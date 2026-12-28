# Independent review — memory optimization changes (adversarial)

Reviewer did not implement any change under review. Scope read in
full: `git diff HEAD` (7 production files), `MEMORY-BASELINE.md`,
`MEMORY-ROOT-CAUSES.md`, `MEMORY-OPTIMIZATIONS.md`, evidence
`optimizer-core.md`, `optimizer-allocator.md`,
`channel-investigator.md`, `rendering-comparator.md`,
`memory-profiler.md` (headline + gap sections), all five
`baselines/*.json` (deltas recomputed below with python from the
per-run samples, not copied from summaries), the channel sites in
`crates/gosh-app/src/app.rs`, `run_backup`/`verify_backups` in
`crates/gosh-services/src/backup.rs`, `crates/gosh-core/src/plan.rs`,
and the regression results for regression-suite / regression-soak /
regression-perf supplied to this review.

Production code was not edited.

**Overall: no production-correctness FIX-REQUIRED was found.** Two
documentation FIX-REQUIRED items remain (R3, R4). The largest risks
are evidence gaps, not code defects (R1, R2).

Verdicts sorted by severity; challenge numbers in brackets.

---

## R1 — RESIDUAL-RISK (highest): end-to-end GUI behavior of the channel changes is unverified [2][8]

What is proven: service-level emission counts and clone volumes
(`diag-channel` Parts A–C against real `gosh-services`), unit tests
(83 passing per regression-suite), disconnected-screen launch,
15 min idle soak flat.

What is **not** proven anywhere: a driven run through the real
window — type token, Connect, run backup/verify to completion,
observe final rows / history entry / dashboard. Both regression
agents disclose this honestly (no GUI driver tooling on the host;
`tests/gui_fixture.py` is an HTTP fixture only). The channel
semantics defended in R5 below are therefore proven by code
inspection + harness, not by observing the shipped UI consume a
real backup. Any final report must keep this as "unverified",
not "passed". This caps confidence in item [2] overall.

## R2 — RESIDUAL-RISK: `MALLOC_ARENA_MAX=2` contention cost under load is unmeasured [5]

The win itself is real and not benchmark gaming (see R6). But all
perf evidence for the cap is idle + startup-proxy:

- Startup proxy (regression-perf): arena2 median 73.79 ms vs
  default 51.83 ms, nominally +42%, n=3, ranges overlap
  (min 41.44 ≈ 40.98). Correctly called inconclusive there.
- No backup/verify throughput, no parallel-clone wall time, no
  render-frame timing under the cap was measured. The cap ships
  to every deb/rpm/Flatpak user (~30 threads sharing 2 arenas;
  up to 8 backup workers plus Mesa/GPUI threads allocate
  concurrently).

Likely impact is small (heavy work runs in `git` subprocesses;
snapshot clones are timer-paced), but that is inference, not
measurement. Acceptable to ship with the disclosure already in
`MEMORY-OPTIMIZATIONS.md` item 7; a load A/B (backup wall time
at N≥100, default vs arena2) should follow before the cap is
described as cost-free.

Two smaller notes: (a) `Exec=env MALLOC_ARENA_MAX=2 …` in the
`.desktop` file overrides any value the user exported in their
session — the packaged launch cannot be tuned back up without
editing the desktop file. (b) `git` children inherit the
variable; harmless for git, worth one line in the docs.

Non-packaged launches (direct binary, macOS, Windows) do **not**
get the cap. The docs state this explicitly and bench the two
configurations in separate JSON files, so the disclosure is
adequate — provided no headline ever quotes arena2 numbers as
"the app's memory" without the packaged-launch qualifier.

## R3 — FIX-REQUIRED (docs/comments): "latest-wins" misdescribes `try_send` [2][7]

`async_channel::try_send` on a full `bounded(1)` channel fails
and drops the **new** payload; the older queued payload is
delivered next. That is drop-newest coalescing, the opposite of
latest-wins. `channel-investigator.md` (Semantics) states this
correctly; the shipped code comments and summaries do not:

- `crates/gosh-app/src/app.rs:1496` — "so try_send latest-wins"
- `crates/gosh-app/src/app.rs:1595-1596` — "so try_send latest-wins"
- `docs/performance/MEMORY-OPTIMIZATIONS.md:21` — heading
  "Latest-wins bounded channels"
- `docs/performance/GPUI-MEMORY-GUIDE.md` — "Intermediate
  snapshots are latest-wins" and checklist item 5

Behavior is still correct (consumers replace state wholesale and
the final payloads are blocking-sent; delivered sequences remain
in send order, so the UI can lag by one queued snapshot but never
goes backwards). The risk is a future maintainer relying on
"freshest progress is always delivered". Minimal fix: reword the
four places to "drop-newest coalescing (queued older snapshot is
delivered next; final state is blocking-sent)". No code change.

