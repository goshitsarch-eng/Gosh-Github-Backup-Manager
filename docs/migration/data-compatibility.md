# Data and Configuration Compatibility

## Profile file (unchanged format)

The Rust application reads and writes the exact profile used by the
Godot application (and previously by the iced version):

- Location: `<data_dir>/gosh-github-backup-manager/gosh-github-backup-manager.json`
  where `<data_dir>` follows the platform data directory
  (`~/.local/share` on Linux, `~/Library/Application Support` on
  macOS, `%APPDATA%` on Windows) — the same directory Godot's
  `user://` resolved to.
- Top-level keys: `token` (string or null), `settings` (object),
  `backup_history` (array). Keys inside `settings`,
  `defaultBackupOptions` and history entries keep the original
  camelCase spelling (`defaultBackupLocation`, `repoCount`, …).
- Unknown fields are preserved round-trip at the levels backed by
  flattened maps: the document root, `settings`,
  `defaultBackupOptions`, and object-valued history entries. That
  covers well-formed Godot profiles, so upgrading and downgrading
  between the Godot and Rust builds does not drop settings.
  Inside the modeled sub-structures the Rust types win: unknown
  keys inside `filterPresets`/`backupPresets` entries are dropped
  (nameless filter presets are dropped entirely), `repoColumns`
  is filtered to known columns, non-object history entries become
  `{}`, and `autoBackup`'s known fields are type-coerced on load
  rather than preserved byte-for-byte.

Compatibility tests: `gosh-core` profile serialization tests pin the
Godot shape (camelCase keys, defaults, partial documents), and
`gosh-services` tests load a legacy profile document end-to-end.

## Write safety

- Saves are atomic: write to a sibling temporary file, `fsync`,
  rename over the target. On Unix the file mode is `0600`.
- A profile that exists but cannot be parsed is **preserved**:
  the app shows "Your saved profile could not be read. It has been
  preserved.", refuses to overwrite it, and runs with defaults
  until the user moves or fixes the file. (The iced version
  silently reset a corrupt profile; the Godot version preserved it.
  The Godot behavior is kept — F46.)
- Save failures are surfaced in the UI status area instead of
  being swallowed.

## Token storage

To stay byte-compatible with the existing profile (including
downgrade), the token remains in the same field, protected by file
permissions (`0600` on Unix) as before. It is never written to
logs, argv, git remotes, archives or history. Moving the token to
the OS keychain would break downgrade compatibility with the
Godot build and is therefore future work (see known-limitations),
not part of this migration.

## Backup data

- Repository clones/mirrors are plain `git` worktrees/bare mirrors
  created by the system `git` CLI — identical layout to the Godot
  build (`<dest>/<owner>/<name>` or `<dest>/<name>` for "none"
  grouping). Incomplete writes go to `<name>.partial-<pid>` and are
  renamed into place only on success, so an interrupted run never
  leaves a half-clone that later verification would mistake for a
  backup.
- Existing destinations are updated (fetch + reset semantics match
  the Godot `backup.gd` update path) only after verifying the
  folder is a checkout of the expected repository and bareness;
  unrelated user folders are never deleted.
- ZIP archives cover the whole destination folder and are
  written to a temporary file first. Only the user's exclude
  patterns apply (defaults: `node_modules`, `.DS_Store`,
  `Thumbs.db`) — `.git` directories are therefore included for
  full clones unless the user adds a `.git` pattern, exactly as
  in the Godot build. Prior `<owner>-backup-<date>.zip` files at
  the destination root are skipped so archives never nest.

## Upgrade / downgrade procedure

1. Quit the running version.
2. Install the new build. The profile and backups are picked up
   in place; no migration step runs and none is needed.
3. To roll back to the Godot build, reinstall it. Because the
   format is shared, settings, history and the token remain valid.
   Rolling back to the retired iced build is weaker: its loader
   silently replaces the whole profile with defaults on any type
   mismatch, so a Godot-shaped profile can be lost by an
   iced downgrade + save. Back up the profile file first.

## Tested scenarios

Fresh profile; legacy profile with missing/partial keys; corrupt
JSON (preserved, no overwrite); legacy timestamps and history
entries; occupied non-repository destination folder (preserved);
cancellation mid-run (history recorded, partial folders cleaned);
Unicode and relative-vs-absolute destination validation. Read-only
profile, disk-full and cross-device rename failures return errors
to the UI (code-reviewed, not all fault-injection tested).
