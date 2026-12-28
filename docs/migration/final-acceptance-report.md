# Final Acceptance Report — Rust + GPUI Migration

Date: 2026-12-28 · Branch: `main` · Base commit: `8216b5d`
("docs: CI packaged artifacts structurally verified")

Tester note: the planned `ember-1.1` acceptance tester could not
start because that model isn't in the catalog. This independent
pass therefore ran on the session model instead, and it trusts
nothing from prior agents: every gate below was re-run fresh on
the exact current tree. This file fully replaces the earlier
(2026-12-27) acceptance report, whose test counts and repository
status were stale.

## Executive summary

Gosh GitHub Backup Manager has been reimplemented from Godot
4.7.2 / GDScript (the active original, with the earlier
Rust/iced 2.1.0 build as the secondary reference) in Rust 1.101.0
(edition 2024) with GPUI 0.3.0. The workspace splits into
`gosh-core` (domain logic, no GPUI), `gosh-services` (GitHub API,
git, ZIP and the backup engine, no GPUI) and `gosh-app` (all GPUI
code). The Godot original still lives in `desktop/` and the iced
build in `legacy/iced/`, and all three share one profile format.

On this Linux arm64 host, every locally runnable gate passes:
formatting, clippy with warnings denied, all 80 tests, and a
stripped release build. The release binary also launched on the
machine's real Wayland session and stayed up for the full bound.
That still isn't enough for COMPLETE, because nobody has run the
GUI on Windows or macOS, and no packaged artifact has been
installed, upgraded or uninstalled anywhere. The verdict is
therefore **INCOMPLETE** (see the verdict section for the exact
blockers).

## Gate results (fresh, this pass)

Environment: user-local Rust 1.101.0 with the gate environment
from `~/build-env.sh` (zig `cc` shims and the local sysroot)
sourced for every cargo command. Toolchain check first:

```text
$ . ~/build-env.sh && cargo --version; rustc --version
cargo 1.101.0 (6b5fa4792 2026-12-16)
rustc 1.101.0 (4fe83d837 2026-12-22)
```

### 1. Formatting — pass

```text
$ cargo fmt --all -- --check
FMT_EXIT:0
```

No output and exit 0, so no formatting fix was needed or made.

### 2. Clippy — pass

```text
$ cargo clippy --workspace --all-targets -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.15s
CLIPPY_EXIT:0
```

### 3. Tests — pass, 80 passed / 0 failed

| Test binary | Passed | Failed | Ignored |
|---|---|---|---|
| `gosh-app` (GPUI interaction, `src/main.rs`) | 8 | 0 | 0 |
| `gosh-core` unit (`src/lib.rs`) | 43 | 0 | 0 |
| `gosh-services` unit (`src/lib.rs`) | 21 | 0 | 0 |
| `gosh-services` e2e (`tests/migration_e2e.rs`) | 8 | 0 | 0 |
| Doc-tests (`gosh-core`, `gosh-services`) | 0 | 0 | 0 |
| **Total** | **80** | **0** | **0** |

```text
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.10s
test result: ok. 43 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 21 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.20s
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.32s
TEST_EXIT:0
```

### 4. Release build — pass

```text
$ cargo build --workspace --release
   Compiling gosh-app v2.1.0 (/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app)
warning: linker stderr: ignoring deprecated linker optimization setting '1'
    Finished `release` profile [optimized] target(s) in 22.99s
BUILD_EXIT:0
target/release/gosh-github-backup-manager 32829200 bytes
target/release/gosh-github-backup-manager: ELF 64-bit LSB pie executable, ARM aarch64, version 1 (SYSV), dynamically linked, interpreter /lib/ld-linux-aarch64.so.1, for GNU/Linux 2.0.0, stripped
```

Binary: `target/release/gosh-github-backup-manager`, 32,829,200
bytes (32 MiB as listed by `ls -lh`, about 31.3 MiB binary). The
one linker warning comes from the toolchain shim, not from
project code, and it didn't fail the build.

### 5. Placeholder scan (production) — clean

```text
$ grep -rn 'todo!()\|unimplemented!()\|TODO\|FIXME' crates/
GREP_EXIT:1
```

