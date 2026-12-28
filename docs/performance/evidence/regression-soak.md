# Regression tester B — stability / soak (post-fix, final binary)

Host Linux aarch64 (`aurora`), workspace `/home/gosh/github/Gosh-Github-Backup-Manager`,
git `b9c652a` + uncommitted memory-mission changes. Final binary
`target/release/gosh-github-backup-manager` sha256
`2b0485990edf068509f72b99b17afbdd6a2a1ab348ca869acd19d77196dc013d` (verified by
`sha256sum` before the soak and recorded in the bench JSON `env.binary.sha256`).
Bench tool: `scripts/memory-bench/memory_bench.py` — launches with isolated
HOME, samples `/proc/<pid>/status` (VmRSS, VmHWM) + `smaps_rollup`
(Rss/PSS/Private_*/Shared_*/Anonymous/Swap), kills only its own process
group. The 3 pre-existing `/work` instances were never signalled.
All figures below report RSS (smaps `Rss`), PSS, Private (clean+dirty)
and VmHWM together, in MiB (KiB/1024).

## (1) Long idle soak — 15 min, samples at 60 s / 300 s / 900 s

Command:

```
python3 scripts/memory-bench/memory_bench.py target/release/gosh-github-backup-manager \
  --runs 1 --samples 60,300,900 --label prod-hw-final-soak15 \
  --output docs/performance/baselines/prod-hw-final-soak15.json
```

Result: `docs/performance/baselines/prod-hw-final-soak15.json`
(+ `.md` summary). One run, `completed_all_samples=true`, 3/3 samples,
terminated by the bench's SIGTERM at 900.006 s wall; binary sha256 in
the JSON is `2b048599…` as above. Ran 02:14:53Z–02:29:53Z.

| Metric | 60 s | 300 s | 900 s | Drift 60→900 s |
|---|---:|---:|---:|---:|
| RSS (smaps `Rss`) | 129,312 KiB = 126.3 MiB | 126.3 MiB | 126.3 MiB | **0 KiB (0.0 MiB)** |
| PSS | 110,212 KiB = 107.6 MiB | 107.6 MiB | 107.6 MiB | **0 KiB (0.0 MiB)** |
| Private (clean+dirty) | 107,184 KiB = 104.7 MiB | 104.7 MiB | 104.7 MiB | **0 KiB (0.0 MiB)** |
| VmHWM | 172,160 KiB = 168.1 MiB | 168.1 MiB | 168.1 MiB | **0 KiB (0.0 MiB)** |
| Anonymous | 59,392 KiB = 58.0 MiB | 58.0 MiB | 58.0 MiB | 0 KiB |
| PSS_Dirty / Private_Dirty | 59,714 / 59,696 KiB | identical | identical | 0 KiB |
| Threads | 31 | 31 | 31 | 0 |
| Swap | 0 KiB | 0 KiB | 0 KiB | 0 KiB |

Drift 60 s → 900 s is exactly zero on every metric — the sampled KiB
values are byte-identical at all three sample times, and interval idle
CPU over 300→900 s is 0.0% (cumulative utime+stime moved 0.15 s → 0.17 s
over the 840 s between the first and last sample). There is no idle
growth, leak, or thread accumulation over 15 minutes in this window.
Note this run's absolute level (RSS 126.3 MiB) is ~1 MiB above the
5-run `prod-hw-final.json` spread on the same binary (median RSS
124.0 MiB, max 125.3 MiB at 60 s); that is run-to-run level variance,
not drift — within this run nothing moved.

Reference: the 60 s baselines on the same binary
(`docs/performance/baselines/prod-hw-final.json`, sha `2b048599…`, 5 runs)
show flat 5 s→60 s; this run extends that window to 900 s with one run.
Early-exit risk: if the process had exited before 900 s the bench records
fewer samples (`completed_all_samples=false`); that field is quoted in the
table notes.

## (2) Repeated operations — service level (no GUI driving)

Harness: `docs/performance/diag-channel/` (bin `channel-probe`, path deps
on real `gosh-core`/`gosh-services`). Rebuilt against the current
(post-fix) workspace and rerun 2026-12-28T02:13Z; full output saved as
`docs/performance/diag-channel/results-soak.txt` (original `results.txt`
left intact, including the optimizer-core rerun section).

### (2a) Post-fix verify emissions / cloned bytes (Part A, rerun)

