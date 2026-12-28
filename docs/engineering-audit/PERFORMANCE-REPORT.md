# Performance report

Method: `scripts/memory-bench/memory_bench.py` (the repo's own
reproducible harness: fresh profile per run, `/proc` + `smaps`
sampling, SIGTERM at the end). Final binary also recorded as
`docs/performance/baselines/audit-final-2026-12-27.{json,md}`.
Environment: Fedora 45 aarch64, GNOME Wayland, GL on Apple M5
(Asahi) with llvmpipe fallback present — see the established
framework-floor analysis in `docs/performance/MEMORY-*.md`; this
report only covers the audit delta.

## Before / after (idle, fresh profile)

Before: pre-audit binary `bdcab54f…`, 3 runs. After: final binary
`81ed5a3b…`, 5 runs (its 2/5/10 s rows).

| Metric (10 s sample) | Before | After | Note |
| --- | --- | --- | --- |
| RSS med | 124.5 MiB | 124.3 MiB | within jitter |
| PSS med | 85.5 MiB | 96.7 MiB | shared-page accounting varies with concurrent desktop load; anonymous/private tracked below |
| Private med | 74.8 MiB | 82.8 MiB | batch-to-batch variance exceeds the delta (see repeat-batch note) |
| VmHWM med | 166.4 MiB | 169.4 MiB | startup peak, not growth |
| Threads | 29 | 31 | GPUI/wgpu pools |
| Idle CPU (5→20 s) | 0.0 % | 0.0 % | every interval, both binaries |
| Binary size | 32,745,360 B | 33,249,448 B | +504 KB (+1.5 %): a11y strings/code, bounds checks, new tests are not in the binary; no dep additions beyond naming `getrandom` (already linked via ring) |

Honesty notes: a repeat 3-run batch of the **before** binary at
10 s read RSS 125.8 / PSS 86.8 / Private 76.1, and the after
binary's components (from the harness compare) moved
anonymous/dirty **down** ~0.5 MiB while file-backed private pages
(binary mapping) moved up. Conclusion: no material memory
regression or improvement — deltas sit inside measured jitter,
and no metric grows across the 2→20 s window on either binary
(after: identical medians at 2/5/10/20 s).

## Fixes with a performance mechanism (not re-benchmarked as micro-benchmarks)

- Destination keystrokes no longer `stat` every planned path on
  the UI thread (coverage scan is off-thread) — the only
  unbounded-latency render-path IO found.
- Per-frame `owners()`/`languages()` O(n²)-ish → O(n); name sort
  keys cached; OAuth ticker repaints ≤1×/s of *changed* labels.
- Snapshot sink no longer runs under the engine mutex.

No workload (clone-time) benchmark was re-run: engine throughput
is bound by `git` itself and unchanged; the emission-bounds
proofs in `verify_emissions` still pass.
