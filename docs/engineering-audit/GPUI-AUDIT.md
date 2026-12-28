# GPUI audit

One root entity (`AppView`), stored subscriptions, detached
foreground tasks fed by bounded channels from std threads,
`uniform_list` for the repo table. The skeleton was sound — the
findings were in GPUI specifics that only surface from the
framework source.

## Keyboard & focus (the headline defect)

Custom controls used `.tab_stop(true)` without `.focusable()`,
so **no button, checkbox, dropdown option or repo row could ever
receive keyboard focus** — Tab reached only text inputs, the
root, and dialog buttons (which use `track_focus`). The manual
Enter/Space `on_key_down` handlers were therefore dead code that
would have double-fired the moment focus worked, because GPUI
synthesizes a click on key-up for focused clickables.

Fix: `focusable()` at all seven tab-stop sites; manual
Enter/Space dispatch removed (dropdown arrows kept); regression
test `keyboard_activation_toggles_once` drives a real
press+release pair and was observed failing pre-fix.

Focus management completed: dialog/drawer record the previously
focused handle, move focus into the surface on open, and restore
it on close (Cancel/Escape/Close/Clear-history confirm).

## Accessibility (AccessKit via GPUI 0.3)

Baseline had zero roles. Now: `Button` + label on every builder
button, `CheckBox` + label + `Toggled` on builder checkboxes and
both repo-row checkboxes, `MenuItem` + selected on dropdown
options, `aria_expanded` on dropdown toggles, `TextInput` +
label/placeholder (+ value for non-secret only) on text fields.
Secret inputs no longer hand plaintext to IME/a11y
(`text_for_range` returns bullets with bullet-unit ranges; copy/
cut were already blocked). Headings cannot take roles (plain
divs), a11y *behavior* with a real screen reader remains
unverified — no compliance claim is made.

## Rendering & invalidation

- `owners()`/`languages()` recomputed per frame: now O(n) hash
  dedup without per-duplicate allocation.
- OAuth countdown ticker invalidated the whole app 2×/s for a
  1-second-granularity label: now notifies only when the
  displayed second flips.
- `refresh_palette` pushed palettes into 7 inputs on every OS
  appearance notice: early-return when unchanged.
- `TextInput::set_text` reset caret + emitted `Changed` for
  identical text on every navigation: early-return.
- Inputs cap content at 8 KiB (tokens/paths fit; unbounded pastes
  previously reshaped per keystroke).
- Idle remains repaint-free: memory-bench shows 0.0 % CPU at
  every sample on the final binary.

Not changed: non-virtualized grid mode and per-frame dashboard
stats — bounded by account sizes this app targets; recorded as
accepted in FINDINGS (E23/E26 residuals).

## Lifecycle

- Subscriptions: stored in `_subscriptions`, correct.
- `WeakEntity` in `main.rs` window-close hook: correct.
- Detached tasks: all generation-guarded (auth) or
  running-flag-guarded (backup/verify); engine-death fallbacks
  now also honor a pending quit-after-work.
- `paint()` writing `last_layout` via `input.update` follows
  GPUI's own input example and does not notify — no loop.
- Folder prompts can stack (last-writer-wins per purpose);
  benign, left as designed.
