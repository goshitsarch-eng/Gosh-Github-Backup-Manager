#!/usr/bin/env python3
"""Launch app once with isolated HOME; sample /proc at 5/10/30/60s."""
import os, sys, time, signal, subprocess, tempfile, json, pathlib

BIN = os.path.abspath("target/release/gosh-github-backup-manager")
RAW = pathlib.Path("docs/performance/evidence/raw-profiler")
CLK_TCK = 100

def read_status(pid):
    d = {}
    try:
        for line in open(f"/proc/{pid}/status"):
            k = line.split(":")[0]
            if k in ("VmRSS","VmHWM","VmSize","Threads","VmPeak","VmData","VmStk","VmExe","VmLib","VmPTE"):
                d[k] = line.split(":",1)[1].strip()
    except FileNotFoundError:
        pass
    return d

def read_rollup(pid, dest):
    try:
        txt = open(f"/proc/{pid}/smaps_rollup").read()
        dest.write_text(txt)
        d = {}
        for line in txt.splitlines()[1:]:
            if ":" in line:
                k, v = line.split(":",1)
                d[k.strip()] = v.strip()
        return d
    except Exception as e:
        return {"error": str(e)}

def cpu_ticks(pid):
    try:
        parts = open(f"/proc/{pid}/stat").read().split()
        # fields 14,15 (1-indexed) -> idx 13,14 ; comm may contain spaces/parens, but gpui binary name has no spaces
        # Safer: split after last ')'
        raw = open(f"/proc/{pid}/stat").read()
        after = raw[raw.rfind(")")+2:].split()
        # after[0]=state(field3); utime field14 -> after[11], stime field15 -> after[12]
        return int(after[11]) + int(after[12]), int(after[11]), int(after[12])
    except Exception as e:
        return None, None, None

def task_count(pid):
    try:
        return len(os.listdir(f"/proc/{pid}/task"))
    except Exception:
        return None

def task_names(pid):
    names = []
    try:
        for t in os.listdir(f"/proc/{pid}/task"):
            try:
                names.append(open(f"/proc/{pid}/task/{t}/comm").read().strip())
            except Exception:
                pass
    except Exception:
        pass
    return sorted(names)

def main():
    run = sys.argv[1]  # e.g. run1
    prefix = RAW / f"{run}"
    home = tempfile.mkdtemp(prefix=f"gosh-prof-{run}-")
    env = dict(os.environ)
    env["HOME"] = home
    env["XDG_CONFIG_HOME"] = os.path.join(home, ".config")
    env["XDG_DATA_HOME"] = os.path.join(home, ".local", "share")
    env["XDG_CACHE_HOME"] = os.path.join(home, ".cache")
    # keep DISPLAY/WAYLAND_DISPLAY/XDG_SESSION_TYPE from parent (real GNOME/Wayland + Xwayland :0)
    print(f"[{run}] HOME={home} DISPLAY={env.get('DISPLAY')} WAYLAND_DISPLAY={env.get('WAYLAND_DISPLAY')} XDG_SESSION_TYPE={env.get('XDG_SESSION_TYPE')}", flush=True)
    out = open(str(prefix)+".stdout.log","wb"); err = open(str(prefix)+".stderr.log","wb")
    t0 = time.monotonic()
    proc = subprocess.Popen([BIN], env=env, stdout=out, stderr=err, start_new_session=True)
    pid = proc.pid
    print(f"[{run}] PID={pid}", flush=True)
    results = {"run": run, "pid": pid, "home": home, "samples": []}
    prev = None  # (monotonic, total_ticks)
    for target in (5,10,30,60):
        while time.monotonic()-t0 < target:
            if proc.poll() is not None:
                print(f"[{run}] EXITED rc={proc.poll()} at {time.monotonic()-t0:.1f}s", flush=True)
                break
            time.sleep(0.2)
        if proc.poll() is not None:
            break
        now = time.monotonic()
        status = read_status(pid)
        roll_dest = pathlib.Path(str(prefix)+f".smaps_rollup_{target}s.txt")
        roll = read_rollup(pid, roll_dest)
        tot, ut, st = cpu_ticks(pid)
        idle_cpu = None
        if prev is not None and tot is not None:
            dt_wall = now - prev[0]; dt_ticks = tot - prev[1]
            idle_cpu = round(100.0*(dt_ticks/CLK_TCK)/dt_wall, 3) if dt_wall>0 else None
        if tot is not None:
            prev = (now, tot)
        sample = {"t_s": target, "wall_since_launch_s": round(now-t0,2), "status": status,
                  "rollup": roll, "threads_task": task_count(pid), "thread_names": task_names(pid),
                  "cpu_total_ticks": tot, "utime_ticks": ut, "stime_ticks": st, "idle_cpu_pct_since_prev": idle_cpu}
        results["samples"].append(sample)
        print(f"[{run}] t={target}s {status} Rss={roll.get('Rss')} Pss={roll.get('Pss')} threads={sample['threads_task']} cpu={idle_cpu}", flush=True)
        if target == 60:
            # full smaps + pmap
            try:
                pathlib.Path(str(prefix)+".smaps_60s.txt").write_text(open(f"/proc/{pid}/smaps").read())
            except Exception as e:
                print(f"smaps fail {e}", flush=True)
            try:
                r = subprocess.run(["pmap","-x",str(pid)], capture_output=True, text=True, timeout=20)
                pathlib.Path(str(prefix)+".pmap_60s.txt").write_text(r.stdout + r.stderr)
            except Exception as e:
                print(f"pmap fail {e}", flush=True)
            # window hints (best effort)
            for cmd in (["wmctrl","-l"], ["xdotool","getactivewindow","getwindowgeometry","--shell"], ["xwininfo","-root","-tree"]):
                try:
                    r = subprocess.run(cmd, capture_output=True, text=True, timeout=5)
                    pathlib.Path(str(prefix)+f".{cmd[0]}.txt").write_text(f"$ {' '.join(cmd)}\nrc={r.returncode}\n{r.stdout}{r.stderr}")
                except Exception as e:
                    pathlib.Path(str(prefix)+f".{cmd[0]}.txt").write_text(f"$ {' '.join(cmd)}\nERROR {e}\n")
    # terminate own PID only
    alive = proc.poll() is None
    results["terminated"] = None
    if alive:
        try:
            os.killpg(os.getpgid(pid), signal.SIGTERM)
        except Exception:
            proc.terminate()
        try:
            proc.wait(timeout=5); results["terminated"]="SIGTERM"
        except subprocess.TimeoutExpired:
            try: os.killpg(os.getpgid(pid), signal.SIGKILL)
            except Exception: proc.kill()
            proc.wait(timeout=5); results["terminated"]="SIGKILL"
    else:
        results["exit_code"] = proc.poll()
    out.close(); err.close()
    pathlib.Path(str(prefix)+".json").write_text(json.dumps(results, indent=2))
    print(f"[{run}] DONE terminated={results['terminated']} rc={proc.poll()}", flush=True)

if __name__ == "__main__":
    main()
