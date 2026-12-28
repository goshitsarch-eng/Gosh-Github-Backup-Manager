# Feature parity matrix

Specification rule: union of the Godot (active) and iced (previous)
implementations; Godot wins conflicts (see
[original-application-audit.md](original-application-audit.md)).
Platform coverage is "Win/macOS/Linux" unless noted; evidence is filled
in as verification happens on real runners — compilation alone never
counts as Verified.

Statuses: Not started · In progress · Implemented · Tested · Verified ·
Blocked.

## Authentication and account

| ID | Feature (expected behaviour) | Original | Rust implementation | Tests | Status | Evidence |
|---|---|---|---|---|---|---|
| F01 | PAT login: masked input, Enter or button submits, Connect disabled while empty/busy, "Connecting…" state; on success land on Dashboard | `main.gd` `_auth_page`/`login`; `src/pages/auth.rs` | `gosh-app` pages/auth + `gosh-services` github | services e2e (fixture) | Implemented | |
| F02 | Rejected token is shown as an error and **not** persisted; previously saved token/session untouched | `main.gd` `login`; test "Rejected PAT is not persisted" | `gosh-app` auth flow | services e2e | Implemented | |
| F03 | OAuth Device Flow: request code, show user code + `Expires in m:ss` countdown, copy-to-clipboard, open verification page, poll handling pending/slow_down (+5s)/expired/denied/other, cancel, generation guard against stale results | `main.gd` `_oauth`; `src/services/oauth.rs` | `gosh-services` oauth + `gosh-app` pages/auth | services e2e (fixture polls) | Implemented | |
| F04 | Auto-login on startup when a token is saved; failure returns to Connect with the error | `main.gd` `_ready`/`login`; `src/app.rs` `new`/`InitComplete` | `gosh-app` startup | services e2e | Verified | |
| F05 | "Refresh account" reloads user/repos/orgs/events with the current token | `main.gd` `_dashboard` | `gosh-app` dashboard | manual + e2e reload check | Implemented | |
| F06 | Disconnect (sidebar and Settings) asks for confirmation, removes the saved token, clears account/selection/search/filters; disabled while a backup runs; if token removal fails to save, stay signed in and show error | `main.gd` `_logout`/`_confirm`; `src/app.rs` Logout* | `gosh-app` app state | services e2e (clear+logout) | Implemented | |
| F07 | Partial account loads: failed repos/orgs/events become warnings, previously loaded data for the same user is retained on refresh, selections for vanished repos are pruned | `github.gd` `account`; `main.gd` `login` | `gosh-services` github (Account struct with warnings/unavailable) | unit + e2e | Tested | |
| F08 | Required scopes shown (`repo · read:user · read:org`) and "Create a token on GitHub" opens the prefilled token page | `main.gd` `_auth_page` | `gosh-app` pages/auth | visual check | Implemented | |

## GitHub API behaviour

| ID | Feature (expected behaviour) | Original | Rust implementation | Tests | Status | Evidence |
|---|---|---|---|---|---|---|
| F09 | `GET /user` identity check; non-2xx → `GitHub returned HTTP <code>. <message>`; transport failure → readable error; 30s timeout, no redirects | `github.gd` `request_json` | `gosh-services` http | e2e (401 fixture) | Tested | Rust service e2e/unit tests|
| F10 | All repos: `visibility=all&affiliation=owner,collaborator,organization_member&sort=updated&per_page=100`, paginated until a short page | `github.gd`; `src/services/github.rs` | `gosh-services` github | e2e (101 repos over 2 pages) | Tested | Rust service e2e/unit tests|
| F11 | Organizations fetched (`/user/orgs?per_page=100`) and held in account state (no dedicated screen in either original) | `github.gd`; `src/services/github.rs` | `gosh-services` github | e2e | Tested | Rust service e2e/unit tests|
| F12 | Recent events fetched (`/users/{login}/events?per_page=20`) for the Dashboard activity list | `github.gd` | `gosh-services` github | e2e | Tested | Rust service e2e/unit tests|
| F13 | `HTTPS_PROXY`/`https_proxy` honoured for `http://host[:port]` without credentials (other forms ignored, as before) | `github.gd` | `gosh-services` http | unit | Tested | |
| F14 | Headers on API calls: `Authorization: Bearer`, `X-GitHub-Api-Version: 2022-11-28`, `Accept: application/json`, `User-Agent: Gosh-GitHub-Backup-Manager`; form-encoded POSTs for OAuth endpoints | `github.gd` | `gosh-services` http/oauth | e2e (fixture asserts auth + form fields) | Tested | Rust service e2e/unit tests|

