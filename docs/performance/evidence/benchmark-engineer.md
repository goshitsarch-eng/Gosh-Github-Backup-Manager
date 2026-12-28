# Benchmark engineer evidence — memory_bench tool

Role: benchmark-engineer. Deliverables: `scripts/memory-bench/memory_bench.py`
(Python 3 stdlib only, 714 lines) and `scripts/memory-bench/README.md`.
Production source untouched (`crates/`, `Cargo.toml`, `Cargo.lock`,
`desktop/` read-only per rules; `scripts/memory-bench/` and this file
were the only writes).

Context figures used: `docs/migration/performance-report.md:26-27`
(VmRSS after 5 s idle, ~198 MiB, headless sway + llvmpipe, fresh
isolated profile; idle CPU = utime+stime over 5 s) and the close-out
re-measure at `docs/migration/performance-report.md:73-78` (~160–164 MiB
max RSS under `/usr/bin/time`, 3× 4 s bounded launches).

## Tool design (memory_bench.py)

| Requirement | Implementation |
|---|---|
| Isolated HOME + env passthrough | `run_one` copies `os.environ`, overrides only `HOME`, applies `--env` (`memory_bench.py:252-262`). DISPLAY/WAYLAND_DISPLAY/XDG_RUNTIME_DIR/PATH pass through untouched (recorded in env block, `:181-197`). |
| Sample status + smaps_rollup at configurable times, default 2,5,10,30,60 s | `sample_once` (`:97-141`) reads `VmRSS/VmHWM/VmPeak/Threads`, `Rss/Pss/Pss_Dirty/Private_Clean/Private_Dirty/Shared_*/Anonymous/Swap`, utime/stime via `read_cpu_seconds` (`:85-94`, parses stat after final `)` so comm with spaces is safe). Times via `--samples` (`parse_times`, `:502-515`). |
| VmHWM peak, thread count, idle CPU | VmHWM per sample + per-run max median (`summarise`, `:309-349`); Threads per sample; interval CPU% between consecutive samples + cumulative% per sample. |
| Repeat N runs, default 5 | `--runs` default 5 (`:552`); fresh HOME per run by default, `--reuse-profile` / `--profile-dir` for warm modes (`:585+` main loop). |
| JSON: env block, per-run samples, median/min/max | `build_env_block` (`:181-215`: timestamp, host, OS/kernel, CPUs, python, git rev+dirty, binary abs path/size/sha256, display vars, label/profile/samples/clk_tck); samples store exact KiB ints; `summary.by_sample_s[*]` median/min/max/n per metric (`:309-349`). |
| Human Markdown summary | `markdown_summary` (`:398-443`): env lines, per-t RSS/PSS/Private/VmHWM/Threads/interval-CPU table, peak line, budget table. Always stdout; `--markdown` also writes file. |
| `--budget-mib metric=value` + tolerance + exit code | `parse_budget` (`:517-529`, metrics `rss,pss,private,vmhwm,anonymous,swap` at `:44`), `check_budgets` (`:371-391`): PASS ≤ budget, PASS_WITHIN_TOLERANCE ≤ budget×(1+tol%), FAIL, NO_DATA. Default tol 10%. Exit 1 on FAIL/NO_DATA (`:704`), 2 on usage/launch error (`:53-55`). Observed = median at final sample (`observed_for_budget`, `:352-368`); vmhwm uses median of per-run maxima. |
| `--compare before.json after.json` table | `compare_markdown` (`:458-499`): Before/After/Change MiB and % per metric per common sample t, plus peak-VmHWM row; validates schema via `load_result` (`:449-455`). |
| Cleanup only own PIDs, never root | Target launched `start_new_session=True` (`:267`); `terminate_group` (`:218-249`) refuses to signal if pgid≠pid, SIGTERM→grace→SIGKILL the child's own group only. No privileged operations anywhere; reads only own child's /proc. |

Known design limits (also in README): main PID only (child `git`
processes during a backup are not sampled); point samples (PSS/Private
peaks between samples missed; VmHWM covers RSS peaks); Linux only.

## Validation results (this host, 2026-12-27)

Host facts: Linux 7.3.0-96.fc45.aurora.aarch64, 10 CPUs, Python 3.15.3,
git `b9c652a25d51…`, `SC_CLK_TCK=100`, `DISPLAY=:0`,
`WAYLAND_DISPLAY=wayland-0`.