Exit 1 means no matches, so there's no `todo!()`,
`unimplemented!()`, `TODO` or `FIXME` anywhere under `crates/`.
The single `panic!` found outside that scan sits in a GPUI test
helper (`crates/gosh-app/src/app.rs`, `interaction_tests::click`),
not in shipping code.

### 6. Bounded launch attempt — stayed up, no crash

Display situation, stated plainly: this host has a real desktop
session (`DISPLAY=:0`, `WAYLAND_DISPLAY=wayland-0`,
`XDG_SESSION_TYPE=wayland`), so the launch below used that real
Wayland session rather than a headless compositor. The binary
ran with an isolated temporary `HOME` so the test couldn't touch
any real profile, and `timeout` killed it after 6 seconds:

```text
$ timeout 6 env HOME=<mktemp -d> RUST_LOG=info ./target/release/gosh-github-backup-manager
LAUNCH_EXIT:124
[2026-12-28T01:04:57Z INFO  gpui_renderer_wgpu::wgpu_context] Found 2 GPU adapter(s):
[2026-12-28T01:04:57Z INFO  gpui_renderer_wgpu::wgpu_context]   - Apple M5 (G17G C0) (vendor=0x10005, device=0x0000, backend=Gl, type=IntegratedGpu)
[2026-12-28T01:04:57Z INFO  gpui_renderer_wgpu::wgpu_context]   - llvmpipe (LLVM 23.1.8, 128 bits) (vendor=0x10005, device=0x0000, backend=Vulkan, type=Cpu)
[2026-12-28T01:04:57Z INFO  gpui_renderer_wgpu::wgpu_context] Selected GPU adapter: "Apple M5 (G17G C0)" (Gl)
```

Exit 124 is `timeout`'s own "still running, killed on purpose"
code, so the process survived the full 6 seconds without
panicking or crashing, and GPUI selected the Apple M5 GPU
adapter over the software fallback. That's a real launch, but
it's still a narrow claim: this pass took no screenshot and
drove no input, so it proves "starts and stays up on this
Wayland session," not "every page renders correctly" or "native
clicks and typing work." The earlier screenshot evidence under
`docs/migration/evidence/` covers rendering, and the 8 GPUI
interaction tests cover in-process input; a driven pass with
native desktop input is still outstanding.

## Feature parity

Counts were taken fresh from `feature-parity-matrix.md` in this
pass by parsing every `F…` row and reading its Status column.
The matrix defines six statuses (Not started, In progress,
Implemented, Tested, Verified, Blocked), and only three of them
appear. Note that row F49 contains an escaped pipe
(`string\|null`) in its feature text, so a naive split misfiles
it; its Status is Tested, and the counts below already include
that correction. The old report's "32 Tested" figure missed it.

| Status | Count | Share of 67 |
|---|---|---|
| Features inventoried (F01–F67) | 67 | 100% |
| Verified (observed end-to-end) | 12 | 17.9% |
| Tested (automated tests) | 33 | 49.3% |
| Implemented (code exists, no test/observation claim) | 22 | 32.8% |
| Not started / In progress / Blocked | 0 | 0% |

Implementation coverage is 67/67 (100%), because every feature
is at least Implemented. Evidence coverage is weaker: 45/67
features (67.2%) are Tested or Verified, and only 12/67 (17.9%)
carry the strongest Verified label, which the matrix reserves
for behaviour observed end-to-end rather than merely compiled
or unit-tested. The 22 Implemented-only features (F01, F02, F03,
F05, F06, F08, F23, F25, F26, F27, F28, F29, F31, F37, F45, F46,
F57, F61, F62, F63, F65, F67) still need driven verification
before anyone calls parity proven, even though the code for
them exists and the workspace test suite is green.

## Performance comparison

No performance re-measurement was done in this pass beyond the
release-binary size and the bounded launch above. The figures
below are reused from `performance-report.md` (measured
2026-12-27), and anything that wasn't measured is marked
unavailable rather than estimated. Two caveats matter when
reading them: the original was measured through the Godot
editor binary rather than an exported build, so its numbers are
an upper bound and not shipped-original figures; and rendering
used headless sway with Mesa llvmpipe, so GPU, battery and
thermal behaviour remain unmeasured on real hardware.

