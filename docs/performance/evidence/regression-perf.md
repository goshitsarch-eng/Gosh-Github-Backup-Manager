# Regression tester C — performance A/B (final binary vs b9c652a baseline)

Date: 2026-12-28 (host `aurora`, aarch64). Tester role: perf A/B only.
Production source was not modified; only this file and the raw outputs
under `docs/performance/evidence/raw-rendering/` were written.

## Binaries and baseline reconstruction

- Final binary: `target/release/gosh-github-backup-manager`,
  sha256 `2b0485990edf068509f72b99b17afbdd6a2a1ab348ca869acd19d77196dc013d`
  (matches `docs/performance/baselines/prod-hw-final.json`), size 32,745,360 B.
- Original b9c652a binary is gone (target was rebuilt); its sha256 in the
  baseline JSON is `5cdd4cff…`, size 32,829,200 B. No same-machine,
  same-metric startup comparison against it is possible (see §1).
- Baselines used:
  - `docs/performance/baselines/prod-hw-b9c652a.json` (label `prod-A-hw-default`, 5 runs × 60 s)
  - `docs/performance/baselines/prod-hw-final.json` (label `prod-hw-final`, 5 runs × 60 s)
  - `docs/performance/baselines/prod-hw-final-arena2.json` (3 runs, for §1 context)
- Old first-frame numbers in `docs/migration/performance-report.md` §Results
  (cold startup to first frame 0.62 s / 0.33 s, warm 0.33 s) compare the
  original Godot app against the Rust+GPUI app in an old harness — they are
  **not** b9c652a-vs-final measurements and use a different metric than the
  proxy below.

Memory medians at idle (10 s sample; RSS/PSS/Private from smaps_rollup,
VmHWM = peak VmRSS median over runs) — all four reported together:

| Metric (KiB) | b9c652a median | final median | Change |
|---|---:|---:|---:|
| RSS | 128,864 | 126,928 | −1.5 % |
| PSS | 108,871 | 107,790 | −1.0 % |
| Private (clean+dirty) | 105,632 | 104,752 | −0.8 % |
| VmHWM (peak median; final max one run 181,840) | 172,480 | 170,864 | −0.9 % |

No memory metric regresses; all four move slightly down (within run noise).

## 1. Startup proxy (launch → VmRSS first ≥ 100 MiB)

Method: Python probe polls `/proc/<pid>/status` VmRSS every 10 ms from
`Popen` (this session's own child, `start_new_session=True`, pgid == pid
verified before any signal). Fresh isolated `HOME` per launch, bounded
15 s deadline, SIGTERM then SIGKILL to own process group only, temp HOME
removed after. **This is a proxy** (shared libraries fault in fast, so
VmRSS crosses 100 MiB long before first frame); it is not a first-frame
measurement and must not be subtracted from the old 0.33–0.62 s numbers.

Raw: `raw-rendering/startup-proxy-default.json`,
`raw-rendering/startup-proxy-arena2.json` (includes a +1 s settle snapshot
of VmRSS/VmHWM/Threads and smaps_rollup RSS/PSS/Private per run).

| Variant | n | Values (ms) | Median | Min | Max |
|---|---:|---|---:|---:|---:|
| default | 5 | 40.98, 51.83, 54.66, 41.45, 61.60 | 51.83 | 40.98 | 61.60 |
| `MALLOC_ARENA_MAX=2` | 3 | 83.14, 73.79, 41.44 | 73.79 | 41.44 | 83.14 |

Settle (+1 s) medians, default: RSS(smaps) ≈126,816 KiB, PSS ≈107,748 KiB,
Private ≈104,720 KiB, VmHWM ≈176,880 KiB, Threads 30 — consistent with
`prod-hw-final.json`. Arena2 settle: RSS ≈115,664, PSS ≈96,621,
Private ≈93,600, VmHWM ≈165,728 KiB (lower arena footprint, as in
`prod-hw-final-arena2.json`).

Verdict on startup:

- **No valid b9c652a-vs-final startup delta exists.** The old harness
  measured time-to-first-frame (0.33–0.62 s) for the Godot→GPUI migration;
  today's proxy measures time-to-100 MiB VmRSS (median 51.83 ms). Different
  metric, different binary pair, original binary gone. No delta is claimed.
