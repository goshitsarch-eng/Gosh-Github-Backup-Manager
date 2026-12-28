# Rendering comparator — HW (Apple M5) vs llvmpipe SW, GL/Vulkan probes, arena probe

Measured 2026-12-28 on this host (Linux aurora 7.3.0-96 aarch64, GNOME
Wayland, `WAYLAND_DISPLAY=wayland-0`, `DISPLAY=:0`), git `b9c652a`.
Production binary `target/release/gosh-github-backup-manager` (32,829,200 B),
plus `diag-empty` / `diag-label` from `docs/performance/diag/` (empty and
single-label 1200×800 GPUI windows). All launches used a fresh isolated
`HOME` per run via `scripts/memory-bench/memory_bench.py`; configs ran
sequentially, never two GUI launches at once. Only PIDs this run started
were signalled (bench tool process-group SIGTERM; manual maps captures
SIGTERM to their own session group). The three pre-existing instances under
`/work/target/release/` (PIDs 540786, 541487, 547029, still running at
write time) were never signalled — their shared Mesa pages make PSS alone
noisy, so RSS, PSS and Private are always reported together below.

## Headline

- Software rendering is not a rounding error: forcing llvmpipe (config B)
  raises the production binary from **VmRSS 167.8 / smaps-RSS 125.8 /
  PSS 106.3 / Private 103.2 MiB (HW, config A)** to **237.4 / 237.4 /
  209.5 / 189.5 MiB** — +69.6 MiB VmRSS (+41%), +103.2 MiB PSS (+97%),
  +86.3 MiB Private, and threads 29 → 42, at every timepoint 5–60 s.
- Most of that delta is framework+driver, not app code: the empty
  `diag-empty` binary (no app UI at all) moves +55.7 MiB VmRSS /
  +80.4 MiB PSS / +63.4 MiB Private under the same forcing. Subtracting
  it leaves an app-specific residual of only +13.9 VmRSS / +22.8 PSS/
  Private MiB for the full Connect screen (and just +3.1 / +7.5 MiB
  against `diag-label`, which already exercises text rendering).
- `WGPU_BACKEND=gl` and `WGPU_BACKEND=vulkan` are **not honored** by this
  build: both probes enumerate the same 2 adapters and select the same
  Apple M5 GL adapter as the default, with identical driver maps and
  medians within ~2 MiB of HW-default (evidence below).
- `MALLOC_ARENA_MAX=2` on HW is worth **−12.7 MiB PSS / −12.8 MiB
  Private / −12.5 MiB anonymous** (−12% PSS) — real, but an env probe
  only; nothing in the shipped binary sets it.

## Configs (exact forcing)

| ID | Name | Env passed via bench `--env` (target only) |
|---|---|---|
| A | HW-default | *(none)* |
| B | SW-llvmpipe | `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json`, `LIBGL_ALWAYS_SOFTWARE=1`, `GALLIUM_DRIVER=llvmpipe` |
| C | GL-only probe | `WGPU_BACKEND=gl` |
| D | Vulkan-only probe | `WGPU_BACKEND=vulkan` |
| E | Allocator probe on HW | `MALLOC_ARENA_MAX=2` |

Runs: prod A and B `--runs 5 --samples 5,10,30,60`; prod C/D/E
`--runs 3 --samples 10,30`; diag-empty/diag-label A and B
`--runs 3 --samples 10,30`. Every run in every config completed all
samples alive and ended on SIGTERM (bench stdout `.txt` files alongside
each JSON in `raw-rendering/`).

Terminology: the bench Markdown column "RSS" is **smaps Rss**
(`rss_kib`). Wave-1's headline 168.3 MiB is **VmRSS** (`/proc/<pid>/status`,
includes the ~42 MiB GPU-charged gap with no CPU VMA). Both are tabulated
here so neither number is silently substituted for the other.
"Private" = Private_Clean + Private_Dirty from `smaps_rollup`.
All values are medians across runs, in MiB.

## Per-config medians at 10 s (the one timepoint every config has)

