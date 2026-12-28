# Memory benchmark (`memory_bench.py`)

Reproducible RSS/PSS/Private/VmHWM sampling for a desktop binary on
Linux, using only Python 3.11+ stdlib and `/proc`. No root needed: the
tool only reads `/proc/<pid>/…` for PIDs it started itself.

## Quick start

```sh
# Cold profile, 5 runs, default samples at 2/5/10/30/60 s after launch
python3 scripts/memory-bench/memory_bench.py \
  target/release/gosh-github-backup-manager \
  --label cold-idle --output results/cold.json --markdown results/cold.md

# Short smoke (fake target, no GUI)
python3 scripts/memory-bench/memory_bench.py /bin/sleep \
  --label smoke --runs 2 --samples 1,2 --output /tmp/a.json -- 30

# Budget gate (exit 1 if median exceeds budget + tolerance)
python3 scripts/memory-bench/memory_bench.py target/release/gosh-github-backup-manager \
  --runs 5 --samples 2,5,10 --budget-mib rss=220 --budget-mib vmhwm=260 \
  --budget-tolerance-pct 10 --output results/gated.json

# Compare two earlier results (no binary launched)
python3 scripts/memory-bench/memory_bench.py --compare before.json after.json
```

Target arguments go after a bare `--`: `memory_bench.py /bin/sleep -- 30`.

## What it does

1. Launches the binary with an isolated `HOME` (fresh temp dir per run
   by default; `--reuse-profile` shares one temp `HOME`; `--profile-dir
   DIR` uses a fixed directory for warm-profile runs). The rest of the
   environment is passed through unchanged, including `DISPLAY`,
   `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR` and `PATH`; `--env KEY=VAL`
   adds/overrides variables.
2. At each `--samples` time (default `2,5,10,30,60` seconds after
   launch) it reads `/proc/<pid>/status` (`VmRSS`, `VmHWM`, `VmPeak`,
   `Threads`), `/proc/<pid>/smaps_rollup` (`Rss`, `Pss`, `Private_Clean`,
   `Private_Dirty`, `Shared_*`, `Anonymous`, `Swap`) and `utime`/`stime`
   from `/proc/<pid>/stat`. Only the main PID is sampled — child
   processes of the target (e.g. `git`) are not included in the figures.
3. Repeats `--runs` times (default 5), then stops each run's process
   tree with `SIGTERM` to its own process group, escalating to `SIGKILL`
   after `--grace-s` (default 5 s). It never signals any other process.
4. Writes JSON (`--output`) with an `env` block (timestamp, host, OS,
   kernel, CPU count, git rev + dirty flag, binary path/size/sha256,
   display vars, profile mode), per-run samples in KiB, a median/min/max
   summary per sample time, and budget verdicts. A Markdown summary is
   always printed to stdout and optionally written with `--markdown`.

Exit codes: `0` ok (or budgets passed / within tolerance), `1` a budget
failed or had no data, `2` usage/launch error.

## Metric definitions — read this before quoting numbers

| Metric | Source | Meaning |
|---|---|---|
| RSS (VmRSS) | `status`, ≈ `smaps Rss` | Pages resident for this process, **including shared pages counted in full** (shared libraries, shared GL/texture buffers on software rendering). Overstates true cost when libraries are shared with other processes. This is the figure behind the historical "~198 MiB idle" report. |
| PSS | `smaps_rollup Pss` | Proportional Set Size: shared pages are split proportionally among sharing processes. Best estimate of *marginal* system cost of one process. Usually much lower than RSS for a lone GUI app with system libraries. |
| Private (Clean+Dirty) | `smaps_rollup` | Pages mapped only by this process. Private_Dirty (heap, anonymous) is the part that disappears on exit and grows with real allocations; Private_Clean is file-backed private pages. |
| VmHWM | `status` | Peak RSS so far in this run (never decreases). Captures startup transients that point samples miss, but a single spike (e.g. first-frame GPU/software buffers) stays forever. |
| Anonymous | `smaps_rollup` | malloc/mmap heap+stack, i.e. allocation-driven footprint. |
| Swap / SwapPss | `smaps_rollup` | Swapped-out pages (PSS-weighted in `SwapPss`, not currently surfaced as a budget metric). |
| Idle CPU % | `stat` interval | `(Δutime+Δstime)/Δwall × 100`, percent of **one** core, between consecutive samples. First sample has no interval (cumulative % is recorded per sample instead). A busy loop reads ~100; a well-behaved idle GUI reads ~0. |
| Threads | `status` | `Threads:` count at sample time. |

Budgets (`--budget-mib METRIC=MiB`, repeatable): `rss`, `pss`,
`private`, `vmhwm`, `anonymous`, `swap`. Observed value = median across
runs at the **final** sample time, except `vmhwm`, which uses the median
of each run's maximum sampled VmHWM. Status is `PASS` (≤ budget),
`PASS_WITHIN_TOLERANCE` (≤ budget × (1+tolerance%)), `FAIL`, or
`NO_DATA` (process died before the final sample).

## CI guidance

- **Gate on the median, not a single run.** GUI memory jitters by
  several percent between launches (font caches, compositor buffers,
  llvmpipe vs GPU). Use `--runs 5` minimum for a gate; `--runs 3` is the
  floor for a smoke gate.
- **Tolerance:** start with `--budget-tolerance-pct 10` for RSS (the
  198 MiB historical figure re-measured at ~160–164 MiB max RSS on a
  different run setup — a ~20% spread across setups, within-setup spread
  is smaller). Tighten to 5 once a stable baseline exists on the CI
  host; never gate at 0% on a shared runner.
- **Pin the environment in the JSON:** the `env` block records kernel,
  git rev, binary sha256 and display vars. A compare that changes
  binary sha256 but not git rev (or vice versa) still shows up — check
  both before trusting a delta. Rendering path matters most: software
  (llvmpipe/pixman) figures are not comparable with GPU figures.
- **Headless CI:** the tool needs a display server for GUI targets
  (`DISPLAY`/`WAYLAND_DISPLAY` passthrough). Under `xvfb`/`sway
  headless` the numbers describe that harness, not end-user hardware —
  record the compositor in the label and never mix harnesses in one
  `--compare`.
- **Long soaks (5–15 min)** are just `--samples 60,300,900` with
  `--runs 1`; expect one run to take that long — they belong in a
  scheduled/nightly job, not a per-PR gate.
- **Keep budgets per scenario, not one global number:** cold-idle RSS,
  warm-profile RSS and post-workload Private_Dirty measure different
  things. Use `--label` to name each JSON and gate each scenario
  separately (see the evidence report for the full matrix proposal).

## Limitations

- Linux only (`/proc`); no macOS/Windows metrics.
- Main PID only; a target that forks its real work into children will
  under-report. (For this app, backup work runs in-process threads plus
  short-lived `git` children — expect git's transient memory to be
  mostly invisible to these figures.)
- Point samples, not continuous tracing: VmHWM covers peaks for RSS
  only; PSS/Private peaks between samples are missed.
- `smaps_rollup` needs `PTRACE_MODE_READ` on the target; for own
  children this succeeds without root (verified), but under strict
  `hidepid`/`yama` settings values may come back null
  (`smaps_error` in JSON) with RSS still available from `status`.