- Arena2 vs default: median is nominally +42 % (73.79 vs 51.83 ms), but
  ranges overlap heavily (arena2 min 41.44 ms ≈ default min 40.98 ms;
  default max 61.60 ms) with n=3. This is **not** a repeatable >5 %
  regression by the stated criterion; it is inconclusive noise at this
  sample size. Flagged as such, not as a confirmed regression.

## 2. Idle CPU (from saved JSONs)

`cpu_interval_pct` median is **0.0 % in both** `prod-hw-b9c652a.json` and
`prod-hw-final.json` at the 10 s, 30 s and 60 s samples (n=5 each).
Individual non-zero intervals are sporadic single ticks in both sets
(baseline: up to 0.25 %; final: one 0.4 % interval at 10 s, otherwise
0.0/0.05 %). No idle-CPU regression; both stay at 0.0 % median.

## 3. Verify throughput micro-benchmark (channel-probe)

Source: `docs/performance/diag-channel/results.txt` (saved pre-fix section
and appended optimizer-core rerun) and
`docs/performance/evidence/optimizer-core.md`, via the real
`gosh-services::verify_backups` in `docs/performance/diag-channel/src/channel-probe.rs`.

| Mode, N=1000 | Before (emissions 1000) | After, saved (emissions 16) | Today rerun (emissions 16) |
|---|---:|---:|---:|
| missing-dir (stat only) | 13.47 ms | 2.37 ms (optimizer-core table); raw rerun line in results.txt says 2.00 ms | **1.54 ms** |
| prefailed (no FS/git) | 29.95 ms | 1.83 ms (table); raw line 1.81 ms | **1.64 ms** |

Note the small internal discrepancy: `optimizer-core.md` tabulates
2.37 ms / 1.83 ms, while the appended raw rerun in `results.txt` records
2.00 ms / 1.81 ms for the same runs. Either figure is the same magnitude.

Today's rerun (Part A only, `channel-probe a`, cargo-verified up to date,
exit 0; raw in `raw-rendering/channel-probe-rerun-a.txt`):
missing-dir N=1000 median wall **1.54 ms**, cloned rows 8,680
(was 500,500), cloned bytes 1,406,160 (was 81,081,000), final payload
complete (`last_is_full true`); prefailed N=1000 **1.64 ms**. Same
magnitude as the saved post-fix numbers (1.5–2.4 ms), i.e. roughly
6–9× faster than the 13.47 ms pre-fix missing-dir wall. The throughput
fix still holds today; no regression.

## 4. Thread count

From the saved JSONs (all samples, all runs):

| Binary | Median threads | Observed range |
|---|---:|---:|
| b9c652a (`prod-hw-b9c652a.json`) | 29 | 28–30 |
| final (`prod-hw-final.json`) | 30 | 28–33 |

(The task brief quoted a 29–32 baseline range; the saved b9c652a JSON
itself shows 28–30 with median 29 — the JSON governs.) Final median 30
is within run-to-run noise of the baseline; no thread-count regression.
Today's startup-probe settle snapshots likewise showed 28–31 threads
(default) / 29–33 (arena2), consistent with both JSONs.

## Overall verdict

**No confirmed >5 % repeatable regression found.**

- Memory (RSS/PSS/Private/VmHWM): final is 0.8–1.5 % below baseline medians.
- Idle CPU: 0.0 % median in both.
- Threads: median 30 vs 29, ranges overlap.
- Verify throughput: post-fix magnitude reproduced today (1.54 ms vs saved
  2.00–2.37 ms after, vs 13.47 ms before) — improvement retained.
- Startup: only a VmRSS-proxy for the final binary exists (median
  51.83 ms default). It cannot be compared with the old first-frame
  0.33–0.62 s figures or with the gone b9c652a binary, so no startup
  delta is claimed. Arena2 startup median is nominally higher but with
  overlapping ranges at n=3 — inconclusive, not a confirmed regression.

Only this session's own PIDs were signalled; the three pre-existing
`/work` instances (PIDs 540786, 541487, 547029) were left running and
verified still present at the end of testing.