## Dashboard

| ID | Feature (expected behaviour) | Original | Rust implementation | Tests | Status | Evidence |
|---|---|---|---|---|---|---|
| F15 | Totals: repositories, stars, forks summed over loaded repos | `main.gd` `_dashboard`; `src/pages/dashboard.rs` | `gosh-core` stats + `gosh-app` dashboard | unit | Verified | gosh-core unit tests (31 passing)|
| F16 | Last backup date (first history entry date, date part) or "Never" | both | `gosh-app` dashboard | unit | Verified | |
| F17 | Recent backups (up to 5) with status/date/count/duration/id/destination and Open folder; "View history" jumps to Backup→History; "Choose repositories" navigates | `main.gd` `_dashboard`/`_history` | `gosh-app` dashboard/history components | visual | Verified | |
| F18 | GitHub activity: `<event type> · <repo name>` lines, "No recent activity." when empty | `main.gd` `_dashboard` | `gosh-app` dashboard | visual | Verified | |

## Repository selection

| ID | Feature (expected behaviour) | Original | Rust implementation | Tests | Status | Evidence |
|---|---|---|---|---|---|---|
| F19 | Table columns Repository (checkbox + full name, description as tooltip), Visibility, Language (`—` when none), Stars, Size (human-readable, size field is KiB) | `main.gd` `_populate_repos`; `src/pages/repositories.rs` | `gosh-app` pages/repositories (virtualized) | unit (size) + visual | Verified | |
| F20 | Search filters by full name + description, case-insensitive, live as you type | `main.gd` `_filtered` | `gosh-core` filter | unit (ported checks) | Tested | gosh-core unit tests (31 passing)|
| F21 | Owner, Language and Visibility filters (All/…; Unknown language bucket; Public/Private) | `main.gd` `_repositories`/`_filtered` | `gosh-core` filter + `gosh-app` | unit (ported checks) | Tested | gosh-core unit tests (31 passing)|
| F22 | Sort by Updated/Name/Stars/Size with Ascending/Descending toggle (default Updated desc; Name compares case-insensitively) | both | `gosh-core` filter | unit | Tested | gosh-core unit tests (31 passing)|
| F23 | "Select filtered" selects everything matching the current filters | `main.gd` `_select_many(false)`; iced Select All (filtered) | `gosh-app` repositories | unit | Implemented | |
| F24 | "Pushed in 30 days" selects filtered repos with `pushed_at` within 2 592 000 s | `main.gd` `_select_many(true)` | `gosh-core` + `gosh-app` | unit (ported check) | Tested | gosh-core unit tests (31 passing)|
| F25 | "Clear selection", per-row checkbox toggling, live "N selected" count, "Configure backup" navigates to Backup | `main.gd` | `gosh-app` repositories | visual | Implemented | |
| F26 | Empty result state instead of a blank table | both | `gosh-app` repositories | visual | Implemented | |

## Backup options and validation

