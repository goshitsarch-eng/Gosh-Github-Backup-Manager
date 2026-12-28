# Memory baseline (verified)

Baseline for all before/after comparisons in this investigation.
Raw evidence: [evidence/memory-profiler.md](evidence/memory-profiler.md)
and [evidence/raw-profiler/](evidence/raw-profiler/) (sampler,
per-run JSON, smaps, pmap). Framework floor:
[evidence/framework-investigator.md](evidence/framework-investigator.md).
Benchmark tool: `scripts/memory-bench/memory_bench.py`
(baseline JSONs land in `docs/performance/baselines/`).

## Metric definitions (never interchangeable)

- **VmRSS**: kernel resident counter (`/proc/<pid>/status`). Counts
  shared pages at full weight. This is the metric of the original
  198 MiB report, so acceptance is judged on it.
- **smaps Rss**: sum of resident pages over CPU VMAs. On this host
  it is ~42 MiB below VmRSS; the difference has no CPU-VMA owner
  (inferred GPU-mapped buffer objects; unproven, debugfs denied).
- **PSS**: shared pages charged proportionally. Co-residency
  dependent — other Mesa processes on the desktop move it by
  ~13 MiB with no change in this process.
- **Private**: Private_Clean + Private_Dirty from smaps_rollup —
  pages only this process holds.
- **VmHWM**: peak VmRSS since exec (startup peak).
- GPU memory: **unavailable** on this host (no tooling access).

Every comparison in this mission reports RSS **and** PSS **and**
Private. A lower PSS alone never counts as an optimization.

## Environment

Linux aarch64 (10 cores, 16 KiB pages), GNOME Wayland session
(`DISPLAY=:0` is Xwayland), Apple M5 GPU, wgpu selects the GL
adapter while also enumerating Vulkan (aurora HW + lvp llvmpipe).
Release binary `target/release/gosh-github-backup-manager`
(32,829,200 B, stripped) at git `b9c652a`, fresh isolated profile
(Connect screen), 1200×800 window requested. Three unrelated
instances from another session (`/work/...`) share Mesa pages on
this desktop and are part of why PSS varies run to run.

## Production app, idle (5 runs, medians)

| t | VmRSS MiB | VmHWM MiB | smaps Rss MiB | PSS MiB | Private MiB | Threads |
|---|---|---|---|---|---|---|
| 5 s | 168.3 (162.9–170.2) | 171.5 (166.9–173.6) | 125.6 | 106.1 | 103.0 | 32 (28–37) |
| 10 s | 168.2 | 171.5 | 125.6 | 106.1 | 103.0 | 32 |
| 30 s | 167.1 (145.8–168.9) | 171.5 | 125.5 | 105.7 | 102.5 | 32 |
| 60 s | 167.1 (145.6–168.5) | 171.5 | 125.3 | 105.6 | 102.3 | 32 |

Idle CPU 0.0% in 13/15 intervals. No growth 10 s → 60 s. Startup
peak is reached by 5 s; overshoot over settled ≈ 4.4 MiB. The
145 MiB minimums are one run whose ~42 MiB VmRSS−smaps gap halved
at 30 s (cause unresolved; see profiler report).

## What the original 198 MiB was

VmRSS at 5 s idle under headless sway + Mesa llvmpipe (software
rendering buffers in CPU memory, shared pages at full weight),
per `docs/migration/performance-report.md`. The same metric on
this hardware-rendered session is 168.3 MiB. Wave 2 re-measures
llvmpipe vs hardware on this host under controlled driver
selection (see `evidence/rendering-comparator.md` when landed);
until then the ~30 MiB delta is consistent-with, not proof of,
the software-rendering cost.

## Framework floor (same GPUI 0.3.0, features, release profile)

| App | VmRSS MiB (mean of 3, 10 s) | PSS MiB | Private_Dirty MiB | Threads |
|---|---|---|---|---|
| diag-empty (empty window) | 152.9 | ~87 | ~55 | 28–29 |
| diag-label (+ Inter label) | 160.1 | unstable* | ~56 | 29–33 |
| production | 168.3 @5 s | 106.1 | ~57 | ~32 |

*PSS flipped ~27 MiB between label runs as file pages changed
private↔shared accounting; rank by RSS/Private here.

So at idle the whole application (UI tree, services linked,
profile load) costs only ~8 MiB RSS over a window with one
label, and ~15 MiB over an empty window. Any idle-RSS win must
come from what the empty window already pays: wgpu/Mesa driver
enumeration and buffers, font database, binary/library pages,
allocator and thread infrastructure. App-state optimizations
matter instead under load (backup/verify of many repositories),
which the channel investigation quantifies.

## Largest settled contributors (run 1 smaps, PSS)

Anonymous+heap ~49.7 MiB; libLLVM ~22.4 MiB (faulted in by
llvmpipe Vulkan enumeration although GL renders); executable
text/rodata ~19.7 MiB; libgallium ~4.7 MiB PSS (16.5 MiB RSS);
Vulkan ICDs aurora+lvp ~6.1 MiB; plus the ~41.9 MiB
VmRSS-only gap with no VMA owner. Fonts have zero file
mappings (Inter is embedded).

## Reproduction

```sh
python3 scripts/memory-bench/memory_bench.py \
  target/release/gosh-github-backup-manager \
  --label cold-idle --runs 5 --samples 5,10,30,60 \
  --output docs/performance/baselines/prod-hw.json
```

Longer idle points (5/15 min), window operations, and active
workloads are covered in MEMORY-REGRESSION-TESTING.md; idle
flatness 10 s→60 s plus a 60-minute soak in the regression phase
stand in for the 15-minute point if session time runs short,
and any substitution is called out there explicitly.
