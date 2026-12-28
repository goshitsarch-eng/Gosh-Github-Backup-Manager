# Regression tester A — suite + GUI evidence

- Date/host session: 2026-12-27, DISPLAY=:0, XDG_SESSION_TYPE=wayland, WAYLAND_DISPLAY=wayland-0
- Workspace: `/home/gosh/github/Gosh-Github-Backup-Manager`, HEAD `b9c652a` + uncommitted memory-mission changes (not modified by this tester; read-only on production source)
- Binary under test: `target/release/gosh-github-backup-manager`
  sha256 `2b0485990edf068509f72b99b17afbdd6a2a1ab348ca869acd19d77196dc013d` (matches brief prefix `2b048599`)
- Cargo env for every cargo/GUI command:
  `export PATH="$HOME/zigshim:$HOME/.cargo/bin:$PATH" CC=cc CXX=c++ RUST_FONTCONFIG_DLOPEN=1 RUSTFLAGS="-L native=$HOME/sysroot/usr/lib64"` (bash, login)
- Pre-existing instances never touched: PIDs `540786`, `541487`, `547029` (`/work/target/release/gosh-github-backup-manager`) were alive before, between, and after every launch below (`PREEXISTING_STILL_ALIVE=[540786, 541487, 547029]`). Only PIDs this probe spawned (fixture server + app) were terminated.

## 1. Repo gate (`.github/workflows/ci.yml`) and Linux-applicable run

The gate is job `lint-test-linux` in `.github/workflows/ci.yml:12-52` (ubuntu x86_64 + ubuntu-24.04-arm matrix). Its steps are:

```yaml
- run: cargo fmt --all -- --check
- run: cargo clippy --workspace --all-targets --locked -- -D warnings
- run: cargo test --workspace --locked
- run: cargo build --workspace --release --locked
```

plus GPUI apt deps, tarball packaging, and artifact upload. The other jobs are not Linux-applicable here: `build-windows`, `build-windows-arm64` (cross check only), `build-macos`, and `audit-licenses` (`rustsec/audit-check` + `cargo-deny`). The Linux-applicable parts run below are the first three steps exactly as written in CI. Note the brief shorthand `cargo fmt --check` differs from CI's `cargo fmt --all -- --check`; the CI form was run.

### 1a. `cargo fmt --all -- --check` — PASS

```
FMT_EXIT=0
```

(no diff output)

### 1b. `cargo clippy --workspace --all-targets --locked -- -D warnings` — PASS

Verbatim tail:

```
   Compiling gosh-app v2.1.0 (/home/gosh/github/Gosh-Github-Backup-Manager/crates/gosh-app)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.32s
CLIPPY_PIPE_EXIT=0
```

### 1c. `cargo test --workspace --locked` — PASS, 83 passed / 0 failed

Full output saved to `docs/performance/evidence/raw-regression/cargo-test.log`.
Per-suite summary lines (verbatim):

```
     Running unittests src/main.rs (target/debug/build/gosh-app/c71a2b3b22dbf5ad/out/gosh_github_backup_manager-c71a2b3b22dbf5ad)
running 8 tests
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.09s
     Running unittests src/lib.rs (target/debug/build/gosh-core/45cfb16f426d14cc/out/gosh_core-45cfb16f426d14cc)
running 44 tests
test result: ok. 44 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running unittests src/lib.rs (target/debug/build/gosh-services/b9499a6f8cb95c0d/out/gosh_services-b9499a6f8cb95c0d)
running 21 tests
test result: ok. 21 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.10s
     Running tests/migration_e2e.rs (target/debug/build/gosh-services/f596ececb55bc57d/out/migration_e2e-f596ececb55bc57d)
running 8 tests
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.32s
     Running tests/verify_emissions.rs (target/debug/build/gosh-services/1db6c85197687f30/out/verify_emissions-1db6c85197687f30)
running 2 tests
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
TEST_PIPE_EXIT=0
```

Exact counts: gosh-app unittests 8 passed; gosh-core unittests 44 passed; gosh-services unittests 21 passed; `migration_e2e` 8 passed; `verify_emissions` 2 passed (untracked working-tree test file, included by `--workspace`); doc-tests gosh_core 0, gosh_services 0. Total 83 passed, 0 failed, 0 ignored.

Not run (out of Linux-applicable scope / not requested): `cargo build --workspace --release --locked` (final binary already present and hashed above; not rebuilt by this read-only tester), Windows/macOS jobs, `cargo audit`/`cargo deny`.

## 2. GUI fixture smoke — closest subset (driven backup NOT run)

### What the fixtures are (inspected)

