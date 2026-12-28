# Memory benchmarks — how to run, what is stored

Tool: `scripts/memory-bench/memory_bench.py` (Python 3 stdlib,
Linux `/proc`; see its README for full usage and metric
definitions). It launches the target with an isolated HOME,
samples status + smaps_rollup, and kills only the process
group it started. Baselines live in `docs/performance/baselines/`
as JSON (environment block pins git revision, binary size +
sha256, kernel, display).

## Canonical runs

```sh
# Hardware-rendered idle baseline (release build first)
python3 scripts/memory-bench/memory_bench.py \
  target/release/gosh-github-backup-manager \
  --label prod-hw --runs 5 --samples 5,10,30,60 \
  --output docs/performance/baselines/prod-hw.json

# Packaged-launch equivalent (arena cap, as in .desktop/Flatpak)
python3 scripts/memory-bench/memory_bench.py \
  target/release/gosh-github-backup-manager \
  --label prod-hw-arena2 --runs 3 --samples 10,30 \
  --env MALLOC_ARENA_MAX=2 \
  --output docs/performance/baselines/prod-hw-arena2.json

# Software-rendering (llvmpipe) comparison — NEVER mix with HW budgets
python3 scripts/memory-bench/memory_bench.py \
  target/release/gosh-github-backup-manager \
  --label prod-sw --runs 3 --samples 10,30 \
  --env VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json \
  --env LIBGL_ALWAYS_SOFTWARE=1 --env GALLIUM_DRIVER=llvmpipe \
  --output docs/performance/baselines/prod-sw.json

# Compare any two result files
python3 scripts/memory-bench/memory_bench.py \
  --compare docs/performance/baselines/prod-hw-b9c652a.json \
            docs/performance/baselines/prod-hw.json

# Budget gate (exit 1 on breach; values from MEMORY-REGRESSION-TESTING.md)
python3 scripts/memory-bench/memory_bench.py \
  target/release/gosh-github-backup-manager \
  --runs 5 --samples 10,60 \
  --budget-mib rss=140 --budget-mib vmhwm=185 \
  --budget-tolerance-pct 10
```

Build env on this host (no system `cc`):
`export PATH="$HOME/zigshim:$HOME/.cargo/bin:$PATH" CC=cc CXX=c++ RUST_FONTCONFIG_DLOPEN=1 RUSTFLAGS="-L native=$HOME/sysroot/usr/lib64"`,
then `cargo build --release -p gosh-app --locked`.

## Stored baselines (this investigation)

| File | What |
|---|---|
| `prod-hw-b9c652a.json` | Pre-fix release binary, HW, 5 runs (wave-2 tool run) |
| `prod-hw-after-core.json` | After optimizer-core fixes, HW, 5 runs |
| `prod-hw-final.json` | Final binary (incl. lead channel exactness fix), HW, 5 runs |
| `prod-hw-final-arena2.json` | Final binary + `MALLOC_ARENA_MAX=2`, HW, 3 runs |
| `prod-hw-final-soak15.json` | Final binary 15-min idle soak (regression wave) |
| `evidence/raw-rendering/*.json` | Per-config wave-2 runs (SW/HW/diag/allocator) |

Note the tool's `rss` column is smaps Rss; VmRSS (status) is
in each sample and tracked via `vmhwm` peak. On this GPU,
VmRSS ≈ smaps Rss + ~42 MiB (see MEMORY-BASELINE.md). Quote
the metric you mean.

## Harness validation

The tool was validated against `/bin/sleep` and a busy-loop
shell (sampling, JSON, budgets, compare, idle-CPU math both
ways) before any GUI run — see
`evidence/benchmark-engineer.md`. Service-level load numbers
(verify emissions, channel retention) come from
`docs/performance/diag-channel/` (`channel-probe`), which
links the real `gosh-services` code.
