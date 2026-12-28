# Memory regression testing

What ran for this mission, what passed, what remains
unverified, and the permanent gates. Per-agent detail:
[evidence/regression-suite.md](evidence/regression-suite.md),
[evidence/regression-soak.md](evidence/regression-soak.md),
[evidence/regression-perf.md](evidence/regression-perf.md),
[evidence/independent-review.md](evidence/independent-review.md).

## Automated gate (repo CI, Linux job)

`cargo fmt --all -- --check`, `cargo clippy --workspace
--all-targets --locked -- -D warnings`, `cargo test
--workspace --locked` — all pass: 85 tests (gosh-app 8,
gosh-core 44, gosh-services 21, migration_e2e 8,
verify_emissions 4). New/changed coverage from this mission:
verify emission batching incl. N=0/64/65 and pre-cancelled
edges; `backed_up_ids` duplicate-destination semantics.
Not run here: Windows/macOS CI jobs, cargo audit/deny —
no platform claim is made for them.

## Memory stability

- 15-minute idle soak (1 run, samples 60/300/900 s): drift
  **0 KiB** on RSS/PSS/Private/VmHWM/Anonymous; threads flat;
  idle CPU 0.0%. (`baselines/prod-hw-final-soak15.json`)
- Service-level repeated ops: `verify_backups` ×20 at N=200
  in `channel-probe loop` — process VmRSS/VmHWM flat after
  iteration 1 (0 KiB growth vs 2048 KiB threshold).
- Channel retention bound (analytic + probe sims): backup
  snapshots ≤ 2 payloads (~0.16 MiB @N=1000) regardless of UI
  stall, vs 38.65 MiB pre-fix per 60 s stall at ZIP cadence.
- GUI-level repeated operations (dialogs/navigation ×100,
  driven backup/verify through the real window):
  **UNVERIFIED**. `tests/gui_fixture.py` is a loopback HTTP
  fixture with no input driver, and no xdotool/ydotool-class
  tool exists on this host. The disconnected Connect screen
  was screenshot-verified; the connected dashboard was not
  exercised. Service + harness evidence covers the changed
  code paths; the window-level loop remains future work
  (needs a native-input driver, as
  `docs/migration/known-limitations.md` already notes).

## Performance regression check

No confirmed >5% repeatable regression. Idle CPU median
0.0% before/after. Verify micro-workload ~6–9× faster.
Startup: proxy metric (launch→VmRSS ≥100 MiB) median
51.8 ms default; arena-cap cost inconclusive at n=3
(ranges overlap). No before/after startup delta is claimed:
the original binary's first-frame numbers used a different
harness and that binary no longer exists. Arena contention
under real backup load is unmeasured (residual risk R2 in
the independent review); the cap ships only via Linux
packaging and can be dropped by removing one env entry.

## Permanent budgets (starting points, HW rendering)

From final medians + ~10–15% headroom for host variance.
Gate command in MEMORY-BENCHMARKS.md.

| Metric (bench tool) | Budget MiB | Final median MiB |
|---|---:|---:|
| smaps RSS @60 s | 140 | 124.0 |
| VmHWM (peak RSS) | 185 | 166.2 |
| PSS @60 s (advisory, co-residency-sensitive) | 125 | 105.3 |

llvmpipe needs its own baseline (measured prod 237.4 VmRSS)
— do not gate CI software-rendering runs against these.
Re-pin baselines per release from
`docs/performance/baselines/`; investigate any median shift
>5% even inside budget.
