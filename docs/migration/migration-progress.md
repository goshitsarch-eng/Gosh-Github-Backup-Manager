# Migration progress

Branch `rust-gpui-migration` · Baseline tag `pre-gpui-migration-baseline`
(`cd79d8a`) · Started 2026-12-27.

| Stage | Status | Notes |
|---|---|---|
| 1. Audit + baseline | Done | All original sources read; audit, parity matrix (F01–F67), tech baseline, architecture, roadmap written. Godot wins conflicts; two iced defects documented as not reproduced. Neither original could be executed on this machine (no Godot/Rust toolchain at audit time) — see audit §baseline. |
| 2. Workspace skeleton | Next | Needs toolchain container (host has no cc/sudo); toolbox route. |
| 3. gosh-core | Not started | |
| 4. gosh-services | Not started | |
| 5. GPUI foundation | Not started | |
| 6. Pages | Not started | |
| 7. Platform + packaging + CI | Not started | |
| 8. Hardening + acceptance | Not started | |

## Open risks / blockers

- Dev host (Fedora 45 remix, aarch64) has no compiler and no sudo;
  builds happen in a toolbox/container and in CI. GUI runs use the
  host Wayland session.
- GPUI 0.3.0 is pre-1.0; APIs are verified against the vendored crate
  source at build time, never from memory.
- Context7 MCP was registered for future sessions (user sign-in
  pending); this session uses gpui.rs + vendored sources.
