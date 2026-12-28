#!/usr/bin/env python3
import json, pathlib, re, statistics
RAW = pathlib.Path("docs/performance/evidence/raw-profiler")
def kb(v):
    m=re.search(r"(\d+)",str(v or "")); return int(m.group(1)) if m else None
def mib(k): return round(k/1024,1)
def mm(vals):
    vals=sorted(vals); return f"{mib(statistics.median(vals))} ({mib(min(vals))}–{mib(max(vals))})"
runs=[json.loads((RAW/f"run{i}.json").read_text()) for i in range(1,6)]
print("| t | VmRSS MiB med (min–max) | VmHWM MiB | smaps Rss MiB | PSS MiB | PrivClean+PrivDirty MiB* | Threads |")
for idx,t in enumerate((5,10,30,60)):
    vmrss=[kb(r["samples"][idx]["status"]["VmRSS"]) for r in runs]
    hwm=[kb(r["samples"][idx]["status"]["VmHWM"]) for r in runs]
    rss=[kb(r["samples"][idx]["rollup"]["Rss"]) for r in runs]
    pss=[kb(r["samples"][idx]["rollup"]["Pss"]) for r in runs]
    priv=[kb(r["samples"][idx]["rollup"]["Private_Clean"])+kb(r["samples"][idx]["rollup"]["Private_Dirty"]) for r in runs]
    thr=[r["samples"][idx]["threads_task"] for r in runs]
    print(f"| {t}s | {mm(vmrss)} | {mm(hwm)} | {mm(rss)} | {mm(pss)} | {mm(priv)} | {statistics.median(thr)} ({min(thr)}–{max(thr)}) |")
print("\nPer-run 60s detail (kB):")
for r in runs:
    s=r["samples"][-1]
    print(r["run"], "VmRSS",kb(s["status"]["VmRSS"]),"VmHWM",kb(s["status"]["VmHWM"]),"VmSize",kb(s["status"]["VmSize"]),"Rss",kb(s["rollup"]["Rss"]),"Pss",kb(s["rollup"]["Pss"]),"PrivClean",kb(s["rollup"]["Private_Clean"]),"PrivDirty",kb(s["rollup"]["Private_Dirty"]),"SharedClean",kb(s["rollup"]["Shared_Clean"]),"Anon",kb(s["rollup"]["Anonymous"]),"Swap",kb(s["rollup"]["Swap"]),"gap",kb(s["status"]["VmRSS"])-kb(s["rollup"]["Rss"]))
print("\nIdle CPU % per interval (5-10s,10-30s,30-60s):")
for r in runs:
    print(r["run"], [r["samples"][i]["idle_cpu_pct_since_prev"] for i in (1,2,3)], "ticks@5s ut+st=", r["samples"][0]["utime_ticks"]+r["samples"][0]["stime_ticks"], "ticks@60s=", r["samples"][-1]["utime_ticks"]+r["samples"][-1]["stime_ticks"])