`verify_backups` now emits in batches of 64
([backup.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-services/src/backup.rs:516))
plus a final emit. For N=1000 (the assigned size):

| Mode | N | Emissions (was) | Cloned rows (was) | Cloned bytes (was) | Wall median |
|---|---:|---:|---:|---:|---:|
| prefailed | 1000 | 16 (1000) | 8,680 (500,500) | 1,249,920 B = 1220.6 KiB (72,072,000 B) | 1.03 ms |
| missing-dir | 1000 | 16 (1000) | 8,680 (500,500) | 1,406,160 B = 1373.2 KiB (81,081,000 B) | 1.85 ms |

Cross-check: emissions = ceil(1000/64) = 16; cloned rows = 64+128+…+960+1000
= 8,680 exactly (sum of batch-end prefix lengths). This is a 57× reduction
in cloned bytes vs the pre-fix per-repo clone (81,081,000 → 1,406,160 B,
missing-dir). Final payload unchanged (162,000 B missing-dir / 144,000 B
prefailed) and `last_is_full=true` in every run. N=100 rows likewise:
2 emissions, 164 cloned rows (was 5,050). Values are assignments from the
single `runs[0]` triple in Part A, not medians across the 3 repetitions —
emissions/cloned bytes are deterministic (batch count fixed), wall is the
median.

### (2b) Repeated verify loop ×20 over N=200 — retained-growth check

New minimal subcommand `channel-probe loop` added under
`docs/performance/diag-channel/` only (no production code touched; the
probe's existing `time_verify` counter is reused). It builds 200
missing-dir planned items, then calls the real `verify_backups` 20 times,
reading its own `/proc/self/status` VmRSS/VmHWM after every iteration.

Threshold (stated before running): PASS iff
VmRSS(after iter 20) − VmRSS(after iter 1) ≤ 2048 KiB. Iter 1 is the
warmup baseline so first-touch allocator arena growth is not counted as
retention; 2048 KiB is far above one payload (~32 KiB at N=200) and above
glibc arena noise observed for this probe, while a true per-iteration
retention of the final payload would still be visible in the per-iter
series (slope), which is printed in full.

Observed (single run, 2026-12-28):

- Before loop: VmRSS=2352 KiB, VmHWM=2352 KiB.
- Iter 1: VmRSS=2448 KiB, VmHWM=2448 KiB (4 emissions, 584 cloned rows,
  96,360 cloned bytes, wall 0.51 ms).
- Iters 2–20: VmRSS=2448 KiB and VmHWM=2448 KiB on every iteration —
  flat, zero slope. Per-iter wall fell 0.51 ms → ~0.22 ms (page/cache warm).
- Iter 20 summary: retained growth iter1→iter20 = **0 KiB ≤ 2048 KiB →
  PASS**. Before→after-1 growth is +96 KiB (one-time arena touch),
  VmHWM before→after20 = +96 KiB and then flat.

Caveat: VmRSS/VmHWM are whole-process figures for the small probe binary
(~2.4 MiB), not PSS/Private of the GUI process; glibc may retain freed
arenas without mapping growth. The flat series over 20 iterations at
identical allocation sizes proves no per-iteration retention at this
payload size; it does not prove allocator behaviour at other sizes.

### (2c) GUI-level repeated operations — UNVERIFIED

`tests/gui_fixture.py` is only a loopback HTTP fixture server: it serves
`/user` and `/user/repos` for 3 local-origin repos
(`demo-repo-0..2`) so a GUI *could* be driven against it, but the file
contains no input-driving code at all (no clicks, typing, navigation, or
dialog handling; searched for xdotool/wtype/pyautogui-style callers —
none in `tests/`). The repo's own
[known-limitations.md](/home/gosh/github/Gosh-Github-Backup-Manager/docs/migration/known-limitations.md:13)
states "No native-input GUI pass: clicks, typing, dropdowns and dialogs
are exercised through GPUI's test platform…" and the testing report notes
wlrctl/wtype do not attach to the headless sway seat. There is therefore
no available path in this session to loop GUI dialog/navigation or
verify/backup flows ×100 through the real window. GUI-level
repeated-operations is marked **UNVERIFIED** (not passed); section (2b)
covers the same service entry point (`verify_backups`) without the GUI.

## (3) Load-time channel bound proof — 60 s UI stall, retained bytes

Pre-fix (analytic, [channel-investigator.md](/home/gosh/github/Gosh-Github-Backup-Manager/docs/performance/evidence/channel-investigator.md:128),
Part C): one `EngineSnapshot` payload at N=1000 ≈ 81,064 B. During the
ZIP phase the engine emits every 120 ms, so a 60 s consumer stall queues
~500 snapshots on the old `unbounded` channel:
500 × 81,064 = 40,532,000 B = **38.65 MiB retained** (steady 500 ms tick:
120 × 81,064 = 9.28 MiB). Rerun of Part C in `results-soak.txt` reproduces
both numbers exactly.

Post-fix code ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1598)):
the backup channel is `async_channel::bounded(1)`; running snapshots go
through `try_send` ([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1607)),
so a full slot drops the new snapshot instead of queueing it. The final
`running=false` snapshot and `Finished` use `send_blocking`
([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1609),
[app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1612)),
which waits for a slot rather than adding a second queued payload beyond
the channel capacity.

