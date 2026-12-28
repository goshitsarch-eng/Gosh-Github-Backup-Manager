# Baseline (pre-audit state)

Recorded 2026-12-27 before any audit changes, at commit
`9c95ced` ("docs: memory investigation evidence, baselines, and
GPUI guide"). Environment: Fedora 45 (Aurora) aarch64, kernel
7.3.0-96.fc45, GNOME Wayland session (`DISPLAY=:0` via Xwayland),
Rust 1.101.0 pinned by `rust-toolchain.toml`, GPUI 0.3.0 (crates.io),
edition 2024 workspace (`gosh-core`, `gosh-services`, `gosh-app`).
Local builds require the pre-provisioned zig-cc shim and sysroot
described in `docs/GPUI.md` (no system `cc` on this host).

## What the application is

Gosh GitHub Backup Manager 2.1.0 (AGPL-3.0): connects to GitHub
(PAT or OAuth device flow), lists/filters/searches repositories,
backs them up by shelling out to system `git` (clone/update,
optional mirror + ZIP), verifies backups (`git fsck`), restores
them, and records history in a single cross-version JSON profile
shared with the earlier Godot (`desktop/`) and iced
(`legacy/iced/`) implementations. Architecture boundaries are
documented in `docs/migration/architecture.md` and were confirmed
accurate by full source reads during this audit.

## Baseline gates (measured this session, `9c95ced`)

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo check --workspace --all-targets` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | **85 passed** (app 8, core 44, services 21 + e2e 8 + emissions 4) |
| `cargo doc --workspace --no-deps` | pass |
| `cargo test --workspace --release` | **7 interaction tests fail** (pre-existing: GPUI records debug-selector bounds only with debug assertions; verified identical on `9c95ced` in a clean worktree) |
| Release binary | 32,745,360 bytes, sha256 `bdcab54f83ad20d6…` |
| Unsafe code | none in first-party crates (`unsafe_code = "forbid"`) |
| Production `unwrap`/`expect`/`panic!` | none outside `#[cfg(test)]` (full grep) |

## Baseline idle performance

Measured with `scripts/memory-bench/memory_bench.py` on the exact
pre-audit binary (3 fresh-profile runs, real Wayland session; raw
run kept out of tree):

| t (s) | RSS med MiB | PSS med MiB | Private med MiB | VmHWM med MiB | Threads | Idle CPU % |
| --- | --- | --- | --- | --- | --- | --- |
| 2 | 124.4 | 84.7 | 74.8 | 173.3 | 29 | – |
| 5 | 124.5 | 83.3 | 74.8 | 166.4 | 29 | 0.0 |
| 10 | 124.5 | 85.5 | 74.8 | 166.4 | 29 | 0.0 |

Repeat batch (10 s only): RSS 125.8, PSS 86.8, Private 76.1 —
i.e. ±1–2 MiB run-batch jitter. Established framework context:
`docs/performance/MEMORY-BASELINE.md` (GPUI minimal-window floor,
budget tables). The app starts, renders the Connect screen,
idles at 0.0 % CPU with no repaint loop, and exits cleanly on
SIGTERM.

## Known state going in

`docs/migration/final-acceptance-report.md` already holds an
honest INCOMPLETE verdict (Windows/macOS runtime, debounce, drag
selection, exported-binary hardening proof outstanding).
`docs/migration/known-limitations.md` was confirmed item by item
during this audit. The mission therefore started from a compiling,
tested, well-documented codebase; the audit's job was depth —
reachability of latent defects — not rescue.
