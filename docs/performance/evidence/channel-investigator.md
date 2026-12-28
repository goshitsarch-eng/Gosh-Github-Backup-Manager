# Channel investigator — verify/backup emission volume vs GPUI queue retention

Host: Linux aarch64 (same host as `framework-investigator.md`), workspace git `b9c652a`.
Harness: `docs/performance/diag-channel/` (standalone crate, `[workspace]` table,
path deps `../../../crates/gosh-core`, `../../../crates/gosh-services`, `async-channel=2`),
bin `channel-probe`, raw output `docs/performance/diag-channel/results.txt`.
Build env (same lessons as framework-investigator): `PATH=$HOME/zigshim:$HOME/.cargo/bin:$PATH`,
`CC=cc CXX=c++`, `RUST_FONTCONFIG_DLOPEN=1`, `RUSTFLAGS="-L native=$HOME/sysroot/usr/lib64"`.
Production source was read-only for this investigation; no production code was edited.

## Verdicts on the wave-1 claims

| Claim | Verdict | Evidence |
|---|---|---|
| `verify_backups` emits `rows.clone()` per repo ⇒ O(n²) | **Confirmed** | [backup.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-services/src/backup.rs:512) `on_progress(rows.clone())` inside the per-repo loop; measured cloned rows = n(n+1)/2 exactly (N=1000: 500,500 rows, 81.1 MB cloned, Part A) |
| Backup emits a full snapshot every 500 ms | **Confirmed, understated** | 500 ms is only the idle tick ([backup.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-services/src/backup.rs:169) `recv_timeout(500ms)` then unconditional `emit(true)` at line 174). Active runs also emit on every worker notification wake (lines 170, 302–305, 332), i.e. up to ~3 emissions per repo per worker batch — faster than 500 ms whenever git work moves |
| Backup emits every 120 ms during ZIP | **Confirmed** | [backup.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-services/src/backup.rs:243) `recv_timeout(120ms)` loop emitting per timeout (line 251) |
| Internal `sync_channel(64)` coalesces worker notifies | **Confirmed** | [backup.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-services/src/backup.rs:149); workers use `try_send` and drop when full (lines 304, 332) because the forwarder re-emits full state on any wake |

Related code facts (read in full, see file links):

- Verify consumer replaces state per event: `this.verify_rows = rows` ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1502)); backup consumer likewise `this.snapshot = snapshot` ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1593)). Intermediate snapshots are therefore droppable; terminal events are not (below).
- Both channels are `async_channel::unbounded` with `send_blocking` from the engine thread: verify [app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1489), backup [app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1579).
- `BackupControl` is two atomics, `cancel` and `paused` ([backup.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-services/src/backup.rs:62)). Verify honours only `cancel` (line 507); `paused` is ignored by `verify_backups`. Pause is backup-only: workers poll it between repos (lines 308–310), UI toggles it at [app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1925).
- The backup `emit` closure calls the sink **while holding the `Shared` mutex** ([backup.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-services/src/backup.rs:133), sink call at line 135, guard alive to end of block). Today that sink is an unbounded `send_blocking` that never waits, so the hold is brief. This matters for the bounded-channel options below.

## Payload accounting method

All byte figures use: `len * size_of::<Row>()` (clone capacity == len) + Σ heap `String::len()`
(`full_name` + `detail`/`error`). Allocator rounding and `String` capacity slack are excluded,
so figures are slight underestimates of true heap (typically <10% for these short strings).
Measured sizes on this host: `size_of::<VerifyRow>() = 64 B`, `size_of::<BackupRow>() = 64 B`,
`size_of::<EngineSnapshot>() = 64 B`, `size_of::<PlannedRepo>() = 576 B`.
Representative rows use real shapes: `full_name = "octocat/repo-NNNN"` (17 B);
verify `detail` is the real per-path message (62–81 B depending on mode); backup `error` empty
mid-run. Part A measures the actual rows `verify_backups` produces, not synthetic templates.

## Part A — `verify_backups` emission volume (real service code, counting callback)

Synthetic plans under a temp dir, no network. Two no-git paths through `verify_one`:
`prefailed` (planning already failed the row, returns immediately, [backup.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-services/src/backup.rs:524))
and `missing-dir` (path does not exist, stat only, line 528). Medians of 3 runs.

