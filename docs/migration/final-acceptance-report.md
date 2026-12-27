# Final Acceptance Report — Rust + GPUI Migration

Date: 2026-12-27 · Migration branch: `rust-gpui-migration` · Baseline tag:
`pre-gpui-migration-baseline` (`cd79d8a`)

> **Repository-status update (2026-12-27):** the user subsequently
> directed that the migration and the post-migration feature work be
> merged into `main` (merge `71993e4`) and then authorized pushing it.
> `main` is now published on the origin remote and the GitHub Actions
> CI matrix is green (run `52170701894`: Linux x86-64/arm64, Windows
> x86-64 MSVC build+test, Windows ARM64 cross-check, macOS Apple
> Silicon build+test + Intel check, cargo audit + deny). Nothing has
> been signed or released. The merge and green CI close the
> compilation/test blocker only; the runtime and packaging blockers
> below remain, so the verdict is still INCOMPLETE.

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
- CI has now run on the pushed `main` and is green (run
  `52170701894`): fmt/clippy/test/release on Linux x86-64 and
  arm64, MSVC build+test on Windows x86-64, Windows ARM64
  cross-check, macOS Apple Silicon build+test with Intel
  cross-check, and cargo audit + cargo deny. The first run
  (`52168734486`) exposed two harness issues — a missing
  `checks: write` permission for the audit action and Git for
  Windows CRLF conversion in one e2e fixture — both fixed in
  `a962b69`; no application defects were found by CI.

## Platform compatibility

Linux arm64: runtime-verified (software rendering). Compilation
and the automated test suites are now additionally verified
natively in CI for Linux x86-64, Windows x86-64 (MSVC) and macOS
Apple Silicon, with cross-checks for Windows ARM64 and macOS
Intel; GUI runtime on those platforms is still unverified (CI
runners are headless and the interaction tests use GPUI's test
platform). Packaged install/upgrade/uninstall: not attempted.
Details in `platform-compatibility.md`.

## Repository status

- Migration acceptance snapshot: commit `133a785` on
  `rust-gpui-migration`, plus follow-up verification commits.
- Current integration point: `main` (merge `71993e4` plus
  follow-ups), pushed to `origin/main` with the user's
  authorization.
- Outstanding changes: none intended (`git status` clean).
- CI status: green (run `52170701894`, all six jobs plus the
  security-audit check). Artifacts: CI-built Linux tarballs and
  Windows portable ZIP (unlaunched), plus the local release binary.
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
- Distribution: CI now builds the Linux tarballs and Windows
  portable ZIP, but no packaged artifact has been installed or
  launched on its platform ✗.
- Future migration: ✓.

## Final verdict

**INCOMPLETE** — the application is fully implemented, passes
every locally runnable gate, and the CI matrix is now green on
the pushed `main` (Windows/macOS/Linux compilation + automated
tests). Release-blocking verification remains: (1) a driven GUI
pass on a real desktop (folder picker, close-during-backup, a
real GitHub account and a real backup; in-process clicks,
typing, navigation and dialogs are covered by GPUI interaction
tests), (2) packaged install/upgrade/uninstall checks per
platform, and (3) hardware GPU/DPI spot checks. Until then the
Rust build must not replace the Godot build for users. The
merge into `main` and its publication, made at the user's
explicit direction, do not satisfy or waive these release
blockers.
