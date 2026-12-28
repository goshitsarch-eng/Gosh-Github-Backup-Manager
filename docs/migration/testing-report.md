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
| `cargo test --workspace` | Pass. **Superseding count (2026-12-27 final fix pass): 80 tests executed and passing on the host** (43 gosh-core, 21 gosh-services unit, 8 e2e, 8 gosh-app GPUI interaction). This supersedes the earlier close-out note: the host had no Rust toolchain then, so those 6 tests were source-inspected only; a pinned 1.101.0 toolchain was installed for the final pass and the whole suite — including every close-out test — now runs green locally. CI should still re-run before merge as a matter of policy. |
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
- Driven interaction is covered by seven GPUI test-harness tests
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

Implemented: keyboard operability of the custom controls — focus
handles and tab stops on buttons, checkboxes (table **and** grid
views, the latter added in the final fix pass), repo names,
dropdown options (Enter/Space, plus ArrowUp/ArrowDown between
options) and text inputs; a visible focus ring; Tab trapped
inside the confirm dialog; failures distinguished by a danger
colour as well as text. Not implemented: arrow-key navigation
within the repo lists (Tab walks every row), a focus trap or
focus move for the repository detail drawer, and click-outside
dismissal for dropdowns. GPUI 0.3 exposes AccessKit on Linux;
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

## Close-out additions (2026-12-27)

- **Driven-GUI fixture:** `tests/gui_fixture.py <origins_dir> [port]`
  serves 3 repos whose `clone_url` points at local git origins under
  `<origins_dir>/demo-repo-0..2` (auth: the shared fixture token).
  Run it, create the three origin repos, then launch the app with
  `GOSH_GITHUB_API_ROOT=http://127.0.0.1:<port>` and
  `GOSH_GITHUB_DEVICE_ROOT=http://127.0.0.1:<port>` to drive a real
  backup through the GUI with no network or GitHub account. Verified
  2026-12-27: fixture serves all 3 repos with local clone_urls.
  Endpoint overrides are now restricted to `https://` or loopback
  `http://` (`root_allowed` in `crates/gosh-services/src/http.rs`).
- **X11 native-input evidence:** `docs/migration/evidence/x11-*.png`
  (user-provided, preserved untracked) shows token typing, repo
  selection, a live backup with ZIP archiving progress and
  Pause/Stop, verify results (3 of 3 healthy), history, and window
  sizes. Pixel-inspected in close-out: `x11-backup-running.png` and
  `x11-size-below-min.png` confirm the flows; the below-minimum shot
  also shows the window below 800x600 with the Details column
  clipped, so minimum-size enforcement under that X11 WM is NOT
  proven. The two close-during-backup frames are solid black and do
  not prove the Stop-and-quit dialog.
- **Security close-out (compiled and executed in the final fix
  pass — see below):** git
  transports pinned (`protocol.allow=never`, https+file allowed;
  verified against system git 2.98: local clone OK, `ext::` refused),
  clone-URL allowlist in `backup_one`, redacted `Debug` for OAuth
  credentials, token input cleared after successful login, prior
  `<owner>-backup-*.zip` files no longer nest into new archives, and
  update/verify now share `normalize_remote` comparison.
- **Packaging:** a tarball built from the existing release binary
  (32,780,992 bytes) plus the `.desktop` file was extracted and the
  packaged binary launched on this host (still running at the 4 s
  bound). Install/upgrade/uninstall and deb/rpm/flatpak builds were
  not exercised (no toolchain/package builders on this host).
- **Performance re-measure (prebuilt release binary, this host):**
  3 bounded launches, max RSS 163-168 MB; binary 31 MiB. See
  `performance-report.md`.

## Final fix pass (2026-12-27)

A pinned Rust 1.101.0 toolchain (rustup, minimal profile +
rustfmt/clippy) was installed on the host for this pass; with no
system C compiler available, Zig 0.14.1 `zig cc` served as the
linker/C compiler and the GPUI system `-devel` headers were
supplied from distribution RPMs extracted into a user-local
sysroot (no system packages installed). Observed gate results on
the final tree:

```
cargo fmt --check                                    # clean
cargo clippy --workspace --all-targets -- -D warnings # clean
cargo test --workspace
  gosh-app      8 passed   gosh-core     43 passed
  gosh-services 21 passed  e2e            8 passed   (80 total)
cargo build --release  # target/release/gosh-github-backup-manager, 32,829,200 B
```

The pre-existing tree (including all close-out changes) passed
73/73 before any fix-pass edit, which closes the critical
"uncompiled on this host" gate from the independent reviews.
Seven tests were added in this pass: `Profile` Debug redaction,
IPv6-loopback endpoint override, cancellable git runner,
hooks/fsmonitor pinning, verify-remote userinfo redaction,
nested `*-backup-*.zip` archiving, and a GPUI test proving all
seven text inputs render with unique element ids and that a
reversed IME range is clamped rather than panicking. One
regression was caught by the existing GPUI tests and reverted
during the pass: a click-outside handler on dropdowns also fired
for clicks on the overflowing menu itself, closing it before a
pick could register — dropdowns still close on Escape, toggle,
or pick only. Fixes are enumerated in
`feature-parity-matrix.md` ("Final fix pass"). No new native GUI
pass was run in this pass, so the blockers in
`known-limitations.md` stand.