| Mode | N | Wall (median) | Emissions | Cloned rows | Cloned bytes | Final payload |
|---|---:|---:|---:|---:|---:|---:|
| prefailed | 100 | 0.77 ms | 100 | 5,050 | 727,200 B (710 KiB) | 14,400 B |
| prefailed | 1000 | 29.95 ms | 1000 | 500,500 | 72,072,000 B (68.7 MiB) | 144,000 B |
| missing-dir | 100 | 0.18 ms | 100 | 5,050 | 818,100 B (799 KiB) | 16,200 B |
| missing-dir | 1000 | 13.47 ms | 1000 | 500,500 | 81,081,000 B (77.3 MiB) | 162,000 B |

Cloned rows match n(n+1)/2 exactly in every run; the last emission is always the full list.
Isolated clone cost of the final full Vec (200 reps): N=1000 missing-dir 0.026 ms/clone ⇒
≈13.1 ms for the average-size (N/2) clones across a run, i.e. cloning is the dominant cost of
the fast paths (wall is only 13.5 ms total). Prefailed scaled estimate is 15.5 ms of 30.0 ms.
Caveat: clone-only reps reuse one hot Vec, so treat the scaled figure as approximate;
the cloned-byte totals above are exact counts from the real callback payloads.

Realistic cadence calibration: 5 tiny local repos (empty `clone_url` skips the remote check;
`git rev-parse` + `git fsck --connectivity-only` still run) verified OK at **≈201 ms/repo**
(gaps 200.9–201.1 ms). That floor is poll granularity, not git work: `run_git` sleeps 100 ms
between `try_wait` polls ([git.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-services/src/git.rs:115)),
and a present repo needs ≥2 subprocesses (3 with a remote check). So:

- Present-repo verify: producer cadence ≥200 ms/repo. A consumer rendering in «200 ms keeps depth ≈1.
- Missing/prefailed verify: producer cadence ≈13–30 µs/repo (1000 rows in 13–30 ms). This is
  a genuine burst path (e.g. verifying before any backup exists) and it overwhelms any
  render-rate consumer — see Part B.

## Part B — queue experiment (growing Rows-like payloads, `async-channel`)

Producer sends 80 messages; message k carries k rows (payload 143 B/row in the template:
msg 0 = 143 B, msg 79 = 11,440 B). Schemes: current unbounded+`send_blocking`;
`bounded(1)`+`try_send` with terminal `Done` sent by `try_send` vs by `send_blocking`;
`bounded(8)`+`send_blocking`. Consumer sleeps D ms before each `recv`
(D = 0/50/200 ms burst producer; cadence producer = 201 ms/repo measured above, D = 50 ms).
Retained bytes are tracked with atomic add-on-send/subtract-on-recv counters (peak sampled
after each send); depth is `rx.len()` sampled by the consumer (a racy lower bound — it can
miss transients and it counts the terminal message; the byte counters are primary).
Cross-check: Σ payloads = 143 × (1+…+80) = 463,320 B, exactly the unbounded peak observed
at D ≥ 50 ms, which validates the counter method.

| Producer | Scheme | D | Peak depth | Peak retained | Producer stall | Drops | Done received |
|---|---|---:|---:|---:|---:|---:|---|
| burst | unbounded | 0 ms | 73 | 458,172 B (447 KiB) | 0.0 ms | 0 | yes |
| burst | b(1) try, term try | 0 ms | 1 | 1,573 B | 0.0 ms | 76 | **no** |
| burst | b(1) try, term block | 0 ms | 1 | 2,145 B | 0.0 ms | 77 | yes |
| burst | b(8) block | 0 ms | 8 | 55,770 B (54 KiB) | 0.0 ms | 0 | yes |
| burst | unbounded | 50 ms | 81 | 463,320 B (453 KiB) | 0.0 ms | 0 | yes |
| burst | b(1) try, term try | 50 ms | 1 | 143 B | 0.0 ms | 79 | **no** |
| burst | b(1) try, term block | 50 ms | 1 | 143 B | 49.9 ms | 79 | yes (waited 1×D) |
| burst | b(8) block | 50 ms | 8 | 87,516 B (85 KiB) | 3,655.7 ms | 0 | yes |
| burst | unbounded | 200 ms | 81 | 463,320 B (453 KiB) | 0.0 ms | 0 | yes |
| burst | b(1) try, term try | 200 ms | 1 | 143 B | 0.1 ms | 79 | **no** |
| burst | b(1) try, term block | 200 ms | 1 | 143 B | 199.4 ms | 79 | yes (waited 1×D) |
| burst | b(8) block | 200 ms | 8 | 87,516 B (85 KiB) | 14,608.6 ms | 0 | yes |
| 201 ms/repo | unbounded | 50 ms | 1 | 11,440 B | 0.6 ms | 0 | yes |
| 201 ms/repo | b(1) try, term try | 50 ms | 0* | 11,440 B | 1.8 ms | 0 | **no** |
| 201 ms/repo | b(1) try, term block | 50 ms | 1 | 11,297 B | 1.2 ms | 0 | yes |
| 201 ms/repo | b(8) block | 50 ms | 1 | 11,440 B | 0.9 ms | 0 | yes |