## R4 — FIX-REQUIRED (docs): two stale numbers survive in the evidence trail [7]

1. Verify wall time: `optimizer-core.md` (channel-harness table)
   and `MEMORY-OPTIMIZATIONS.md:16` quote missing-dir N=1000
   after-fix wall as **2.37 ms**; the appended raw rerun in
   `diag-channel/results.txt` records **2.00 ms** for that run
   (regression-perf reran 1.54 ms; regression-soak 1.85 ms).
   Same magnitude, conclusion unchanged, but 2.37 is not
   supported by the raw line it cites. Minimal fix: replace
   2.37 with 2.00 (raw) in both documents.
2. Binary-size delta: `MEMORY-OPTIMIZATIONS.md:59` quotes
   −84,736 B, which was the after-core build (32,744,464 B).
   The final binary is 32,745,360 B (sha256 `2b048599…` in the
   final baselines), so the shipped delta is −83,840 B.
   Minimal fix: update the figure or label it as the
   after-core measurement.

Related staleness (same fix pass): `optimizer-core.md` FIX 2
predates the exactness guards — it never mentions the verify
thread's blocking final-`Rows` resend (`app.rs:1509`) or the
backup sink's blocking final snapshot (`app.rs:1609`), and its
"`backup_finished` clears `snapshot.running` because try_send
may drop the final snapshot" rationale no longer describes the
mechanism (the final snapshot is now blocking-sent; the clear is
a harmless belt-and-braces). `MEMORY-OPTIMIZATIONS.md:29-34`
describes the guards correctly; add a one-line correction
pointer in `optimizer-core.md` so the older evidence file does
not stand as the description of shipped behavior.

## R5 — OK: channel change semantics (loss, order, deadlock) [2]

Traced in full: verify producer `app.rs:1499-1511`, consumer
`1512-1542`; backup producer `1598-1613`, consumer `1615-1644`;
`run_backup` emit sites `backup.rs:130-145, 174, 194, 251, 289`;
`should_close` `app.rs:1676-1685`; StopAndQuit `1806-1814`;
pause/cancel atomics `backup.rs:308-310`, `app.rs:1956-1959`
(pause toggle), cancel stores at `1809/1909/1980`.

- **Final verify rows cannot be lost or reordered while the
  receiver lives.** Service emits batched `try_send` prefixes,
  then the producer thread blocking-sends the returned final
  `Rows(rows)` and then `Done` on the same FIFO channel from the
  same thread (`app.rs:1509-1510`). A stale queued prefix is
  consumed first, then the final rows, then `Done` (whose
  handler does not refetch rows, `1521-1528`). Cancel-mid-batch:
  `verify_backups` breaks, emits the partial tail if dirty
  (`backup.rs:521-523`), and the producer's blocking resend
  covers the exact-boundary case anyway.
- **Final backup snapshot cannot be lost or reordered.**
  `run_backup` always ends with `emit(false)`
  (`backup.rs:289`); the sink blocking-sends any
  `running == false` snapshot (`app.rs:1608-1610`), and
  `Finished(entry)` is blocking-sent after `run_backup` returns
  (`1612`), same thread, FIFO. The consumer applies Snapshot,
  then `backup_finished` (`1618-1628`). `backup_finished` also
  clearing `snapshot.running` (`1652`) is redundant-but-harmless.
- **No deadlock cycle found.**
  - Intermediate sends never block, so the `Shared`-mutex-held
    `emit` (`backup.rs:134-141`) cannot stall workers during
    the run.
  - The one blocking send made **while holding `Shared`** is
    the final `emit(false)`. By then workers are joined
    (`backup.rs:179-181`) and the ZIP thread is joined (`259`),
    so no worker contends for the mutex; the GPUI consumer
    never acquires `Shared` (it is private to `run_backup`),
    so there is no lock-order cycle. Worst case is the engine
    thread waiting for a busy UI to drain one queued snapshot —
    a stall, not a deadlock, and only at end-of-run.
  - Pause: workers wait between repos without holding the lock
    (`308-310`); cancel breaks the pause wait. Neither touches
    the channel.
  - Cancel/StopAndQuit: sets the atomic, `quit_after_backup`,
    keeps the window open (`1806-1814`); run winds down,
    `Finished` → `backup_finished` → `cx.quit()`. Works.
  - Close during backup is refused by `should_close`
    (`1676-1685`), so the receiver cannot vanish mid-run
    through the normal path. Close during **verify** is allowed
    (pre-existing); receiver drop makes `send_blocking` return
    `Err` and every call site ignores it (`let _ =`), so the
    orphaned thread exits instead of wedging. The channel-close
    fallbacks (`1532-1540`, `1635-1642`) still unwedge the
    flags if a producer thread dies.
