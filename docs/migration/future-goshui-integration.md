# Future GoshUI Integration (Phase 2 — not in this migration)

GoshUI was deliberately **not** integrated here: there is no
GoshUI dependency, fork or vendored copy. This document records
where Phase 2 plugs in so it becomes a presentation swap, not a
rewrite.

## Current presentation architecture

- `crates/gosh-core` — profile/settings, GitHub domain types,
  filtering/sorting/planning. No GPUI dependency.
- `crates/gosh-services` — profile store, GitHub HTTP, OAuth device
  steps, git CLI, ZIP, backup engine, notification. No GPUI
  dependency; consumed through plain Rust APIs and event enums.
- `crates/gosh-app` — the only GPUI code:
  - `src/theme.rs` — every visual token (palette for light/dark,
    font family/sizes, spacing scale, radii, control/row/sidebar
    sizes, focus ring). Pages and components reference tokens, not
    literals (a handful of one-off sizes remain in `pages.rs`).
  - `src/components/` — reusable controls: `TextInput` entity
    (selection/IME/clipboard/secret/scrolling) plus button,
    checkbox, dropdown, stepper, card, tabs, confirm-overlay
    builders in `components/mod.rs`.
  - `src/app.rs` — `AppView`: application state and async wiring
    (login/OAuth/backup generation guards, close interception).
  - `src/pages.rs` — per-page layout composed from the components.

## Phase 2 replacement points

1. **Tokens**: map GoshUI's token set onto `theme.rs` (or replace
   `Palette::for_appearance` with a GoshUI theme provider). The
   light/dark/system selection logic in `AppView` can stay.
2. **Controls**: swap the `components/mod.rs` builders one by one
   (button → checkbox → dropdown → stepper → tabs → card). Each
   builder has a narrow signature (label/state/callback), so call
   sites in `pages.rs` should barely change.
3. **Text input**: `TextInput` implements GPUI's `EntityInputHandler`
   directly. A GoshUI text field can wrap or replace it, but must
   preserve: secret masking with bullet rendering, IME marked
   text, selection/clipboard actions, horizontal scroll-to-caret,
   and Enter-to-submit emission.
4. **Tables**: the repositories/progress lists are `uniform_list`
   rows built in `pages.rs`; a GoshUI table component would take
   over `repo_row`/`progress_row` plus the header builders.
5. **Dialogs**: the confirm overlay is rendered by `AppView` from a
   `Confirm` state struct (title/body/labels/callback) — a direct
   match for a GoshUI dialog component.

## What should not change in Phase 2

- `gosh-core`/`gosh-services` APIs, the profile format, and the
  `AppView` async state machine (generations, backup control,
  close-request flow).
- Keyboard contracts: focus order, Enter/Space activation, arrow
  keys in dropdowns/steppers, Escape closes dropdown/dialog.

## Risks to check when Phase 2 starts

- GPUI version drift between this app (pinned 0.3.0) and GoshUI's
  target GPUI — budget for a joint GPUI bump first.
- Token mismatches (e.g. GoshUI radii/spacing scales) are expected
  to change pixel metrics; re-run the screenshot evidence set in
  `docs/migration/evidence/` as the visual baseline.