\* sampled depth 0 is the sampling race (consumer sleeps, then samples); byte counters show
the queue held ≤1 payload. Raw lines in `results.txt`.

Findings:

1. **Terminal-try loses `Done` in every measured configuration**, including the benign
   201 ms cadence case with zero drops. Mechanism: the producer sends the final `Rows`,
   then immediately try-sends `Done` while that final `Rows` still occupies the single slot.
   In the current app the consequence is not a hang — all senders then drop, `recv` returns
   `Closed`, and the fallback handlers reset the flags ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1518) verify, [app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1608) backup) — but terminal *work* is lost (see Semantics).
2. Terminal-blocking waits at most one consumer delay (49.9 ms at D=50, 199.4 ms at D=200)
   and never loses the terminal in any run. At real git cadence it did not wait at all (1.2 ms total stall).
3. `bounded(8)`+blocking converts the burst queue into producer stall almost 1:1
   (3.7 s stall at D=50, 14.6 s at D=200 for 80 messages): the engine is throttled to consumer
   rate. At 201 ms cadence it never blocks (0.9 ms).
4. Unbounded never stalls the producer and never loses anything; its cost is retention:
   all produced-but-unconsumed payload bytes. Extrapolated to a full stalled verify burst:
   retained ≈ total cloned volume = **77.3 MiB (N=1000, missing-dir)** / 68.7 MiB (prefailed),
   i.e. O(n²) retained, vs O(n) (one 162 KiB payload) for `bounded(1)`+try.

## Part C — backup snapshots (500 ms tick / 120 ms ZIP phase)

One `EngineSnapshot` payload (rows buffer + heap strings, `error` empty mid-run):

| N | One snapshot | Unbounded retained, 10 s stall @500 ms | @120 ms | Unbounded retained, 60 s stall @500 ms | @120 ms |
|---:|---:|---:|---:|---:|---:|
| 100 | 8,164 B (8.0 KiB) | 0.16 MiB (20 deep) | 0.65 MiB (83 deep) | 0.93 MiB (120 deep) | 3.89 MiB (500 deep) |
| 1000 | 81,064 B (79.2 KiB) | 1.55 MiB (20 deep) | 6.42 MiB (83 deep) | 9.28 MiB (120 deep) | 38.65 MiB (500 deep) |

(Analytic: depth = stall/cadence; active-phase notify-driven emissions make the
steady-phase rows lower bounds. Clone volume paid regardless of queueing is the same
product: e.g. 60 s of ZIP-phase ticks at N=1000 clones 38.7 MiB total even if every
snapshot is dropped at the channel — the clone happens in `emit` before the send.)

Compressed-time sim (10× speed: 50 ms / 12 ms producer intervals, 500 ms initial consumer
stall = 5 s real, fixed 1000-row payloads, ~1.2 s producer runtime):

| Phase | Scheme | Peak depth | Peak retained | Drops | Received | Done |
|---|---|---:|---:|---:|---:|---|
| steady (50 ms) | unbounded | 9 | 1,287,000 B (1.23 MiB) | 0 | 24/24 | yes |
| steady (50 ms) | b(1) try + blocking term | 1 | 143,000 B (0.14 MiB) | 8 | 16/24 | yes |
| ZIP (12 ms) | unbounded | 40 | 5,720,000 B (5.46 MiB) | 0 | 100/100 | yes |
| ZIP (12 ms) | b(1) try + blocking term | 1 | 143,000 B (0.14 MiB) | 39 | 61/100 | yes |