Worst-case retained snapshot bytes during a 60 s stall, post-fix,
accounting both holders the task names:

- 1 payload in the channel queue: ≤ 81,064 B (N=1000) / 8,164 B (N=100).
- 1 payload in the consumer's hand (received, not yet rendered/dropped):
  ≤ 81,064 B.
- **Total ≤ 162,128 B = 0.155 MiB at N=1000** (0.016 MiB at N=100),
  independent of stall duration — vs 38.65 MiB pre-fix at the same stall,
  a 250× reduction, and the bound no longer grows with stall time.

Two honest qualifications. First, *retained* is not *churned*: the engine
still clones a snapshot every 120 ms during ZIP, so over 60 s it produces
~500 × 81,064 B ≈ 38.7 MiB of payload that is mostly dropped at
`try_send` — CPU/allocator churn is unchanged by the channel bound; only
queue retention is capped. Second, the terminal path can make the
*producer* wait after the run ends (blocking final snapshot/`Finished`
behind a stalled consumer), which caps retention at the cost of a bounded
producer stall of at most one consumer delay at the end of the run —
the Part B sims in `results-soak.txt` show this trade explicitly for the
sibling verify channel. The same bound applies to verify:
`bounded(1)` + `try_send`
([app.rs](/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app/src/app.rs:1499)),
1 queued + 1 in hand ≤ 2 × 162,000 B = 0.31 MiB at N=1000, plus the
reliable terminal `Rows` re-send (blocking, occupies the single slot).

Payload byte basis: `len × size_of::<Row>()` + Σ heap `String::len()`,
allocator rounding excluded (channel-investigator method); true heap is
typically <10% higher for these short strings, which does not change the
order of the bound.

## Reproduction

```
export PATH="$HOME/zigshim:$HOME/.cargo/bin:$PATH" CC=cc CXX=c++ \
  RUST_FONTCONFIG_DLOPEN=1 RUSTFLAGS="-L native=$HOME/sysroot/usr/lib64"
python3 scripts/memory-bench/memory_bench.py target/release/gosh-github-backup-manager \
  --runs 1 --samples 60,300,900 --label prod-hw-final-soak15 \
  --output docs/performance/baselines/prod-hw-final-soak15.json
cargo build --release --manifest-path docs/performance/diag-channel/Cargo.toml
./docs/performance/diag-channel/target/release/channel-probe a      # Part A post-fix
./docs/performance/diag-channel/target/release/channel-probe loop   # Part D x20 loop
./docs/performance/diag-channel/target/release/channel-probe all    # full, tee'd to results-soak.txt
```

## Unresolved / limits

- GUI-level repeated-operations (dialog/nav ×100, driven verify/backup
  through the real window): UNVERIFIED — no native-input driving path
  exists in this repo/session (see 2c).
- Soak is a single 15 min idle run (`--runs 1` as assigned); no
  statistical spread. Idle drift only — no load was applied during the
  soak window.
- Part D loop uses one payload size (N=200 missing-dir) and whole-process
  VmRSS/VmHWM of the probe; allocator retention at other sizes and in the
  GUI process is inferred, not measured.
- Channel bound is analytic from the measured payload sizes + the
  `bounded(1)` code path; the full GPUI consumer was not stalled for a
  real 60 s during a backup in this session (Part B/C sims in the probe
  are the measured queue evidence).