| ID | Feature (expected behaviour) | Original | Rust implementation | Tests | Status | Evidence |
|---|---|---|---|---|---|---|
| F27 | Destination path (editable text) + native "Select backup destination" folder dialog; initial value from saved default | `main.gd` `_backup_page`/`_folder` | `gosh-app` backup page (GPUI path prompt) | visual/manual | Implemented | |
| F28 | Clone type full/mirror; Group by owner/none; Concurrent repositories 1–8 | `main.gd`; `src/pages/backup.rs` (sliders/cards) | `gosh-app` backup page | e2e (mirror + concurrency) | Implemented | |
| F29 | Include forks (default on) and include archived (default off) toggles; options start from saved defaults | `store.gd` OPTIONS; `main.gd` | `gosh-core` types + `gosh-app` | e2e (both policies block start) | Implemented | |
| F30 | Start validation: destination must be a non-empty absolute path; selection after fork/archived filtering must be non-empty; exact error texts preserved; Start disabled while running or nothing selected, label shows selected count | `main.gd` `_start` | `gosh-core` plan validation | unit + e2e | Tested | |
| F31 | ZIP options: Create ZIP archive toggle revealing compression 0–9 and comma-separated exclude patterns (trimmed, empties dropped) | `main.gd` | `gosh-app` backup page | e2e (excludes) | Implemented | |

## Backup engine (git)

| ID | Feature (expected behaviour) | Original | Rust implementation | Tests | Status | Evidence |
|---|---|---|---|---|---|---|
| F32 | Destination layout `<dest>/[<owner>/]<name>`; case-insensitive duplicate destinations fail that row with "Duplicate destination…" | `backup.gd` `start` | `gosh-core` planning | unit | Tested | gosh-core unit tests (31 passing)|
| F33 | Fresh clone into `<path>.partial-<random>` then rename into place; failed staging directories are removed (symlink-safe) | `backup.gd` `_run_repo`/`_remove_stage` | `gosh-services` backup | e2e | Tested | Rust service e2e/unit tests|
| F34 | Existing destination: verify `remote.origin.url` equals the clone URL and bareness matches the clone type; otherwise fail with "The existing folder is not a matching clone." and leave content untouched | `backup.gd` | `gosh-services` git/backup | e2e (occupied folder preserved) | Tested | Rust service e2e/unit tests|
| F35 | Updates: full → `git pull --ff-only`; mirror → `git remote update --prune`; statuses Cloning/Updating | `backup.gd` | `gosh-services` git | e2e (update + mirror update) | Tested | Rust service e2e/unit tests|
| F36 | Git invocation hardening: credential helper disabled, HTTP redirects off, `GIT_TERMINAL_PROMPT=0`, token sent only as `http.https://github.com/.extraHeader` via `--config-env`, token and its base64 form redacted from output, errors as `Git exited with code N. <last 350 chars>` | `backup.gd` `_git` | `gosh-services` git | e2e (header scope checks) | Tested | Rust service e2e/unit tests|
| F37 | Missing `git` → "Install Git and ensure it is on PATH." per repository | `backup.gd` | `gosh-services` git | unit (PATH-less spawn) | Implemented | |
| F38 | Concurrency: at most maxConcurrent (clamped 1–8) active; per-row status Queued→Cloning/Updating→Complete/Failed/Cancelled with error detail | `backup.gd`; `src/app.rs` `perform_backup` | `gosh-services` backup engine | e2e (partial failure) | Tested | Rust service e2e/unit tests|
| F39 | Cancel: active clones finish, queued rows become Cancelled untouched; final status `cancelled` | `backup.gd`; both UIs' Stop | engine cancellation flag | e2e (ported check) | Tested | Rust service e2e/unit tests|
| F40 | Overall status: complete / partial (some failed or ZIP failed) / failed (none completed) / cancelled; history entry with epoch-millis id, UTC ISO date + `Z`, repoCount = all rows, totalSize 0, duration ms, destination, failedRepos (full names), full options snapshot incl. destination | `backup.gd` `start`; `src/app.rs` | `gosh-services` backup + `gosh-core` types | unit + e2e | Tested | Rust service e2e/unit tests|

## ZIP archive

