# Optimizer (core) — verified fixes implemented

Date: 2026-12-28. Base: git `b9c652a` + uncommitted changes (this task).
Sources: `MEMORY-ROOT-CAUSES.md`, `channel-investigator.md`
(recommendation 1+2), `lifecycle-auditor.md` (logout/plan rows),
`dependency-auditor.md` §3.1 rank 6 (env_logger), `resource-auditor.md`
(icon row). No unsafe code; all behavior/UI preserved.

## Per-fix summary

### FIX 1 — verify O(n²) emissions (`crates/gosh-services/src/backup.rs`, `verify_backups` ~L500)

Was: `on_progress(rows.clone())` after every repo.
Now: emit every 64 processed repos; one final emit iff rows changed
since the last emit (no duplicate when the last batch boundary just
emitted; cancelled-mid-batch still emits the partial final rows).
Signature unchanged; doc comment updated.

New maintained test `crates/gosh-services/tests/verify_emissions.rs`
(200 missing-dir repos ≤5 emissions + final rows=200 all `Missing`;
N=3 exactly 1 emission). Run **before** the fix it failed as
expected: `expected <=5 emissions for 200 repos, got 200` and
`N=3: left: 3 right: 1`. After: both pass.

### FIX 2 — bounded(1) channels (`crates/gosh-app/src/app.rs`, verify ~L1499, backup ~L1593)

Both channels `unbounded` → `bounded(1)`. Intermediate
`Rows`/`Snapshot`: `try_send` (droppable; consumers replace state
wholesale — latest-wins). Terminal `Done`/`Finished`:
`send_blocking` with `let _ =` kept (reliable; Err only if receiver
dropped on shutdown). Consumer loops and close-fallback blocks
unchanged. Comments cite the semantics at both sites.
One behavior-preserving addition outside the loops, per the
channel-investigator mitigation: `backup_finished` (~L1634) now
also clears `snapshot.running`, so a dropped-by-try_send final
engine snapshot cannot leave the view showing a finished run as
running (previously the final snapshot always arrived first over
the unbounded FIFO, making this a no-op).

### FIX 3 — no repo clones in `backed_up_ids` (`crates/gosh-core/src/plan.rs`)

Extracted private `planned_path(&GitHubRepo, &BackupOptions,
&mut seen) -> (PathBuf, Option<String>)` carrying the exact
path-build, unsafe-component (`ERR_INVALID_NAME`), and
case-insensitive duplicate (`ERR_DUPLICATE`, insert-only-on-clean)
semantics. `plan()` uses it and clones; `backed_up_ids()` uses it
over `&repo` with no clones (removes the per-keystroke O(n) deep
clones of every `GitHubRepo`).
Existing tests pass unchanged. Added inline test
`backed_up_ids_excludes_duplicate_destination_even_if_dir_exists`:
later duplicate-destination repo id is NOT in `backed_up_ids` even
though its `.git` dir exists on disk (pins preserved semantics).

### FIX 4 — disconnect retention (`crates/gosh-app/src/app.rs`, `logout` ~L1162)

Added after the existing teardown (nothing else changed):
`verify_rows = Vec::new()`, `backed_up = HashSet::new()` (fresh
containers, so allocations are freed rather than merely cleared),
`detail = None`.

### FIX 5 — icon (`crates/gosh-app/src/app.rs`, ~L336)

`include_bytes!("../../../desktop/icon.png")` (512×512, 4,555 B) →
`include_bytes!("../../../assets/128x128@2x.png")` (256×256,
1,938 B; shown at 40 px). Same artwork verified three ways:
(1) PNG headers 512×512 vs 256×256; (2) PIL: 512² downscaled
(LANCZOS) vs the 256² asset mean absolute channel difference
1.089/255 (resampling noise only); (3) packaging installs the
`assets/` set as the app icon family (`packaging/deb/rules:23-28`,
`packaging/rpm/*.spec:59-65` → hicolor 32/128/256), and
`desktop/icon.png` is byte-identical to `assets/icon.png`
(md5 `b2d16b53…`). Decoded bitmap drops 512²×4 B = 1.0 MiB CPU
(+GPU copy) → 256²×4 B = 0.25 MiB.

### FIX 6 — env_logger defaults (`Cargo.toml`, root workspace dep, L29)

`env_logger = "0.11"` → `env_logger = { version = "0.11",
default-features = false }` (auditor §3.1 exact change; drops
regex + humantime/jiff + anstream/color). `Cargo.lock` regenerated
by the build (anstream/anstyle-* etc. leave the graph).
Logger verified working: release binary run with isolated HOME +
`RUST_LOG=info` emitted normal `[INFO …]` lines on stderr
(zbus/gpui_platform_linux/gpu-adapter selection; hardware Gl
adapter "Apple M5" selected) and stayed up until timeout.
`Builder::from_env(...).default_filter_or("info")` (main.rs:54)
unchanged. Accepted trade-offs per auditor: no timestamps in log
lines, `RUST_LOG` regex filters (`/re/`) no longer match —
literal directives only.

## Tests (repo CI gate: fmt + clippy -D warnings + test + release build)