| Metric | Original (Godot editor-run) | Rust + GPUI (release) | Change |
|---|---|---|---|
| Cold startup to first frame | 0.64 s / 0.65 s | 0.62 s / 0.33 s | comparable (within ~0.25 s polling granularity) |
| Warm startup | not separately measured (unavailable) | 0.33 s (2nd run) | — |
| Idle RAM (RSS) | ~316 MiB | ~198 MiB | lower in this setup |
| Active RAM | unavailable | unavailable | — |
| Peak RAM | unavailable | unavailable | — |
| Idle CPU (5 s window) | ~250–287% of one core | 0.0% | harness artifact (vblank-free headless compositor keeps the editor loop busy); don't quote it against the shipped original |
| Active CPU / GPU / frame latency | unavailable | unavailable | — |
| Installed size | editor binary 132 MiB; exported-original size unavailable (no export templates) | single binary, 32,829,200 bytes fresh this pass (31 MiB in the earlier report) | exported-original size unavailable |
| Representative workload | Godot suite: 32 checks pass | Rust e2e suite: 8 tests in 1.32 s this pass (excl. compile) | suites aren't directly comparable |

Still outstanding before any release performance claim: an
exported-original versus packaged-Rust comparison on physical
Windows, macOS and Linux machines with real GPUs; large-account
rendering (1,000+ repositories) on hardware; and high-DPI
(125–200%) frame cost on real displays.

## Testing summary

The fresh numbers from this pass come first, because they're
the ones this report stands behind:

1. `cargo fmt --all -- --check` — pass (exit 0, no diff).
2. `cargo clippy --workspace --all-targets -- -D warnings` —
   pass (exit 0).
3. `cargo test --workspace` — **80 passed, 0 failed, 0 ignored**
   (8 `gosh-app` GPUI interaction + 43 `gosh-core` unit + 21
   `gosh-services` unit + 8 `gosh-services` e2e; doc-tests 0).
4. `cargo build --workspace --release` — pass, stripped arm64
   binary at `target/release/gosh-github-backup-manager`
   (32,829,200 bytes).
5. Production placeholder scan — clean (no matches).
6. Bounded 6-second launch on the real Wayland session — the
   process stayed up until `timeout` killed it (exit 124), with
   the Apple M5 GPU adapter selected and no panic in the log.

What those tests do and don't prove also matters. The
`gosh-services` e2e suite exercises the full backup story
against a loopback fixture (PAT rejection, pagination, OAuth
device flow, clone/update/mirror, ZIP, verify and restore,
cancellation), and the `gosh-app` suite drives clicks, typing,
navigation, dialogs and search through GPUI's test platform.
Neither of those is native desktop input, and neither talks to
the real GitHub API, so a driven pass on a real desktop (folder
picker portal, close-during-backup, browser open, a real GitHub
account and a real backup) is still missing. Earlier CI
evidence (green run `52170701894` on `main`, plus structural
artifact inspection from run `52173250992`) is recorded in
`platform-compatibility.md`; this pass didn't re-run CI, and CI
success there means compilation plus automated tests only, not
runtime verification.

## Platform compatibility

The levels below use the same key as `platform-compatibility.md`
(**Not attempted** · **Compilation verified** · **Runtime
verified** · **Packaged verified** · **Full acceptance**), and
each row names the highest level the evidence actually supports.
The distinction that matters most is the CI one: a green CI job
proves that the code compiles and that the automated tests pass
on that target, but CI runners are headless and the interaction
tests use GPUI's test platform, so green CI is **not** runtime
verification and must never be reported as such.

