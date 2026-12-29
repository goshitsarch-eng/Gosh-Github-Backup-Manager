# Data and settings

## The profile

One JSON file, `gosh-github-backup-manager.json`, in the folder of the
application:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\gosh-github-backup-manager\` |
| macOS | `~/Library/Application Support/gosh-github-backup-manager/` |
| Linux | `$XDG_DATA_HOME/gosh-github-backup-manager/`, or `~/.local/share/…` |

`GOSH_BACKUP_PROFILE_DIR` names another folder. It has to be an absolute path;
anything else is ignored with a warning, so that a typing error cannot put the
token into the working directory.

The top level has `token`, `settings` and `backup_history`. The keys below are
in camelCase. The format is the one of the earlier versions, and
[their description](migration/data-compatibility.md) still applies. This
version adds one optional object to `settings`:

| Key in `settings.appearance` | Values | Without it |
| --- | --- | --- |
| `lightTheme` | `white`, `g10` | `g10` |
| `darkTheme` | `g90`, `g100` | `g100` |
| `density` | `compact`, `comfortable` | Standard |
| `scale` | 0.75 to 3.0 | 1.0 |
| `highContrast`, `reduceMotion` | `true` | Off |

A key is only written when it differs from the default, and keys that this
version does not know are kept. `settings.theme` stays `system`, `light` or
`dark` as before.

`settings.repoColumns` can also have `Updated`, a new column. If a profile
already has a list of columns, the new one stays hidden until you turn it on.

## How it is written

- In one step: a new file beside the old one, written to the disk, then
  renamed. On Linux and macOS its mode is `0600`.
- After every change, not when the application ends.
- **A file that cannot be read is never overwritten.** The application says
  so in the window, works with the defaults, and saves nothing until the file
  is repaired or moved away.

## The window

`window.json` in the same folder has the size and place of the window, and
whether the navigation shows names. It can be deleted at any time.

## Going back to an older version

Quit, and start the older one. The Rust, Godot and later iced versions read
the same profile and ignore `appearance`. The oldest iced version replaces a
profile that it does not understand with an empty one, so copy the file first.

## Backups

They are ordinary git repositories, in `<folder>/<owner>/<name>` or
`<folder>/<name>`. A working copy has a `.git` folder, a mirror is a bare
repository. You can use them with any git, without this application.