| Binary / config | VmRSS | RSS (smaps) | PSS | Private | VmHWM | Threads |
|---|---:|---:|---:|---:|---:|---:|
| prod A HW-default (n=5) | 167.8 | 125.8 | 106.3 | 103.2 | 168.4 | 29 |
| prod B SW-llvmpipe (n=5) | 237.4 | 237.4 | 209.5 | 189.5 | 237.4 | 42 |
| prod C `WGPU_BACKEND=gl` (n=3) | 170.0 | 127.9 | 107.9 | 104.7 | 170.0 | 33 |
| prod D `WGPU_BACKEND=vulkan` (n=3) | 168.4 | 126.5 | 106.9 | 103.8 | 168.9 | 28 |
| prod E `MALLOC_ARENA_MAX=2` (n=3) | 155.1 | 113.3 | 93.6 | 90.4 | 156.3 | 29 |
| diag-empty A HW (n=3) | 154.1 | 121.1 | 101.6 | 98.3 | 154.1 | 30 |
| diag-empty B SW (n=3) | 209.8 | 209.8 | 182.0 | 161.7 | 209.8 | 42 |
| diag-label A HW (n=3) | 159.0 | 121.3 | 101.9 | 98.7 | 159.0 | 29 |
| diag-label B SW (n=3) | 225.5 | 225.5 | 197.6 | 177.3 | 225.5 | 42 |

Ranges at 10 s (min–max): prod A PSS 105.4–108.8, Private 102.2–105.6,
VmRSS 166.8–170.2; prod B PSS 204.1–210.6, Private 188.6–190.3, VmRSS
225.5–238.5 (one run at 225.5 MiB, rest 237–238); prod E PSS 93.5–94.9,
Private 90.2–91.7. Values are flat from 5 s to 60 s for prod A/B
(identical medians at 5/10/30/60 s; see the per-config `.md` files) and
flat 10 s → 30 s everywhere else — idle numbers, no drift. Idle CPU was
0.0% in every sampled interval in every config.

Note the VmRSS−RSS gap: prod A +42.0 MiB (the wave-1 GPU-charged gap;
diag-empty A +33.0), prod B **0.0** (SW buffers are ordinary CPU RAM, so
counter and smaps agree; diag-empty B also 0.0). That is why B's VmRSS
delta (+69.6) is *smaller* than its PSS delta (+103.2): HW VmRSS already
carried ~42 MiB that PSS never counted.

Baseline saved: `docs/performance/baselines/prod-hw-b9c652a.json`
(byte-copy of `raw-rendering/prod-A-hw.json`). This reproduces wave-1:
167.8 vs 168.3 MiB VmRSS median, PSS 106.3 vs 105.6, Private 103.2 vs
102.3, VmHWM 168.4 vs 171.5 (threads 29 vs 32 median — run-to-run Mesa
thread variance; wave-1 range was 28–37).

## HW vs SW delta, split app vs framework+driver (B − A at 10 s, MiB)

| Metric | prod Δ (B−A) | diag-empty Δ | diag-label Δ | prod − diag-empty (app residual) | prod − diag-label |
|---|---:|---:|---:|---:|---:|
| VmRSS | +69.6 | +55.7 | +66.5 | +13.9 | +3.1 |
| RSS (smaps) | +111.6 | +88.7 | +104.2 | +22.9 | +7.4 |
| PSS | +103.2 | +80.4 | +95.7 | +22.8 | +7.5 |
| Private | +86.3 | +63.4 | +78.6 | +22.9 | +7.7 |
| VmHWM | +69.0 | +55.7 | +66.5 | +13.3 | +2.5 |
| Anonymous | +42.3 | +33.2 | +39.9 | +9.1 | +2.4 |
| Threads | +13 | +12 | +13 | +1 | 0 |

Reading: **~75–80% of the PSS/Private SW penalty exists with no app code
at all** (diag-empty column) — llvmpipe's CPU-side render/animation
buffers, LLVM JIT, and +12 Mesa worker threads land in any GPUI window.
The residual app-specific part is +22.8 MiB PSS against diag-empty, but
only +7.5 MiB against diag-label: most of the "residual" is just the
text/atlas work the Connect screen shares with diag-label, already
priced into diag-label's SW delta. Consistent with that, the app's own
overhead over diag-empty *grows* under SW (HW: +4.7 PSS MiB, 106.3 vs
101.6; SW: +27.5 MiB, 209.5 vs 182.0) because the app renders more
surface/text into CPU buffers — but even so, framework+driver dominates.
Anonymous memory alone accounts for +42.3 of prod's +86.3 Private delta.

