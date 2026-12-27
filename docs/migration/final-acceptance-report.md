# Final Acceptance Report — Rust + GPUI Migration

Date: 2026-12-27 · Migration branch: `rust-gpui-migration` · Baseline tag:
`pre-gpui-migration-baseline` (`cd79d8a`)

> **Repository-status update (2026-12-27):** the user subsequently
> directed that the migration and the post-migration feature work be
> merged locally into `main` (merge `71993e4`). Local `main` is ahead
> of `origin/main` and has not been pushed, signed or released. That
> merge was a repository-management decision, not acceptance evidence;
> the verdict and blockers in this report remain unchanged.

## Executive summary

Gosh GitHub Backup Manager was reimplemented from Godot 4.7.2 /
GDScript (with the earlier Rust/iced 2.1.0 build as a secondary
reference) in Rust 1.101.0 (edition 2024) with GPUI 0.3.0
(crates.io; `gpui` + `gpui_platform`, Wayland/X11/font-kit
features; two exact-revision Git patches mirroring GPUI's own
manifest). The workspace is `gosh-core` (domain, zero GPUI),
`gosh-services` (GitHub/git/ZIP/backup engine, zero GPUI) and
`gosh-app` (all GPUI code). The Godot original remains in
`desktop/`, the iced build in `legacy/iced/`, and all three share
one profile format. At the time this report was first written,
nothing had been pushed, merged, signed or released; see the
repository-status update above for the subsequent local merge.

## Feature parity

| | Count |
|---|---|
| Features inventoried (F01–F67) | 67 |
| Implemented (incl. below) | 67 |
| Tested (automated) | 32 |
| Verified (observed end-to-end) | 12 |
| Implemented, interaction unverified | 23 |
| Not started / Blocked | 0 |

Implementation coverage is 67/67; verification coverage is not
complete (see below). Statuses and evidence per feature live in
`feature-parity-matrix.md`. An independent review agent re-ran
the suites and challenged the claims; it found no critical/high
regressions, two medium durability bugs (both fixed), and
several small drifts (fixed or documented in
`known-limitations.md`).

## Performance comparison

Full methodology in `performance-report.md`. Environment: Apple
M5 host, Fedora container, headless sway + Mesa llvmpipe
(software rendering); the original was measured via the Godot
editor binary, not an exported build — treat its figures as an
upper bound, not shipped-original numbers.

| Metric | Original | Rust + GPUI | Change |
|---|---|---|---|
| Cold startup to first frame | 0.64–0.65 s | 0.62 s (0.33 s 2nd run) | comparable |
| Warm startup | unavailable | 0.33 s | — |
| Idle RAM (RSS) | ~316 MiB | ~198 MiB | lower here |
| Active/peak RAM | unavailable | unavailable | — |
| Idle CPU | ~250–287 % (editor loop, vblank-free harness) | 0.0 % | harness artifact; do not quote against the shipped original |
| Active CPU / GPU | unavailable | unavailable | — |
| Installed size | unavailable (no export templates) | 31 MiB | — |
| Representative workload | Godot suite 32/32 checks | Rust e2e 7/7 (~0.1 s) | not directly comparable |

## Testing summary

- `cargo fmt --check`, `cargo check --all-targets`, `cargo clippy
  -D warnings`, `cargo test --workspace` (54 tests), release
  build: all pass locally (container, Linux arm64). Post-migration
  feature work later increased the merged local suite to 67 tests;
  those additions do not add native-platform verification evidence.
- Original Godot suite executed pre-acceptance: 32 checks,
  0 failures; its scenarios are ported to the Rust e2e suite.
- GUI: every page screenshot-verified in headless sway against
  the repo's loopback fixture (101 repos), light + dark, plus
  820×620. Click/typing interaction is verified through GPUI's
  test platform (3 interaction tests: navigation, selection,
  dialogs, token entry); native input/portals on a real desktop
  remain to be confirmed — release blocker until done.
- `cargo-deny` passes; `cargo-audit` has one documented ignore
  (transitive zbus via GPUI 0.3.0).
- CI is configured for Linux x86-64/arm64, Windows, macOS and
  has **not run** (local `main` is unpushed; pushing has not been
  authorized).

## Platform compatibility

Linux arm64: runtime-verified (software rendering). Windows
x86-64: compilation-verified via GNU-target cross-check of the
full GPUI app (CI uses MSVC). Linux x86-64: non-GUI crates
cross-check clean. macOS: only the pure-Rust core cross-checks
from Linux (no macOS SDK locally). Windows ARM64 and packaged
install/upgrade/uninstall: not attempted. Details in
`platform-compatibility.md`.

## Repository status

- Migration acceptance snapshot: commit `133a785` on
  `rust-gpui-migration`, plus follow-up verification commits.
- Current integration point: local `main` at merge `71993e4`,
  ahead of `origin/main` and unpushed at this update.
- Outstanding changes: none intended (`git status` clean before
  this documentation reconciliation).
- CI status: never run. Artifacts: local release binary only.
- Docs: `docs/migration/` (13 files + evidence screenshots).

## GoshUI readiness

Tokens are centralized in `crates/gosh-app/src/theme.rs`;
controls are small builders in `components/mod.rs` plus the
`TextInput` entity; pages compose them without business logic.
`future-goshui-integration.md` lists the five replacement points
(tokens, controls, text input, tables, dialogs). No GoshUI
dependency exists, as required for Phase 1.

## Acceptance-criteria audit

- Functional: inventory ✓, implementation ✓, data/settings/
  formats ✓ (shared profile, tested), placeholders ✗ none —
  but per-feature *verification* is incomplete (23 features rest
  on code, rendering and GPUI test-platform interaction evidence, not native driven input). ✗
- Engineering: versions pinned ✓, architecture separated ✓,
  gates pass ✓, licenses/audit ✓.
- UX: rendering verified ✓; keyboard operation implemented but
  driven on GPUI's test platform, not yet on native input ✗; one screen size beyond default ✓;
  DPI/multi-monitor ✗.
- Performance: measured with stated caveats ✓ (hardware/GPU
  numbers outstanding).
- Distribution: builds/packages defined, **not executed** ✗.
- Future migration: ✓.

## Final verdict

**INCOMPLETE** — the application is fully implemented and passes
every locally runnable gate, but release-blocking verification
remains: (1) obtain authorization, push `main`, and get the CI matrix green
(Windows/macOS/Linux-x86-64 compilation + tests), (2) a driven
GUI pass on a real desktop (folder picker, close-during-backup,
a real GitHub account and a real backup; in-process clicks,
typing, navigation and dialogs are now covered by GPUI
interaction tests), (3) packaged install/upgrade/uninstall checks
per platform, and (4) hardware GPU/DPI spot checks. Until then
the Rust build must not replace the Godot build for users. The
subsequent local merge into `main`, made at the user's explicit
direction, does not satisfy or waive these release blockers.
