# Testing Report

All results below were produced in this session (2026-12-27) in the
Fedora 45 Podman container on the aarch64 host, unless marked as
configuration-only.

## Quality gates (Rust workspace)

| Gate | Result |
|---|---|
| `cargo fmt --all -- --check` | Pass |
| `cargo check --workspace --all-targets` | Pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | Pass (no warnings) |
| `cargo test --workspace` | Pass — 54 tests (32 gosh-core, 12 gosh-services unit, 7 e2e, 3 gosh-app interaction; 0 failures) |
| `cargo build --workspace --release` | Pass (31 MiB binary) |
| `cargo deny check licenses bans sources` | Pass |
| `cargo audit` | No unignored vulnerabilities; 1 documented ignore (RUSTSEC-2026-0724, zbus 5 pinned by GPUI 0.3.0), 5 unmaintained-crate warnings, all transitive |

## Original-application baseline

- The repository's own Godot suite was executed against the
  unmodified original with a downloaded Godot 4.7.2 binary:
  `python3 tests/migration.py` → `Checks executed: 32`,
  `Migration checks complete. Failures: 0`.
- This is the same suite whose scenarios were ported to
  `crates/gosh-services/tests/migration_e2e.rs` (401 handling,
  101-repo pagination, OAuth pending→token, full clone + ZIP
  excludes/content, update, mirror + update, partial failure,
  cancellation, occupied-folder preservation, history persistence).

## GUI verification

- Headless sway (software rendering), isolated profile, loopback
  GitHub fixture with 101 repositories (the repo's own
  `tests/github_fixture.py`, reached via the documented
  `GOSH_GITHUB_*_ROOT` override).
- Screenshots inspected pixel-by-pixel: Connect (light), Dashboard,
  Repositories, Backup Options + Progress, Settings, About (dark),
  Repositories at 820×620. Stored in `docs/migration/evidence/`.
- Two defects were found this way and fixed: virtualized rows not
  stretching to the header's column layout, and keyboard focus
  remaining on the unmounted token field after login.
- Pages other than Dashboard were captured via a temporary
  start-page env hook that was removed before committing (verified
  absent by search), because synthetic pointer/keyboard devices
  (wlrctl/wtype) do not attach to the headless sway seat.
- Driven interaction is covered by three GPUI test-harness tests
  (`crates/gosh-app/src/app.rs::interaction_tests`, TestAppContext
  simulated clicks/typing through real GPUI event dispatch):
  auth-tab switching + token typing; sidebar navigation, row
  checkbox selection, Select filtered/Clear, Configure backup;
  Disconnect dialog cancel + confirm. This exercises hit-testing,
  listeners and state transitions on GPUI's test platform — not
  native OS input, portals (folder picker), or browser opening,
  which still need a real-desktop pass before release (one is in
  the user's hands with a loopback fake GitHub).

## Accessibility

Implemented: full keyboard operability of custom controls (focus
handles, Enter/Space activation, arrow-key dropdowns/steppers,
Tab order, visible focus ring), labelled inputs, contrast taken
from the original palette. GPUI 0.3 exposes AccessKit on Linux;
screen-reader output was not verified in this environment. No
accessibility compliance is claimed.

## Not covered / configuration only

- CI (`.github/workflows/ci.yml`) has since run on the pushed
  `main` and is green (run `52170701894`): Windows/macOS/
  Linux-x86-64 compilation and automated tests are verified;
  native GUI runtime on those platforms remains unverified
  (headless runners). Two first-run harness failures (audit
  check-run permission, Windows CRLF in one fixture) were fixed
  in `a962b69`.
- Packaged-artifact install/upgrade/uninstall tests were not run
  (the Linux binary was run from the build tree; deb/rpm/flatpak
  definitions were updated but the packages were not built).
- Long-session soak, 1k+-repository accounts, real GitHub
  (non-fixture) accounts, real GPU/DPI/multi-monitor behavior.
- Repeated launch/shutdown cycles were exercised informally
  (every screenshot run relaunches cleanly); no automated cycle
  test exists.