Caveat on the subtraction: diag-empty and prod differ in window content,
not just "app on/off", so `prod − diag-empty` is an attribution estimate,
presented alongside the diag-label version rather than as exact math.

## Which backend actually engaged (maps + adapter log, never env alone)

One manual run per config (isolated HOME, snapshot at 10 s, SIGTERM to
the captured PID's own group; all six alive at 10 s, rc=−15). Files:
`raw-rendering/maps-<label>.txt` (full `/proc/<pid>/maps`),
`maps-<label>.drivers.txt` (driver `.so` summary), `.status.txt` /
`.smaps_rollup.txt` at 10 s, `.stderr.txt` (adapter-selection log).

| Capture | Adapter log (stderr) | Driver maps |
|---|---|---|
| prod-A-hw | `Found 2 GPU adapter(s): Apple M5 … (Gl)`, `llvmpipe … (Vulkan)` → `Selected GPU adapter: "Apple M5 (G17G C0)" (Gl)` | `libvulkan_aurora.so` ×4, `libvulkan_lvp.so` ×3, `libLLVM.so` ×8, 71× `/dev/dri/renderD128` |
| prod-B-sw | `Found 1 GPU adapter(s): llvmpipe (LLVM 23.1.8) (Vulkan)` → `Selected … "llvmpipe" (Vulkan)`; `MESA-EGL: warning: egl: failed to create dri2 screen` | **no aurora, no `/dev/dri`**, `libvulkan_lvp.so` ×3, `libLLVM.so` ×8 |
| diag-empty-A-hw | *(no adapter log — diag binary sets no logger)* | aurora ×4 + lvp ×3, 51× `/dev/dri/renderD128` |
| diag-empty-B-sw | `MESA-EGL: warning: egl: failed to create dri2 screen` | **no aurora, no `/dev/dri`**, lvp ×3 only |
| prod-C-gl (`WGPU_BACKEND=gl`) | identical to A: 2 adapters, `Selected "Apple M5" (Gl)` | identical set to A, 75× `/dev/dri/renderD128` |
| prod-D-vulkan (`WGPU_BACKEND=vulkan`) | identical to A: 2 adapters, `Selected "Apple M5" (Gl)` | identical set to A, 72× `/dev/dri/renderD128` |

Conclusions:

1. **Config B really is llvmpipe Vulkan** (not merely "env was set"):
   the aurora ICD and every `/dev/dri/renderD128` mapping disappear, the
   adapter list collapses to the single llvmpipe (Cpu) adapter, and that
   adapter is selected. Same map signature in diag-empty-B. The
   `LIBGL_ALWAYS_SOFTWARE`/`GALLIUM_DRIVER` vars are belt-and-braces;
   the winning adapter is the Vulkan llvmpipe one because enumeration
   found only it once `VK_ICD_FILENAMES` pinned the ICD list.
2. **Config A enumerates llvmpipe but renders on HW GL**: both ICDs are
   mapped (aurora ×4 VMA groups, lvp ×3) even though the selected
   adapter is Apple M5 GL — enumeration faults the llvmpipe driver in
   regardless (wave-1 found the same ~22.8 MiB libLLVM private-clean).
   Presence of `libvulkan_lvp.so` in a map therefore does *not* prove SW
   rendering; absence of aurora/`/dev/dri` does.
3. **`WGPU_BACKEND` is not honored by this build.** Both probes produce
   byte-for-byte the same adapter enumeration, the same selection
   ("Apple M5" Gl — note D does *not* select the Vulkan adapter), the
   same driver set, and medians within noise of A (C: +1.6 PSS MiB,
   threads 33 vs 29; D: +0.6 PSS MiB, threads 28). There is no
   GL-only or Vulkan-only configuration reachable this way; forcing a
   backend would need a code-level `InstanceDescriptor` change in
   GPUI's wgpu context, not an env var. (Whether wgpu 0.3 renamed the
   env var or GPUI passes explicit backends is not separable from
   outside the binary; the observable contract — env has no effect — is
   what matters for benchmarking.)

## MALLOC_ARENA_MAX=2 effect (prod E − A at 10 s, MiB)

