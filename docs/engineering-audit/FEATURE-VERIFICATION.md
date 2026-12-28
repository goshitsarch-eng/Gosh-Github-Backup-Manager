# Feature verification matrix

How each feature was exercised in this audit. "Harness" = GPUI
`#[gpui::test]` interaction tests driving the real view tree;
"E2E" = fixture loopback tests in `crates/gosh-services/tests/`;
"GUI" = real release binary launches (memory-bench runs + prior
evidence captures in `docs/migration/evidence/`).

| Feature | Expected | Method | Result |
| --- | --- | --- | --- |
| PAT sign-in (invalid token error text) | Godot error strings | E2E fixture | Pass |
| OAuth device flow (codes, polling states, expiry) | Pending → token; clamped timings | E2E fixture + unit clamps | Pass |
| Account load (user/repos/orgs/events, pagination, partial failures, cancel) | Sections warn independently; cancel stops paging | E2E + new cancel/oversize/org-pagination logic | Pass |
| Dashboard (stats, history, coverage) | Counts from account + profile | Harness + GUI evidence | Pass |
| Repositories: filter/search/sort/select (table + grid, columns, presets) | Structured terms, strict bounds intersect | Core tests + harness | Pass (semantics per FINDINGS F3) |
| Keyboard operation (Tab, Enter/Space, dropdown arrows, dialog/drawer focus) | Single activation; focus returns on close | New harness keyboard test; focus by inspection | Pass (was broken — F1) |
| Backup options (presets, estimate, free space, validation, plan preview) | Godot option model + errors | Harness + core `plan` tests | Pass |
| Backup run (workers, progress, pause/cancel, ZIP, history, notify) | Coalesced emissions; terminal exactly once | E2E fixture w/ real git + `verify_emissions` | Pass |
| Backup cancel mid-clone | Tree killed promptly, staging removed | Shim probe (out-of-tree) + e2e cancel case | Pass (Unix); Windows direct-child only |
| Verify (fsck, wrong-remote, missing, cancel) | Typed statuses incl. new Cancelled | E2E fixture | Pass |
| Restore (fresh clone from backup) | No clobber; origin = real remote | E2E incl. new origin assertion | Pass |
| History (record, retry-failed, export CSV, clear w/ confirm) | Format preserved; CSV safe vs formulas | Core tests + harness | Pass |
| Auto-backup scheduler | Due logic; **selection preserved** | Core due tests + new harness test | Pass (was clobbering — F8) |
| Settings (theme incl. system, defaults, notifications toggle) | Persist across restart in same JSON | Harness + profile round-trip tests | Pass |
| Profile integrity (corrupt file preserved & blocks saves, unknown keys kept) | No silent data loss | Store tests + new preset-extra test | Pass |
| Window lifecycle (close during backup/verify/restore, quit-after) | No orphaned children; quit completes | In-process paths tested; close gating by construction | Pass (GUI-level close not re-driven this session — user desktop in active use) |
| Launch/idle/shutdown ×5 (final binary) | Stable RSS/PSS, 0 % idle CPU, clean SIGTERM exit | memory-bench GUI runs | Pass (see PERFORMANCE-REPORT) |

Not exercised this session: real GitHub (network) sign-in,
Windows/macOS runtime, screen-reader behavior of the new
AccessKit annotations, deb/rpm/Flatpak installs. Each is stated
as such in PLATFORM-COMPATIBILITY and FINAL-REVIEW.
