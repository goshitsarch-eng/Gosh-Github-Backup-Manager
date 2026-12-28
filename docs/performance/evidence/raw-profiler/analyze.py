#!/usr/bin/env python3
import json, pathlib, re, statistics, collections

RAW = pathlib.Path("docs/performance/evidence/raw-profiler")

def kb(v):
    m = re.search(r"(\d+)", str(v or ""))
    return int(m.group(1)) if m else None

def stats(vals):
    vals = sorted(v for v in vals if v is not None)
    return f"median={statistics.median(vals)} min={min(vals)} max={max(vals)} n={len(vals)} vals={vals}"

runs = []
for i in range(1,6):
    runs.append(json.loads((RAW/f"run{i}.json").read_text()))

print("=== PER-TIMEPOINT STATS (kB unless noted) ===")
for t in (5,10,30,60):
    print(f"--- t={t}s ---")
    for field in ("VmRSS","VmHWM","VmSize","VmPeak"):
        print(f" {field}: {stats([kb(r['samples'][t//5-1 if False else [s['t_s'] for s in r['samples']].index(t)]['status'].get(field)) for r in runs])}")
    # simpler indexing: samples ordered 5,10,30,60
    idx = [5,10,30,60].index(t)
    for rfield in ("Rss","Pss","Pss_Dirty","Pss_Anon","Pss_File","Pss_Shmem","Private_Clean","Private_Dirty","Shared_Clean","Shared_Dirty","Anonymous","Swap","SwapPss"):
        print(f" rollup.{rfield}: {stats([kb(r['samples'][idx]['rollup'].get(rfield)) for r in runs])}")
    print(f" Threads(task): {stats([r['samples'][idx]['threads_task'] for r in runs])}")
    cpus = [r['samples'][idx]['idle_cpu_pct_since_prev'] for r in runs]
    print(f" idle_cpu_pct_since_prev: {cpus}")
    gaps = [kb(r['samples'][idx]['status'].get('VmRSS')) - kb(r['samples'][idx]['rollup'].get('Rss')) for r in runs]
    print(f" VmRSS-minus-rollupRss: {gaps}")

print("\n=== THREAD NAMES per run (60s) ===")
for r in runs:
    c = collections.Counter(r['samples'][-1]['thread_names'])
    print(r['run'], dict(c))

print("\n=== CPU TICKS ===")
for r in runs:
    print(r['run'], [(s['t_s'], s['utime_ticks'], s['stime_ticks'], s['idle_cpu_pct_since_prev']) for s in r['samples']])

# --- smaps parse (run1 60s, also check all runs sums) ---
def parse_smaps(path):
    vmas = []
    cur = None
    for line in path.read_text().splitlines():
        m = re.match(r"^([0-9a-f]+)-([0-9a-f]+)\s+(\S+)\s+(\S+)\s+(\S+)\s+(\d+)\s*(.*)$", line)
        if m:
            if cur: vmas.append(cur)
            size_kb = (int(m.group(2),16)-int(m.group(1),16))//1024
            cur = {"addr": f"{m.group(1)}-{m.group(2)}", "perms": m.group(3), "offset": m.group(4),
                   "dev": m.group(5), "inode": m.group(6), "path": m.group(7).strip(), "Size": size_kb,
                   "Rss":0,"Pss":0,"Private_Clean":0,"Private_Dirty":0,"Shared_Clean":0,"Shared_Dirty":0,"Anonymous":0}
            continue
        if cur is not None and ":" in line:
            k,v = line.split(":",1)
            kk = k.strip()
            if kk in ("Rss","Pss","Private_Clean","Private_Dirty","Shared_Clean","Shared_Dirty","Anonymous","Swap"):
                cur[kk]=kb(v)
            elif kk == "VmFlags":
                cur["VmFlags"]=v.strip()
    if cur: vmas.append(cur)
    return vmas

def pss(v):
    return kb(v.get("Pss")) or 0

