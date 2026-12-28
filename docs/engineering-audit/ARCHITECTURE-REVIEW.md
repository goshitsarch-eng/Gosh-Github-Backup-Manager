# Architecture review

The three-crate split held up under full reads:

- **`gosh-core`** — profile format, GitHub types, search/filter/
  sort, backup planning. Pure except `plan::backed_up_ids` path
  probing (now called out in the crate docs; its caller moved off
  the UI thread). No new layer justified itself anywhere.
- **`gosh-services`** — synchronous IO on caller-owned threads:
  HTTP (ureq), account loading, backup/verify engines, ZIP,
  profile store, OAuth, notifications. Error contract is
  user-facing `String`s by design (both originals); replacing it
  with typed errors would churn every call site for no user gain.
- **`gosh-app`** — one root `AppView` entity owning all state,
  `UiAction` dispatch, GPUI builders in `app.rs`, pages in
  `pages.rs`, one reusable `TextInput` component.

## What the audit changed architecturally (small, deliberate)

1. **Coverage scan thread** (`refresh_coverage`): filesystem
   probing moved from the UI thread to a worker with a generation
   counter; stale results are discarded. This follows the app's
   existing thread+channel pattern rather than adding an executor.
2. **Cancellable account load**: `fetch_account` polls an
   `AtomicBool` between pages; the app cancels the previous flag
   on every auth-generation bump (`bump_auth_generation`).
3. **Close gating** extended from backups to verify/restore so
   window close cannot orphan git children (`quit_after_*` flags).
4. **Restore staging**: clone into `.partial-*` sibling + origin
   rewrite + rename — mirrors the backup clone design.

## What was intentionally left alone

- Single-entity UI state and full-tree `cx.notify()` rendering:
  correct and fast enough at this scale; the wasteful parts were
  per-frame recomputations, fixed locally (see GPUI-AUDIT).
- Engine snapshot cloning (`Vec<BackupRow>` per emit) with
  bounded(1)+try_send coalescing: bounded, lock-free consumer
  side; verified by `verify_emissions` tests.
- `String` service errors, hand-rolled base64/date/CSV modules:
  small, tested, dependency-free; the audit hardened them rather
  than swapping in crates (one exception: `getrandom`, already in
  the tree, now named directly for OS CSPRNG temp names).
- Godot + iced trees remain first-class citizens sharing the
  profile; no format field was removed or repurposed. Additions
  (preset `extra` maps, history id suffix) are backward
  compatible: older versions ignore unknown preset keys (they
  re-serialize presets from known fields — a pre-existing
  downgrade nuance, now at least not worsened by the Rust side).
