#!/usr/bin/env python3
"""Regression-A GUI probe: fixture server + isolated launch + screenshot + SIGTERM own PID only."""
import json, os, signal, subprocess, sys, time, urllib.request, urllib.error
from pathlib import Path

WS = Path("/home/gosh/github/Gosh-Github-Backup-Manager")
BIN = WS / "target/release/gosh-github-backup-manager"
TMP = Path(sys.argv[1])
MODE = sys.argv[2]  # gui15 or plain15
PORT = 18081

def pre_pids():
    out = subprocess.run(["ps","-eo","pid,args"], capture_output=True, text=True).stdout
    return sorted(int(l.split()[0]) for l in out.splitlines() if "gosh-github-backup-manager" in l and "/work/" in l or ("gosh-github-backup-manager" in l and str(WS) in l))

preexisting = pre_pids()
print(f"PREEXISTING_PIDS={preexisting}", flush=True)

# origins
origins = TMP / "origins"; origins.mkdir(parents=True, exist_ok=True)
for i in range(3):
    r = origins / f"demo-repo-{i}"
    r.mkdir(exist_ok=True)
    if not (r/".git").exists():
        subprocess.run(["git","init","-qb","main",str(r)], check=True)
        for k,v in [("user.name","Fixture"),("user.email","fixture@example.invalid")]:
            subprocess.run(["git","-C",str(r),"config",k,v], check=True)
        (r/"README.md").write_text(f"demo {i}\n")
        subprocess.run(["git","-C",str(r),"add","."], check=True)
        subprocess.run(["git","-C",str(r),"commit","-qm","initial"], check=True)
print(f"ORIGINS_CREATED={list(origins.iterdir())}", flush=True)

