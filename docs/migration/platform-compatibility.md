> **A record of December 2026.** It describes the interface that was replaced
> by GoshUI-GPUI. For what is true now, see [Modernization report](../MODERNIZATION-REPORT.md#platforms).

# Platform Compatibility

Status key: **Not attempted** · **Compilation verified** ·
**Runtime verified** · **Packaged verified** · **Full acceptance**.
Claims below distinguish what was actually executed during this
migration (2026-12-27) from what CI is configured to check.

The cross-checks were rerun after the post-migration features were
merged locally into `main`: the full workspace passes
`cargo check --target x86_64-pc-windows-gnu`; `gosh-core` and
`gosh-services` pass for `x86_64-unknown-linux-gnu` using Clang as
the cross C compiler; and `gosh-core` passes for both
`aarch64-apple-darwin` and `x86_64-apple-darwin`. These reruns
maintain the compilation-only claims below; they are not Windows
MSVC, macOS full-application, runtime, or packaging evidence.

The packaged artifacts from the green CI run (`52173250992`) were
also inspected structurally: the Windows portable ZIP contains a
PE x86-64 `gosh-github-backup-manager.exe` plus README/LICENSE;
the macOS artifact is a universal (fat Mach-O, 2 architectures)
`.app` with the expected bundle identifier, icon and minimum-OS
metadata; the Linux x86-64 tarball contains an x86-64 ELF binary
plus README/LICENSE. None of these three artifacts has been
installed or launched on its target platform yet.

## Matrix

| Platform | Status | Evidence |
|---|---|---|
| Linux arm64 | Runtime verified (software rendering); CI tarball launch-verified only (no install/upgrade/uninstall test) | Built and run in the Fedora 45 container on the aarch64 host; headless-sway screenshots of every page (`evidence/gpui-*.png`); 67 tests pass. The actual CI-built tarball (`GoshGitHubBackupManager-2.1.0-linux-arm64.tar.gz`, run `52172446094`) was downloaded, extracted outside the build tree, and its binary launches, auto-logs in against the loopback fixture and renders the dashboard (`docs/evidence/packaged-linux-arm64-dashboard.png`). Rendering used llvmpipe, not a physical GPU; deb/rpm/flatpak builds still untested. |
| Linux x86-64 | Compilation verified (native CI build+test) | Cross-check of `gosh-core` + `gosh-services` locally, plus CI job `lint-test-linux (x86_64)` green on `main` (fmt, clippy, full test suite, release build, tarball artifact; run `52170701894`). GUI runtime on x86-64 unverified. |
| Windows x86-64 | Compilation verified (MSVC CI build+test) | Full workspace incl. GPUI app passes `cargo check --target x86_64-pc-windows-gnu` locally, and the MSVC CI job on `main` is green (clippy, full test suite, portable ZIP artifact; run `52170701894`). The ZIP has not been launched on Windows; runtime unverified. |
| Windows ARM64 | Compilation verified (CI cross-check) | `cargo check --target aarch64-pc-windows-msvc` green in CI on `main` (run `52170701894`); runtime needs ARM64 hardware. |
| macOS Apple Silicon | Compilation verified (CI build+test) | `gosh-core` cross-checks locally; the macOS CI job on `main` builds the full app and runs the test suite green (run `52170701894`). The `.app` bundle was not launched; runtime and signing unverified. |
| macOS Intel | Compilation verified (CI cross-check) | `gosh-core` compiles for `x86_64-apple-darwin` locally; CI cross-checks the workspace for Intel from the arm64 runner, green on `main` (run `52170701894`); universal bundling via `lipo`. Not runtime-verified. |

No platform beyond Linux arm64 may be described as supported until
its CI job has passed and the packaged artifact has been launched
on that platform.

## Platform integration notes

### Linux

- Wayland and X11 backends both compiled in (`gpui_platform`
  features `wayland`, `x11`). Runtime verified on Wayland (sway);
  X11 exercised via user captures (`evidence/x11-*.png`, see
  testing-report.md) with below-minimum-size and close-dialog
  behavior still unproven.
- Folder picking uses GPUI's portal/dialog integration; URLs use
  GPUI's `open_url`, and opening a backup folder uses GPUI's
  `open_with_system`.
- Notifications on backup completion are best-effort via
  `notify-send` when available (F57); absence is not an error.
- Runtime dependencies for the tarball/deb/rpm: `git`, fontconfig,
  wayland, libxkbcommon, libxcb, Vulkan or EGL/GLES drivers
  (Mesa). Flatpak manifest keeps the previous permissions and
  bundles `git` as before.

### Windows

- Native window, DPI handling and dialogs are GPUI's; the `.exe`
  embeds `assets/icon.ico` and version resources via
  `crates/gosh-app/build.rs` (compile failure there only warns).
- Profile permissions rely on the user profile ACL (no `0600`
  equivalent is set explicitly), matching the Godot build.
- Notifications: no toast integration yet (best-effort no-op);
  see known-limitations.

### macOS

- `scripts/bundle-macos.sh` assembles the `.app` (bundle ID
  `com.goshitsarch-eng.gosh-github-backup-manager`, existing
  `assets/icon.icns`, `LSMinimumSystemVersion 10.15`, Retina
  capable). Codesigning runs only when `SIGN_ID` is provided;
  notarization is release-automation work requiring credentials
  and was not performed.
- The original Godot bundle script is preserved as
  `scripts/bundle-macos-godot.sh`.

## Window/DPI verification performed

- 1400×950 (all pages) and 820×620 (Repositories) screenshots in
  headless sway; layout wraps filter rows and keeps the table
  usable at the small size. Minimum window size 800×600 is set in
  `WindowOptions`.
- Not verified: 1024×768 through 3840×2160, 125–200 % scaling,
  multi-monitor, maximize/restore on a real window manager. These
  need a physical desktop session (see testing-report).
