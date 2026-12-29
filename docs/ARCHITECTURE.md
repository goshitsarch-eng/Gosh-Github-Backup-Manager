# Architecture

One program, three crates. Each knows the ones below it and nothing above.

```text
gosh-app        the window
  ui/           shows the model, turns clicks and keys into calls
  commands.rs   every command once: menu, palette, shortcut
  model/        what the application knows and does, without a window
gosh-services   GitHub, git, ZIP, disk, notifications; blocking functions
gosh-core       profile, search, plans, formats; no input or output
```

## The layers

**`gosh-core`** has the rules that can be tested with values alone: the
profile format, the terms of the search, sorting, what a backup would do, and
when a scheduled one is due.

**`gosh-services`** does the slow things: HTTP, git as a program, archives,
the profile file. Its functions block, take a callback for progress and a
`BackupControl` to pause or cancel, and know nothing about windows. Secrets are
removed here, before an error text goes any further.

**`gosh-app/model`** is one entity, `Model`, which owns the state: the
account, the repositories, the selection, the options, the run. Its methods
are what the application can do. It never touches a window, so its tests need
none. It tells the outside through `cx.notify()` ("draw again") and
`ModelEvent` ("this happened"), for example when options were replaced and
the text fields have to follow.

**`gosh-app/ui`** has one view for each page. A view keeps only what belongs
to the display, such as a text field, the scroll position, or whether the
details are open. `Main` in `shell.rs` owns the pages, the navigation, the
title bar with the menu, and the notifications.

## Commands

`commands.rs` describes each command once, with its name, icon, shortcut,
what it does and when it is possible. The menu bar, the command palette, the
shortcuts and the menu of macOS come from that list. Whether a command is
possible is asked of the model and never of a view, because a view may be
drawing at that moment.

## Background work

- Everything slow runs through `cx.background_spawn`, and the thread of the
  window never waits for it.
- The task lives in a field of the model. A new one takes its place, and the
  result of the old one is never seen. Signing out drops them all.
- A run and a check send their progress through a channel with room for one
  snapshot, and a newer one takes the place of the older. So nothing polls,
  and a fast run cannot flood the window.
- Cancelling ends git at once, and pausing waits for the repositories that git
  is working on. A copy that is not complete never gets the name of a complete
  one: it is made in `<name>.partial-<random>`, then renamed. The same goes for
  the ZIP, which can be paused and cancelled in the middle of a file.
- The ZIP comes after the last repository and gets the folders of this backup
  only, never what else is in the destination.
- Work that can panic, for example in a package that reads a broken file, is
  caught at the edge of its task and becomes an error message.

## The interface

- **GoshUI-GPUI** has the controls, the Carbon themes, the shell with title
  bar and navigation, the tables, the settings page, dialogs and
  notifications. `goshui::kit` gives access to GPUI and GPUI Kit in the
  versions that fit. See `AGENTS.md` for how to look things up.
- **Look.** `appearance.rs` translates the settings into a GoshUI
  `Display` and back. Colors, type styles and sizes come from tokens, and
  sizes are scaled with the setting of the person.
- **Room.** Pages are made for 1200 × 800 and work from 480 × 420. Below
  672 points in width, or 560 in height, a page is *tight*: it keeps what
  people came for and puts the rest behind a button. All widths are multiplied
  with the scale, so a large window at 200 % is tight as well.
- **Large accounts.** The table and the tiles only draw the rows in sight.
  The table gets the filtered set of rows and does not build new ones when the
  filter changes.
- **Focus.** Every page has a place where the focus goes when it opens. A
  dialog or panel gives it back when it closes.

## Files

The profile is written after every change of a setting, on a background
thread, in one step (`gosh-services/src/store.rs`). Size and place of the
window are in `window.json` beside it, written by GoshUI. The format is in
[data-and-settings.md](data-and-settings.md).

## Tests

| Where | What |
| --- | --- |
| `gosh-core/src` | Rules, with values |
| `gosh-services/src`, `tests/` | Real git in temporary folders, a GitHub on this computer |
| `gosh-app/src/model/tests.rs` | The model with real services and no window |
| `gosh-app/src/ui/tests/` | The whole window: pointer, keys, sizes, themes, and what a screen reader gets |

`fixtures.rs` has the GitHub for these tests and for the pictures of the
documentation (`capture.rs`, feature `capture`). Neither is part of a normal
build.