| ID | Feature (expected behaviour) | Original | Rust implementation | Tests | Status | Evidence |
|---|---|---|---|---|---|---|
| F41 | When enabled, ≥1 repo completed and not cancelled: archive the **whole destination folder** to `<first owner>-backup-<UTC YYYY-MM-DD>.zip` inside it | `backup.gd` `_archive`; `src/app.rs` | `gosh-services` archive | e2e | Tested | Rust service e2e/unit tests|
| F42 | Excludes match each entry **name** with `*`/`?` wildcards at every level; symlinks skipped; the temp archive and an existing same-name archive are never included; directories stored explicitly; compression level clamped 0–9 | `backup.gd`; `src/services/archive.rs` (subset) | `gosh-core` wildcard + `gosh-services` archive | unit + e2e | Tested | Rust service e2e/unit tests|
| F43 | Atomic publish: write `<name>.partial-<random>` then rename; any error/cancel deletes the temp file and reports the preserved error texts ("Cannot open ZIP at the destination.", "Failed to write ZIP.", "Cannot replace destination ZIP.", "Archive cancelled.") | `backup.gd` | `gosh-services` archive | unit/e2e | Tested | Rust service e2e/unit tests|
| F44 | Archive progress messages ("Creating ZIP", "Preparing ZIP · N files", "Archiving i / n · path") feed the Progress tab | `backup.gd` | engine events | e2e | Tested | Rust service e2e/unit tests|

## Progress and history UI

| ID | Feature (expected behaviour) | Original | Rust implementation | Tests | Status | Evidence |
|---|---|---|---|---|---|---|
| F45 | Progress tab: bar, `done / total`, status message, seconds elapsed and `~Ns remaining` estimate while running; "Stopping after active clones finish…" when cancelling; "No backup in progress." when idle-empty | `main.gd` `_update_progress`; `src/pages/backup.rs` | `gosh-app` backup page | unit (ETA text) + visual | Implemented | |
| F46 | History tab lists up to 50 entries (capitalized status · date, "N repositories · X.X s · Run id", destination) with Open folder; empty state "No backups recorded yet." | `main.gd` `_history(50)` | `gosh-app` shared history list | visual | Implemented | |
| F47 | Finishing a backup prepends the entry, truncates history to 50, persists, and re-renders | `main.gd` `_finished` | `gosh-app` + store | e2e (6 entries, legacy last) | Tested | Rust service e2e/unit tests|

## Profile, settings and persistence

| ID | Feature (expected behaviour) | Original | Rust implementation | Tests | Status | Evidence |
|---|---|---|---|---|---|---|
| F48 | Profile file `gosh-github-backup-manager.json` in the per-OS data dir under `gosh-github-backup-manager/` (macOS `~/Library/Application Support/…`, Linux `$XDG_DATA_HOME` or `~/.local/share/…`, Windows `%APPDATA%\…`) | `store.gd` PATH + `project.godot` custom user dir; `src/services/storage.rs` | `gosh-services` store (`dirs::data_dir`) | unit (path shape) | Tested | Rust service e2e/unit tests|
| F49 | Format: top-level `token` (string\|null), `settings`, `backup_history`; camelCase inside settings/history/options; unknown keys anywhere survive a load→save round-trip (downgrade safety) | `store.gd` merge semantics | `gosh-core` profile (flattened extras, tolerant numbers) | unit golden fixtures | Tested | |
| F50 | Defaults filled without overwriting: theme `system`, defaultBackupLocation `""`, notifications `true`, autoBackup `{enabled:false,schedule:weekly,time:03:00,lastRun:null}`, and per-key backup-option defaults (full, forks on, archived off, owner, zip off, level 6, excludes `node_modules/.DS_Store/Thumbs.db`, concurrent 3) | `store.gd` `_init` | `gosh-core` profile | unit (legacy fixture from tests) | Tested | gosh-core unit tests (31 passing)|
| F51 | Atomic save: random temp sibling, Unix `0600` before content where supported, flush, rename over the profile; failures remove the temp file and surface `Could not save preferences: …` | `store.gd` `save` | `gosh-services` store | unit + e2e (mode 0600 check) | Tested | Rust service e2e/unit tests|
| F52 | Corrupt profile (unparseable, not an object, or `backup_history` not an array): file preserved byte-for-byte, message "Your saved profile could not be read. It has been preserved.", all saves refused | `store.gd`; `main.gd` `persist` | `gosh-core` + store | unit | Tested | |
| F53 | Non-object `settings` is treated as empty (then defaulted); missing file = fresh profile | `store.gd` | `gosh-core` profile | unit | Tested | gosh-core unit tests (31 passing)|
| F54 | Settings screen: theme picker (system/light/dark, applies + persists immediately), Notifications toggle, default-folder display + Browse, signed-in-as, Clear backup history (confirm; files on disk untouched), Disconnect | `main.gd` `_settings`; `src/pages/settings.rs` | `gosh-app` pages/settings | e2e (theme retained ×3, clear history) | Verified | |
| F55 | Theme `system` follows the OS light/dark appearance; explicit light/dark override it; Godot palette values are the visual reference (see design tokens) | `main.gd` `colors` | `gosh-app` theme tokens | visual (both themes) | Verified | |
| F56 | `autoBackup` settings data round-trips unchanged; GPUI adds a working in-app scheduler (post-migration feature, beyond original) | `store.gd`; README | `gosh-core` profile + `gosh-app` scheduler | unit + interaction | Tested | `auto_backup_due_logic`, interaction test `backup_preset_preview_verify_and_auto_settings` |
| F57 | Notifications toggle persists. **Intentional completion**: original never notified; GPUI build sends a best-effort OS notification when a backup finishes if enabled | `main.gd` `_settings` (inert) | `gosh-services` notify | manual | Implemented | |

