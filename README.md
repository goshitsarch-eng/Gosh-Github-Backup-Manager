# Gosh GitHub Backup Manager

A native desktop app for backing up your GitHub repositories. Built with Rust and [GPUI](https://github.com/zed-industries/zed) (Zed's GPU-accelerated UI framework) for macOS, Windows, and Linux (runtime-verified on Linux; Windows/macOS are built and tested in CI — see the note below).

> The Rust/GPUI implementation lives in `crates/` and is the primary build (see `docs/migration/`). The previous Godot 4.7.2 app remains in `desktop/` and the earlier iced prototype in `legacy/iced/`; all three share the same profile file, so you can switch between them without losing settings or history. Migration validation status: Linux runtime-verified; Windows/macOS builds are CI-configured but not yet verified — see `docs/migration/platform-compatibility.md`.

Connect with your GitHub account, pick the repos you care about, and back them up locally with a couple of clicks. You can clone everything, mirror repos, archive them as zips, and keep a history of what you've backed up.

## Screenshots

The current GPUI app (Dashboard, captured on Linux):

![Dashboard (GPUI)](screenshots/gpui-main.png)

The remaining screens below are from the previous Godot implementation, which shares the same workflows and layout; they will be replaced as GPUI captures are taken.

![Connect to GitHub](screenshots/img1.png)
![Dashboard](screenshots/img2.png)
![Repository selection](screenshots/img3.png)
![Backup options](screenshots/img4.png)
![Settings](screenshots/img5.png)

## What it does

Connect via a Personal Access Token or GitHub's OAuth Device Flow. Once linked, you get a dashboard showing your repos, stars, and recent backup activity.

From the repository browser you can filter by language, visibility, or owner, then select which repos to back up. The backup screen lets you choose between a full clone or a mirror, set how many repos to clone in parallel, and optionally create a compressed zip archive when it's done. Progress is tracked in real-time with per-repo status.

Settings are persisted between sessions — including your theme preference (dark, light, or system).

For a full walkthrough, see the [User Manual](https://docs.goshapps.com/7/gosh-github-backup-manager).

## Installation

### From source (Rust)

You need Rust (the exact toolchain, 1.101.0, is pinned in `rust-toolchain.toml` and installed automatically by rustup) and Git 2.31 or later on PATH — the app uses the system Git for cloning and updating repositories.

```bash
git clone https://github.com/goshitsarch-eng/Gosh-Github-Backup-Manager.git
cd Gosh-Github-Backup-Manager
cargo run --release -p gosh-app
```

Linux build dependencies (Fedora names; Debian/Ubuntu equivalents are in `packaging/deb/control`): `fontconfig-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel vulkan-loader mesa-libEGL-devel pkgconf gcc gcc-c++ perl`.

Linux runtime notes: folder pickers use the XDG desktop portal (`xdg-desktop-portal`), completion notifications use `notify-send` when available, and the GPU path needs Wayland or X11 with Vulkan/EGL (GPUI falls back where possible).

Release packaging:

```bash
./scripts/export.sh                    # Linux/Windows binary -> target/release/
./scripts/bundle-macos.sh universal    # macOS .app (Apple Silicon + Intel)
pwsh ./scripts/package-windows.ps1     # Windows portable ZIP
./packaging/build-all.sh               # Linux binary + Flatpak
```

Run the test suites with `cargo test --workspace` (Rust port of the behavioral suite, fixture-based) and `python -B tests/migration.py` (original Godot suite; needs Godot 4.7.2 on PATH). Both use temporary repositories and isolated profiles.

The Godot version can still be run/exported from `desktop/` with `godot --path desktop` and `./scripts/export-godot.sh` (see git history/README at tag `pre-gpui-migration-baseline` for details).

### Pre-built binaries

Check the [Releases](https://github.com/goshitsarch-eng/Gosh-Github-Backup-Manager/releases) page for downloads. Also available on the [AUR](https://aur.archlinux.org/packages/gosh-github-backup-manager-bin) for Arch Linux users.

## GitHub token scopes

The app needs a token with `repo`, `read:user`, and `read:org` scopes. You can create one at [github.com/settings/tokens/new](https://github.com/settings/tokens/new) — or just use the OAuth sign-in flow and skip the token entirely.

## Data storage

Your token, settings, and backup history are stored in a single JSON file:

| Platform | Path |
|----------|------|
| macOS | `~/Library/Application Support/gosh-github-backup-manager/` |
| Linux | `~/.local/share/gosh-github-backup-manager/` |
| Windows | `%APPDATA%\gosh-github-backup-manager\` |

On Unix systems the file permissions are set to `0600` (owner-only).

## Known limitations

- **Token storage** is plain text JSON, not a system keychain (kept for profile compatibility)
- **Scheduled backups** run while the app is open: when the configured interval elapses, every repository is backed up to your default folder with your default backup options (there is no background daemon)
- If a repo already exists at the destination, the app fetches updates rather than re-cloning
- Migration-specific limitations: see `docs/migration/known-limitations.md`

## License

AGPL-3.0-only

---

*This project is independent and not affiliated with GitHub, Inc.*
