# Rust & GPUI research notes

Scope: only findings that changed (or deliberately did not change)
this codebase. Versions in play: Rust 1.101.0 (edition 2024),
GPUI 0.3.0 as published on crates.io (656-package tree; two
exact-revision git patches for `blade-graphics`/`cosmic-text`
already in `Cargo.toml`). GPUI documentation was consulted via
docs.rs (`gpui` 0.3.0 API docs) and, decisively, the vendored
0.3.0 sources in the local cargo registry — several behaviors
below are documented only in code comments there. Context7 served
current docs.rs content without a guaranteed 0.3.0 match, so every
API claim used here was re-verified against the 0.3.0 sources.

## Findings applied

1. **Keyboard click synthesis.**
   `gpui-0.3.0/src/elements/div.rs` (~l.3130): for a focused,
   clickable element GPUI registers key listeners that synthesize
   a `ClickEvent` (Keyboard button) on Enter/Space **key-up**,
   guarded by `focus_generation`. Application `on_key_down`
   dispatch for the same keys therefore double-fires — confirmed
   by a failing-then-passing interaction test. Fix: rely on
   synthesis; keep only ArrowUp/Down handling (dropdowns).

2. **`tab_stop` ≠ focusable.** `InteractiveElement::tab_stop()`
   only sets a flag; `focusable()`/`track_focus()`/`tab_index()`
   create the focus handle (div.rs ~l.812/833/1563). This
   workspace used `tab_stop(true)` alone everywhere, so custom
   controls were never focusable. Fix: `focusable()` at all seven
   tab-stop sites.

3. **AccessKit surface.** GPUI 0.3 re-exports
   `accesskit::{Role, Toggled, Orientation}` and `Div` offers
   `role/aria_label/aria_toggled/aria_expanded/aria_selected/
   aria_value/aria_placeholder` (div.rs ~l.1356+). Roles exist
   only on interactive (stateful) elements — plain heading divs
   cannot take `Role::Heading` without becoming stateful, so
   headings remain unannotated (documented in code).

4. **`debug_bounds` requires debug assertions**
   (test_context.rs doc: "Returns `None` in builds without
   `debug_assertions`"). This is why `cargo test --release`
   always failed the click tests. Fix without touching the
   shipped profile: `[profile.release-test] inherits="release"`
   with `debug-assertions=true`.

5. **Test-scheduler threading rule.** GPUI's deterministic test
   scheduler aborts when a foreground task is woken from a
   foreign thread ("local task dropped by a thread that didn't
   spawn it"). The app's std-thread + async-channel bridges are
   correct in production but cannot be harness-driven past the
   wake point; tests must stop at synchronous boundaries (done
   for auto-backup selection; noted for coverage).

6. **rustls providers.** With ureq `rustls-no-provider`, HTTPS
   needs an installed `CryptoProvider`. rustls 0.23.48+ deprecates
   `ring::default_provider()` to steer users to aws-lc-rs
   (post-quantum). This workspace deliberately pins ring, so the
   call is kept behind a scoped `#[allow(deprecated)]` with the
   rationale recorded; installation is now explicit instead of
   relying on feature unification.

7. **Edition 2024 / current std idioms already in use** (let-else,
   `is_some_and`, `div_ceil`, saturating arithmetic) are the right
   tools for the overflow class found; no edition or MSRV change
   was needed. `rust-version` now records the tested pin.

## Considered and rejected

- **Upgrading GPUI** past 0.3.0: no newer crates.io release line
  is used by this repo's lockfile; a git-rev jump would churn 656
  packages for no demonstrated defect. Rejected.
- **Replacing thread-per-operation services with GPUI's
  background executor**: the current `std::thread` + channel +
  generation-guard pattern is sound, testable without a window,
  and matches the migration parity design. Rejected.
- **Splitting the root `AppView` entity**: every `cx.notify()`
  re-renders sidebar+page, but measured render cost is small for
  this app's page sizes; the perf findings were fixable locally
  (cached keys, dedup, ticker gating) without re-architecture.
- **`panic = "abort"` / allocator swaps**: no evidence of need;
  memory investigations already rejected allocator interposition
  (`docs/performance/`).