1. **py_compile:** `python3 -m py_compile scripts/memory-bench/memory_bench.py`
   → `PY_COMPILE_OK`, exit 0.
2. **--help:** full argparse help renders (usage, all flags, `--`
   target-args epilogue), exit 0. Invalid inputs also checked:
   `--runs 0` → `error: --runs must be >= 1`; `--budget-mib bogus=3` →
   argparse error listing valid metrics; nonexistent binary →
   `error: binary not executable`, exit 2.
3. **Fake-target test (`/bin/sleep`, isolated HOME per run):**
   `--runs 2 --samples 1,2 --budget-mib rss=50 --budget-mib vmhwm=50 -- 30`
   → exit 0. Both runs SIGTERM-clean. Per-run sample (run 1, t=1 s):
   `vmrss_kib=2192, vmhwm_kib=2192, threads=1, pss_kib=221,
   private_kib=208 (clean 32 + dirty 176), shared_clean_kib=1984,
   anonymous_kib=176, swap_kib=0, cpu_cumulative_pct=0.0`. Markdown
   medians: RSS 2.1 MiB, PSS 0.2, Private 0.2, VmHWM 2.1, Threads 1.
   Budgets: `rss observed_mib=2.133 PASS (limit 55.0)`,
   `vmhwm … PASS`. JSON env block verified: git rev, dirty=true (the
   new untracked bench files), binary size 69496 B, sha256
   `ffc93c83…c1359556`, display vars captured.
4. **Idle-CPU interval (non-vacuous both ways):** sleep target →
   `cpu_interval_pct=0.0` at t=2. Busy-loop target (`/bin/sh -c
   'while :; do :; done'`, samples 1,2) → interval **97.0%** at t=2,
   RSS 3.6 MiB. This caught and fixed a real bug: the first sample
   initially never seeded the interval baseline (`_cpu_now` only set
   when a previous sample existed), leaving interval CPU permanently
   empty; fixed in `sample_once` (`:135-138` area) and re-verified.
5. **Compare:** two sleep JSONs → Before/After/Change table, all
   deltas `+0.0 MiB / +0.0%`, peak-VmHWM row present, exit 0.
6. **Budget FAIL path:** `--budget-mib rss=1 --budget-tolerance-pct 0`
   on sleep → exit 1 as expected. Early-exit path also exercised
   accidentally-but-usefully first (`-- sleep 30` double-arg made sleep
   exit instantly): runs recorded `already_exited`, 0 samples, budgets
   `NO_DATA`, exit 1 — no crash, no hang.
7. **Cleanup audit:** after all tests, `pgrep` shows no leftover
   `sleep 30`/spinner from this tool (pre-existing unrelated
   `sleep infinity` pid 288568 and other-owner gosh instances under
   `/work/…` were present before and untouched).

**Live GUI smoke: skipped.** `pgrep -f gosh-github-backup-manager`
showed already-running instances not started by me (three PIDs under
`/work/target/release/…`), so per task rules I did not launch the real
binary this round; the memory-profiler owns live runs. The isolated-
HOME + sample + JSON + compare + budget paths are proven on fake
targets; the only unproven-in-this-round path is sampling the actual
GPUI binary (which may fork/respond differently to SIGTERM).

## Scenario matrix proposal

Tool capability key: **A** = fully automatable headlessly today,
**P** = partial (launch/sample automatable, the *action* needing
memory is not), **M** = manual (needs GUI driving or hardware).