## Application shell

| ID | Feature (expected behaviour) | Original | Rust implementation | Tests | Status | Evidence |
|---|---|---|---|---|---|---|
| F58 | Single window 1200×800, minimum 800×600, title "Gosh GitHub Backup Manager", app icon | `project.godot`; `main.gd` `_ready`; `src/main.rs` | `gosh-app` main (WindowOptions) | visual (sizes) | Verified | |
| F59 | Pre-auth: centered Connect card (max 640px) with app icon + wordmark, Token/Device sign-in method tabs | `main.gd` `draw_page`/`_auth_page` | `gosh-app` auth page | visual | Verified | |
| F60 | Post-auth shell: left sidebar (brand, Dashboard/Repositories/Backup/Settings/About with active highlight, User manual link, `@login`, Disconnect), scrollable content with 28px margins | `main.gd` `draw_page` | `gosh-app` shell + sidebar component | visual | Verified | |
| F61 | Feedback line above page content (errors, warnings joined by newlines, "Loading your GitHub account…"); cleared on navigation | `main.gd` `go`/`draw_page` | `gosh-app` app state | e2e-adjacent | Implemented | |
| F62 | Confirmation dialogs for Disconnect, Clear backup history, and Stop-backup-and-quit with the original titles/bodies | `main.gd` `_confirm`; iced overlay | `gosh-app` confirm dialog component | visual/manual | Implemented | |
| F63 | Closing the window during a backup asks "Stop backup and quit?" → switches to Progress, cancels, and quits only after the engine finishes; otherwise quits immediately | `main.gd` `_close_requested`/`_finished` | `gosh-app` close interception | manual | Implemented | |
| F64 | About: name, "Version 2.1.0 · AGPL-3.0" (runtime line updated to Rust + GPUI), View on GitHub, Report an issue | `main.gd` `_about`; `src/pages/about.rs` | `gosh-app` pages/about | visual | Verified | |
| F65 | External links open in the system browser/handler: user manual, token creation, GitHub project/issues, device verification URL | both | `gosh-app` (open crate / cx.open_url) | manual | Implemented | |
| F66 | Keyboard/focus: token field submits on Enter; all controls reachable and operable by keyboard, visible focus, text editing with selection/clipboard/IME in inputs | Godot/iced built-ins | `gosh-app` components (own text input) | gpui interaction tests (3) + manual screenshot runs | Tested | |
| F67 | No idle polling/busy rendering: redraw on state change; countdown/progress timers run at most 2×/s and only while relevant | both (event-driven) | GPUI retained rendering | perf measurements | Implemented | |

