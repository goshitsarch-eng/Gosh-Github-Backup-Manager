> **A record of December 2026.** It describes the interface that was replaced
> by GoshUI-GPUI. For what is true now, see [Architecture](../ARCHITECTURE.md).

# Architecture (Rust + GPUI)

## Workspace layout

```text
Cargo.toml                  virtual workspace + [patch] entries (GPUI Linux fixes)
Cargo.lock                  committed
rust-toolchain.toml         Rust 1.101.0, rustfmt + clippy
crates/
  gosh-core/                pure domain types + rules, std + serde + time only
  gosh-services/            IO services on std threads: http, github, oauth,
                            git CLI, zip archive, backup engine, profile store,
                            notifications
  gosh-app/                 GPUI binary `gosh-github-backup-manager`
    src/theme.rs            design tokens (the only place raw visual values live)
    src/components/         text_input, button, checkbox, dropdown, stepper,
                            tabs, progress, dialog, table, scroll
    src/pages/              auth, dashboard, repositories, backup, settings, about
    src/app.rs              AppState + intents (no rendering logic)
desktop/                    legacy Godot app, kept as behavioural reference
legacy/iced/                legacy Rust/iced app (moved, history preserved)
tests/                      original Godot test suite + loopback GitHub fixture
docs/migration/             this migration's documentation
packaging/, scripts/        updated for the Rust binary (see roadmap)
```

## Dependency rules

- `gosh-core` depends on nothing UI- or IO-related; it holds the profile
  format, GitHub data types, filtering/sorting/selection rules, backup
  planning/validation, wildcard matching, base64. Everything testable
  without a window, a network, or a disk lives here.
- `gosh-services` depends on `gosh-core` (+ ureq, zip, serde, time,
  dirs). All functions are synchronous and are called on worker
  threads; long operations take a progress callback and a cancellation
  flag (`Arc<AtomicBool>`). Secrets are redacted at this layer and
  never logged.
- `gosh-app` depends on both + gpui/gpui_platform. It owns entities,
  focus, windows and rendering only. Page code reads `AppState` and
  emits intents; state transitions live in `app.rs` methods that, where
  possible, delegate decisions to `gosh-core`.
- UI→services calls go through one helper that runs the closure on a
  fresh thread and returns results over a bounded `async-channel`;
  the UI thread never blocks on IO. Auth flows carry a generation
  counter exactly like the original, so stale async results are dropped.

## Error handling

One error type per layer: `gosh_core` validation errors are plain
values; `gosh_services::Error` is a `thiserror`-free hand-written enum
with user-presentable messages (original strings preserved verbatim
where users could see them). No `unwrap`/`expect` in production paths
(enforced by review + clippy pedantic-adjacent lints where cheap);
worker-thread panics are caught at the thread boundary and surfaced as
errors instead of hanging the UI.

## GoshUI readiness (Phase 2 preparation, no GoshUI code)

All colours, spacing, radii, font sizes, control heights and focus
styles are tokens in `gosh-app/src/theme.rs`; components take tokens,
never literals. Replacing the presentation layer later means swapping
`components/` + tokens. See future-goshui-integration.md.
