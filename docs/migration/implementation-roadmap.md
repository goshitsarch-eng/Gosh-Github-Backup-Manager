# Implementation roadmap

Each stage lands as its own commit(s) on `rust-gpui-migration` with
tests green. Status lives in migration-progress.md.

1. **Audit + baseline** — this documentation set, branch + tag. ✔ (this commit)
2. **Technology + workspace skeleton** — rust-toolchain.toml, workspace,
   legacy iced moved to `legacy/iced/`, GPUI hello-window proof on the
   dev machine (compile + run + screenshot).
3. **gosh-core** — profile format + defaults + tolerant parsing,
   GitHub types, filtering/sorting/selection, planning/validation,
   wildcard/base64/size helpers. Unit + golden-fixture tests.
4. **gosh-services** — store (atomic IO), HTTP/GitHub/OAuth, git CLI,
   archive, backup engine, notify. Integration tests port
   `tests/migration.gd` against `tests/github_fixture.py`.
5. **GPUI foundation** — tokens, components (text input first), shell,
   navigation, dialogs.
6. **Pages** — Auth, Dashboard, Repositories, Backup
   (Options/Progress/History), Settings, About; close-during-backup.
7. **Platform + packaging** — icons/metadata, scripts, deb/rpm/flatpak
   updates, macOS bundle + Windows zip, CI (fmt/clippy/test/build on
   Linux x86_64+aarch64, Windows, macOS), license/audit checks.
8. **Hardening** — resize/scale matrix, keyboard-only pass, stress
   (large repo lists, repeated launch/quit), performance measurements,
   independent review, final acceptance report.