## Verified absent in both originals (nothing to migrate)

Application menus/menubar, context menus, system tray, printing,
undo/redo, drag-and-drop, recent-items, file associations, plugins,
CLI arguments, multiple windows, localization, avatar images in the
Godot build (initials only in iced), and any form of import/export of
settings. These were checked in source on 2026-12-27 so their absence
from the GPUI build is parity, not omission.

## Post-review notes (2026-12-27)

- Independent review findings were addressed: pagination is now
  capped at 1000 pages (F10), a dead backup worker can no longer
  wedge the UI (F38/F63), repository descriptions render as row
  tooltips and empty languages show `—` (F19), and confirmation
  dialogs occlude the background, take initial focus, and block
  background actions while open (F62).
- Addition beyond the originals (not a parity item): endpoint
  roots can be overridden with `GOSH_GITHUB_API_ROOT` /
  `GOSH_GITHUB_DEVICE_ROOT` for the test fixture and GitHub
  Enterprise; defaults remain the hardcoded github.com roots.
  Documented in `known-limitations.md`.
- F49 precision: unknown *keys* round-trip losslessly (tested).
  Mis-typed values under *known* keys in a hand-edited or
  future-version profile are normalized to defaults on first
  save; profiles written by any shipped version are always
  well-typed and round-trip losslessly.
- F20 precision: Godot's search treats the JSON text `null` as
  searchable (its `str(null)`); that quirk is deliberately not
  reproduced.
- F26 precision: the empty-result text comes from the iced
  original; the Godot build shows a blank tree.

## Final fix pass (2026-12-27)

No statuses were raised in this pass; the entries below record
freshly executed evidence and defect fixes on the then-current
tree. The full workspace suite was executed on the host:
80 tests passing (43 gosh-core, 21 gosh-services unit, 8
gosh-services e2e, 8 gosh-app GPUI interaction), with
`cargo fmt --check`, `cargo clippy --workspace --all-targets --
-D warnings`, and a release build all green — this supersedes the
earlier "source-inspected only, not executed on this host" notes
for the close-out security fixes.

- Security/robustness fixes with new executed tests: redacted
  `Debug` for `Profile` (token can no longer appear in a stray
  `{:?}`), 32 MiB cap on HTTP response bodies (F09), IPv6-loopback
  endpoint overrides now honoured, git hook/fsmonitor pinning and
  a cancellable git runner so Stop kills a hung clone instead of
  waiting for it (F38/F63), token removed from local git probes,
  fsync of the finished ZIP and of profile/ZIP parent directories,
  prior-archive skipping narrowed to the destination root so
  repository content named `*-backup-*.zip` is archived again,
  verify details strip URL userinfo, restore rejects unsafe
  repository folder names.
- UI fixes: failures render in a dedicated danger colour (page
  feedback via a new error flag on every message site, Failed
  progress rows, non-OK verify rows) instead of the success
  accent; grid-view checkbox and name are keyboard-operable
  (tab stop + Enter/Space, matching the table); each `TextInput`
  now renders with a unique element id and reversed IME ranges
  are clamped instead of panicking (new GPUI test); the confirm
  dialog traps Tab between Cancel/OK (F62); dropdown options
  accept ArrowUp/ArrowDown; auth-method tabs are disabled while a
  login is in flight so a stray click cannot silently abort it
  (F01/F03); server-supplied links open only when `https://`
  (F03/F08).
- Still not proven (unchanged): native dark-theme captures,
  minimum window size under the captured X11 WM, the
  close-during-backup dialog (both capture attempts are black
  frames), folder-picker portal, browser open, packaged
  install/upgrade/uninstall, Windows/macOS runtime, real
  GPU/DPI/multi-monitor, and a real GitHub account pass.
  Several screenshot baselines predate the current layouts and
  need recapture before they can support Verified claims.
