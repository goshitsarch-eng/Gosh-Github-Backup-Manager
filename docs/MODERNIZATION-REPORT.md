# Modernization report

The move of Gosh GitHub Backup Manager to GoshUI-GPUI, 29 December 2026.
Every number here was measured or counted on that day. What was not tried is
named as such.

## Summary

- The whole interface is new and stands on GoshUI-GPUI 1.0.1. The old one,
  about 6,200 lines with its own controls, colors and text field, is gone.
- The [table below](#features) goes through all features. One was missing at
  first, the progress of the ZIP, see [After the delivery](#after-the-delivery).
- The profile file is the same. Older versions can still read it.
- The engine that talks to GitHub and git stayed, with a few faults repaired.
- 156 automatic tests pass on Windows and 158 on Linux, with no warning from
  Clippy. The original had 97.
- The program was run and looked at on Windows 11 and on Ubuntu 24.04. It was
  **not** run on macOS or on ARM64.
- It starts a little slower than before, needs a little more memory, and the
  file is more than twice as large. See [Performance](#performance).
- **GoshUI-GPUI is a private repository without a public license.** Nobody
  without access can build this public repository, and the owner has to settle
  the license before handing out builds. See
  [What the owner has to decide](#what-the-owner-has-to-decide).

## Before and after

| | Before | Now |
| --- | --- | --- |
| Interface | GPUI with controls of its own | GoshUI-GPUI, Carbon design |
| Structure | `app.rs` with 3,214 lines and `pages.rs` with 1,948 for state, work and drawing | `model/` decides, `ui/` shows, one file for each page |
| Text field | 928 lines of its own | The one of the library |
| Colors | Two palettes of its own | Carbon: White, Gray 10, Gray 90, Gray 100, and high contrast |
| Navigation | Sidebar | Sidebar, menu bar, command palette, shortcuts |
| Repositories | Table of its own | Virtual table with sorting, keyboard and context menu; virtual tiles |
| Messages | One line above the page | Toasts, a list of them, banners for what stays, notifications of the system |
| Work | Partly on the thread of the window | Always in the background |

[ARCHITECTURE.md](ARCHITECTURE.md) describes the new one.

### Versions

| Package | Version |
| --- | --- |
| Rust | 1.101.0, edition 2024; the oldest that works is 1.100 |
| GoshUI-GPUI | tag `v1.0.1`, commit `b2fccc0b` |
| GPUI Kit | 1.1.0, exactly |
| GPUI | 0.3.0, comes with the two above |

New dependencies are `goshui`, `goshui-testing` (only for the pictures) and
`fs4` (free space of a disk). `unicode-segmentation` is gone. There is no web
view and no HTML.

## Where the knowledge about the library came from

Context7 has the documentation of GoshUI-GPUI as
`/goshitsarch-eng/goshui-gpui`. It is a private entry: the server has to be
signed in with an account that may see it. Asked were, for version 1.0.1:

- setting up, initializing and opening a window
- using it from a public application: access, license, notices
- commands, menu bar, palette, toasts and notifications in one window
- the data grid: checkboxes, activating by a click, filters, context menus,
  columns, tooltips
- layouts in small windows
- testing a view with clicks, keys and the accessibility tree

Also asked were `cargo-deny` (private git packages) and
`taiki-e/install-action`. Where an answer was not complete, the source of the
exact version decided. Nothing was guessed: what the compiler accepts and the
tests use is what exists. No text or code of the private library was copied
into this repository.

## Features

"Tests" names the kind of evidence: **UI** clicks and types in the real
window, **model** drives the state below it, **engine** runs the real git
against a small GitHub on the same computer.

| Feature | Now | Tests |
| --- | --- | --- |
| Sign in with a token, a wrong one is explained and not saved | Connect | UI, model, engine |
| Sign in with a device code: code, time left, copy, open, cancel, expire, refuse | Connect | UI, model, engine |
| Sign in at the start with the saved token | At the start | UI, engine |
| Refresh; what fails keeps the old data | Overview, `Ctrl+R` | UI, model |
| Sign out after a question; the rest of the profile stays | Account menu, Settings | UI, model |
| Totals, languages, last backups, activity | Overview | UI |
| How many are backed up, show the missing ones | Overview, status bar | UI, model |
| Table with visibility, language, stars, size, backup state | Repositories; "Updated" is new | UI |
| Description over the name | Repositories | UI |
| Search with terms such as `lang:Rust is:private stars:>5` | Repositories, `Ctrl+F` | UI, core |
| Owner, language, visibility, order | Repositories | UI, model |
| Filter presets, built in and own | Presets | UI, model |
| Select shown, pushed in 30 days, clear | Repositories | UI, model |
| Hide columns, tiles, both remembered | Repositories | UI, model |
| Details, open on GitHub, copy the address, open the folder | Side panel, context menu | UI |
| Folder, working copy or mirror, folders by owner, forks, archived, 1 to 8 at once | Back up | UI, model, engine |
| ZIP with compression and exclusions | Back up | UI, engine |
| What will happen: new, updated, download, free space | Back up; free space now also on Windows | UI, model |
| Backup presets with options and selection | Presets | UI, model |
| Progress, time left, pause, resume, cancel, retry what failed | Back up | UI, model, engine |
| Never overwrites a folder that is something else | Engine | engine |
| History of 50 runs, folder, export as CSV, clear after a question | History | UI, model |
| Verify every copy | Verify; now shows its progress | UI, model, engine |
| Restore one repository | Details, context menu | UI, model, engine |
| Schedule: daily, weekly, monthly, with a time | Settings | UI, model |
| Notification of the system | Settings; now also on Windows | UI |
| Default folder and options | Settings | UI, model |
| Light, dark, or like the system | Settings; new: four themes, contrast, size, density, motion | UI |
| Question before quitting during a backup | Window | UI, model |
| A damaged profile is kept and never overwritten | Banner | UI, model, core |
| About, manual, report a problem | Help | UI |
| Size and place of the window | New: remembered | UI |

Behavior that differs on purpose:

- The first folder that people choose for a backup becomes the default one.
- What failed, and what needs attention, is at the top of its table.
- "Retry failed" uses the options of that run and leaves the selection alone.

## How it looks

Carbon as the library has it: one accent color, thin lines, small headings,
no gradients, no cards around everything. The first look goes to how many
repositories are backed up and what to do about the others.

- White or Gray 10 when light, Gray 90 or Gray 100 when dark, chosen for each.
- Sizes from 75 % to 300 %, tested up to 200 %, three densities, less motion, high contrast.
- Everything changes at once, without a restart, and is remembered.
- The smallest window is 480 × 420 points, and nothing gets lost there:
  filters go behind a button, the navigation folds up, and buttons become a
  menu.

### Screenshots

Twenty pictures in [screenshots](screenshots/README.md), each in light and
dark, 1800 × 1140 pixels: overview, repositories, tiles, details, back up,
progress, history, verify, settings, connect. They come from the running
program, which renders its own window. The people and repositories in them
are invented. The pictures were saved again without loss and without
metadata, and not edited.

## Performance

Windows 11, 24 logical cores, Intel graphics, 150 %. Both programs were built
with the same compiler and measured by `scripts/windows_bench.py`: a new
profile, a hidden desktop, a GitHub on the same computer. Median of five
runs.

| | Before | Now | |
| --- | ---: | ---: | ---: |
| Window after the start, new profile | 108 ms | 156 ms | +48 ms |
| Window after the start, signing in with 101 repositories | 101 ms | 156 ms | +55 ms |
| Processor time to start, 101 repositories | 0.14 s | 0.20 s | +0.06 s |
| Private memory, 101 repositories, after 3 s | 61 MiB | 83 MiB | +22 MiB |
| The same after 25 s | 61 MiB | 65 MiB | +4 MiB |
| Working set, 101 repositories | 81 MiB | 93 MiB | +12 MiB |
| Highest working set, 101 repositories | 90 MiB | 120 MiB | +30 MiB |
| Processor while nothing happens, of one core | 1.5 % | 1.4 % | same |

So the new one costs something. The window still comes in less than a sixth of
a second. Its memory falls some seconds after the start; in two of the five
runs with 101 repositories it had not yet fallen after 25 seconds. Both
versions use between 1 and 2 % of one core while nothing happens, so that is no
cost of the new interface.

Memory over hours, and very large accounts with a real network, were not
measured.

| Build | Before | Now |
| --- | ---: | ---: |
| Release from a clean start | 1 min 43 s | 2 min 15 s |
| Size of the program | 19.2 MiB | 43.3 MiB |

The size comes from the library: icons, the Plex typefaces, and parts of the
kit that this application does not use.

What keeps the window quick:

- The table and the tiles draw only what is visible. A test loads 5,000
  repositories, filters, sorts and scrolls them.
- Counting, planning, looking at the disk, git and the network run in the
  background. A newer request replaces the older one.
- A backup keeps one message for the window, the newest. A slow window sees
  fewer steps and nothing piles up.
- Nothing polls, apart from the clock of the schedule once a minute, and only
  while a schedule is on.

## Tests

| Part | Tests |
| --- | ---: |
| `gosh-app`, 34 with the window and 30 without | 64 |
| `gosh-core` | 53 |
| `gosh-services` | 28 on Linux, 26 on Windows |
| `gosh-services`, whole ways through git and GitHub | 13 |

The commands are in [AGENTS.md](../AGENTS.md#checks). All of them passed on
Windows with Rust 1.101.0. On Linux the format, `cargo check`, Clippy, the
tests and the release build passed too. `cargo deny` accepts every license, source and version.
`cargo audit` finds no vulnerability, and six packages without a maintainer,
which come with GPUI and its kit.

`every_page_fits_everywhere_and_has_names` draws each page in five window
sizes, every theme and three scales. It fails when an element has no name, or
when two have the same id.

No test was weakened or switched off. The eleven tests of the old window
went away with it. Each one has a successor that does the same in the new
window, apart from one about the old text field, which no longer exists.

### Faults found and repaired

| Fault | Since |
| --- | --- |
| A scheduled backup overwrote the options that people were editing | Before |
| A schedule that could not start tried and complained every minute | Before |
| "Retry failed" replaced the selection | Before |
| Saving the profile and the CSV file stopped the window for a moment | Before |
| Verify judged by a rewritten address (`insteadOf`), and called good copies wrong | Before |
| Verify said nothing until the end when there were fewer than 64 repositories | Before |
| The time of the schedule was only saved with Enter | Before |
| No free space and no notification on Windows | Before |
| Errors of git were cut in the middle of a word | Before |
| Menus stayed open after a click beside them, and arrow keys did nothing in them | Before |
| Linux did not match the window with its icon (`StartupWMClass`) | Before |
| The Debian package could not be built: no compatibility level | Before |
| Packages had no license texts of others | Before |
| `zbus` with a known vulnerability (RUSTSEC-2026-0724) | Before |
| After "Pause", the button could say "Pause" again for half a second, and pressing it did not resume | During this work |
| Tiles stayed in one column until something else happened | During this work |

The last two were found by the program that takes the pictures and by a test.
Both have a test that fails without the repair, as has the one about
`insteadOf`.

## Accessibility

Checked by tests, with the tree that a screen reader gets:

- every control has a name and a role, on every page, in every size
- selection, sorting, progress, states and results are in words, never only
  in a color
- signing in, finding, selecting, backing up and reading the result works
  with the keyboard alone
- Escape closes dialogs, menus and the side panel, and the focus goes back

**Not checked:** no person has used it with a screen reader. Names in a tree
do not prove that listening to it makes sense.

## Platforms

| System | Built | Tests | Run and looked at |
| --- | --- | --- | --- |
| Windows 11, x64 | Yes, debug and release, and the portable ZIP | 156 passed | Yes: 75 pictures of every page, a backup, a check, sizes, themes |
| Ubuntu 24.04, x64 | Yes, debug and release, and the Debian package | 158 passed | Yes, on X11 with a graphics card in software: sign in, palette, a backup, a check, quitting |
| Linux on Wayland, or with a real graphics card | Same program | – | **No** |
| Linux, ARM64 | **No** | **No** | **No** |
| macOS, both processors | **No** | **No** | **No** |
| Windows, ARM64 | **No** | **No** | **No** |
| Flatpak, RPM, macOS bundle | **No** | – | **No** |

CI has jobs for the others. They could not run yet, see
[Delivery](#delivery).

## Limits

[known-limitations.md](known-limitations.md) has the whole list.
[upstream-notes.md](upstream-notes.md) has what was noticed in GoshUI-GPUI.
Nothing was changed there.

## Delivery

Six commits on `main`, from `e71fc90` to `174fd4a`, pushed without force on
29 December 2026. The last of them, exported fresh, passed every check of
[AGENTS.md](../AGENTS.md#checks) that uses only Cargo on Ubuntu before it was
pushed.

**CI is red.** In its
[first run](https://github.com/goshitsarch-eng/Gosh-Github-Backup-Manager/actions/runs/52536769806)
all six jobs that build stopped at the first step, because the secret
`GOSHUI_TOKEN` does not exist yet. Nothing was compiled there, so this run says
nothing about macOS and ARM64. Dependabot stops for the same reason. The
security audit, which needs no access, passed.

## After the delivery

The first backup of a real account, with 140 repositories and 21 GiB, saved
every repository. Its ZIP looked stuck and then failed. Version 3.0.0 has these
repairs:

| Fault | Since |
| --- | --- |
| The ZIP failed when one file had more than 4 GiB | Before |
| The ZIP took everything in the backup folder, also files that are no backup | Before |
| "Pause" during the ZIP said "Paused", and the ZIP went on | Before |
| Cancelling the ZIP made the whole backup a cancelled one | Before |
| A repository without a commit failed at every backup after the first one | Before |
| The page did not show the progress of the ZIP, which the old window did | During this work |
| A backup without its ZIP ended with a green bar | During this work |

"Stop" is called "Cancel backup", "Cancel ZIP" or "Cancel verifying" now.

163 tests pass on Windows. A ZIP with 70,703 entries and a file of 4.2 GiB was
written and read back without damage by another program. Linux was not built
again for 3.0.0, and the numbers above are from the day of the delivery.

## What the owner has to decide

1. **Access for CI.** Every job that builds needs a secret with the name
   `GOSHUI_TOKEN`: a token that may read the contents of
   `goshitsarch-eng/GoshUI-GPUI`, and nothing else. It is needed twice, under
   Actions and under Dependabot. Until then these jobs stop with a sentence
   that says so.
2. **The license.** This application is AGPL-3.0-only. People who get the
   program may ask for its complete source, and GoshUI-GPUI belongs to it.
   Its license does not allow passing it on. Before a release, either
   GoshUI-GPUI needs a license that fits, or this application an exception
   for it. This is a hint and not legal advice.
3. **The release.** The version is 3.0.0. There is no tag and no release for it
   on GitHub yet.