Sim depths match the analytic stall/cadence prediction (≈10 and ≈42). Note the sim
payload uses the Part B template row (143 B/row); the analytic table uses 81 B/row
(empty `error`), which is why sim bytes are ~1.76× the analytic per-snapshot figure.

## Semantics — what may be dropped, what must not, and deadlock analysis

**Droppable:** intermediate `Rows`/`Snapshot` events. Both consumers replace whole
state and re-render from it ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1502), [app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1593));
no consumer appends, diffs, or counts events. Dropping the newest when the slot is
full (async-channel `try_send` semantics) delivers the queued older snapshot next —
harmless under replace semantics, and exactly the coalescing the backup engine
already uses internally for worker notifies ([backup.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-services/src/backup.rs:304)).

**Not droppable:** terminal events. Verify `Done` also runs `refresh_coverage()` +
`recompute_filtered()` ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1506));
backup `Finished(entry)` runs `backup_finished` ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1597)),
which persists the history entry, updates auto-backup `last_run`, fires the
notification, and performs a pending `quit_after_backup` ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1620)).
Part B shows a try-sent terminal is lost in practice (final-payload slot race).
The channel-close fallbacks ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1518), [app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1608))
reset the running flags so the app does not wedge, but they skip all of the above:
stale coverage badges, a history entry that never reaches `push_history`/`persist`,
no notification, no deferred quit. `should_close` ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1645))
would then allow close on the next attempt — degraded, not deadlocked.

**Pause/cancel/close vs a blocking producer:** no deadlock cycle was found for
`bounded(8)`+blocking or for blocking terminal sends, because the consumer is a
detached GPUI task on the foreground executor ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1497), [app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1588))
that polls independently of the engine thread, and pause/cancel are plain atomics
the UI sets without touching the channel ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1876), [app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1925), [app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1947)).
Two real hazards instead of deadlock:

1. **Lock-held blocking send (backup only).** `emit` invokes the sink while holding
   the `Shared` mutex ([backup.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-services/src/backup.rs:133)).
   A blocking send there stalls every worker trying to `set_row`/pop the queue
   behind the same mutex, for up to the consumer stall duration. Cancel is still
   *observed* (atomic), but workers cannot record the cancelled/finished row or
   start the next repo until the send completes — cancel latency becomes consumer-bound.
   `try_send` for snapshots eliminates this entirely; `bounded(8)`+blocking keeps it.
   (Verify holds no lock across its send, so its blocking terminal is benign.)
2. **Engine throttling is user-visible.** Part B: a burst producer against a 200 ms
   consumer stalls 14.6 s of 16.2 s wall under `bounded(8)`. Mapped to backup: git
   work pauses while the UI is busy (e.g. a long render or a synchronous coverage
   scan), even though the UI does not need those intermediate snapshots.

Close-during-verify is not intercepted (`should_close` checks only `backup_running`,
[app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1646)); dropping the
receiver makes subsequent `send_blocking` calls fail fast with the error ignored
(`let _ =`), so a blocking scheme cannot wedge the orphaned verify thread either.

## Recommendation (ranked by benefit/risk)

1. **`bounded(1)` + `try_send` for `Rows`/`Snapshot`, blocking send for the terminal
   event** (verify `Done`, backup `Finished`), both channels. Benefit: retained queue
   memory bounded by one payload — O(n) rows ≈162 KiB at N=1000 verify, ≈81 KiB per
   backup snapshot — replacing unbounded O(n²) burst retention (77.3 MiB worst case
   measured-equivalent) and unbounded stall-time growth (38.65 MiB/min ZIP-phase
   analytic at N=1000). Also caps GPUI `update_in`+`notify` work at consumer rate in
   bursts. Producer never stalls on snapshots (Part B: 0.0 ms); terminal waits ≤1
   consumer delay in the worst measured case and 0 ms at real git cadence. Risk:
   low. Intermediate snapshots dropped by design (replace semantics make this safe);
   the one subtlety is backup's final `emit(false)` snapshot, which would also go
   through `try_send` — if dropped, `snapshot.running` stays true in the view until
   `Finished` clears `backup_running`; `backup_finished` does not rewrite
   `snapshot.running` ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1620)).
   Mitigate by having `backup_finished` also clear `snapshot.running`, or by sending
   the final snapshot with the blocking terminal path. Keep the existing
   channel-close fallbacks as a safety net.
