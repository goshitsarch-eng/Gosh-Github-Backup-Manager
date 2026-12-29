> **A record of December 2026.** It describes the interface that was replaced
> by GoshUI-GPUI. For what is true now, see [Modernization report](../MODERNIZATION-REPORT.md).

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
  - `src/theme.rs` — the central tokens: the light/dark `Palette`
    (ground/panel/ink/muted/accent/edge/danger), font family and
    weights, radii, and control/row/sidebar sizes. Text sizes,
    column widths and fixed list heights are still literals at the
    call sites in `pages.rs`/`app.rs` (dozens of `px(…)`), so
    Phase 2 token work includes harvesting those, not just
    swapping this file.
  - `src/components/` — `TextInput` entity
    (selection/IME/clipboard/secret/scrolling) in
    `text_input.rs`, plus a tooltip view in `mod.rs`. The button,
    checkbox, dropdown, stepper, card and confirm-overlay
    builders are **methods on `AppView` in `src/app.rs`**, wired
    directly to `UiAction`/`dispatch` — extracting them into
    standalone controls is part of Phase 2. Checkbox rendering is
    also inlined twice more in `pages.rs` (table rows, grid cards).
  - `src/app.rs` — `AppView`: application state and async wiring
    (login/OAuth/backup generation guards, close interception)
    plus the control builders above.
  - `src/pages.rs` — per-page layout composed from the components.

## Phase 2 replacement points

1. **Tokens**: map GoshUI's token set onto `theme.rs` (palette
   choice today is the free fn `palette_for` in `app.rs` over
   `Palette::light/dark` + `theme::appearance_is_dark`). The
   light/dark/system selection logic in `AppView` can stay.
2. **Controls**: first extract the `AppView` builders in `app.rs`
   (button → checkbox → dropdown → stepper → card) into
   standalone controls decoupled from `UiAction`, then swap them
   one by one. Their signatures today take `&self`/`Context<Self>`
   and a `UiAction`, so call sites in `pages.rs` will change.
3. **Text input**: `TextInput` implements GPUI's `EntityInputHandler`
   directly. A GoshUI text field can wrap or replace it, but must
   preserve: secret masking with bullet rendering, IME marked
   text, selection/clipboard actions, horizontal scroll-to-caret,
   and Enter-to-submit emission.
4. **Tables**: the repositories/progress/verify lists are
   `uniform_list` rows built inline in `pages.rs`; a GoshUI table
   component would take over those row closures plus the headers.
5. **Dialogs**: the confirm overlay is rendered by `AppView` from
   a `ConfirmKind` enum (fixed title/body per kind, Cancel/OK) —
   a close match for a GoshUI dialog component.

## What should not change in Phase 2

- `gosh-core`/`gosh-services` APIs, the profile format, and the
  `AppView` async state machine (generations, backup control,
  close-request flow).
- Keyboard contracts: focus order, Enter/Space activation, arrow
  keys move between dropdown options, Escape closes
  dropdown/dialog/drawer, Tab is trapped inside the confirm dialog.

## Risks to check when Phase 2 starts

- GPUI version drift between this app (pinned 0.3.0) and GoshUI's
  target GPUI — budget for a joint GPUI bump first.
- Token mismatches (e.g. GoshUI radii/spacing scales) are expected
  to change pixel metrics; re-run the screenshot evidence set in
  `docs/migration/evidence/` as the visual baseline. Note several
  baseline images predate the current layouts (dashboard Insights
  card, Settings auto-backup card, repositories preset/view rows)
  and all native X11 captures are light-theme — recapture before
  treating them as a baseline.
