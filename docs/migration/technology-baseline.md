# Technology baseline

Researched 2026-12-27 from upstream sources (rust-lang release notes via
web, crates.io API, gpui.rs docs, github.com/zed-industries/gpui).

## Rust

| Item | Selected | Evidence |
|---|---|---|
| Toolchain | **Rust 1.101.0** (stable, released 2026-12-24), pinned in `rust-toolchain.toml` with `rustfmt` + `clippy` | Latest stable as of 2026-12-27 |
| Edition | **2024** (`edition = "2024"` in all crates) | Default since Rust 1.85 |
| Nightly | Not used. GPUI desktop needs stable only (nightly is only for multithreaded web builds, out of scope) | gpui.rs |
| Targets | `x86_64`/`aarch64` × `unknown-linux-gnu`, `pc-windows-msvc`, `apple-darwin` | CI matrix verifies what it claims; see platform-compatibility.md |
| Quality gates | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` | CI |

## GPUI

| Item | Selected | Notes |
|---|---|---|
| Version | **gpui 0.3.0 + gpui_platform 0.3.0** (crates.io, published 2026-12-09) | First release from the standalone `zed-industries/gpui` repo (Apache-2.0). Pre-1.0: breaking changes possible; both crates are upgraded together. Exact versions are locked in `Cargo.lock`. No git dependency needed. |
| Features | `gpui_platform/font-kit` (macOS text), `gpui_platform/wayland`, `gpui_platform/x11` | Per the official install command. On Linux each display feature also brings the renderer + text system. |
| App entry | `gpui_platform::application().with_quit_mode(QuitMode::LastWindowClosed).run(...)` | Quick-start at gpui.rs/docs. |
| Rendering | Metal (macOS), DirectX 11 (Windows), Blade via `wgpu`-class Linux backends requiring Vulkan or OpenGL driver | Linux runtime needs a working GPU driver; software Vulkan (lavapipe) works for CI smoke tests. |
| Dependency patches | The `calloop` and `khronos-egl` `[patch.crates-io]` entries recommended for Linux in the GPUI README are included in the workspace root `Cargo.toml`, pinned to exact revs | `windows-capture`/`wasm_thread` patches are omitted: we don't use screen capture or the web target. |
| MSRV | GPUI guarantees no MSRV and tracks latest stable | Matches our toolchain pin. |

### GPUI capability findings relevant to this app

- **Widgets**: GPUI ships no widget library. We implement the small set
  this app needs (text input with selection/IME/clipboard, checkbox,
  dropdown, number stepper, tabs, progress bar, scrollable virtualized
  table, confirm dialog) following the official examples
  (`crates/gpui/examples` in the selected crate source, in particular
  the text-input and uniform-list examples). No third-party component
  framework is adopted, which also keeps the future GoshUI swap small.
- **Native dialogs**: folder picking via the platform path prompt
  (`prompt_for_paths`); on Linux this needs `xdg-desktop-portal` with a
  file-chooser backend at runtime (documented in the README).
- **Clipboard**: `write_to_clipboard` (used for the device code).
- **Async**: GPUI's executor for UI-side tasks; blocking service work
  (HTTP, git, zip) runs on dedicated OS threads and reports through
  bounded channels. No tokio.
- **Accessibility**: GPUI exposes AccessKit integration; coverage is
  partial upstream. We set accessible names/roles where the API allows
  and document the limits in known-limitations.md. No compliance claim.
- **Window close**: the app intercepts close while a backup runs
  (confirm → cancel → quit when finished), matching the original.
- **Drag-and-drop / native menus**: not used by the original app, so
  their maturity does not block parity. The original has no menubar on
  any platform.

## Other dependencies (audited, versions at selection time)

All are mature, actively maintained, and permissively licensed
(MIT/Apache-2.0 family; the app itself stays AGPL-3.0). Exact resolved
versions live in `Cargo.lock`; licenses are checked in CI.

| Crate | Why | Replaces |
|---|---|---|
| `serde`, `serde_json` | GitHub API + profile JSON (format must stay byte-compatible) | same as iced build |
| `ureq` (rustls) | Synchronous HTTPS for the GitHub/OAuth endpoints on worker threads. No async runtime, small tree, pure-Rust TLS (no OpenSSL) | reqwest + tokio |
| `zip` | ZIP archive creation (deflate) | same as iced build |
| `time` | RFC 3339 parsing/formatting for dates and the 30-day rule | chrono |
| `dirs` | Per-platform data directory, identical roots to Godot `user://` | same as iced build |
| `open` | Open URLs and reveal backup folders with the OS handler | same as iced build |
| `async-channel` | Bounded progress channel from worker threads to the UI (already in GPUI's tree) | tokio mpsc |
| `log`, `env_logger` | Diagnostics; tokens are never logged | same as iced build |

Deliberately **not** used: tokio (no async service code remains),
git2/libgit2 (system `git` CLI matches the active app and its docs),
rfd (GPUI provides native path prompts), uuid (history IDs are
epoch-millis strings, as before), gpui-component or any second UI
framework, and anything from GoshUI (Phase 2, explicitly out of scope).

Implemented in-tree instead of adding dependencies: base64 encoding
(git auth header), wildcard matching for ZIP exclude patterns
(Godot `String.match` semantics), human-readable sizes. Each has unit
tests.

## Runtime requirements (unchanged in kind)

- `git` 2.31+ on PATH (application requirement, as before).
- Linux: Vulkan or OpenGL driver; `xdg-desktop-portal` file chooser for
  native folder dialogs; `notify-send` only if notifications enabled.
- Build-time system packages per OS are listed in the README
  (from gpui.rs platform pages).
