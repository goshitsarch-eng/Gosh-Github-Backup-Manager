# Backups

## Backup presets

On the Back up page, the **Presets** menu stores the current
options plus the selected repositories (by `full_name`) under a
name. Choosing one changes options, destination, ZIP excludes and
selection together. The menu also deletes the one that is
applied. Persisted as
`settings.backupPresets`; absent when empty, preserved verbatim
by older builds.

## The plan

**This backup**, beside the options, always says what a start
would do with the current selection and options: new clones,
updates, repositories that are left out or cannot be placed (same
planning code as the real run), the estimated size from the sizes
that GitHub reports, and the free space at the destination on
every system. It follows each change after a moment and changes
nothing on disk. The start button is only available when the plan
is valid; otherwise the reason is there.

## Verifying

**Verify all backups** on the Verify page checks every repository the current options
plan for: presence at the destination, "is a git repository"
(`rev-parse`), origin identity (normalized URL comparison,
trailing `.git`/`/` ignored), and `git fsck --connectivity-only`.
Statuses: OK, Missing, Not a repository, Wrong remote, Corrupt.
Verification is sequential by design (fsck is disk-heavy),
reports progress at least twice a second, and can be cancelled; the
coverage scan refreshes when it finishes. What needs attention is
at the top of the list then.

## Pause / resume, retry failed

The engine now takes a `BackupControl { cancel, paused }`.
Pause holds workers *between* repositories — an active clone or
update still finishes its repository (same philosophy as
cancel). After a run the failed repositories are at the top of
the list, with the reason. **Retry N failed** backs up exactly
these again and leaves your selection as it was.

## Export history

**Export…** on the History page writes `backup-history.csv`
(one row per entry: id, date, status, counts, sizes, duration,
destination, failed repositories) into a chosen folder.

## On a schedule

*Settings › Backups › Back up automatically* uses the
`autoBackup` block of the profile (`enabled`, `schedule`, `time`,
`lastRun`). While
the app is open it checks once a minute and starts a backup of
every repository (default folder + starting options) when the
interval (daily/weekly/monthly) has elapsed since `lastRun`
and the configured time of day has passed. The options and the
selection on your screen stay as they are. When the backup cannot
start, for example without a default folder, the window says so
until the reason is gone, and does not ask again every minute. Any finished backup
(manual or scheduled) refreshes `lastRun` while auto-backup is
enabled.

Honest limits: there is no background daemon — nothing runs
while the app is closed — and the time of day is interpreted in
**UTC** because the profile stores no timezone (the settings UI
says so).

## Restore

The details of a repository have **Restore to…** when a local
backup exists: it `git clone`s the backup into
`<chosen folder>/<repository name>` as a fresh working copy and
refuses to overwrite an existing folder.

## Tests

- `gosh-services` e2e: verify-OK, verify-missing, and a restore
  round trip against real git repositories.
- `gosh-core`: auto-backup due-date logic, CSV escaping,
  backup-preset/view settings round-trips.
- `gosh-app`, `model/tests.rs`: plan, presets, schedule, retry,
  restore, closing during a run.
- `gosh-app`, `ui/tests/backing_up.rs`: the whole way from the
  button to the result, verifying, folder dialogs, history,
  notifications, quitting.
