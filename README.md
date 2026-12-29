# Gosh GitHub Backup Manager

Keep a copy of every GitHub repository you care about, on your own disk. A
native desktop application for Windows, Linux and macOS, written in Rust.

| Light | Dark |
| --- | --- |
| ![Overview in the light theme: 20 of 28 repositories are backed up](docs/screenshots/main-light.png) | ![Overview in the dark theme](docs/screenshots/main-dark.png) |

Every picture here shows the running application with invented data. How they
are made: [docs/screenshots](docs/screenshots/README.md).

## What it does

- **Connects to GitHub** with a personal access token or with a device code.
- **Finds repositories.** Search by words or by terms such as
  `lang:Rust is:private stars:>5 pushed:<30d`, filter, sort, and save a filter
  as a preset. A table for many repositories, tiles for a quick look.
- **Backs them up with git**, up to eight at the same time: as working copies
  that you can open, or as mirrors with every branch and tag. A repository
  that is there already is updated, not cloned again. Pause, cancel, and
  retry what failed. A ZIP archive of these repositories on top, if you want
  one.
- **Shows what a backup will do before it starts**: how many are new, how
  much there is to download, and how much space is free.
- **Verifies** that every copy is there, comes from the right repository and
  has no damage, and **restores** one into a folder of your choice.
- **Backs up on a schedule** while the application is open, daily, weekly or
  monthly.
- **Remembers** every backup, and writes the history to a CSV file.

| Light | Dark |
| --- | --- |
| ![The table of repositories, light](docs/screenshots/repositories-light.png) | ![The table of repositories, dark](docs/screenshots/repositories-dark.png) |
| ![Repositories as tiles, light](docs/screenshots/repositories-tiles-light.png) | ![Repositories as tiles, dark](docs/screenshots/repositories-tiles-dark.png) |
| ![Details of a repository, light](docs/screenshots/repository-details-light.png) | ![Details of a repository, dark](docs/screenshots/repository-details-dark.png) |
| ![Options of a backup, light](docs/screenshots/backup-light.png) | ![Options of a backup, dark](docs/screenshots/backup-dark.png) |
| ![A backup that is running, light](docs/screenshots/backup-progress-light.png) | ![A backup that is running, dark](docs/screenshots/backup-progress-dark.png) |

<details>
<summary>More pictures: history, verify, settings, connecting</summary>

| Light | Dark |
| --- | --- |
| ![History, light](docs/screenshots/history-light.png) | ![History, dark](docs/screenshots/history-dark.png) |
| ![Verify, light](docs/screenshots/verify-light.png) | ![Verify, dark](docs/screenshots/verify-dark.png) |
| ![Settings, light](docs/screenshots/settings-light.png) | ![Settings, dark](docs/screenshots/settings-dark.png) |
| ![Connecting to GitHub, light](docs/screenshots/connect-light.png) | ![Connecting to GitHub, dark](docs/screenshots/connect-dark.png) |

</details>

