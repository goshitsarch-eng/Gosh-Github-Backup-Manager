> **A record of December 2026.** It describes the interface that was replaced
> by GoshUI-GPUI. For what is true now, see [Known limitations](../known-limitations.md).

# Known Limitations

Honest list as of 2026-12-27. Items marked *(inherited)* behave the
same in the Godot original and were preserved for parity.

## Verification gaps (release blockers)

1. **Only Linux arm64 has run the GUI.** Windows, macOS and Linux
   x86-64 compile and pass the automated suites in CI (green on
   `main`, run `52170701894`), but no packaged artifact has been
   installed or launched there. Packaged install/upgrade/uninstall
   was not tested on any platform.
2. **No native-input GUI pass.** Clicks, typing, dropdowns and
   dialogs are exercised through GPUI's test platform (8
   interaction tests), and every page is screenshot-proven, but
   native desktop input, the folder-picker portal and
   close-during-backup have not been driven end-to-end on a real
   desktop (headless sway accepts no synthetic input).
3. **Software rendering only.** No physical GPU, no 125–200 % DPI,
   no multi-monitor, no real maximize/restore test.
4. **No real GitHub account test.** All network verification used
   the loopback fixture; large real accounts (1k+ repos), GitHub
   Enterprise endpoints and real OAuth approval in a browser were
   not exercised.

## Deliberate deviations (documented, with tests)

- Git auth header is scoped per-process (`--config-env`) instead of
  Godot's global `git config` mutation, which raced and could leak
  the token into the user's global config *(security fix)*.
- Corrupt profiles are preserved and never overwritten; saves are
  atomic with `0600` *(Godot behavior; the older iced build reset
  and wrote non-atomically)*.
- Repository size displays use correct KiB-based units *(the iced
  build mislabeled MiB as MB)*.
- Partial account-load failures warn and retain previously loaded
  data instead of discarding the whole session *(union behavior;
  see audit conflict table)*.
- `settings.notifications` ("Notifications" checkbox) was inert in
  both originals; it now sends a best-effort OS notification when
  a backup finishes (F57 — an intentional completion, Linux
  `notify-send` on Linux and `osascript` on macOS; Windows is currently a no-op, so the Notifications toggle has no effect there).

## Inherited limitations kept for compatibility

- The token is stored in the plaintext JSON profile (file `0600`
  on Unix) *(inherited)*. OS-keychain storage would break
  downgrade compatibility; it is future work.
- `settings.autoBackup` is implemented by a 60 s in-app scheduler (`check_auto_backup`); it only runs while the app is open (supersedes the earlier 'no scheduler' note), and a due backup that fails validation re-fires each minute
  *(inherited — the flag never had behavior in any version)*.
- Backups require the system `git` CLI (≥2.31 for
  `--config-env`) *(inherited design)*.

## Technical limitations

- GPUI 0.3.0 is pre-1.0: expect API changes on upgrades. Two
  exact-revision Git patches (calloop, khronos-egl) mirror GPUI's
  own manifest and must be revisited on every GPUI bump.
- One transitive advisory is ignored with rationale in
  `.cargo/audit.toml` (RUSTSEC-2026-0724, zbus 5 via GPUI 0.3.0).
- Accessibility is keyboard/focus basics; screen-reader behavior
  (AccessKit/AT-SPI on Linux, UIA/NSAccessibility elsewhere) is
  unverified.
- The endpoint override env vars (`GOSH_GITHUB_API_ROOT`,
  `GOSH_GITHUB_DEVICE_ROOT`) exist for the test fixture and
  GitHub Enterprise. Only `https://` roots and loopback
  `http://` roots are honoured (anything else falls back to
  github.com), but any honoured root receives the token, so they
  should only be set deliberately.
- Text fields are single-line only, as in the original (all
  original inputs were single-line).
- Remaining UI gaps from the final review, deliberately not
  papered over: dropdowns do not dismiss on click-outside and an
  open menu can overlap controls beneath it (Escape/toggle/pick
  close it); the repository detail drawer does not move or trap
  keyboard focus; repo lists have no arrow-key navigation (Tab
  walks each row); failure details are a single truncated line
  in the progress/verify tables; the fixed-column tables clip
  (no horizontal scroll) if a window manager allows the window
  below the 800x600 minimum; several screenshot baselines
  predate the current layouts and two evidence pairs are
  byte-identical duplicates, so they cannot support Verified
  claims until recaptured. Auto-backup time still commits only
  on Enter, as its label states.
- Hand-edited profiles with mis-typed values under known keys
  (e.g. a numeric `theme`) are normalized to defaults on first
  save; unknown keys and all well-typed values round-trip
  losslessly.
- Minor error-text drifts from Godot remain: transport failures
  do not carry Godot's numeric `(<code>)` suffix (ureq does not
  expose an equivalent), and proxy edge cases differ slightly
  (an unparseable proxy port connects directly instead of using
  port 0).