- `tests/gui_fixture.py` (72 lines): standalone loopback HTTP server only. Docstring usage: `python3 tests/gui_fixture.py <origins_dir> [port]`, repos `<origins_dir>/demo-repo-0..2`, token `fixture-session`. It serves `GET /user`, `GET /user/repos?page=1` (3 repos whose `clone_url` are local origin paths), `page!=1` → `[]`, `/user/orgs` and `/users/fixture/events` → `[]`, 401 `{"message":"Bad credentials"}` without `Authorization: Bearer fixture-session`. It contains no GUI driver, input, or screenshot code.
- `tests/github_fixture.py`: loopback `GitHubFixture` handler class (101 repos, no `clone_url`, device-flow POSTs) used by `tests/migration.py` against the old Godot project — not a GPUI driver.
- Repo-wide search for `gui_fixture` found only its own docstring and mentions in `docs/migration/*`; there is no checked-in script that types the token, connects, or drives a backup through the GPUI GUI.
- The app side supports the fixture via env overrides in `crates/gosh-services/src/http.rs`: `GOSH_GITHUB_API_ROOT` / `GOSH_GITHUB_DEVICE_ROOT` (loopback `http://` honored, remote plaintext refused).

### Why the full driven mode is unavailable here

Input automation tooling is absent on this host: `xdotool: MISSING`, `wtype: MISSING`, `ydotool: MISSING`, `dotool: MISSING`, `scrot: MISSING`, `maim: MISSING`, `xwd: MISSING`, and `import Xlib` → `ModuleNotFoundError: No module named 'Xlib'` (python3 + PIL 12.3.0 are present). `grim` and ImageMagick `import`/`convert`/`magick` are present. On Wayland (`DISPLAY=:0`) there is therefore no available way to type the fixture token into the GPUI window and click Connect. Screenshot capture itself works via `grim`.

### Closest subset actually run (no external network, isolated HOME)

Probe script: `docs/performance/evidence/raw-regression/probe_gui.py` (run copy; original in `/tmp/gosh-regression-A.jsfQjO/probe_gui.py`). It creates 3 real local git origins (`demo-repo-0..2`, one commit each) under a `mktemp -d` dir, starts `tests/gui_fixture.py` on `127.0.0.1:18081`, probes the API over loopback, launches the final binary with isolated `HOME`/`XDG_*` under the temp dir plus `GOSH_GITHUB_API_ROOT=http://127.0.0.1:18081` and `GOSH_GITHUB_DEVICE_ROOT=http://127.0.0.1:18081`, screenshots with `grim`, then SIGTERMs only its own app PID and terminates its own fixture PID.

Verbatim fixture probe lines (both GUI run and 15 s run; saved in `gui-probe.log` / `plain15-probe.log`):

```
FIXTURE_GET /user -> 200 {'login': 'fixture'}
FIXTURE_GET /user/repos?page=1 -> 200 len=3 names=['demo-repo-0', 'demo-repo-1', 'demo-repo-2'] clone_urls=['/tmp/gosh-regression-A.jsfQjO/origins/demo-repo-0', '/tmp/gosh-regression-A.jsfQjO/origins/demo-repo-1', '/tmp/gosh-regression-A.jsfQjO/origins/demo-repo-2']
FIXTURE_GET /user/repos?page=2 -> 200 len=0 names=[] clone_urls=[]
FIXTURE_GET /user/orgs -> 200 len=0 names=[] clone_urls=[]
FIXTURE_NOAUTH -> 401 {"message": "Bad credentials"}
```

GUI launch (8 s dwell before screenshot; full log `gui-probe.log`, app stderr `launch-gui15.log`):

```
APP_PID=779176 MODE=gui15
APP_ALIVE_AFTER_8S=True poll=None
GRIM_EXIT=0 stdout='' stderr='' exists=True
SCREENSHOT_SIZE=(2560, 1664) mode=RGB bytes=491394
SIGTERM_OWN_PID=779176
APP_EXIT_AFTER_SIGTERM=-15
FIXTURE_EXIT=-15
PREEXISTING_STILL_ALIVE=[540786, 541487, 547029]
```

`APP_EXIT_AFTER_SIGTERM=-15` means the process was terminated by SIGTERM (no graceful-exit handler observed). No SIGKILL was needed.

Explicitly NOT done / unavailable: typing the token, clicking Connect/Device sign-in, repo list rendering from a connected session, selecting repos, running a backup/clone, and any post-connect dashboard screenshot. These need input automation (`xdotool`/`wtype`/`ydotool` or python-xlib) that is missing here; no such claim is made.

### Screenshots (in `docs/performance/evidence/raw-regression/`)

- `gui-launch-fullscreen.png` — full-output `grim` capture (2560×1664) during the GUI-fixture launch; sha256 `84ed898f9186422555bd9f5a724caba252aa259b6c93f0110cbf3ccc39d42287`
- `gui-launch-window-crop.png` — PIL crop of the app window from the above (1600×1120); sha256 `da01c57d81082f689bd1992d6cd93d2065797596e3125e8040c666bc7fb7be24`
- `plain15-fullscreen.png` / `plain15-window-crop.png` — same captures from the §3 launch (identical hashes to the GUI captures, as observed: the disconnected window and desktop behind it were static)

Visual description (inspected by opening both crops with the image reader): dark-background window titled “Gosh GitHub Backup Manager” showing the disconnected state — “Gosh / Backup Manager”, heading “Connect to GitHub”, subtitle “Sign in to choose repositories for a local backup.”, a Token / Device sign-in tab pair (Token highlighted mint), label “Personal access token”, empty input with placeholder “Enter your GitHub token” and a visible text cursor, a muted/disabled-looking “Connect” button, “Required scopes repo · read:user · read:org”, and a “Create a token on GitHub” button. No repo list is shown (not connected).