2. **Service-level emit throttling for verify** (mirror backup's timer pattern):
   emit at most every ~100–250 ms plus a final emission, instead of per repo.
   Benefit: removes the O(n²) *clone CPU* itself, which no channel scheme can —
   a dropped-at-channel payload was still cloned (Part A: 81.1 MB cloned for a
   13.5 ms missing-dir run; throttled to ~2–3 emissions that falls to ~0.5 MB).
   At present-repo cadence (≥200 ms/repo) a 250 ms throttle changes nothing
   observable; the final emission guarantees the terminal state is exact, and the
   existing `Done` remains the completion signal. Risk: low–medium — progress UI
   updates become slightly coarser during fast batches (arguably better: fewer
   full-list re-renders), and `on_progress` no longer guarantees one call per repo,
   so any future consumer that counts calls would break (none does today; the only
   consumer replaces state). Combine with (1): throttle cuts CPU, bounded channel
   bounds retention during consumer stalls.
3. **`bounded(8)` + blocking snapshots: not recommended.** Caps retention at
   8×snapshot (≈1.3 MiB at N=1000 verify) but backpressures the engine (measured
   stall 3.7–14.6 s in burst sims) and, for backup, does so while holding the
   `Shared` mutex (hazard 1 above), delaying cancel observability. Benefit is
   strictly between (1) and unbounded on memory, with the worst producer behaviour.
4. **Keep unbounded: acceptable only by accident of current cadence.** At
   present-repo verify cadence (≥200 ms/repo) and healthy UI, depth stays ≈1
   (Part B cadence row). But missing/prefailed batches burst at µs/repo, backup
   ticks accumulate 0.93–38.65 MiB per 60 s consumer stall (Part C analytic), and
   retention grows without bound for as long as the foreground executor is busy.
   No correctness benefit over (1); strictly worse memory.

Expected effect of (1)+(2) together: worst-case retained queue bytes go from
O(total cloned volume) — 77.3 MiB for a stalled N=1000 missing-dir verify — to
≤1 payload (~162 KiB); emitted clone volume for fast-path verify drops from
81.1 MB to ~O(payload × emissions) ≈ 0.5 MB; backup clone volume is unchanged
(its cadence is already timer-bound) but queue retention during stalls is capped
at one snapshot (81 KiB at N=1000) instead of growing 9.28 MiB/min (500 ms tick)
to 38.65 MiB/min (ZIP phase). No change to git work, pause/cancel responsiveness,
or terminal handling; the only user-visible difference is fewer intermediate
progress renders during bursts.

## Reproduction

```
export PATH=$HOME/zigshim:$HOME/.cargo/bin:$PATH CC=cc CXX=c++
cargo build --release --manifest-path docs/performance/diag-channel/Cargo.toml
./docs/performance/diag-channel/target/release/channel-probe all   # tee'd to results.txt
./docs/performance/diag-channel/target/release/channel-probe a|b|c  # sections
```

## Unresolved / caveats

- Peak depth via `rx.len()` sampling is racy (documented in Part B); retained-byte
  counters are the primary metric and cross-validated exactly (463,320 B).
- Clone-only timings reuse one hot Vec; scaled CPU shares are approximate.
  Cloned-row/byte totals are exact counts over real callback payloads.
- Git calibration used empty tiny repos (fsck trivial); real repos add fsck work
  on top of the 200 ms poll floor, so ≥200 ms/repo is a floor, not a typical value.
  The 100 ms `try_wait` poll itself is context, not a finding of this task.
- Part C sim ran at 10× compressed time with template rows (143 B/row vs 81 B/row
  analytic); depths scale linearly as shown, bytes should be read from the analytic
  table for production payloads.
- GPUI render cost per event (`update_in` + `notify` re-render) was not measured;
  consumer delays in Part B are synthetic stand-ins for it.
- `verify_backups` ignoring `paused` is noted as a code fact; whether verify
  *should* pause is a product question outside this investigation.

