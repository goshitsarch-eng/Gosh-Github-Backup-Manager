# Original application audit

Audit date: 2026-12-27. Baseline commit: `cd79d8a` (branch `main`),
preserved as tag `pre-gpui-migration-baseline`. Migration branch:
`rust-gpui-migration`.

## Which implementation is the specification?

The repository contains two implementations of the same product
(Gosh GitHub Backup Manager, version 2.1.0, AGPL-3.0):

| Implementation | Location | Status |
|---|---|---|
| Godot 4.7.2 + GDScript | `desktop/` | **Active application** per README and commit `077fef6` ("Migrate the desktop backup manager to Godot 4.7.2"). Export presets, scripts and packaging target it. |
| Rust + iced 0.13 | `src/`, root `Cargo.toml` | Previous implementation, kept "for migration comparisons" (README). Supersedes an earlier Tauri/React app (commit `61bfa0d`, `0650e99`). |

Rule adopted for this migration: **the union of user-visible behaviour is
preserved; where the two implementations conflict, the active Godot
behaviour wins**, because it is what current users run and it is also the
behaviour locked in by the existing end-to-end tests
(`tests/migration.gd`, ~30 checks). Every conflict found is listed below.

## Inventory summary

- 6 screens: Connect (auth), Dashboard, Repositories, Backup
  (Options / Progress / History tabs), Settings, About.
- Auth: Personal Access Token and OAuth Device Flow
  (client ID `Ov23liGgLL9AjIdQnRFt`, scopes `repo,read:user,read:org`).
- Data: GitHub REST (`/user`, paginated `/user/repos`, `/user/orgs`,
  `/users/{login}/events`), backup via clones with optional ZIP archive.
- Persistence: one JSON profile file (token, settings, backup history),
  see [data-compatibility.md](data-compatibility.md).
- No database, no plugins, no CLI arguments, no menus/menubar, no tray,
  no printing, no drag-and-drop, no localization (English only),
  single window. These absences were verified in source; they are part
  of the specification (nothing to migrate), not gaps.

## Files audited (all read in full)

- Godot: `desktop/main.gd` (937 lines), `desktop/backup.gd`,
  `desktop/github.gd`, `desktop/store.gd`, `desktop/project.godot`,
  `desktop/main.tscn`, `desktop/export_presets.cfg`.
- Rust/iced: `src/main.rs`, `src/app.rs` (1176 lines), `src/types.rs`,
  `src/theme.rs`, `src/pages/*.rs`, `src/widgets/sidebar.rs`,
  `src/services/*.rs`, root `Cargo.toml`/`Cargo.lock`.
- Tests: `tests/migration.gd`, `tests/migration.py`,
  `tests/github_fixture.py`, `tests/migration.sh`.
- Packaging: `packaging/**` (deb, rpm, flatpak, desktop, metainfo),
  `scripts/export.sh`, `scripts/bundle-macos.sh`, `entitlements.plist`,
  `assets/**`, `build/**`, `screenshots/*`.

## Behavioural conflicts found (Godot wins)

1. **Git operations**: Godot shells out to `git` on PATH with a scoped
   `http.https://github.com/.extraHeader` credential; iced uses `git2`
   (libgit2). The Rust migration uses system `git` (also what README
   documents: "Git 2.31 or later").
2. **Existing destinations**: Godot verifies origin URL and bareness and
   refuses to touch a non-matching folder; fresh clones go to a
   `.partial-<random>` staging directory renamed into place. iced pulls
   into any folder containing `.git`. Godot semantics are safer, tested,
   and kept.
3. **Fork/archived filtering at backup start**: enforced by Godot,
   silently ignored by iced `perform_backup`. Kept (enforced).
4. **Destination validation**: Godot requires an absolute path and a
   non-empty matching selection, with user-visible errors. Kept.
5. **Storage writes**: Godot writes atomically (random temp file, Unix
   `0600`, rename) and refuses to save over a corrupt profile; iced
   overwrites in place and silently resets unreadable data. Godot wins;
   the iced behaviour is a data-loss defect and is not reproduced.
6. **Repository size display**: the GitHub `size` field is KiB. Godot
   displays `humanize_size(size * 1024)`; iced prints it as "MB"/"GB"
   (wrong by 1024×). Godot wins; the iced defect is not reproduced.
7. **Partial API failures**: Godot tolerates failed repo/org/event
   requests with warnings and reuses previous data when refreshing the
   same account; iced fails the whole load. Godot wins.
8. **Dashboard events**: shown by Godot, absent in iced. Shown.
9. **Owner filter control**: present in Godot; iced keeps the state but
   renders no owner picker. The picker is kept.
10. **Window**: Godot 1200×800, minimum 800×600. iced 1280×800.
    Godot wins.

## Intentional completions (not behavioural changes to working features)

- `settings.notifications` exists in the UI and profile in both
  implementations but never sends a notification. The GPUI build keeps
  the setting and additionally sends a best-effort desktop notification
  when a backup finishes (failures are logged, never fatal). Recorded
  in the parity matrix as F57 so it is not mistaken for original
  behaviour.
- `settings.autoBackup` (enabled/schedule/time/lastRun) is stored in
  the profile but has no UI and no scheduler in either implementation
  (README: "Scheduled backups are not yet implemented"). The data is
  round-tripped unchanged; no scheduler is invented in this migration.

## Baseline build/run state (this machine, 2026-12-27)

- Host: Aurora (Fedora 45 remix), aarch64, Wayland session, git 2.98.0.
- `godot` is **not installed** on this machine and no Rust toolchain or
  C compiler was present at audit time, so neither the Godot app nor
  the iced app was executed here before migration. The Godot end-to-end
  suite (`tests/migration.py`) therefore has no local pre-migration
  result; its checks are instead ported to the Rust test suite against
  the same loopback fixture (`tests/github_fixture.py`), which is the
  stronger regression net because it runs in CI. This gap is recorded
  honestly rather than back-filled.
- Existing reference screenshots: `screenshots/img1..5.png` (Godot UI).
- Working tree was clean at `cd79d8a`; no uncommitted user work existed.

## Known original limitations (carried over, documented)

From README and source: token stored as plaintext JSON (mitigated only
by `0600` permissions on Unix); scheduled backups inert; an existing
matching clone is updated in place rather than re-cloned. The profile
format is unchanged by this migration so users can downgrade; moving
the token to an OS keychain is future work, noted in
[known-limitations.md](known-limitations.md).
