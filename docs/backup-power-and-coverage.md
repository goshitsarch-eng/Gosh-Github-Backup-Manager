# Backup power & coverage (post-migration feature pack)

Everything here is additive on top of the migrated backup
engine; original backup semantics (`.partial-` staging, cancel
lets active clones finish, history entries) are unchanged.

## Backup presets

On the Backup page (Options tab), **Save preset** stores the
current options plus the selected repositories (by `full_name`)
under a name; the dropdown applies one (options, destination,
ZIP excludes and selection change together), and **Delete
preset** removes the applied one. Persisted as
`settings.backupPresets`; absent when empty, preserved verbatim
by older builds.

## Plan preview

**Preview plan** summarizes what starting the backup would do
with the current selection/options: new clones vs updates vs
unplaceable (same planning code as the real run), estimated
size from GitHub-reported repository sizes, and free space at
the destination (Unix `df`; omitted elsewhere). It runs the
same validation as Start and changes nothing on disk.

## Verify tab

**Verify backups** checks every repository the current options
plan for: presence at the destination, "is a git repository"
(`rev-parse`), origin identity (normalized URL comparison,
trailing `.git`/`/` ignored), and `git fsck --connectivity-only`.
Statuses: OK, Missing, Not a repository, Wrong remote, Corrupt.
Verification is sequential by design (fsck is disk-heavy),
reports progress per repository, and can be stopped; the
coverage scan refreshes when it finishes.

## Pause / resume, retry failed

The engine now takes a `BackupControl { cancel, paused }`.
Pause holds workers *between* repositories — an active clone or
update still finishes its repository (same philosophy as
cancel). After a run, **Retry N failed** re-selects exactly the
failed rows and starts again.

## Export history

History tab → **Export history (CSV)** writes `backup-history.csv`
(one row per entry: id, date, status, counts, sizes, duration,
destination, failed repositories) into a chosen folder.

## Auto-backup

Settings → Auto-backup wires the profile's long-standing
`autoBackup` block (`enabled`, `schedule`, `time`, `lastRun` —
round-tripped since the Godot app) to a real scheduler: while
the app is open it checks once a minute and starts a backup of
every repository (default folder + starting options) when the
interval (daily/weekly/monthly) has elapsed since `lastRun`
and the configured time of day has passed. Any finished backup
(manual or scheduled) refreshes `lastRun` while auto-backup is
enabled.

Honest limits: there is no background daemon — nothing runs
while the app is closed — and the time of day is interpreted in
**UTC** because the profile stores no timezone (the settings UI
says so).

## Restore

The repository detail drawer gains **Restore to…** when a local
backup exists: it `git clone`s the backup into
`<chosen folder>/<repository name>` as a fresh working copy and
refuses to overwrite an existing folder.

## Tests

- `gosh-services` e2e: verify-OK, verify-missing, and a restore
  round trip against real git repositories.
- `gosh-core`: auto-backup due-date logic, CSV escaping,
  backup-preset/view settings round-trips.
- `gosh-app` interaction tests: plan preview, backup-preset
  save/apply through the real dropdown, verify tab, auto-backup
  settings toggles. One layout bug was found by test and fixed:
  an open dropdown's options overlay the content directly below
  it, so the preset Delete button lives in the same row.