A walkthrough of the workflows is in the
[user manual](https://docs.goshapps.com/7/gosh-github-backup-manager). Its
pictures can show an older version.

## Install

Download a build from the
[releases](https://github.com/goshitsarch-eng/Gosh-Github-Backup-Manager/releases),
or on Arch Linux take the
[AUR package](https://aur.archlinux.org/packages/gosh-github-backup-manager-bin).
Released builds can be older than this page.

You also need **[Git](https://git-scm.com/downloads) 2.31 or later** on the
`PATH`. The application uses it for every clone and update.

| System | State of this version |
| --- | --- |
| Windows 11, x64 | Built, tested and run |
| Linux, x64 | Built, tested and run on Ubuntu 24.04 with X11. Wayland was not tried |
| Linux, ARM64 | Not built or run yet with the new interface |
| macOS, Apple silicon and Intel | Not built or run yet with the new interface |
| Windows, ARM64 | Not built or run yet with the new interface |

CI has jobs for all of them. What was tested where, and how, is in the
[modernization report](docs/MODERNIZATION-REPORT.md#platforms).

On Linux the application needs a Vulkan driver, Wayland or X11, and a desktop
portal such as `xdg-desktop-portal-gtk` for the folder dialogs. Notifications
use `notify-send`.

## Use

1. **Connect.** Create a token with the scopes `repo`, `read:user` and
   `read:org` ([this link](https://github.com/settings/tokens/new?scopes=repo,read:user,read:org)
   has them filled in), or choose *Device code* and type the code into GitHub.
2. **Select** repositories, for example with *Select all shown*.
3. **Choose a folder** and start. The first folder you choose becomes the
   default for later starts and for the schedule.

Everything works with the keyboard. On macOS, use Command in place of Ctrl.

| Keys | What they do |
| --- | --- |
| Ctrl+Shift+P | Search all commands |
| Ctrl+1 to Ctrl+5 | Overview, repositories, back up, history, verify |
| Ctrl+, | Settings |
| Ctrl+F | Find a repository |
| Space, Enter | In the table: select a row, open its details |
| Ctrl+Enter | Start the backup |
| Ctrl+R | Load the repositories again |
| Ctrl+B | Show or hide the names in the navigation |
| Ctrl+= Ctrl+- Ctrl+0 | Larger, smaller, usual size |
| F1 | User manual |

The terms of the search are in
[docs/filtering-and-views.md](docs/filtering-and-views.md), and presets, the
schedule, verifying and restoring in
[docs/backup-power-and-coverage.md](docs/backup-power-and-coverage.md).

## Settings and your data

*Settings › Appearance* follows the light or dark mode of the system, or keeps
one. Each mode has a Carbon theme of your choice (White and Gray 10, Gray 90
and Gray 100), and there are high contrast, three densities, a size from 75 to
300 %, and reduced motion. Changes apply at once.

Settings, presets, history **and the token** are in one JSON file, which is
unchanged from earlier versions of this application:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\gosh-github-backup-manager\` |
| macOS | `~/Library/Application Support/gosh-github-backup-manager/` |
| Linux | `~/.local/share/gosh-github-backup-manager/` |

The token is plain text in that file. On Linux and macOS only your user can
read it. The token goes to GitHub and nowhere else.

| Variable | Meaning |
| --- | --- |
| `GOSH_BACKUP_PROFILE_DIR` | Another folder for the profile, as an absolute path |
| `GOSH_GITHUB_API_ROOT`, `GOSH_GITHUB_DEVICE_ROOT` | Another GitHub, for example an Enterprise server. `https://`, or `http://` on this computer. It receives your token |
| `RUST_LOG` | How much the program writes to its error output, for example `info` |

Details: [docs/data-and-settings.md](docs/data-and-settings.md).

## Build

You need [rustup](https://rustup.rs), which installs the Rust version from
`rust-toolchain.toml` (1.101.0; the oldest that works is 1.100), Git, Python 3
for the packaging scripts, and **access to GoshUI-GPUI**.

### Access to GoshUI-GPUI

The interface uses [GoshUI-GPUI](https://github.com/goshitsarch-eng/GoshUI-GPUI)
1.0.1, which is a private repository. **Without access to it, this application
cannot be built from source.** Cargo fetches it with your own `git`, so this has
to work before you start:

```sh
git ls-remote https://github.com/goshitsarch-eng/GoshUI-GPUI refs/tags/v1.0.1
```

If it does not, sign in once with the [GitHub CLI](https://cli.github.com):
`gh auth login`, then `gh auth setup-git`.

### Build and run

```sh
git clone https://github.com/goshitsarch-eng/Gosh-Github-Backup-Manager
cd Gosh-Github-Backup-Manager
cargo run --release -p gosh-app
```

On Windows you need the
[C++ build tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/),
on macOS the Xcode command line tools, and on Debian or Ubuntu:

```sh
sudo apt-get install build-essential clang cmake pkg-config perl \
  libfontconfig1-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libxcb1-dev libx11-dev libx11-xcb-dev libvulkan-dev libegl1-mesa-dev \
  libssl-dev libzstd-dev
```

### Test

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo deny check licenses bans sources   # cargo install cargo-deny
cargo audit                              # cargo install cargo-audit
```

The tests need no account and no network. They use a small GitHub on this
computer, real git in temporary folders, and a window that only exists in the
test. They never touch your profile.

### Package

```sh
pwsh ./scripts/package-windows.ps1     # ZIP for Windows
./scripts/bundle-macos.sh universal    # .app for macOS
./scripts/export.sh                    # program for Linux
./packaging/build-all.sh               # program and Flatpak for Linux
```

`packaging/` also has files for deb and rpm. Every package contains the
licenses of what is in the program (`scripts/licenses.py`).

## How it is made

| Part | What is in it |
| --- | --- |
| `crates/gosh-core` | Rules without any input or output: the profile, search, plans |
| `crates/gosh-services` | GitHub, git, archives, the disk |
| `crates/gosh-app` | The window: GoshUI-GPUI 1.0.1 with GPUI Kit 1.1.0 on GPUI 0.3.0 |

[Architecture](docs/ARCHITECTURE.md) explains how they fit together,
[AGENTS.md](AGENTS.md) has the rules for changing the code, and
[docs](docs/README.md) lists everything else. The earlier versions of the
application, made with Godot and iced, are in `desktop/` and `legacy/iced/`.
They read the same profile file.

## Limits

- The schedule only runs while the application is open. Its time is UTC.
- The token is not in the keychain of the system.
- Issues, pull requests, wikis and releases are not backed up, only git.
- The interface is in English.
- No person who uses a screen reader has tried it yet.

The whole list: [docs/known-limitations.md](docs/known-limitations.md).

## License

[AGPL-3.0-only](LICENSE). GoshUI-GPUI, the icons, the fonts and the Rust
packages have licenses of their own, see [licenses/NOTICE.md](licenses/NOTICE.md).

This project is independent and not affiliated with GitHub, Inc.