| # | Scenario | Command shape | Cap. | Notes / gap |
|---|---|---|---|---|
| S1 | Cold start, fresh profile, idle to 60 s (headline) | `--runs 5 --samples 2,5,10,30,60` default fresh HOME | A | Direct successor to the 198 MiB measurement (`performance-report.md:35`). Gate candidate: rss + vmhwm. |
| S2 | Warm profile (second launch, same HOME) | `--profile-dir <dir>` pre-warmed once, then `--runs 5` | A | Measures warm caches/fonts/config. Expect ≠ cold; never compare S1 vs S2. |
| S3 | Idle soak 5 min / 15 min (leak sniff) | `--runs 1 --samples 60,300,900 --label soak` | A | Slow by definition: nightly only. The growth question is final-vs-5 s Private_Dirty delta; tool gives it, verdict is human/`--compare` eyeball. |
| S4 | Repeated launch/exit cycles | loop S1 externally (shell for-loop, aggregate JSONs) | A | Per-run JSONs already separate; no in-tool loop needed. Checks Home-dir litter via `--keep-profile` inspection too. |
| S5 | Connect screen → repo list loaded (101 fixtures) | needs GUI automation to connect a fixture account | M | Tool can only hold the process at Connect. Needs a fixture profile dir pre-seeded so launch lands past Connect (then P), or UI driving (not available: no Xvfb/input tooling on this host). |
| S6 | Large account render (1k+ repos) | as S5 with big fixture | M | Pre-seeded profile trick is the realistic headless route; rendering-path (llvmpipe vs GPU) dominates numbers. |
| S7 | Backup run (git clone/pull of fixture repos) | launch + trigger backup action | M | Even with UI driving, main-PID sampling misses `git` children transient memory — the actively-working set is under-reported. Would need descendant-PID sampling added to the tool (future work, not built). |
| S8 | Post-workload idle (memory returned?) | S7 then idle samples | M | Same gap as S7; Private_Dirty at S8 vs S1 is the interesting delta but unreachable headlessly today. |
| S9 | Window resize / DPI / occlusion churn | GUI interaction | M | Out of scope for this tool entirely. |
| S10 | Real-GPU vs llvmpipe | same binary, different env/compositor | P | Tool supports it via `--env` + passthrough and records display vars, but results across rendering paths are incomparable by design — label them, never `--compare` across. |

First automatable set to adopt: **S1 (gate), S2 (report), S3 (nightly),
S4 (smoke)**. S5/S6 become automatable the day someone commits a
pre-seeded fixture HOME; S7/S8 need descendant sampling first.

## Regression-gate design

- **Baseline capture (once, per host class):** run S1 on the release
  binary under the exact harness that produced the historical figures
  (headless sway, llvmpipe) and record JSON. The 198 MiB (5 s VmRSS)
  and ~160–164 MiB (`/usr/bin/time` max RSS) figures bracket the
  expected range; the tool's S1 median at t=5 becomes the new baseline.
  Pin by binary sha256 + git rev from the JSON `env` block.
- **Per-PR gate (≤ ~2 min):** `--runs 3 --samples 2,5,10`,
  budgets on `rss` and `vmhwm` set at baseline×1.10 via
  `--budget-tolerance-pct 10` (i.e. NO_DATA/FAIL → exit 1). RSS is the
  headline metric for continuity with past reports; vmhwm catches
  startup spikes the 5 s point sample would miss. Do not gate `pss`
  yet: for a single-process GUI under a software compositor PSS mostly
  re-measures shared-library accounting, and no baseline exists.
- **Nightly:** S1 with `--runs 5 --samples 2,5,10,30,60` + S3 soak;
  `--compare` nightly-vs-baseline attached to the report. Suggested
  human-review thresholds (not tool gates, estimates): RSS median
  +10% warn, +20% investigate; Private_Dirty growth S1(5 s)→S3(15 min)
  > 10 MiB investigate (leak suspect); interval idle CPU > 1% of one
  core sustained investigate (the GPUI idle expectation is ~0%).
- **Noise policy:** medians only, never single-run gates; tolerance
  10% default, tighten to 5% after ≥1 week of stable host baselines.
  Any environment change (compositor, Mesa, GPU path) invalidates the
  baseline — recapture, don't widen tolerance.
- **Where it runs:** needs a display harness. On this host class that
  means the sway-headless setup already used for the migration report;
  plain CI containers without a compositor can't run S1 against the
  GUI at all (binary won't reach its event loop) — in that case the
  gate simply doesn't run there and the fake-target smoke
  (`/bin/sleep`) only proves the tool, not the app. Say so in CI output
  rather than silently passing.

## Unresolved / gaps

- Live GPUI binary sampling not exercised this round (see above);
  first live run should confirm SIGTERM cooperation and that smaps_rollup
  reads succeed for the app under the harness compositor.
- Descendant (child-process) memory during backups — not sampled (S7/S8).
- Continuous peak PSS/Private between samples — not captured; VmHWM
  only covers RSS.
- macOS/Windows metrics — none (Linux /proc only).
- No committed baseline JSON yet: deliberately left to whoever runs
  S1 first on the canonical harness (memory-profiler this round),
  since a baseline from a different harness would poison the gate.