Build env: `PATH=$HOME/zigshim:$HOME/.cargo/bin:$PATH CC=cc CXX=c++
RUST_FONTCONFIG_DLOPEN=1 RUSTFLAGS="-L native=$HOME/sysroot/usr/lib64"`.

- `cargo fmt --all -- --check` — clean (one reformat pass applied
  to `plan.rs` only).
- `cargo clippy --workspace --all-targets --locked -- -D warnings`
  — clean (after fixing `&PathBuf`→`&Path` in the new test).
- `cargo test --workspace --locked` — all pass: gosh-app 8,
  gosh-core 44 (43 existing + 1 new), gosh-services 21 unit +
  8 migration_e2e + 2 new verify_emissions.
- `cargo build --release -p gosh-app` — succeeds (pre-existing
  zig linker hint warning only).

## Binary size

| | bytes |
|---|---:|
| Before (`b9c652a` build) | 32,829,200 |
| After (this task) | 32,744,464 |
| Δ | −84,736 (−82.8 KiB) |

Combined effect of env_logger feature trim + smaller embedded
icon (−2,617 B encoded). Small because most of the trimmed crates
(regex etc.) remain in the graph via other dependencies or were
already unreferenced; the auditor's 0.5–1.5 MB was an estimate.

## Idle bench (prod HW, 5 runs, samples 5/10/30/60 s)

`docs/performance/baselines/prod-hw-after-core.json` vs baseline
`prod-hw-b9c652a.json` (medians, MiB; via `memory_bench.py
--compare`):

| Metric | Before | After | Δ |
|---|---:|---:|---:|
| RSS (smaps) | 125.8 | 124.6 | −1.2 (−1.0%) |
| PSS | 106.3 | 105.9 | −0.4 (−0.4%) |
| Private | 103.2 | 103.0 | −0.2 (−0.2%) |
| VmHWM peak | 168.4 | 166.6 | −1.8 (−1.1%) |
| Anonymous | 57.2 | 56.3 | −0.9 (−1.6%) |

Identical at every sample time (flat idle, as before).

**Honest idle statement:** the idle delta is small (~1 MiB RSS/HWM,
within/near run noise) and was expected to be small — at the
Connect screen none of the fixed paths run (no verify/backup in
flight, icon already decoded once, coverage set empty). These
fixes are load-time/peak fixes, not idle-state fixes: the win is
on the verify/backup paths below, plus −0.75 MiB decoded icon
bitmap and −82.8 KiB binary.

## Channel harness rerun (`docs/performance/diag-channel`)

Rebuilt against the fixed `gosh-services`; full output appended
to `results.txt` under an `optimizer-core rerun 2026-12-28…`
header. Part A (real `verify_backups`, counting callback):

| Mode | N | Emissions before → after | Cloned rows before → after | Cloned bytes before → after | Wall before → after |
|---|---|---|---|---|---|
| missing-dir | 1000 | 1000 → 16 | 500,500 → 8,680 | 81.1 MB → 1.41 MB | 13.47 ms → 2.37 ms |
| prefailed | 1000 | 1000 → 16 | 500,500 → 8,680 | 72.1 MB → 1.25 MB | 29.95 ms → 1.83 ms |
| missing-dir | 100 | 100 → 2 | 5,050 → 164 | 818 KB → 26.6 KB | 0.18 ms → 0.14 ms |

`last_is_full true` in all rows (final emission is the complete
list). Parts B/C (synthetic queue schemes, unchanged) rerun
identically — bounded(1)+try with blocking terminal: peak
retained 143 B–0.14 MiB vs unbounded 463 KB–5.46 MiB at matched
stalls, terminal always received.

## Files changed

- `crates/gosh-services/src/backup.rs` (FIX 1)
- `crates/gosh-services/tests/verify_emissions.rs` (new, FIX 1 test)
- `crates/gosh-app/src/app.rs` (FIX 2, 4, 5 + `snapshot.running` guard)
- `crates/gosh-core/src/plan.rs` (FIX 3 + inline test)
- `Cargo.toml`, `Cargo.lock` (FIX 6)
- `docs/performance/baselines/prod-hw-after-core.json` (new bench)
- `docs/performance/diag-channel/results.txt` (appended rerun)
- this file

Nothing was reverted; no fix broke a test.

## Errata (lead, post-independent-review)

- FIX2 as shipped also includes two reliable-final-payload guards
  added by lead review after this report: verify thread
  blocking-resends final rows before `Done`, and the backup sink
  blocking-sends the final `running == false` snapshot
  (`crates/gosh-app/src/app.rs` channel sites). Wording
  "latest-wins" is corrected to drop-newest coalescing.
- Verify wall figure: raw `diag-channel/results.txt` rerun line
  is 2.00 ms (later reruns 1.54-1.85 ms); the 2.37 ms in the
  table above is the optimizer's own first rerun. All are
  6-9x below the 13.47 ms pre-fix line.
- Shipped binary delta: final binary is 32,745,360 B
  (-83,840 B vs original), superseding the after-core
  32,744,464 B figure above.
