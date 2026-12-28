# Memory profiler evidence — Gosh GitHub Backup Manager (release binary)

Measured 2026-12-28 (host clock; session timestamps in raw logs are UTC
`2026-12-28T01:14Z`+). Agent role: `memory-profiler`. This is a re-measure on
the **real desktop session** of this host, not the headless-sway container
used for the original 198 MiB figure in
[docs/migration/performance-report.md](../migration/performance-report.md).
Read the reconciliation section before quoting either number.

## Headline

- Settled idle (fresh isolated profile, Connect screen, untouched window):
  **VmRSS median 167.1 MiB** at 60 s (5-run min–max 145.6–168.5 MiB; the
  minimum is one run whose GPU-charged gap partly vanished, see below),
  **smaps Rss median 125.3 MiB**, **PSS median 105.6 MiB**,
  **private (Private_Clean + Private_Dirty) median 102.3 MiB**,
  **VmHWM (startup peak) median 171.5 MiB**, threads median 32 (28–37),
  idle CPU 0.0 % in 13 of 15 sampled intervals.
- VmRSS exceeds smaps Rss by a near-constant **42,912 kB (41.9 MiB)** in
  4 of 5 runs at every timepoint. That memory is counted by the kernel mm
  RSS counter (and by `/proc/<pid>/statm`) but is **not resident in any CPU
  VMA** that smaps walks: `/dev/dri/renderD128` CPU mappings total only
  7,360 kB Size with Rss 0. Attribution of the gap to GPU-mapped buffer
  objects is an inference, not proven here (debugfs was permission-denied);
  the gap itself is proven three ways (status, statm, rollup) in run 6.
- Largest proven private contributors at 60 s (run 1 smaps, PSS basis):
  anonymous mappings 27,776 kB, `[heap]` 23,136 kB, the executable's own
  text/rodata 20,208 kB, and **libLLVM private-clean ≈ 22.8 MiB** — the Mesa
  driver stack is loaded and faulted in even though the AGX GL adapter is
  selected, because wgpu also enumerates the llvmpipe Vulkan adapter.

## Environment

| Item | Value |
|---|---|
| Host | Linux aurora 7.3.0-96.fc45.aurora.aarch64, aarch64, 10 cores exposed |
| Kernel page size | 16 KiB (`os.sysconf('SC_PAGE_SIZE')`, smaps `KernelPageSize: 16 kB`) |
| Session | GNOME on **Wayland**: `XDG_SESSION_TYPE=wayland`, `WAYLAND_DISPLAY=wayland-0`, `DISPLAY=:0` is Xwayland (`XAUTHORITY=/run/user/1000/.mutter-Xwaylandauth.*`) |
| Display | grim PPM header 2560×1664 framebuffer pixels; window requests 1200×800 centered ([main.rs:67](../../crates/gosh-app/src/main.rs)) — actual placed size unverified (no Wayland window-list tool; `xprop` shows no Xwayland clients because the window is Wayland-native) |
| Renderer selected | Apple M5 integrated GPU via **GL** (wgpu log: `Selected GPU adapter: "Apple M5 (G17G C0)" (Gl)`); llvmpipe Vulkan also enumerated as a candidate. See `raw-profiler/run1.stderr.log`. This differs from the original report's headless `WLR_RENDERER=pixman` + llvmpipe-only setup. |
| Binary | `target/release/gosh-github-backup-manager`, 32,829,200 bytes, ELF aarch64 PIE, stripped, dynamically linked. Not rebuilt for this task. |
| Tools present | `pmap`, `python3`, `/proc` smaps, `ldd`, `xprop`, `grim`, `gdbus` |
| Tools absent (verified with `which`) | `smem`, `heaptrack`, `valgrind`, `perf`, `Xvfb`, `wmctrl`, `xdotool`, `xwininfo`. Consequences: PSS comes from smaps `Pss` fields directly (no smem USS); no allocation-level heap profiling; no isolated virtual display (real session used instead). |

## Method (exact commands)

One launch per run, isolated `HOME` via `tempfile.mkdtemp`, sampling at
5/10/30/60 s after launch:

