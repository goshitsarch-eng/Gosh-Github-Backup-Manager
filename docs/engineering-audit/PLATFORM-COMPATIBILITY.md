# Platform compatibility

Authoritative per-platform evidence remains
`docs/migration/platform-compatibility.md` (two overstated lines
corrected by this audit). Summary, honestly separated:

| Platform | Compiled | Runtime-tested | Evidence |
| --- | --- | --- | --- |
| Linux arm64 | Yes (local + CI) | **Yes** | This session: real Wayland launches, harness tests, fixture e2e with real git; prior: every-page captures, X11 user captures |
| Linux x86-64 | Yes (CI) | No | CI `lint-test-linux (x86_64)`: fmt/clippy/tests/release build |
| Windows x86-64 | Yes (CI MSVC) | No | CI build+test + portable ZIP artifact; never launched |
| Windows ARM64 | Check only (CI cross) | No | `cargo check` job; no hardware |
| macOS Apple Silicon | Yes (CI) | No | CI build+test + universal bundle; unsigned/unnotarized, never launched |
| macOS Intel | Check only (CI cross) | No | `cargo check` from arm64 runner + lipo |

Local cross-checks for other targets were not attempted this
session (host has only the aarch64 std + sysroot); CI is the
compile authority for them and its status after push is recorded
in FINAL-REPORT.

## Audit-introduced platform deltas

- **Keyboard/accessibility**: GPUI-level, identical on all
  platforms. AccessKit adapters differ per OS (AT-SPI/UIA/NS);
  annotations are in place, behavior unverified with a reader.
- **Process-group kill**: Unix-only (`process_group(0)` +
  `kill -TERM -pgid`). Windows retains direct-child kill — a
  stalled grandchild can still delay cancellation there.
- **`core.hooksPath=/dev/null`** (pre-existing): on Windows this
  resolves to a nonexistent `\dev\null` directory, which also
  yields "no hooks" — inert either way; no Windows runtime proof.
- **`getrandom`**: gives Windows/macOS real OS CSPRNG temp names
  (previously predictable fallback off-Unix).
- **Windows resources**: embedding now keys on
  `CARGO_CFG_TARGET_OS`; `winresource` is an unconditional
  build-dependency so cross-builds compile (embedding itself
  still needs a Windows resource compiler; failure is a cargo
  warning, native CI unaffected).
- Packaging: deb/rpm metadata corrected but **packages remain
  unbuilt** (clean-chroot needs vendored sources + pinned
  toolchain story); Flatpak manifest made self-consistent
  (single app ID, icons) but unbuilt; tarball/ZIP/.app remain
  CI artifacts, launch-verified only for the Linux arm64 tarball.
