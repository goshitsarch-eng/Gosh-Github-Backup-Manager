# Known limitations

## Nobody has tried it

- **Screen readers.** Tests check that every control has a name and a role,
  and that focus, selection and states are announced to the system. No person
  has listened to it, with any screen reader.
- **macOS, ARM64, and Wayland on Linux** with this interface, see the
  [report](MODERNIZATION-REPORT.md#platforms) for what was built and run.
- **Every kind of GitHub account.** The tests use a small GitHub on this
  computer. One real account was backed up on Windows, with 140 repositories
  and 21 GiB. Larger ones and Enterprise servers were not tried.
- **Dialogs of the system.** The tests answer the folder dialog themselves.
- **Moving the window between displays** with different scales.

## By design

- The token is plain text in the profile, which only your user can read on
  Linux and macOS. The keychain of the system would lock out the older
  versions that share the file.
- The schedule runs while the application is open. There is no service in the
  background. Its time is UTC, because the profile has no time zone.
- Git has to be installed, 2.31 or later.
- Only git data is saved: no issues, pull requests, wikis, releases or LFS
  settings.
- Pause waits until git is done with the repositories that it is working on.
  Cancel ends git at once, and removes a clone that is not complete.
- The ZIP has the repositories of the backup that made it. Others that are in
  the same folder from earlier backups are not in it.
- The ZIP takes long for large backups, because it uses one processor core.
  Most data of git is compressed already, so compression 0 is faster and makes
  the file only a little larger.
- Checking goes through the repositories one after the other, because it is
  hard work for the disk.
- `GOSH_GITHUB_API_ROOT` and `GOSH_GITHUB_DEVICE_ROOT` receive the token.
  Only `https://`, and `http://` on this computer, are accepted.

## Of the interface

- English only, and left to right only.
- The columns of the table can be hidden and sorted. Their widths and their
  order are not remembered.
- An open window uses a little of one processor core even when nothing
  happens. The numbers are in the [report](MODERNIZATION-REPORT.md#performance).
- On X11 the window does not return to its old position, and on Wayland no
  application can ask for one.
- On Linux without a Vulkan driver the window stays empty.
- In the theme Gray 90, some links on raised surfaces have a contrast a little
  below 4.5 : 1. High contrast, or the theme Gray 100, avoids it.

## Of the build

- The repository of GoshUI-GPUI is private, so only people with access to it
  can build the application.
- Packages are not signed. Windows and macOS can warn before the first start.
- `cargo audit` reports six packages without a maintainer (`bincode`,
  `paste`, `ttf-parser`, `zbus_names`, `zvariant`, `zvariant_derive`). All
  come with GPUI or GPUI Kit, and none has a known hole.