| Platform | Highest level reached | What stands behind it |
|---|---|---|
| Linux arm64 | Runtime verified (this host); one CI tarball launch-verified, but not Packaged verified and not Full acceptance | Built, tested (80/80) and launched natively in this pass on a real Wayland session; earlier headless-sway screenshots cover every page, and an earlier pass downloaded the CI-built arm64 tarball, extracted it outside the build tree and launched it against the loopback fixture. Install/upgrade/uninstall and deb/rpm/Flatpak builds are still Not attempted, so Packaged verified doesn't hold. |
| Linux x86-64 | Compilation verified | Native CI build + full test suite + release tarball green on `main` (run `52170701894`). GUI runtime on x86-64 is Not attempted. |
| Windows x86-64 | Compilation verified | MSVC CI build + full test suite + portable ZIP green on `main`; the ZIP's contents were inspected structurally (PE x86-64 executable plus README/LICENSE). Launching it on Windows is Not attempted. |
| Windows ARM64 | Compilation verified (check only) | `cargo check --target aarch64-pc-windows-msvc` green in CI. No test run, no launch; runtime is Not attempted and needs ARM64 hardware. |
| macOS Apple Silicon | Compilation verified | CI builds the full app and runs the test suite green; the universal `.app` was inspected structurally (fat Mach-O, bundle ID, icon, minimum-OS metadata). Launching, signing and notarization are Not attempted. |
| macOS Intel | Compilation verified (cross-check only) | Workspace cross-checked for `x86_64-apple-darwin` from the arm64 runner, green in CI, with universal bundling via `lipo`. Runtime is Not attempted. |

No platform reaches Full acceptance, and only Linux arm64 gets
past Compilation verified. Packaged install, upgrade and
uninstall haven't been attempted on any platform, which on its
own blocks a COMPLETE verdict.

## Repository status

Fresh from this pass, before this report was rewritten:

```text
$ git status --short
 M crates/gosh-app/src/app.rs
 M crates/gosh-app/src/components/text_input.rs
 M crates/gosh-app/src/pages.rs
 M crates/gosh-app/src/theme.rs
 M crates/gosh-core/src/profile.rs
 M crates/gosh-services/src/archive.rs
 M crates/gosh-services/src/backup.rs
 M crates/gosh-services/src/git.rs
 M crates/gosh-services/src/http.rs
 M crates/gosh-services/src/oauth.rs
 M crates/gosh-services/src/store.rs
 M docs/migration/data-compatibility.md
 M docs/migration/feature-parity-matrix.md
 M docs/migration/future-goshui-integration.md
 M docs/migration/known-limitations.md
 M docs/migration/migration-progress.md
 M docs/migration/performance-report.md
 M docs/migration/testing-report.md
?? docs/migration/evidence/x11-*.png   (26 files)
?? tests/gui_fixture.py
$ git diff --stat
 18 files changed, 969 insertions(+), 160 deletions(-)
```

In other words, the working tree sits on `main` at `8216b5d`,
up to date with `origin/main`, but it carries substantial
uncommitted work: 18 modified tracked files (969 insertions,
160 deletions across `gosh-app`, `gosh-core`, `gosh-services`
and the migration docs), plus 26 untracked
`docs/migration/evidence/x11-*.png` screenshots and an untracked
`tests/gui_fixture.py`. Rewriting this report adds one more
modified file (`docs/migration/final-acceptance-report.md`
itself). **All of it is UNCOMMITTED and left for human review:**
this acceptance pass didn't commit, push, sign or release
anything, it didn't fix any code (no fix was needed, since
formatting already passed), and it preserved every untracked
file listed above. Nobody should treat the gates in this report
as describing `origin/main`; they describe this exact dirty
tree, and the tree still needs a human to review, commit and
push it before CI can confirm any of it.

## GoshUI readiness

Phase 1 deliberately has no GoshUI dependency, fork or vendored
copy, and this pass confirmed that no `goshui` entry appears in
the workspace manifests. The presentation layer is nevertheless
shaped for the Phase 2 swap that
`future-goshui-integration.md` describes: design tokens are
centralized in `crates/gosh-app/src/theme.rs` (the light/dark
`Palette`, fonts, radii and control sizes), the `TextInput`
entity lives in `src/components/text_input.rs`, and
`gosh-core`/`gosh-services` carry no GPUI dependency at all, so
their APIs, the profile format and the `AppView` async state
machine shouldn't need to change.

