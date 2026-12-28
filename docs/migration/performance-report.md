# Performance Report

Measured 2026-12-27. These numbers describe this test environment
only; they are not production performance claims for end-user
hardware.

## Environment and methodology

- Host: Apple M5 (aarch64, 10 cores exposed), Fedora 45 remix,
  rootless Podman container (Fedora 45) for all builds and runs.
- Rendering: software only — headless sway (`WLR_RENDERER=pixman`)
  with Mesa llvmpipe for both applications. No physical GPU was
  available, so GPU usage, real frame latency, battery and thermal
  behavior are **unavailable** and must be measured on real hardware
  before any release claim.
- New app: release build (`cargo build --release --locked -p gosh-app`,
  Rust 1.101.0), fresh isolated profile (Connect screen).
- Original app: the unmodified `desktop/` project run with the
  Godot 4.7.2 **editor binary** (`godot --path desktop`). This is
  not an exported template build, so its memory/CPU figures are an
  upper bound, not the shipped Godot numbers. Export templates were
  not installed, so an exported-original measurement is unavailable.
- Startup: time from process launch until a captured frame differs
  from the empty-compositor frame (grim polling every 250 ms, so
  values are quantized to ~0.25 s). Two runs each.
- Memory: `VmRSS` from `/proc/<pid>/status` after 5 s idle and again
  after 10 s. Idle CPU: `utime+stime` delta over a 5 s idle window.

## Results

| Metric | Original (Godot editor-run) | Rust + GPUI (release) | Change |
|---|---|---|---|
| Cold startup to first frame | 0.64 s / 0.65 s | 0.62 s / 0.33 s | comparable (within polling granularity) |
| Warm startup | not separately measured | 0.33 s (2nd run) | — |
| Idle RAM (RSS) | ~316 MiB | ~198 MiB | lower in this setup |
| Active RAM | unavailable | unavailable | — |
| Peak RAM | unavailable | unavailable | — |
| Idle CPU (5 s window) | ~250–287 % (of one core) | 0.0 % | GPUI does not redraw when idle; Godot editor binary renders continuously under a vblank-free headless compositor |
| Active CPU | unavailable | unavailable | — |
| Installed size | editor binary 132 MiB (not the exported app) | 31 MiB single binary | exported-original size unavailable |
| Representative workload | Godot suite: 32 checks pass (wall time dominated by engine import/start) | Rust e2e suite: 7 tests in ~0.1 s (excl. compile) | suites are not directly comparable |

## Interpretation and caveats

- The idle-CPU difference mostly reflects the harness: headless
  sway delivers frames on demand, and the Godot editor binary keeps
  its rendering loop busy, while GPUI only presents on invalidation.
  An exported Godot build on a real display would behave better;
  do not quote the 287 % figure as a property of the shipped
  original.
- RSS for both includes software-rendering buffers (llvmpipe). On a
  real GPU the GPUI process should use less system RAM; verify on
  hardware.
- No unbounded growth was observed: GPUI RSS was identical at 5 s
  and 10 s idle. Long-session soak testing remains outstanding.
- Backup throughput is bounded by `git` and the network in both
  implementations (same system-git design); the Rust port adds
  bounded concurrency (1–8 workers, same range as the original)
  and whole-destination ZIP with the same exclusion rule.

## Outstanding measurements before release

1. Exported-original vs packaged-Rust comparison on physical
   Windows/macOS/Linux machines with real GPUs (startup, idle,
   active, peak, battery).
2. Large-account rendering (1k+ repositories) on hardware — the
   virtualized list is designed for this but only 101 fixture
   repositories were exercised here.
3. High-DPI (125–200 %) frame cost on real displays.

## Close-out re-measure (2026-12-27)

Prebuilt release binary on this Linux host (no Rust toolchain here,
so not rebuilt after the close-out source edits): size 32,780,992
bytes (31 MiB); three bounded 4 s launches under `/usr/bin/time`,
maximum RSS 164,368 / 163,168 / 168,080 KB (~160-164 MiB), process
still running at each bound (GUI stayed up). Idle-CPU and
first-frame timing were not re-measured in close-out.
