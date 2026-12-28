# Memory optimizations — implemented, rejected, deferred

All changes preserve functionality, visuals, accessibility, and
platform support. Evidence per item in
[evidence/optimizer-core.md](evidence/optimizer-core.md) and
[evidence/optimizer-allocator.md](evidence/optimizer-allocator.md).
Idle figures are hardware-rendered medians (see
[MEMORY-BASELINE.md](MEMORY-BASELINE.md) for metrics).

## Implemented

### 1. Verify progress throttling — `gosh-services/backup.rs`
`verify_backups` emitted a full `rows.clone()` per repository:
O(n²) clones (n=1000 → 500,500 rows, ~81 MB churn). Now emits
every 64 repos plus a final emit if dirty. Measured after:
16 emissions, 8,680 rows, 1.41 MB, wall 13.47 → ~1.5–2.4 ms
across reruns (missing-dir burst, channel-probe; raw lines in
`diag-channel/results.txt`). Maintained test:
`crates/gosh-services/tests/verify_emissions.rs` (observed
failing pre-fix: 200 emissions at n=200).

### 2. Coalescing bounded channels — `gosh-app/app.rs`
Verify (`:1492`) and backup (`:1589`) channels:
`unbounded` → `bounded(1)`. Intermediate snapshots/rows use
`try_send` (drop-newest coalescing: consumers replace state
wholesale and the queued payload is delivered next, so drops
are semantically free); terminals (`Done`, `Finished`) use
`send_blocking`. Worst-case queue retention falls from
~77 MiB (verify burst) / ~39 MiB per 60 s stall (backup ZIP
cadence, n=1000) to one payload (≤162 KiB verify, ≤81 KiB
backup at n=1000). Two exactness guards, added after lead
review found the final payload could still lose the slot race:
the verify thread re-sends the returned final rows with
`send_blocking` before `Done`, and the backup sink blocking-
sends the engine's guaranteed last snapshot (`running ==
false`). Deadlock analysis: consumer tasks are detached and
always receive; pause/cancel are atomics; a dropped receiver
makes blocking sends return `Err`; intermediates never block
while the services state mutex is held.

### 3. No deep clone per keystroke — `gosh-core/plan.rs`
`backed_up_ids` called `plan()`, deep-cloning every
`GitHubRepo` to stat destination dirs (runs on each
destination-field edit). A shared `planned_path` helper now
serves both callers with identical duplicate/unsafe-component
semantics; `backed_up_ids` clones nothing. New inline test
pins the duplicate-destination exclusion.

### 4. Release session caches on disconnect — `app.rs`
Logout now also drops `verify_rows` capacity, the `backed_up`
set, and the open detail repo (previously retained O(n)).

### 5. Display-sized window icon — `app.rs`
Embedded 512×512 PNG (drawn at 40 px) → existing
`assets/128x128@2x.png` (256×256, same artwork family as the
packaged icons). Saves ~0.75 MiB decoded CPU bitmap plus its
GPU texture; 256 px still covers >6× the display size.

### 6. `env_logger` without default features — root `Cargo.toml`
Drops regex/humantime/color machinery from the binary
(final binary 32,745,360 vs 32,829,200 bytes, -83,840
combined with item 5; lockfile shrinks).
Logging behavior: `RUST_LOG` level/module filters unchanged;
regex filters and timestamps in log output are gone (stderr
diagnostics only — no user-facing change). Rejected sibling:
dropping `serde_json/preserve_order` (profile JSON ordering
is a data-compat surface; ~0 runtime gain).

### 7. Allocator arena cap for packaged Linux launches
`MALLOC_ARENA_MAX=2` measured **-12.0 MiB PSS / -12.0 MiB
Private / -12.4 MiB VmHWM** on the final binary (all
anonymous; glibc per-thread arenas across ~30 threads).
Shipped where a launcher can set it before exec:
`packaging/*.desktop` (`Exec=env MALLOC_ARENA_MAX=2 …`, used
by deb+rpm) and Flatpak `finish-args: --env=MALLOC_ARENA_MAX=2`.
Direct-binary and macOS/Windows launches are unaffected
(glibc-only knob); users can set it manually. This is real
retained-memory reduction, disclosed as launch configuration,
and benchmarked separately (`prod-hw-final-arena2.json`) so it
is never conflated with code changes.

## Rejected after measurement

- **mimalloc** (Rust-global and `override` interposition):
  +5.9/+6.0 MiB PSS on diag-empty vs glibc — worse at idle.
  Not adopted; no production files changed. The arena problem
  is glibc retention including Mesa C allocations, which a
  Rust-only allocator cannot reach, and interposition did not
  help either on this workload.
- **Skipping system-font enumeration** (patch GPUI to
  `new_without_system_fonts`): measured cost 0.81 MiB;
  would break system font fallback. Not worth it.
- **Forcing wgpu backend** (`WGPU_BACKEND`): ignored by
  GPUI 0.3.0 (proven by identical maps); avoiding the
  ~28 MiB unused-adapter enumeration needs an upstream/GPUI
  patch — filed as future work in the final report, not
  hacked around with ICD env vars in production (breaks on
  machines where the "unused" adapter is the only one).

## Deferred (with reason)

- Binary-size trims (wgpu dual backend, image formats, font
  stack dedup, wayland/x11 split): 2–5 MB binary each,
  ≈0 idle RSS, several need GPUI patches or drop platform
  support. Worth doing for download size in a separate pass.
- Static Inter instances instead of the variable font:
  <1 MiB; typography risk not justified now.
- Per-row render clones in `pages.rs`: churn, not retention
  (list is virtualized); revisit with a CPU profile.

## Idle effect (honest accounting)

Code changes 1–6 move idle Connect-screen memory only
slightly (smaps RSS -1.9 MiB, PSS -1.1 MiB, VmHWM -2.2 MiB,
5-run medians) because the idle footprint is framework floor.
Their real wins are load-time bounds (items 1–4) that idle
benchmarks cannot show; the harness numbers above are the
evidence. Item 7 is the large idle win for packaged Linux.
Against the original 198 MiB (llvmpipe VmRSS): same-metric
llvmpipe today measures 237 MiB on this newer stack — see
the final report for why cross-stack deltas are not quoted
as improvements.