The honest caveats are also in that document and still hold.
The button, checkbox, dropdown, stepper, card and
confirm-overlay builders are methods on `AppView` in
`src/app.rs` wired straight to `UiAction`/`dispatch`, checkbox
rendering is inlined twice more in `pages.rs`, and dozens of
`px(…)` literals still sit at call sites in `pages.rs`/`app.rs`.
Phase 2 therefore starts with extracting those builders into
standalone controls and harvesting the remaining literals, not
with a drop-in theme swap. The five replacement points (tokens,
controls, text input, tables, dialogs) are identified, and the
screenshot set in `docs/migration/evidence/` is the intended
visual baseline, although several baselines predate the current
layouts and all native X11 captures are light-theme, so they'll
need recapture first. Verdict on readiness: the seams are in
the right places, but GoshUI integration is future work, not
something this migration already contains.

## Acceptance-criteria audit

- Functional parity: inventory complete and implementation
  complete (67/67 at least Implemented, shared profile format
  covered by tests, no placeholders in production code), but
  per-feature verification is incomplete, because 22 features
  rest on code plus rendering or test-platform evidence rather
  than driven native verification. Not fully met.
- Engineering: pinned toolchain and GPUI versions,
  GPUI-free core/services split, and fresh fmt/clippy/test/
  release gates all pass on this host. Met locally; the dirty
  tree still needs a CI run after commit.
- UX: rendering is screenshot-evidenced and keyboard operation
  is covered through GPUI's test platform, but native-input
  driving, the folder-picker portal, close-during-backup on a
  real window manager, high-DPI and multi-monitor behaviour
  are unproven. Not met.
- Performance: measured with stated caveats (editor-run
  original, software rendering); hardware GPU, active/peak and
  exported-original numbers are unavailable. Partially met.
- Distribution and cross-platform: CI compiles and tests every
  target and produces artifacts whose contents check out
  structurally, but no artifact has been launched on Windows
  or macOS, and packaged install/upgrade/uninstall hasn't been
  attempted anywhere. Not met.
- Future migration (GoshUI): seams documented and no Phase 1
  GoshUI dependency. Met as a readiness claim only.

## Final verdict

**INCOMPLETE**

The migration is fully implemented and every gate that can run
on this Linux arm64 host passes fresh: formatting, clippy with
warnings denied, 80/80 tests, a clean release build, no
production placeholders, and a bounded launch that stayed up on
the real Wayland session. COMPLETE would require evidence for
every acceptance criterion, including cross-platform runtime
and packaged installation, and that evidence doesn't exist yet.

Remaining blockers, in the order they should be cleared:

1. Launch the packaged artifacts on their real platforms
   (Windows x86-64 and ARM64, macOS Apple Silicon and Intel,
   Linux x86-64) and run a driven GUI pass there; green CI
   alone only proves compilation plus automated tests.
2. Test packaged install, upgrade and uninstall per platform,
   including the Linux deb/rpm/Flatpak builds, macOS signing
   and notarization, and the Windows portable ZIP.
3. Drive the native desktop paths end-to-end: folder-picker
   portal, browser open, close-during-backup, and a backup
   against a real GitHub account (including a large account),
   instead of the loopback fixture and GPUI test platform.
4. Raise the 22 Implemented-only features to Tested or
   Verified with driven evidence, and recapture the screenshot
   baselines that predate the current layouts (including native
   dark-theme and minimum-window-size captures).
5. Spot-check real hardware concerns: physical GPU rendering,
   125–200% DPI, multi-monitor and maximize/restore, plus the
   outstanding exported-original performance comparison.
6. Review and commit the uncommitted working tree (18 modified
   tracked files plus this report, 26 evidence screenshots and
   `tests/gui_fixture.py`), push it, and confirm CI stays green
   on the committed tree.

Until at least items 1–3 are done, the Rust build shouldn't
replace the Godot build for users, even though nothing in this
pass suggests the code itself is broken. It's also worth
repeating why this verdict isn't BLOCKED: nothing prevented
the local gates from running, and the app demonstrably builds,
tests green and launches here. The gap is unattempted
verification on other platforms and in packaged form, which is
exactly what INCOMPLETE means.
