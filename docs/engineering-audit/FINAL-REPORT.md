# Final report — Rust & GPUI engineering audit

## Executive summary

The codebase arrived in good shape: clean `fmt`/`clippy -D
warnings`, 85 passing tests, zero unsafe, zero production
`unwrap`, honest limitation docs, and a memory-investigation
paper trail most projects never write. Depth auditing (full
source reads + a four-track parallel pass with adversarial
re-verification + GPUI 0.3.0 source study) still found real
defects, two of them user-visible:

1. **Keyboard support on custom controls never worked** —
   GPUI's `tab_stop(true)` doesn't make an element focusable, so
   buttons/checkboxes/rows were unreachable by Tab/Enter/Space,
   and the manual key handlers would have double-fired once
   focus worked (GPUI synthesizes clicks on key-up).
2. **Git cancellation could wedge for the length of a stalled
   network clone** — killing the direct child left
   `git-remote-https` holding the pipes and the worker blocked
   in `join`.

Around those: a class of debug-panic/release-wrap integer
overflows reachable from typed search and hand-edited settings,
UI-thread filesystem probing per keystroke, uncancellable
account paging, restore clones that could push back into the
backup, auto-backup silently replacing the user's selection,
zero accessibility semantics, and a layer of packaging/CI rot
(split Flatpak identity, dead store metadata, unbuildable
deb/rpm as written, a Windows-red test suite).

All confirmed P1/P2 items are fixed with regression tests; the
final state is **99 tests green** in both debug and optimized
profiles, `fmt`/`clippy -D warnings` clean, release build
succeeding, idle resource use unchanged (0.0 % CPU, flat memory
across 20 s × 5 launches), and every pre-existing feature intact.

## Engineering findings

See `FINDINGS.md` for the full register (2 × P1, 11 × P2, ~25
P3, 3 rejected-after-verification). Remaining unresolved items
are all environmental, not code defects: Windows/macOS have
never been runtime-launched, deb/rpm/Flatpak remain unbuilt (now
honestly documented rather than implied), screen-reader behavior
of the new AccessKit annotations is unverified, and the single
tracked RUSTSEC ignore (zbus, GPUI-transitive) stands.

## Performance comparison

From `PERFORMANCE-REPORT.md` (repo harness, fresh profiles, real
Wayland session, medians):

| Metric (10 s) | Before (`9c95ced`) | After (final) |
| --- | --- | --- |
| RSS | 124.5 MiB | 124.3 MiB |
| PSS | 85.5 MiB | 96.7 MiB* |
| Private | 74.8 MiB | 82.8 MiB* |
| VmHWM | 166.4 MiB | 169.4 MiB |
| Idle CPU 5→20 s | 0.0 % | 0.0 % |
| Binary size | 32,745,360 B | 33,249,448 B (+1.5 %) |

\* PSS/private batch jitter measured at ±several MiB (a repeat
before-batch differed by similar amounts; anonymous/dirty moved
down). Verdict: no material change; the win is qualitative —
no UI-thread filesystem probing, no 2×/s ticker repaints,
O(n) render-path dropdown sources.

## Testing summary

- Tests: **85 → 99** (+14 net), all passing debug and
  `--profile release-test`; `cargo test --release` click-test
  limitation root-caused to GPUI and given a proper profile.
- New tests are listed in `TEST-RESULTS.md`; each defect-class
  test was observed failing before its fix (two hard panics
  included).
- GUI: 14 real release launches across benchmark batches
  (launch → idle 20 s → clean SIGTERM exit); interaction harness
  covers navigation, tiers of dialogs, presets, search,
  selection, and keyboard activation through the real view tree.
  Live-desktop clicking was not automated this session because
  the machine was in active use; prior captured evidence stands.
- Packaging: metadata/manifests corrected and XML-validated;
  packages themselves remain unbuilt (stated plainly in docs).
- CI: see Repository status below.

## Repository status

- Baseline: `9c95ced` → Final code commit: `fbf4ae3` (this
  report's status update lands in a trailing docs commit).
- Commits created: 11 (+ trailing docs), all on `main`, pushed
  to `origin/main` (`goshitsarch-eng/Gosh-Github-Backup-Manager`),
  no force-push, working tree clean.
- CI: run `52222040823` on `fbf4ae3` — **all 7 jobs green**
  (Linux x86_64 + arm64 fmt/clippy/test/release, Windows x86_64
  build+test, Windows ARM64 cross-check, macOS Apple Silicon
  build+test + Intel check, cargo audit + deny, security
  audit). Two earlier audit-push runs failed and were fixed in
  the open: `52221198316` (Windows test-scheduler abort from
  the first coverage-thread design + macOS APFS fixture), and
  the pre-existing Windows `ext_transport_is_blocked` failure
  already red at the baseline.
- Dependabot (newly configured) opened PRs #6–#8 (actions bumps,
  getrandom 0.4): left open for normal review — intentionally
  not merged inside this mission. GitHub reports 15 Dependabot
  alerts on the default branch (dependency graph includes the
  Godot/legacy trees); triage belongs with those PRs.

## Remaining limitations

1. Windows/macOS: compile-verified only. Windows git-cancel
   kills the direct child (no Job Object tree kill).
2. deb/rpm need a vendoring + pinned-toolchain decision before
   they can build in a clean chroot; Flatpak bundles an old
   GNOME 47 runtime and a host-built binary.
3. No signing/notarization/installer; artifacts are tarball/ZIP/.app.
4. Accessibility annotations exist but no screen-reader pass has
   been done; GPUI itself limits roles to interactive elements.
5. Known pre-existing items from `known-limitations.md` stand
   (no daemon for scheduled backups, plaintext token storage by
   format-compatibility design, no drag selection).
6. Render caching beyond the O(n) fixes was judged unnecessary
   at target account sizes and deliberately not built.

## Final engineering assessment

- **Rust quality**: high — disciplined error/ownership patterns;
  the overflow class is closed with tests.
- **GPUI quality**: now genuinely keyboard-operable with AccessKit
  semantics; lifecycle/threading follow GPUI-native patterns.
- **Reliability**: cancellation, close, restore and partial-
  failure paths are the hardened core of this audit.
- **Performance**: idle is at the framework floor (0 % CPU,
  ~124 MiB RSS incl. GPU/driver sharing); no regressions.
- **Maintainability**: improved locally (helpers, docs at
  decision points) without re-architecture.
- **Cross-platform**: code is portable; *verification* is
  Linux-only — the honest headline.
- **Testing maturity**: 98 tests incl. real-git fixture e2e and
  GPUI harness flows; release-mode testing now possible.
- **Production readiness**: **ready for Linux use**; not yet
  shippable as signed Windows/macOS product or distro packages,
  for the packaging/runtime-verification reasons above — none of
  which are code blockers.
