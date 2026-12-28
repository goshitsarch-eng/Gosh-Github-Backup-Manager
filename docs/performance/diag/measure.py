#!/usr/bin/env python3
import os, subprocess, tempfile, time, signal, sys, json

def measure(binary, label, runs=3, idle=10.0):
    out = []
    for i in range(runs):
        home = tempfile.mkdtemp(prefix="diag-home-")
        env = dict(os.environ)
        env["HOME"] = home
        env.pop("GPUI_HEADLESS", None)
        p = subprocess.Popen([binary], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            time.sleep(idle)
            status = {}
            with open(f"/proc/{p.pid}/status") as f:
                for line in f:
                    k, _, v = line.partition(":")
                    status[k.strip()] = v.strip()
            smaps = {}
            with open(f"/proc/{p.pid}/smaps_rollup") as f:
                for line in f:
                    parts = line.split()
                    if len(parts) >= 2 and parts[0] in ("Rss:", "Pss:", "Private_Clean:", "Private_Dirty:", "Shared_Clean:", "Shared_Dirty:"):
                        smaps[parts[0][:-1]] = int(parts[1])
            threads = []
            for t in sorted(os.listdir(f"/proc/{p.pid}/task")):
                try:
                    with open(f"/proc/{p.pid}/task/{t}/comm") as f:
                        threads.append(f.read().strip())
                except FileNotFoundError:
                    pass
            rec = {
                "label": label, "run": i + 1, "pid": p.pid, "home": home,
                "VmRSS_kB": status.get("VmRSS"), "VmHWM_kB": status.get("VmHWM"),
                "Threads": status.get("Threads"), "thread_names": threads,
                "smaps_kB": smaps,
            }
            out.append(rec)
            print(json.dumps(rec), flush=True)
        finally:
            try:
                p.send_signal(signal.SIGTERM)
                p.wait(timeout=5)
            except Exception:
                try:
                    p.kill(); p.wait(timeout=5)
                except Exception as e:
                    print(f"kill failed {label}: {e}", file=sys.stderr)
    return out

if __name__ == "__main__":
    base = os.path.dirname(os.path.abspath(__file__))
    results = []
    for name in ("diag-empty", "diag-label"):
        results += measure(os.path.join(base, "target/release", name), name)
    with open(os.path.join(base, "measure-results.json"), "w") as f:
        json.dump(results, f, indent=2)
