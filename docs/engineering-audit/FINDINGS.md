# Findings register

Source: full first-party reads this session plus a four-track
parallel audit with adversarial re-verification. Claims that did
not reproduce against this tree were rejected (three are listed
at the end for the record). Severity counts **shipped-binary,
default-configuration** impact: P1 high, P2 medium, P3 low. No P0
(data-loss/unusable) was confirmed on genuine GitHub data.

Status key: **Fixed** (code + regression where practical),
**Documented** (accepted limitation, text corrected),
**Residual** (partially addressed; remainder recorded).

## P1 — High

| ID | Finding | Status |
| --- | --- | --- |
| F1 | Custom controls never focusable (`tab_stop` without `focusable()`); manual Enter/Space dispatch would double-fire against GPUI key-up click synthesis (`app.rs`/`pages.rs` builders + rows) | **Fixed** — `focusable()` ×7, handlers removed; `keyboard_activation_toggles_once` |
| F2 | Git cancel killed only direct child; stalled grandchild held pipes and wedged the worker (`git.rs`) | **Fixed** — Unix process-group kill; shim probe 0.5 s vs 60 s; Windows residual documented |

## P2 — Medium

| ID | Finding | Status |
| --- | --- | --- |
| F3 | Debug panics / release wraps: search bounds, pushed windows, extreme dates, `is_due` (`filter.rs`, `format.rs`, `profile.rs`) | **Fixed** — saturating/checked math + calendar validation; 4 tests |
| F4 | Coverage filesystem scan ran on the UI thread per destination keystroke (`refresh_coverage`) | **Fixed** — worker + generation discard; residual: clones repo vec per request (P3) |
| F5 | Login loads uncancellable on detached thread (`fetch_account`) | **Fixed** — per-page cancel polling + `bump_auth_generation`; e2e cancel assertion |
| F6 | Window close during verify/restore orphaned git children | **Fixed** — `should_close` gates all three operations |
| F7 | Restore deleted target on failure and left `origin` pointing at the backup (push-back hazard) | **Fixed** — staging rename + origin rewrite; e2e origin assertion |
| F8 | Auto-backup replaced the user's selection (even when validation then failed) | **Fixed** — selection snapshot/restore; interaction test |
| F9 | HTTPS silently depended on provider-by-feature-unification | **Fixed** — explicit ring install + provider test |
| F10 | Hostile endpoint: oversized pages, orphaned orgs >100, ZIP aborts on non-UTF-8 names, env-injected git config, credential fragment in error tails | **Fixed** — bounds, pagination, OsStr paths, env scrub, redact-before-tail |
| F11 | Flatpak: split app ID (`goshitsarcheng` vs `goshitsarch-eng`), no icon installed, unused secrets portal | **Fixed** (manifest) — package itself still **unbuilt**; see PLATFORM-COMPATIBILITY |
| F12 | deb/rpm unbuildable in a clean chroot (distro toolchain ≠ pinned 1.101.0, no vendoring for `--locked` + git patches); under-declared runtime deps; control syntax error | **Residual** — deps/git-floor/syntax fixed; clean-chroot build still needs a vendoring/toolchain decision; documented, not claimed |
| F13 | Store metadata pointed at the pre-rename GitHub org, dead screenshot URL, stale 1.0.0 release, `example.com` maintainer | **Fixed** — URLs/license/release/maintainer/screenshot (real GPUI capture) |

## P3 — Low (all Fixed unless noted)

- `cargo test --release` could never pass (debug_bounds gating) →
  `release-test` profile; shipped profile untouched.
- Cancelled clones/fscks mislabeled Failed/Corrupt; queued rows
  after worker panic; same-millisecond history ids; engine sink
  under mutex; ZIP staging-file inclusion + unbounded concurrent
  growth; lost exec bits; error text missing the offending path.
- `null` JSON objects failed whole payloads; preset unknown keys
  dropped; flat-layout plans pre-failed on unused owner;
  `pushed:` strictness collapsed; repeated bounds overwrote;
  name-sort allocations; O(n·k) dropdown sources in render.
- OAuth timing clamps; notifier reaper deadline; profile read
  cap + save-without-load guard; predictable temp names off-Unix
  → `getrandom`; Enterprise git auth host.
- Accessibility: zero AccessKit semantics → roles/labels/state
  added; secret text leaked to IME; 8 KiB input cap.
- Ticker repaint 2×/s; palette/set_text no-op churn; stop-flow
  wording claimed clones "finish" (they are stopped); Settings
  auto-backup text misstated which options apply.
- Build/CI: host-keyed Windows resources; dead CI branch; no
  timeouts/concurrency/permissions; no Dependabot; deprecated
  SPDX `AGPL-3.0`; missing `rust-version`; macOS bundle `cp`
  without `mkdir -p`; archive filename re-validation.
- **Residual/Documented**: render caching for dashboard stats &
  dropdown sources beyond the O(n) fix (accepted at target
  scale); foreground `persist()`/CSV/`df` (small, deliberate
  durability semantics); index-keyed row identity in
  `uniform_list` (focus may move between rows on re-filter);
  coverage scan clones repos per request; restore lacks a cancel
  control; deny `multiple-versions` stays `warn` (duplicates are
  GPUI-forced; Dependabot now watches the tree).

## Rejected after verification

- "History records false completes" — finalization requires
  `Finished` **and** a history entry by construction.
- "Store corrupts profiles on save" — no caller saves without
  loading; fixed anyway as a latent API footgun (F10 batch).
- Parallel-pass items naming files/concepts absent from this
  tree (`cloud-render`, `timing.json`, veil/formation): no such
  code exists here; discarded without action.
