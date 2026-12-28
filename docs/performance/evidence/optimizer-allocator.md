# Allocator experiment — mimalloc (optimizer-allocator)

Verdict: **REJECTED — not adopted in production.** Both diag variants regressed PSS and
Private by ~6 MiB versus glibc, far from the ≥4 MiB saving required in both metrics.
No production files were changed (`crates/gosh-app/Cargo.toml`, `crates/gosh-app/src/main.rs`
unchanged; mimalloc absent from the root `Cargo.lock`).

## Context

`MALLOC_ARENA_MAX=2` measured −12.7 MiB PSS / −12.8 MiB Private on prod (all anonymous)
in `docs/performance/evidence/rendering-comparator.md` config E — glibc arena retention
across ~32 threads. The workspace forbids `unsafe_code`, so `mallopt` via libc is not
available. Candidate: the `mimalloc` crate as `#[global_allocator]`.

## Method (diag only, STEP 1)

- `cargo add mimalloc --dry-run` in `docs/performance/diag` resolved **mimalloc v3.7.3**
  (not a 0.1.x line — the current docs.rs latest is 3.x). Pinned `mimalloc = "3.7"` in
  the diag `Cargo.toml`; lock resolved `mimalloc 3.7.3` + `libmimalloc-sys 3.7.3`.
- `diag-empty-mi`: copy of `src/diag-empty.rs` plus
  `use mimalloc::MiMalloc; #[global_allocator] static GLOBAL: MiMalloc = MiMalloc;`
  (Rust allocations only; Mesa/C allocations stay on glibc).
- Built with the standard env (`PATH` zigshim/cargo, `CC=cc CXX=c++`,
  `RUST_FONTCONFIG_DLOPEN=1`, `RUSTFLAGS=-L native=$HOME/sysroot/usr/lib64`), release.
- Bench: `python3 scripts/memory-bench/memory_bench.py <bin> --label X --runs 3
  --samples 10,30` (isolated HOME per run). Compared against the pre-existing
  `diag-empty-A-hw.json` (glibc, same `--runs 3 --samples 10,30`, same machine/HW path).
- Rust-only win was <2 MiB PSS (it was negative), so the `features=["override"]` variant
  `diag-empty-miovr` was also built and benched the same way. Note on final diag state:
  the diag `Cargo.toml` now enables `override` package-wide, so rebuilding `diag-empty-mi`
  from the current tree would also link the override; the `diag-empty-mi.json` result below
  was measured before that feature was toggled on (its binary hash/size in the JSON prove it).

## Results (medians, MiB, 3 runs)

### t = 10 s

| Variant | RSS | PSS | Private | VmHWM | Anon | Threads | Binary bytes |
|---|---:|---:|---:|---:|---:|---:|---:|
| diag-empty-A (glibc) | 121.08 | 101.61 | 98.33 | 154.11 | 55.50 | 30 | 25,668,768 |
| diag-empty-mi (Rust only) | 126.14 | 107.54 | 104.47 | 158.58 | 61.75 | 30 | 26,621,872 |
| diag-empty-miovr (override) | 126.09 | 107.65 | 104.70 | 158.55 | 61.67 | 29 | 26,625,712 |
| mi − A | +5.06 | **+5.93** | **+6.14** | +4.47 | +6.25 | — | +953,104 |
| miovr − A | +5.01 | **+6.04** | **+6.37** | +4.44 | +6.17 | — | +956,944 |

### t = 30 s

| Variant | RSS | PSS | Private | VmHWM | Anon | Threads |
|---|---:|---:|---:|---:|---:|---:|
| diag-empty-A (glibc) | 121.08 | 101.75 | 98.59 | 153.52 | 55.50 | 30 |
| diag-empty-mi (Rust only) | 126.14 | 107.54 | 104.47 | 158.78 | 61.75 | 30 |
| diag-empty-miovr (override) | 126.09 | 107.65 | 104.70 | 159.14 | 61.67 | 29 |
| mi − A | +5.06 | **+5.79** | **+5.88** | +5.27 | +6.25 | — |
| miovr − A | +5.01 | **+5.90** | **+6.11** | +5.62 | +6.17 | — |

Raw JSON: `docs/performance/evidence/raw-rendering/diag-empty-mi.json`,
`docs/performance/evidence/raw-rendering/diag-empty-miovr.json` (vs pre-existing
`diag-empty-A-hw.json` in the same directory). All 3 runs of each variant completed all
samples alive and were terminated by the harness SIGTERM (`completed_all_samples: true`).

The `override` variant launched cleanly: 3/3 bench runs alive at 10 s and 30 s, plus a
separate 8 s smoke launch under an isolated HOME that was still running at timeout with
empty stderr. No launch/stderr anomaly — it is simply more expensive at idle, presumably
because mimalloc's per-thread/segment reservations at ~30 threads exceed glibc's retained
arenas for this workload's working set, and the Mesa interposition adds no saving either.

## Decision gate (STEP 2)

Adopt only if the best variant saves ≥4 MiB in **both** PSS and Private on diag with no
anomalies. Best variant here saves −5.8/−5.9 MiB PSS and −5.9/−6.1 MiB Private (a
regression). **Gate failed → production adoption skipped entirely** (not built-and-reverted:
diag evidence already settles it, and the prod-bench step only applies after a passing gate).
No `prod-hw-after-alloc.json` was produced, correctly.

Reference prod baseline (unchanged code): `prod-hw-after-core.json` medians at 10 s —
RSS 124.62 / PSS 105.94 / Private 102.97 / VmHWM 166.61 MiB; release binary 32,744,464 bytes.

## Repo gate re-run (production tree untouched by this experiment)

With the standard build env:

- `cargo fmt --all -- --check` — clean.
- `cargo clippy --workspace --all-targets --locked -- -D warnings` — clean.
- `cargo test -p gosh-core -p gosh-services` — all pass (services 21 + 8 migration_e2e +
  2 verify_emissions; core suite green).
- `cargo build --release -p gosh-app` — succeeds; binary 32,744,464 bytes (unchanged).

`git diff` on the permitted prod files: `crates/gosh-app/Cargo.toml` and
`crates/gosh-app/src/main.rs` have no diff. The root `Cargo.lock` diff in the tree is the
prior core-optimizer work (env_logger), not mimalloc.

## Risks / notes (why rejection is also the safe call)

- New native dependency: `libmimalloc-sys` builds C code, so builds need a C compiler —
  already required here (ring/fontconfig), so incremental risk on Linux is low, but it is
  still a new supply-chain/native surface for a measured *regression*.
- `override` interposes libc `malloc` process-wide, including Mesa/fontconfig C code;
  it launched fine here, but it widens blast radius (e.g. allocator-mismatch crashes are
  a known failure class) with no measured benefit to justify it.
- Platform: mimalloc supports Windows/macOS upstream, but neither was verified here;
  CI builds those platforms, so adoption would need cross-platform re-validation.
- Binary grows ~0.95 MiB on diag-empty (+3.7%); prod would grow similarly for no gain.
- The `MALLOC_ARENA_MAX=2` prod saving (−12.7 MiB PSS) remains unexplained by mimalloc:
  whatever glibc retains across threads, mimalloc retains more at idle for this app shape.
  If the arena effect is chased later, an env/config knob (not `unsafe` mallopt) or
  reducing thread count would be the next lever; mimalloc is not it.