| VmRSS | RSS | PSS | Private | VmHWM | Anonymous | Threads |
|---:|---:|---:|---:|---:|---:|---:|
| −12.7 | −12.5 | −12.7 | −12.8 | −12.1 | −12.5 | 0 (29 vs 29) |

The entire saving is anonymous (allocator arenas retained by idle
Mesa/GPUI worker threads); Private ranges don't overlap (E 90.2–91.7 vs
A 102.2–105.6), so it is not noise. It is ~12% of PSS — the largest
single lever found in this pass — but it exists only as a probe:
glibc reads the variable at process start, so shipping it would mean
setting it in the environment/launcher or calling `mallopt(M_ARENA_MAX)`
before any thread spawns, each with perf/behaviour trade-offs this
pass did not measure. Recorded as a candidate, not a recommendation.

## What llvmpipe would have done to the original 198 MiB measurement

The original 198 MiB (docs/migration/performance-report.md, via wave-1)
was VmRSS at 5 s idle in a rootless container under headless sway with
`WLR_RENDERER=pixman` and Mesa llvmpipe. Today's controlled A/B says
llvmpipe inflates exactly that metric by **+69.6 MiB (+41%)** on this
host/session (167.8 HW → 237.4 SW), and inflates the fairer metrics far
more: PSS 106.3 → 209.5 (+97%), Private 103.2 → 189.5 (+84%). Three
honest consequences:

1. **198 MiB was never app memory.** Even on HW today, PSS is 106 MiB
   and Private 103 MiB against 168 MiB VmRSS; under llvmpipe the VmRSS
   additionally carried tens of MiB of CPU render buffers (of which
   ~56 MiB VmRSS / ~80 MiB PSS is present in an empty GPUI window with
   no app code). Quoting 198 MiB as "the app uses 198 MiB" overstates
   the app by roughly 2× on a PSS basis.
2. **A HW rendering of that old setup would plausibly have read
   ~130–145 MiB VmRSS** (198 minus a 56–70 MiB SW penalty) — but this is
   a transferred estimate, not a measurement: the old setup differed in
   compositor (sway/pixman vs GNOME/Mutter), container vs bare metal,
   kernel, and llvmpipe path (Gallium/pixman compositing vs today's
   Vulkan-llvmpipe adapter). The delta's *sign and rough size* transfer;
   its exact value does not.
3. **Today's SW number (237.4 MiB VmRSS) is higher than the old 198**,
   which proves the two setups are not the same measurement: forcing
   Vulkan llvmpipe on a 42-thread Mesa stack under GNOME costs more
   than the old headless-sway path did. Anyone comparing "198 then vs
   237 now" as a regression would be comparing rendering stacks, not
   app changes — same binary, same git, both llvmpipe, still not
   comparable. Cross-stack comparisons must be labelled, never diffed
   (as `benchmark-engineer.md` §S10 already warned).

Bottom line for budgets: gate on HW numbers (PSS/Private/VmHWM from
`prod-hw-b9c652a.json`), and treat any llvmpipe/sway-headless number —
198 MiB included — as "framework floor + SW tax", useful only against
other SW numbers from the *same* stack.

## Raw data & reproduction

- `raw-rendering/prod-{A-hw,B-sw,C-gl,D-vk,E-arena2}.json|.md|.stdout.txt`
- `raw-rendering/diag-{empty,label}-{A-hw,B-sw}.json|.md|.stdout.txt`
- `raw-rendering/maps-{prod-A-hw,prod-B-sw,diag-empty-A-hw,diag-empty-B-sw,prod-C-gl,prod-D-vulkan}.{txt,drivers.txt,status.txt,smaps_rollup.txt,stderr.txt}` + `maps-capture.stdout.txt`
- `../baselines/prod-hw-b9c652a.json` — prod A baseline (5 runs × 4 samples)

Reproduce prod A: `python3 scripts/memory-bench/memory_bench.py --runs 5
--samples 5,10,30,60 --label prod-A-hw-default --output <json>
target/release/gosh-github-backup-manager` (add the three `--env` pairs
from config B for the SW variant). No production source was modified;
writes confined to `docs/performance/evidence/rendering-comparator.md`,
`docs/performance/evidence/raw-rendering/`, `docs/performance/baselines/`.
All configs launched first try — no config was unavailable, no retries
needed.