- One residual (not a regression): if the UI foreground were
  hung indefinitely, the detached producer threads would sit in
  the final `send_blocking` until process exit; process exit is
  not blocked by detached threads. Accepted.

Note the retention bound in regression-soak ("≤162,128 B at
N=1000") counts 1 queued + 1 in consumer hand. During the final
blocking snapshot send there can transiently be a third payload
in the producer's hand (stale queued + final being sent +
consumer-held). Still O(1) payloads; the bound's conclusion
(250× vs the analytic pre-fix 38.65 MiB) stands.

## R6 — OK: metric honesty; arena win is real, code-only idle win is noise-level [1][5]

Recomputed from per-run final samples in the baseline JSONs
(medians, KiB):

| Metric | b9c652a (n=5) | final (n=5) | Δ | final-arena2 (n=3) | Δ vs final |
|---|---|---|---|---|---|
| smaps RSS | 128,864 | 126,928 | −1,936 (−1.5%) | 114,576 | −12,352 |
| PSS | 108,871 | 107,790 | −1,081 (−1.0%) | 95,507 | −12,283 |
| Private | 105,632 | 104,752 | −880 (−0.8%) | 92,480 | −12,272 |
| VmRSS | 171,776 | 169,520 | −2,256 (−1.3%) | 156,912 | −12,608 |
| Anonymous (MiB) | 57.20 | 55.62 | −1.58 | 43.64 | −11.98 |

- **Code-only idle delta is within run noise.** Baseline PSS
  range 105.4–108.8 MiB vs final 105.0–106.6 MiB overlap almost
  completely; spread within the baseline alone (3.2%) exceeds
  the claimed delta. `optimizer-core.md` says exactly this
  ("within/near run noise … load-time fixes, not idle fixes"),
  and regression-perf repeats it. `MEMORY-OPTIMIZATIONS.md`
  "Idle effect" quotes the point medians (−1.9/−1.1/−2.2 MiB,
  which match my recomputation) without the word "noise" —
  acceptable because it frames them as "only slightly", but the
  final report should keep the noise qualifier attached to
  those numbers.
- **Arena delta is not PSS co-residency noise.** Ranges are
  disjoint (PSS 93.1–94.2 vs 105.0–106.6 MiB), and crucially
  **Private falls by the same ~12 MiB as PSS**, with anonymous
  accounting for ~all of it. A co-residency artifact moves PSS
  while Private stays put; that signature is absent. It is
  also not RSS-vs-smaps confusion: smaps RSS, VmRSS and VmHWM
  all fall ~12 MiB together.
- Metric labeling is disciplined throughout: `MEMORY-BASELINE`
  defines VmRSS vs smaps Rss vs PSS vs Private and the ~42 MiB
  ownerless gap; tables that say "RSS" mean smaps `rss_kib`
  and say so (`rendering-comparator.md`, regression-perf).
  The one place to watch is `MEMORY-BASELINE`'s thread median
  (32, memory-profiler sampler) vs the bench JSONs (median 29)
  — two tools, both cited; regression-perf already flags the
  JSON as governing.
- Sample series in the JSONs are genuinely flat per run (small
  wiggles, not duplicated summaries), supporting the no-drift
  and soak claims. Soak is n=1 and idle-only, as disclosed.

## R7 — OK: `plan.rs` `backed_up_ids` semantics are identical [3]

Compared `planned_path` (`plan.rs:37-62`) against the removed
inline code in the diff: identical path construction, identical
lower-cased key, identical unsafe-component predicate, and —
the subtle point — identical `seen` behavior: unsafe rows do
**not** insert their key (short-circuit preserved at
`plan.rs:54-60`), clean rows insert, later duplicates fail.
`backed_up_ids` (`89-103`) calls `planned_path` for every repo
in slice order before the `is_backup_dir` check, exactly as the
old `plan()`-then-filter did, so duplicate/seen-order outcomes
match even for repos whose directory is missing. Only the
`GitHubRepo` deep clone is gone.

Test coverage: the new test
(`plan.rs:287-315`) pins the duplicate-destination exclusion
through `backed_up_ids` itself, which is the behavior most
likely to regress. Unsafe-component and case-insensitive paths
are pinned through `plan()` (`174-188`, `231-254`) over the
same shared helper; acceptable.

Cosmetic only: the doc comment at `plan.rs:30-36` now attaches
to `planned_path` but opens with `plan()`'s description, and
`plan()` lost its doc. Worth a tidy during the R3/R4 pass; not
a behavior issue.

## R8 — OK (low-severity accepted loss): `env_logger` without default features [4]

Change: root `Cargo.toml` `env_logger = { version = "0.11",
default-features = false }`. `Cargo.lock` confirms `anstream`
chain and the second `jiff` (1.1.1) left the graph; `env_filter`
and `log` remain. Production uses exactly one call site
(`crates/gosh-app/src/main.rs:54`,
`Builder::from_env(Env::default().default_filter_or("info"))`),
which needs none of the dropped features; no timestamp/color
Builder APIs are used anywhere.

