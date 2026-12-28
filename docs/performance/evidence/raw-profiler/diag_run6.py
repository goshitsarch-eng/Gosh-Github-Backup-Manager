#!/usr/bin/env python3
"""Supplementary diagnostic (NOT part of 5-run stats): triple-read status/statm/rollup at same instant."""
import os, time, signal, subprocess, tempfile, pathlib
BIN = os.path.abspath("target/release/gosh-github-backup-manager")
RAW = pathlib.Path("docs/performance/evidence/raw-profiler")
home = tempfile.mkdtemp(prefix="gosh-prof-diag6-")
env = dict(os.environ); env["HOME"]=home
env["XDG_CONFIG_HOME"]=os.path.join(home,".config"); env["XDG_DATA_HOME"]=os.path.join(home,".local","share"); env["XDG_CACHE_HOME"]=os.path.join(home,".cache")
out=open(str(RAW/"run6diag.stdout.log"),"wb"); err=open(str(RAW/"run6diag.stderr.log"),"wb")
t0=time.monotonic(); proc=subprocess.Popen([BIN],env=env,stdout=out,stderr=err,start_new_session=True); pid=proc.pid
print(f"run6diag PID={pid} HOME={home}",flush=True)
lines=[f"run6diag PID={pid} HOME={home} DISPLAY={env.get('DISPLAY')} WAYLAND_DISPLAY={env.get('WAYLAND_DISPLAY')} XDG_SESSION_TYPE={env.get('XDG_SESSION_TYPE')}"]
def snap(label):
    try: status=open(f"/proc/{pid}/status").read()
    except Exception as e: status=str(e)
    try: statm=open(f"/proc/{pid}/statm").read()
    except Exception as e: statm=str(e)
    try: roll=open(f"/proc/{pid}/smaps_rollup").read()
    except Exception as e: roll=str(e)
    def get(txt,k):
        for l in txt.splitlines():
            if l.startswith(k+":"): return l
        return ""
    pagesize = os.sysconf("SC_PAGE_SIZE")
    res_pages = int(statm.split()[1]) if statm.split() else -1
    s=f"[{label}] wall={time.monotonic()-t0:.2f}s {get(status,'VmRSS')} | {get(status,'VmHWM')} | statm='{statm.strip()}' resident_kB={res_pages*pagesize//1024} pagesize={pagesize} | {get(roll,'Rss')} | {get(roll,'Pss')} | {get(roll,'Private_Clean')} | {get(roll,'Private_Dirty')} | {get(roll,'Anonymous')} | {get(roll,'Swap')}"
    print(s,flush=True); lines.append(s)
for target in (5,10):
    while time.monotonic()-t0<target: time.sleep(0.2)
    if proc.poll() is not None: break
    snap(f"t={target}s#1"); snap(f"t={target}s#2"); snap(f"t={target}s#3")
# X11 window list attempt (best effort; app is Wayland-native so may be absent)
for cmd in (["xprop","-root","_NET_CLIENT_LIST","_NET_ACTIVE_WINDOW"],["grim","-t","ppm","/dev/stdout"]):
    try:
        r=subprocess.run(cmd,capture_output=True,timeout=10)
        tag = "xprop" if cmd[0]=="xprop" else "grim_probe"
        if cmd[0]=="xprop":
            (RAW/f"run6diag.{tag}.txt").write_text(f"$ {' '.join(cmd)}\nrc={r.returncode}\n{r.stdout.decode(errors='replace')}{r.stderr.decode(errors='replace')}")
            lines.append(f"xprop rc={r.returncode} out={r.stdout[:300]!r} err={r.stderr[:200]!r}")
        else:
            lines.append(f"grim probe rc={r.returncode} bytes={len(r.stdout)} (screenshot not saved; probe only)")
    except Exception as e:
        lines.append(f"{cmd[0]} ERROR {e}")
try:
    os.killpg(os.getpgid(pid), signal.SIGTERM); proc.wait(timeout=5); lines.append("terminated=SIGTERM")
except subprocess.TimeoutExpired:
    try: os.killpg(os.getpgid(pid), signal.SIGKILL)
    except Exception: proc.kill()
    proc.wait(timeout=5); lines.append("terminated=SIGKILL")
out.close(); err.close()
(RAW/"run6diag.txt").write_text("\n".join(lines)+"\n")
print("\n".join(lines),flush=True)