fixture = subprocess.Popen([sys.executable, str(WS/"tests/gui_fixture.py"), str(origins), str(PORT)],
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
print(f"FIXTURE_PID={fixture.pid}", flush=True)
try:
    time.sleep(1.5)
    # probe endpoints (loopback only)
    for path in ["/user", "/user/repos?page=1", "/user/repos?page=2", "/user/orgs"]:
        req = urllib.request.Request(f"http://127.0.0.1:{PORT}{path}", headers={"Authorization":"Bearer " + "fixture-" + "session"})
        try:
            with urllib.request.urlopen(req, timeout=5) as resp:
                body = resp.read().decode()
                data = json.loads(body)
                desc = f"len={len(data)} names={[x.get('name') for x in data]} clone_urls={[x.get('clone_url') for x in data]}" if isinstance(data, list) else str(data)[:200]
                print(f"FIXTURE_GET {path} -> {resp.status} {desc}", flush=True)
        except Exception as e:
            print(f"FIXTURE_GET {path} -> ERROR {e}", flush=True)
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/user")
    try:
        urllib.request.urlopen(req, timeout=5); print("FIXTURE_NOAUTH -> unexpected 200", flush=True)
    except urllib.error.HTTPError as e:
        print(f"FIXTURE_NOAUTH -> {e.code} {e.read().decode()[:120]}", flush=True)

    home = TMP / ("home-gui" if MODE=="gui15" else "home-plain15"); home.mkdir(exist_ok=True)
    env = dict(os.environ)
    env.update({
        "HOME": str(home),
        "XDG_DATA_HOME": str(home/".local/share"), "XDG_CONFIG_HOME": str(home/".config"), "XDG_CACHE_HOME": str(home/".cache"),
        "RUST_LOG": "info",
        "GOSH_GITHUB_API_ROOT": f"http://127.0.0.1:{PORT}",
        "GOSH_GITHUB_DEVICE_ROOT": f"http://127.0.0.1:{PORT}",
        "DISPLAY": os.environ.get("DISPLAY", ":0"),
    })
    if os.environ.get("WAYLAND_DISPLAY"): env["WAYLAND_DISPLAY"] = os.environ["WAYLAND_DISPLAY"]
    logpath = WS / f"docs/performance/evidence/raw-regression/launch-{MODE}.log"
    shotpath = WS / "docs/performance/evidence/raw-regression/gui-launch-fullscreen.png"
    with open(logpath, "w") as logf:
        proc = subprocess.Popen([str(BIN)], env=env, stdout=logf, stderr=subprocess.STDOUT)
        print(f"APP_PID={proc.pid} MODE={MODE}", flush=True)
        try:
            if MODE == "gui15":
                time.sleep(8)
                alive = proc.poll() is None
                print(f"APP_ALIVE_AFTER_8S={alive} poll={proc.poll()}", flush=True)
                if alive:
                    r = subprocess.run(["grim", str(shotpath)], capture_output=True, text=True, timeout=20)
                    print(f"GRIM_EXIT={r.returncode} stdout={r.stdout[:300]!r} stderr={r.stderr[:500]!r} exists={shotpath.exists()}", flush=True)
                    if shotpath.exists():
                        from PIL import Image
                        im = Image.open(shotpath); print(f"SCREENSHOT_SIZE={im.size} mode={im.mode} bytes={shotpath.stat().st_size}", flush=True)
                    # memory snapshot
                    try:
                        smaps = Path(f"/proc/{proc.pid}/smaps_rollup").read_text()
                        keep = [l for l in smaps.splitlines() if any(k in l for k in ("Rss:","Pss:","Private","Shared"))]
                        print("SMAPS_ROLLUP " + " | ".join(keep), flush=True)
                        status = Path(f"/proc/{proc.pid}/status").read_text()
                        print("VMHWM " + " | ".join(l for l in status.splitlines() if l.startswith(("VmHWM:","VmRSS:","VmSize:"))), flush=True)
                    except Exception as e:
                        print(f"SMAPS_ERROR {e}", flush=True)
            else:
                time.sleep(15)
                alive = proc.poll() is None
                print(f"APP_ALIVE_AFTER_15S={alive} poll={proc.poll()}", flush=True)
                if alive:
                    try:
                        smaps = Path(f"/proc/{proc.pid}/smaps_rollup").read_text()
                        keep = [l for l in smaps.splitlines() if any(k in l for k in ("Rss:","Pss:","Private","Shared"))]
                        print("SMAPS_ROLLUP " + " | ".join(keep), flush=True)
                        status = Path(f"/proc/{proc.pid}/status").read_text()
                        print("VMHWM " + " | ".join(l for l in status.splitlines() if l.startswith(("VmHWM:","VmRSS:","VmSize:"))), flush=True)
                    except Exception as e:
                        print(f"SMAPS_ERROR {e}", flush=True)
                    r = subprocess.run(["grim", str(WS/"docs/performance/evidence/raw-regression/plain15-fullscreen.png")], capture_output=True, text=True, timeout=20)
                    print(f"GRIM15_EXIT={r.returncode} stderr={r.stderr[:300]!r}", flush=True)
        finally:
            if proc.poll() is None:
                print(f"SIGTERM_OWN_PID={proc.pid}", flush=True)
                proc.send_signal(signal.SIGTERM)
                try:
                    rc = proc.wait(timeout=10); print(f"APP_EXIT_AFTER_SIGTERM={rc}", flush=True)
                except subprocess.TimeoutExpired:
                    print("APP_DID_NOT_EXIT_AFTER_SIGTERM_10S", flush=True)
                    proc.kill(); print(f"APP_EXIT_AFTER_SIGKILL={proc.wait(timeout=5)}", flush=True)
            else:
                print(f"APP_ALREADY_EXITED={proc.poll()}", flush=True)
    print("---APP_LOG---", flush=True)
    print(logpath.read_text(errors="replace")[:8000], flush=True)
    print("---END_APP_LOG---", flush=True)
finally:
    if fixture.poll() is None:
        fixture.terminate()
        try: fixture.wait(timeout=5)
        except subprocess.TimeoutExpired: fixture.kill()
    print(f"FIXTURE_EXIT={fixture.poll()}", flush=True)
    print(f"POST_PIDS={pre_pids()}", flush=True)
    still = [p for p in preexisting if Path(f'/proc/{p}').exists()]
    print(f"PREEXISTING_STILL_ALIVE={still}", flush=True)