Comparison vs `docs/migration/evidence/gpui-dashboard-dark.png` (exists, 81348 bytes, PNG 1400×950 RGB): method is side-by-side visual inspection only — **no pixel-diff claim** (no diff tool run). The reference shows the *connected* Dashboard state (left nav Dashboard/Repositories/Backup/Settings/About/User manual, “101 Repositories / 101 Stars / 4950 Forks” cards, Recent backups, GitHub activity, `@fixture` + Disconnect), whereas this run necessarily shows the pre-connect screen because input driving was unavailable. The two share the same dark theme palette (near-black blue-green background, mint accents, rounded cards/buttons), but they are different app states at different window sizes, so layout/pixel equivalence cannot be concluded from this pair.

## 3. Isolated 15 s launch of the final binary — PASS (adapter selected, no panic)

Separate launch (mode `plain15`): isolated HOME under the temp dir, `RUST_LOG=info`, fixture env roots set (no connect attempted, no external network), 15 s dwell, then SIGTERM to own PID only. Full app stderr: `docs/performance/evidence/raw-regression/launch-plain15.log`; probe log: `plain15-probe.log`.

```
APP_PID=778501 MODE=plain15
APP_ALIVE_AFTER_15S=True poll=None
SIGTERM_OWN_PID=778501
APP_EXIT_AFTER_SIGTERM=-15
FIXTURE_EXIT=-15
PREEXISTING_STILL_ALIVE=[540786, 541487, 547029]
```

Adapter-selection lines (verbatim from `launch-plain15.log`):

```
[INFO  gpui_renderer_wgpu::wgpu_context] Found 2 GPU adapter(s):
[INFO  gpui_renderer_wgpu::wgpu_context]   - Apple M5 (G17G C0) (vendor=0x10005, device=0x0000, backend=Gl, type=IntegratedGpu)
[INFO  gpui_renderer_wgpu::wgpu_context]   - llvmpipe (LLVM 23.1.8, 128 bits) (vendor=0x10005, device=0x0000, backend=Vulkan, type=Cpu)
[INFO  gpui_renderer_wgpu::wgpu_context] Testing adapter: Apple M5 (G17G C0) (Gl)...
[INFO  gpui_renderer_wgpu::wgpu_context] Selected GPU (passed configuration test): Apple M5 (G17G C0) (Gl)
[INFO  gpui_renderer_wgpu::wgpu_context] Selected GPU adapter: "Apple M5 (G17G C0)" (Gl)
```

Panic check: `grep -i panic` on both launch logs returns no matches (count 0 in `launch-plain15.log` and `launch-gui15.log`). The only non-adapter INFO noise is zbus portal/a11y handshake chatter and `[INFO  gpui_platform_linux::linux::platform] activate is not implemented on Linux, ignoring the call`.

Memory at dwell (smaps_rollup + status, reported together as required):

- 15 s launch (PID 778501): `Rss: 126896 kB | Pss: 107794 kB | Shared_Clean: 22064 kB | Shared_Dirty: 64 kB | Private_Clean: 47488 kB | Private_Dirty: 57280 kB` → Private = 104768 kB; `VmHWM: 170320 kB | VmRSS: 170320 kB | VmSize: 1314880 kB`
- GUI-fixture launch (PID 779176, 8 s): `Rss: 117072 kB | Pss: 98497 kB | Shared_Clean: 21440 kB | Shared_Dirty: 64 kB | Private_Clean: 47280 kB | Private_Dirty: 48288 kB` → Private = 95568 kB; `VmHWM: 160768 kB | VmRSS: 160496 kB | VmSize: 1175088 kB`

These are single-sample, whole-process values for the disconnected connect screen under two other `/work` instances plus desktop load; they are not attributions and are not compared against the baselines in `docs/performance/baselines/` here.

## Failures

None in fmt/clippy/test or the 15 s launch. The one gap is §2: the full driven-GUI backup path could not be exercised because input-automation tooling (`xdotool`, `wtype`, `ydotool`, python-xlib) is missing on this host and `tests/gui_fixture.py` ships no driver. The fixture server + isolated launch + screenshot subset above is the evidence available; the connected/dashboard GUI path remains unverified by this tester.

## Artifacts

- This file: `docs/performance/evidence/regression-suite.md`
- `docs/performance/evidence/raw-regression/cargo-test.log`
- `docs/performance/evidence/raw-regression/gui-probe.log`, `plain15-probe.log`, `probe_gui.py`
- `docs/performance/evidence/raw-regression/launch-gui15.log`, `launch-plain15.log`
- `docs/performance/evidence/raw-regression/{gui-launch,plain15}-{fullscreen.png,window-crop.png}`

No production source was modified. Retain `/tmp/gosh-regression-A.jsfQjO/` (isolated HOMEs + origins) if re-inspection is needed.