```sh
export PATH="$HOME/.cargo/bin:$PATH"   # not needed: no rebuild
python3 docs/performance/evidence/raw-profiler/sampler.py run<N>   # ×5
```

`sampler.py` sets `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
`XDG_CACHE_HOME` inside the temp profile, inherits `DISPLAY=:0` and
`WAYLAND_DISPLAY` from the session, launches the release binary with
`subprocess.Popen(..., start_new_session=True)`, and at each timepoint reads
`/proc/<pid>/status` (VmRSS, VmHWM, VmSize, VmPeak, Threads),
`/proc/<pid>/smaps_rollup` (saved verbatim), `/proc/<pid>/task` count and
thread names, and `utime+stime` from `/proc/<pid>/stat` (idle CPU = tick
delta / 100 ticks·s⁻¹ / wall delta). At 60 s it also saves full
`/proc/<pid>/smaps` and `pmap -x <pid>`. Termination: SIGTERM to the
process group it started, SIGKILL only on timeout. All 5 runs ended on
SIGTERM (`rc=-15`); no other process was signalled.

Supplementary diagnostic run 6 (`diag_run6.py`, **not** part of the 5-run
statistics) triple-reads status/statm/smaps_rollup back-to-back at 5 s and
10 s to test the VmRSS↔smaps gap at a single instant.

Static linkage/base data:

```sh
ldd target/release/gosh-github-backup-manager   # saved to raw-profiler/ldd.txt
pmap -x <pid>                                    # per run, raw-profiler/run<N>.pmap_60s.txt
python3 docs/performance/evidence/raw-profiler/analyze.py    # smaps parsing
python3 docs/performance/evidence/raw-profiler/gen_tables.py # tables below
```

No production source was modified; writes are confined to
`docs/performance/evidence/`.

## Five-run statistics (idle, fresh profile)

All values kB in raw JSON; MiB below = kB/1024. `n=5` per timepoint.
Private = Private_Clean + Private_Dirty from smaps_rollup.

| t | VmRSS MiB med (min–max) | VmHWM MiB med (min–max) | smaps Rss MiB med (min–max) | PSS MiB med (min–max) | Private MiB med (min–max) | Threads med (min–max) |
|---|---|---|---|---|---|---|
| 5 s | 168.3 (162.9–170.2) | 171.5 (166.9–173.6) | 125.6 (120.6–128.2) | 106.1 (101.0–108.6) | 103.0 (97.7–105.3) | 32 (28–37) |
| 10 s | 168.2 (162.9–170.1) | 171.5 (166.9–173.6) | 125.6 (120.6–128.2) | 106.1 (101.1–108.6) | 103.0 (98.0–105.3) | 32 (28–37) |
| 30 s | 167.1 (145.8–168.9) | 171.5 (166.9–173.6) | 125.5 (120.6–127.0) | 105.7 (93.5–106.2) | 102.5 (77.5–103.0) | 32 (28–37) |
| 60 s | 167.1 (145.6–168.5) | 171.5 (166.9–173.6) | 125.3 (120.4–126.6) | 105.6 (93.2–106.2) | 102.3 (77.2–103.0) | 32 (28–37) |

Rollup detail at 60 s (median/min–max, kB): Private_Clean 46,384
(18,064–47,040); Private_Dirty 58,368 (53,264–61,024); Shared_Clean 23,456
(23,152–50,496); Shared_Dirty 64 constant; Anonymous 58,064
(52,960–60,720); Swap 0 in 4 runs, 3,488 in run 2. VmSize median
1,348,848 kB (1,217,104–1,482,208) — virtual reservations (thread-stack
guards and a 256 MiB arena), not resident memory.

Per-run 60 s (kB):

| run | VmRSS | VmHWM | VmSize | Rss | Pss | PrivClean | PrivDirty | SharedClean | Anon | Swap | VmRSS−Rss |
|---|---|---|---|---|---|---|---|---|---|---|---|
| run1 | 171104 | 176992 | 1249456 | 128192 | 108216 | 47040 | 57936 | 23152 | 57632 | 0 | 42912 |
| run2 | 149072 | 175568 | 1217104 | 128272 | 108121 | 46384 | 58368 | 23456 | 58064 | 3488 | 20800 |
| run3 | 171856 | 177760 | 1482208 | 128944 | 108792 | 46384 | 59040 | 23456 | 58736 | 0 | 42912 |
| run4 | 166656 | 170912 | 1448128 | 123264 | 103145 | 46512 | 53264 | 23424 | 52960 | 0 | 43392 |
| run5 | 172560 | 174656 | 1348848 | 129648 | 95446 | 18064 | 61024 | 50496 | 60720 | 0 | 42912 |

Idle CPU (`utime+stime` delta, % of one core): run1 0.0/0.0/0.033,
run2 0.2/0.0/0.0, run3–run5 0.0/0.0/0.0 for the 5–10 s / 10–30 s / 30–60 s
intervals. Total CPU consumed by 5 s after launch: 9–20 ticks
(0.09–0.20 CPU-seconds), essentially flat thereafter. GPUI does not redraw
when idle on this session either.

Two single-run anomalies, both explained by the data rather than hidden:

- **run5 PSS collapse at 30 s** (PSS 111,162 kB at 10 s → 95,770 kB at
  30 s with Rss unchanged): Private_Clean fell 47,040 → 18,320 kB while
  Shared_Clean rose to 50,624 kB and Pss_File fell to 34,727 kB. File pages
  that were private-clean became shared between samples — i.e. another
  process on the system mapped the same Mesa libraries in that window.
  PSS is co-residency-dependent; VmRSS/Pss_File swings of ≈13 MiB can occur
  with zero change in this process's own footprint.
- **run2 VmRSS drop at 30 s** (172,640 → 149,328 kB with smaps Rss flat):
  the VmRSS−Rss gap halved (44,032 → 20,800 kB) and stays there at 60 s;
  run2 also shows Swap 3,488 kB from 30 s. Whatever the gap folios are,
  about 22 MiB of them left RSS in this run only. Cause unresolved
  (idle BO-cache eviction is a guess; debugfs evidence was unavailable).

## Startup peak vs settled

VmHWM was already at its final value at the 5 s sample in all 5 runs and
never increased afterward (identical VmHWM at 5/10/30/60 s per run). Median
peak 175,568 kB (171.5 MiB, range 166.9–173.6 MiB) vs median settled VmRSS
171,104 kB at 60 s: the startup overshoot above settled RSS is only
≈4.4 MiB median. The memory cost is paid by 5 s and then flat; there is no
slow leak or growth across the 60 s idle window in any run (all rollup
fields constant between 10 s and 60 s except the two anomalies above).

## Smaps breakdown (run 1, settled at 60 s)

362 VMAs. Sum of VMA Size = 1,249,456 kB (matches VmSize and the
`pmap -x` total line `total kB 1249456 128192 58000`); sum of VMA Rss =
128,192 kB, exactly the rollup Rss. Full capture:
`raw-profiler/run1.smaps_60s.txt`.

Top 25 VMAs by PSS (kB):

| PSS | Rss | Size | PrivClean | PrivDirty | Anon | Mapping |
|---|---|---|---|---|---|---|
| 22528 | 22528 | 22528 | 0 | 22528 | 22528 | `[heap]` |
| 15184 | 15184 | 22000 | 15184 | 0 | 0 | binary `r-xp` (text) |
| 13811 | 14528 | 68192 | 13632 | 0 | 0 | `libLLVM.so.23.1` `r-xp` |
| 7808 | 7808 | 71952 | 7808 | 0 | 0 | `libLLVM.so.23.1` `r--p` |
| 5568 | 5568 | 5568 | 0 | 5568 | 5568 | anon `rw-p` |
| 3840 | 3840 | 8816 | 3840 | 0 | 0 | binary `r--p` (rodata) |
| 3474 | 15488 | 44960 | 976 | 0 | 0 | `libgallium-27.0.0-devel.so` `r-xp` |
| 2777 | 3136 | 25392 | 2688 | 0 | 0 | `libvulkan_aurora.so` `r-xp` |
| 2296 | 2368 | 7936 | 2272 | 0 | 0 | `libvulkan_lvp.so` `r-xp` (llvmpipe ICD) |
| 2048 | 2048 | 2048 | 0 | 2048 | 2048 | anon ×8 rows (arenas/thread stacks) |
| 1312 | 1312 | 1312 | 0 | 1312 | 1312 | `libLLVM.so.23.1` `r--p` (dirty reloc) |
| 1136 | 1136 | 1136 | 0 | 1136 | 1136 | binary `r--p` |
| 1040 | 1040 | 1040 | 0 | 1040 | 1040 | `libgallium…so` `r--p` |
| 1040 | 1040 | 1040 | 0 | 1040 | 1040 | anon `rw-p` |
| 768 | 768 | 262656 | 0 | 768 | 768 | anon arena reservation (256 MiB VMA) |
| 720 | 720 | 720 | 0 | 720 | 720 | anon `rw-p` |
| 608 | 608 | 1616 | 0 | 608 | 608 | `[heap]` (second VMA) |

Category totals (run 1, 60 s):

| Category | VMAs | Rss kB | Pss kB | Size kB |
|---|---|---|---|---|
| Anonymous (incl. thread stacks/arenas, excl. main stack) | 91 | 27776 | 27776 | 939008 |
| `[heap]` | 2 | 23136 | 23136 | 24144 |
| `libLLVM.so.23.1` (file) | 8 | 23696 | 22979 | 141648 |
| Executable (file) | 4 | 20208 | 20208 | 32112 |
| `libgallium-27.0.0-devel.so` (file) | 4 | 16864 | 4850 | 46416 |
| `libvulkan_aurora.so` (file) | 4 | 3920 | 3561 | 26224 |
| `libvulkan_lvp.so` (file) | 3 | 2768 | 2696 | 8336 |
| Mesa shader cache index (memfd/file in profile cache) | 2 | 336 | 320 | 4128 |
| All other shared libraries (file, combined) | ~170 | ~7000 | ~1100 | ~20000 |
| `/dev/dri/renderD128` (device) | 74 | 0 | 0 | 7360 |
| Main `[stack]`, vdso, vvar | 3 | 240 | 192 | 320 |

Reading of the breakdown:

- **Shared libraries** dominate RSS but not PSS: gallium alone is
  16,864 kB RSS yet only 4,850 kB PSS because most of its pages are shared
  with other Mesa processes on this desktop. LLVM is the opposite: of its
  22,979 kB PSS, 21,440 kB is private-clean (this process appears to be the
  only one with those pages faulted in), making LLVM the single largest
  library cost to *this* process (≈22.4 MiB PSS). The `anon ×8` row in the
  top-25 table represents eight distinct 2,048 kB VMAs (ranks 10–17).
- **Private anonymous + heap** (Private_Dirty 57,936 kB) is the largest
  private block: `[heap]` 23,136 kB plus anonymous 27,776 kB (eight
  2,048 kB arena/stack VMAs, one 5,568 kB anon VMA, the 256 MiB arena
  reservation of which only 768 kB is resident, etc.). No allocation-level
  attribution inside the heap is possible with the available tools.
- **Stacks**: main stack 192 kB resident; thread stacks live inside the
  anonymous category (the eight 2 MiB VMAs). Ten 63,488 kB `---p` guard
  reservations inflate VmSize but hold no pages.
- **Fonts**: zero font-file mappings. Inter is embedded with
  `include_bytes!` ([main.rs:62](../../crates/gosh-app/src/main.rs)) and
  handed to the text system from memory, so its cost sits inside the
  executable's rodata/heap pages, not in any mmap'd font file.
- **GPU/device**: 74 `/dev/dri/renderD128` CPU mappings, total Size
  7,360 kB, Rss 0, PSS 0 (plus two 16 kB mutter dmabuf format-table memfds,
  PSS 1 kB each, and one `memfd:lp_dma_buf`, Rss 0). None of the
  VmRSS−smaps gap lives in CPU mappings.

Thread composition at 60 s (run 1, 29 threads): 2 main app threads,
10× `Worker-*`, 3× `zbus::Connectio`, `async-io`, `smol-1`, `Timer`,
2× `blocking-*`, 2× `agx-bo-cache`, `gosh-g:agx_sh0..2` (AGX shader
threads), `gosh-gi:disk$0` ×2, `disk$1`, `gosh-git:gdrv0`. Across runs the
count varies 28–37 almost entirely through AGX shader threads
(run 3 spawned `agx_sh0..7`) and extra `blocking/disk` threads — which also
explains the VmSize spread (1.19–1.45 GiB of mostly guard reservations).

## ldd and pmap

`ldd` lists only 11 direct dependencies (vdso, libxcb family, libxkbcommon,
libm, libpthread, libc, libdl, libXau, ld-linux): the binary is statically
linked Rust apart from the platform C libraries. That understates the real
footprint because the graphics stack is dlopen'd at runtime. Libraries
actually mapped resident at 60 s, largest first by RSS (run 1, file sizes
on disk in brackets):

| Library | RSS kB | PSS kB | On-disk size |
|---|---|---|---|
| `libLLVM.so.23.1` | 23696 | 22979 | 146,652,256 B |
| Executable itself | 20208 | 20208 | 32,829,200 B |
| `libgallium-27.0.0-devel.so` | 16864 | 4850 | 53,015,464 B |
| `libvulkan_aurora.so` | 3920 | 3561 | 28,309,456 B |
| `libvulkan_lvp.so` | 2768 | 2696 | 9,583,808 B |
| Everything else (libvulkan, GLdispatch, EGL_mesa, SPIRV-Tools, xcb/wayland/xkb, libc, …) | ~7000 combined | ~1100 combined | — |

Note both Vulkan ICDs are mapped and partly faulted in (aurora = AGX
Vulkan, lvp = llvmpipe) although the GL/AGX adapter won selection — the
cost of adapter enumeration. `pmap -x` totals (run 1: Size 1,249,456,
RSS 128,192, Dirty 58,000 kB) agree with smaps; pmap Dirty (58,000 kB)
tracks Private_Dirty + dirty file pages and likewise cannot see the
42,912 kB gap.

## The VmRSS − smaps Rss gap (proven, attribution inferred)

Run 6 triple-reads at the same instant (16 KiB pages):

- t=5 s: VmRSS 172,080 kB; statm resident 10,755 pages × 16 KiB =
  172,080 kB; smaps_rollup Rss 129,072 kB; gap 43,008 kB.
- t=10 s: VmRSS 171,984 kB; statm 10,749 pages = 171,984 kB; Rss
  129,072 kB; gap 42,912 kB.

Status and statm agree exactly; smaps (a CPU page-table walk) sees
≈43 MB less. The `/dev/dri` CPU mappings account for none of it (Size
7,360 kB, Rss 0 in every run). The remaining explanation consistent with
the evidence is folios charged to this mm's RSS counter but mapped only
into the GPU (AGX) page tables — buffer objects the CPU never faults in.
That attribution is **inferred, not proven**: `/sys/kernel/debug/dri/`
returned `Permission denied`, and neither `perf` nor GEM debug tools are
available. The size of the gap is proven; its owner is not.

Practical consequence: on this host, any VmRSS-based number (status,
statm, `ps`, `/usr/bin/time` ru_maxrss) includes ≈42 MiB that no smaps
category can explain. Summing VMA categories will undercount VmRSS by
that amount, every time.

## What the original 198 MiB was, vs these numbers

Per [docs/migration/performance-report.md](../migration/performance-report.md):
198 MiB was **VmRSS after 5 s idle**, release build, fresh isolated profile
(Connect screen), in a rootless container under **headless sway with
`WLR_RENDERER=pixman` and Mesa llvmpipe software rendering** for both apps.
VmRSS at full weight counts every resident page once, shared or not, and
on that setup additionally included llvmpipe's CPU-side animation/render
buffers (the report itself notes RSS included software-rendering buffers).

On this real GNOME/Wayland session with the AGX GL adapter selected, the
same metric (VmRSS at 5 s) is **168.3 MiB median (162.9–170.2 MiB)** —
about 30 MiB lower, consistent with hardware-GPU rendering moving buffers
out of CPU-visible memory, though the two setups differ in kernel,
container, and compositor, so the delta is not a controlled A/B.
Decomposed on this session at 5 s: PSS 106.1 MiB is the fairly-charged
cost; private-clean+dirty is 103.0 MiB; shared pages add ≈23 MiB at full
weight in VmRSS but only ≈3 MiB beyond PSS; and the ≈42 MiB
mm-counter-vs-smaps gap sits in VmRSS with no VMA owner. In other words,
**198 MiB was never the app's private memory** — private memory here is
≈103 MiB, and even VmRSS overstates attributable resident pages by
≈42 MiB. The close-out re-measure in the same report (160–164 MiB max RSS
under `/usr/bin/time`, 4 s bounded launches) is directionally consistent
with the VmHWM range measured here (166.9–173.6 MiB; the close-out used a
shorter 4 s bound and a different session path, and was not re-run here).

## Largest private-memory contributors (proven)

At settled idle, private memory (PSS, run 1 60 s; total private
104,976 kB of 108,216 kB PSS):

1. **Anonymous + heap dirty memory — 50,912 kB combined PSS**
   (anon 27,776 + `[heap]` 23,136; rollup Private_Dirty 57,936 kB adds
   ≈7,024 kB of dirty file/relocation pages on top):
   the app's own working set, GPUI scene/render state, thread stacks and
   allocator arenas. Largest single VMA: `[heap]` 22,528 kB.
2. **libLLVM private-clean — ≈22,752 kB** (13,632 + 7,808 + 1,312 kB
   VMAs): Mesa/llvmpipe machinery loaded during adapter enumeration.
   This is the largest *library* private cost and it is not on the
   selected render path (GL/AGX won). Whether wgpu/Mesa can avoid
   faulting llvmpipe in when another adapter is chosen is a code question
   outside this measurement; the resident cost is proven.
3. **Executable text/rodata — 20,208 kB PSS** (15,184 r-xp + 3,840 r--p +
   1,136 dirty + 48): the 31.3 MiB binary's faulted-in pages, including
   the embedded Inter font.
4. **Vulkan ICDs — aurora 2,688 kB + lvp 2,272 kB private-clean** of their
   totals (PSS 3,561 / 2,696 kB): again enumeration cost, largely off the
   selected path.
5. **Not contributors**: fonts (embedded, no mmap), thread stacks beyond
   ≈16 MiB of the anon total, the 256 MiB arena reservation (768 kB
   resident), DRM CPU mappings (0 RSS), swap (0 in 4 of 5 runs).

Unproven (explicit gaps): the owner of the ≈42 MiB VmRSS−smaps gap; why
run 2's gap halved at 30 s; allocation-level breakdown inside `[heap]`
(no heaptrack/valgrind); GPU-side memory totals (debugfs denied); actual
placed window size (requested 1200×800, unverified on screen); active
(workload) memory — all numbers here are idle/Connect-screen only.

## Raw evidence index

All under `docs/performance/evidence/raw-profiler/`:

- `sampler.py`, `diag_run6.py`, `analyze.py`, `gen_tables.py` — harness
- `run{1..5}.json` — per-run status/rollup/thread/CPU samples
- `run{1..5}.smaps_rollup_{5,10,30,60}s.txt` — rollup snapshots
- `run{1..5}.smaps_60s.txt` — full smaps at 60 s (362–367 VMAs)
- `run{1..5}.pmap_60s.txt` — `pmap -x` at 60 s
- `run{1..5}.stderr.log` — app stderr incl. wgpu adapter selection
- `run{1..5}.{wmctrl,xdotool,xwininfo}.txt` — absent-tool probes
- `run6diag.txt`, `run6diag.stderr.log`, `run6diag.xprop.txt` — gap diagnostic
- `ldd.txt`, `analysis.txt`, `tables.txt` — derived outputs