What is actually lost, and severity:

- **Timestamps in stderr logs** (humantime off). Real
  diagnosability loss for user-reported hangs ("when did it
  stall?"), mitigated only by external capture timestamps.
  Severity: low for a desktop app whose logs are opt-in
  diagnostics, but it is not "cosmetics only".
- **`RUST_LOG` regex directives** (`module/re/`) no longer
  match. Literal level/module filters keep working. Severity:
  low; affects developers, documented in both
  `optimizer-core.md` FIX 6 and `MEMORY-OPTIMIZATIONS.md` item 6.
- Color output: cosmetic.

No other functionality depends on the dropped features (logger
initialization with `RUST_LOG=info` was observed working by
optimizer-core and regression-suite). Verdict: acceptable
trade for the measured binary reduction; the honest framing is
"diagnostic-output features", and `MEMORY-OPTIMIZATIONS.md`'s
"no user-facing change" is accurate only because log output is
not user-facing UI.

## R9 — OK: icon swap, visual/accessibility risk negligible [6]

`app.rs:336`: embedded icon `desktop/icon.png` (512×512,
4,555 B) → `assets/128x128@2x.png` (verified IHDR 256×256,
1,938 B; `desktop/icon.png` is md5-identical to
`assets/icon.png`, so it is the same artwork family the deb/rpm
rules already install). Shown at 40 logical px (`pages.rs:254`),
i.e. 256 px source still gives 6.4× headroom (3.2× at 2× HiDPI) —
no blur risk at any current display size, no contrast/shape
change, so no accessibility impact. Decoded saving
(512²×4 B = 1.0 MiB → 0.25 MiB CPU) is arithmetic, correct;
the "plus GPU texture" part is plausible inference (GPU memory
is unmeasurable on this host per `MEMORY-BASELINE`) and should
stay worded as such. Residual: if a future surface renders this
image large (about/splash), revisit; none exists today.

## R10 — Tests pin the service behaviors; app-channel behaviors are harness-only [8]

- `crates/gosh-services/tests/verify_emissions.rs`: genuinely
  pins batching (≤5 emissions at N=200; actual is 4), final
  emission completeness, ordering and status; N=3 exactly one
  emission. Optimizer-core reports observing it fail pre-fix
  (200 emissions), which makes it a real regression pin.
  Gaps: no N=0, no exact-64 boundary (duplicate-final check),
  no cancel-mid-batch partial-final test — the cancel claim in
  `optimizer-core.md` is code-true but untested.
- `plan.rs` inline test: see R7. Good pin.
- **No maintained test covers the `bounded(1)` app wiring**
  (final-Rows resend, final-snapshot blocking send, terminal
  ordering). That behavior is evidenced only by the
  `diag-channel` harness (not part of `cargo test`) and code
  inspection — combined with R1, this is the softest spot in
  the change set. A small channel-level test around the two
  producer closures would close it, but extracting them from
  `AppView` is non-trivial; record as follow-up, not a blocker.
- Logout cache release (`app.rs:1167-1169`) and the icon swap
  have no tests; both are inspection-trivial and low-risk.
- Regression evidence itself is internally consistent: fmt,
  clippy `-D warnings`, 83 workspace tests, soak flatness, and
  the channel-probe reruns all cross-check (e.g.
  ceil(1000/64)=16 emissions, 8,680 cloned rows = sum of batch
  prefixes).

## Item checklist

| # | Challenge | Verdict |
|---|---|---|
| 1 | Metric honesty (PSS noise / RSS confusion) | OK — arena win is real in Private too; code-only idle delta is noise and mostly labeled as such (R6) |
| 2 | Channel loss/order/deadlock incl. `should_close` | OK by inspection + harness; GUI end-to-end unverified (R1, R5); "latest-wins" wording FIX-REQUIRED (R3) |
| 3 | `backed_up_ids` equivalence | OK — truly identical incl. no-insert-on-unsafe (R7) |
| 4 | `env_logger` default-features loss | OK low severity — timestamps + regex filters, disclosed (R8) |
| 5 | `MALLOC_ARENA_MAX=2` legitimacy/disclosure/perf | Legitimate tuning, adequately disclosed, packaged-only; load contention unmeasured RESIDUAL-RISK (R2, R6) |
| 6 | Icon visual/accessibility | OK negligible risk (R9) |
| 7 | Unsupported claims in `docs/performance/*.md` | FIX-REQUIRED: stale 2.37 ms and −84,736 B figures, stale `optimizer-core.md` FIX 2 (R4); rest supported |
| 8 | Tests pin behaviors | Mostly — service tests strong; app-channel wiring + cancel/boundary cases untested RESIDUAL (R10) |
