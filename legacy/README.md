# Legacy implementations

Frozen references for the Rust + GPUI migration. Recoverable,
read-only; do not develop here.

- `iced/` — the Rust + iced 0.13 application (v2.1.0), moved from the
  repository root with history preserved. It reads shared files from
  `legacy/assets` (symlink to repo `assets/`). The exact pre-migration
  tree is tag `pre-gpui-migration-baseline`.
- The Godot 4.7.2 application stays in `desktop/` at the repo root
  because its test suite (`tests/migration.py`) and export scripts
  reference that path.

Behavioural decisions taken from these implementations are recorded in
`docs/migration/original-application-audit.md`.
