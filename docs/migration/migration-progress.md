# Migration progress

Branch `rust-gpui-migration` · Baseline tag `pre-gpui-migration-baseline`
(`cd79d8a`) · Started 2026-12-27.

| Stage | Status | Notes |
|---|---|---|
| 1. Audit + baseline | Done | All original sources read; audit, parity matrix (F01–F67), tech baseline, architecture, roadmap written. Godot wins conflicts; two iced defects documented as not reproduced. At audit time neither original could be executed here; the Godot suite was later run in the build container with a downloaded Godot 4.7.2: 32 checks, 0 failures (see testing-report). |
| 2. Workspace skeleton | Done | GPUI 0.3.0 proof window compiled+ran on host Wayland (evidence/gpui-hello-proof.png); workspace builds, clippy -D warnings and tests green in the gosh-build container; legacy iced moved to legacy/iced. Build cmd: podman exec gosh-build cargo ... (toolchain + deps persist in container/volumes). GUI checks should use a nested headless compositor — the host desktop is in active use. |
| 3. gosh-core | Done | Profile format + defaults + corrupt handling, GitHub types, filter/sort, planning/validation, wildcard + base64, Godot-exact humanize_size. 31 unit tests, clippy -D warnings clean. Parity: F15,F20-F22,F24,F32,F50,F53,F56 Tested. | |
| 4. gosh-services | Done | Atomic profile store, ureq GitHub/OAuth client, scoped git CLI auth, ZIP engine and backup engine implemented. 12 service unit tests + 7 ported e2e checks pass (loopback GitHub fixture, real git origin: full clone, ZIP excludes/content, update, mirror + update, partial failure, cancellation, occupied-folder preservation, history persistence). | |
| 5. GPUI foundation | Done | Theme tokens from Godot palette, custom TextInput entity (selection/IME/clipboard/secret/horizontal scroll), keyboard-operable buttons/checkboxes/dropdowns/steppers, confirm overlay, bundled Inter font. | |
| 6. Pages | Done (interaction caveat) | All six pages screenshot-verified against the loopback fixture (evidence/gpui-*.png, light+dark, 820×620). Two defects found+fixed (row widths, post-login focus). Click-driven e2e still outstanding — synthetic input does not attach in headless sway; see testing-report. | |
| 7. Platform + packaging + CI | Done (unexecuted in CI) | Rust export/bundle/ZIP scripts, deb/rpm/flatpak on Cargo, Windows icon resources, CI matrix (Linux x64/arm64, Windows x64 + arm64 check, macOS + Intel check, audit/deny). Branch unpushed, so no CI run exists yet. |
| 8. Hardening + acceptance | Done — verdict INCOMPLETE | cargo-deny/audit clean (1 documented ignore), performance measured (software rendering), independent review done (2 medium bugs fixed), final-acceptance-report.md written. Remaining before release: push + green CI, driven GUI pass on a real desktop, packaged install checks. |

## Open risks / blockers

- Dev host (Fedora 45 remix, aarch64) has no compiler and no sudo;
  builds happen in a toolbox/container and in CI. GUI runs use the
  host Wayland session.
- GPUI 0.3.0 is pre-1.0; APIs are verified against the vendored crate
  source at build time, never from memory.
- Context7 MCP was registered for future sessions (user sign-in
  pending); this session uses gpui.rs + vendored sources.