for run in ("run1","run2","run3","run4","run5"):
    vmas = parse_smaps(RAW/f"{run}.smaps_60s.txt")
    dri = [v for v in vmas if v['path'].startswith("/dev/dri")]
    print(f"\n{run}: nVMAs={len(vmas)} sumSize={sum(v['Size'] for v in vmas)} sumRss={sum(v.get('Rss',0) for v in vmas)} sumPss={sum(pss(v) for v in vmas)} dri_n={len(dri)} dri_Size={sum(v['Size'] for v in dri)} dri_Rss={sum(v.get('Rss',0) for v in dri)} gap60={kb(runs[int(run[-1])-1]['samples'][-1]['status'].get('VmRSS')) - kb(runs[int(run[-1])-1]['samples'][-1]['rollup'].get('Rss'))}")
    # per-run rollup anomaly detail
    r60 = runs[int(run[-1])-1]['samples'][-1]['rollup']
    print(f"  {run} 60s rollup Private_Clean={r60.get('Private_Clean')} Shared_Clean={r60.get('Shared_Clean')} Pss_File={r60.get('Pss_File')} Swap={r60.get('Swap')}")

vmas = parse_smaps(RAW/"run1.smaps_60s.txt")
print("\n=== RUN1 TOP 25 BY PSS ===")
for v in sorted(vmas, key=pss, reverse=True)[:25]:
    print(f"Pss={pss(v):>7} Rss={v.get('Rss',0):>7} Size={v['Size']:>7} PrivClean={v.get('Private_Clean',0):>6} PrivDirty={v.get('Private_Dirty',0):>6} Anon={v.get('Anonymous',0):>6} {v['perms']} {v['path'] or '(anon)'} off={v['offset']} inode={v['inode']}")
print("\n=== RUN1 TOP 15 BY RSS ===")
for v in sorted(vmas, key=lambda v: v.get('Rss',0), reverse=True)[:15]:
    print(f"Rss={v.get('Rss',0):>7} Pss={pss(v):>7} Size={v['Size']:>7} {v['perms']} {v['path'] or '(anon)'}")
print("\n=== RUN1 TOP 15 BY SIZE (incl non-resident) ===")
for v in sorted(vmas, key=lambda v: v['Size'], reverse=True)[:15]:
    print(f"Size={v['Size']:>8} Rss={v.get('Rss',0):>7} Pss={pss(v):>7} {v['perms']} {v['path'] or '(anon)'}")
print("\n=== RUN1 VMAs with /dev or nonstandard paths ===")
for v in vmas:
    p=v['path']
    if p.startswith("/dev") or "dri" in p or "dmabuf" in p or "memfd" in p or "shader" in p.lower():
        print(f"Size={v['Size']:>7} Rss={v.get('Rss',0):>7} Pss={pss(v):>7} {v['perms']} {p}")

def cat(v):
    p=v['path']
    if p=="[heap]": return "heap"
    if p=="[stack]": return "main-stack"
    if p.startswith("[stack"): return "thread-stacks"
    if p=="[vdso]": return "vdso"
    if p=="[vvar]": return "vvar"
    if p=="": return "anon"
    if p.startswith("/dev"): return "device:"+p
    if p.startswith("["): return "special:"+p
    if "/fonts/" in p or p.endswith((".ttf",".otf",".woff2")): return "fonts"
    if p.startswith("//"): return "deleted/other"
    return "file:"+p.split("/")[-1]

print("\n=== RUN1 CATEGORY TOTALS (Rss/Pss/Size kB) ===")
agg=collections.defaultdict(lambda:[0,0,0,0])
for v in vmas:
    c=cat(v); a=agg[c]; a[0]+=v.get('Rss',0); a[1]+=pss(v); a[2]+=v['Size']; a[3]+=1
for c,(rss,psss,size,n) in sorted(agg.items(), key=lambda kv:-kv[1][1]):
    print(f"{c:40s} n={n:3d} Rss={rss:>7} Pss={psss:>7} Size={size:>8}")

print("\n=== RUN1 AGGREGATE BY PATH (top 20 by Pss) ===")
bypath=collections.defaultdict(lambda:[0,0,0])
for v in vmas:
    p=v['path'] or "(anon)"
    bypath[p][0]+=v.get('Rss',0); bypath[p][1]+=pss(v); bypath[p][2]+=v['Size']
for p,(rss,psss,size) in sorted(bypath.items(), key=lambda kv:-kv[1][1])[:20]:
    print(f"Pss={psss:>7} Rss={rss:>7} Size={size:>8} {p}")
