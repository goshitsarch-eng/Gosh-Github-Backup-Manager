# Final review (independent pass over the change set)

Reviewed as an outsider: full diff `9c95ced..HEAD` (39 files at
review time), every fix re-traced to a finding, tests re-run
after the last edit.

## Decisions I challenged and kept

- **Date strictness** (`parse_naive_unix` now rejects Feb 29 on
  non-leap years, negative clock parts): deviates from Godot's
  normalizing parser, but only for inputs GitHub never sends and
  hand-edits produce. `None` degrades to existing fallbacks
  (age "—", last-run epoch). Kept.
- **`pushed:` strictness**: structured search postdates Godot,
  so no parity contract exists; conventional operator meaning is
  the least surprising. Kept.
- **Stop-flow wording** ("Active clones will be stopped…"):
  deviates from Godot text because Rust kills the child where
  Godot waited. Truthful text wins. Kept.
- **ring provider behind `#[allow(deprecated)]`**: swapping to
  aws-lc-rs for one deprecation note would add a C toolchain to
  every build. Kept with rationale in code.
- **Unconditional `winresource` build-dep**: tiny graph growth on
  non-Windows hosts, required for correct cross-build behavior.
  Kept.
- **Secret `text_for_range` bullets**: may confuse exotic IME
  composition inside token fields; token entry is paste/ASCII in
  practice, and leaking the secret to the platform is worse.
  Kept.

## Things checked and found sound

- No public behavior removed: every `UiAction`, page, dialog,
  engine path and profile field still exists; signing of
  `fetch_account`/`restore_backup` changed only internally
  (workspace-only APIs).
- Saturation sites preserve ordering semantics at all realistic
  values (existing expectations updated only where strictness
  intentionally changed, with comments).
- The `aria_label` on buttons duplicates the visible text — fine
  for AccessKit trees; headings documented as unannotated.
- `git diff` contains no generated artifacts except the intended
  benchmark baseline JSON/MD and one screenshot; `Cargo.lock`
  delta is the single `getrandom` direct-dep line.

## Remaining risks (explicit)

1. Windows/macOS runtime still unverified (CI compile/test only).
2. deb/rpm/Flatpak unbuilt; signing/notarization absent.
3. Screen-reader behavior of new annotations unverified.
4. GUI close-during-work verified by construction + unit-level
   paths, not driven on a live desktop this session.
5. GPUI-forced duplicate dependencies remain (3× windows-sys
   etc.); `cargo deny multiple-versions` stays warn by design.
6. One known RUSTSEC ignore (zbus via GPUI portal stack) —
   unchanged, tracked in `.cargo/audit.toml`.

Verdict: the change set is coherent, each hunk maps to a
FINDINGS entry, and nothing speculative survived review.
