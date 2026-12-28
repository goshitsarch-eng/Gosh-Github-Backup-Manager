# Framework investigator — GPUI 0.3.0 floor vs text vs full app

Host: Linux aarch64, 10 cores, `DISPLAY=:0`, `WAYLAND_DISPLAY=wayland-0` (ambient env kept except `HOME`).
Workspace at git `b9c652a`. Production binary: `target/release/gosh-github-backup-manager` (32,780,992 B).
Diag binaries: `diag-empty` 25 MB, `diag-label` 26 MB (both stripped, thin-LTO).

## Headline attribution (10 s idle, isolated `HOME`, means of 3)

| Stage | VmRSS (status) | VmHWM | smaps PSS | Private_Dirty | Threads |
|---|---:|---:|---:|---:|---:|
| `diag-empty` (1200×800 window, empty div) | **156,592 kB ≈ 152.9 MiB** | 156,592–157,216 kB | 88,844–89,772 kB | 56,400–56,816 kB | 28–29 |
| `diag-label` (+ bundled Inter, one label) | **163,931 kB ≈ 160.1 MiB** | = VmRSS each run | 90,102–106,521 kB (see caveat) | 56,624–58,960 kB | 29–33 |
| Incremental text/font cost | **+7,339 kB ≈ +7.2 MiB VmRSS** | — | unreliable across runs (below) | ≈ +1–2 MiB | +0–4 (Mesa variance) |
| Full production app | pending (see below) | pending | pending | pending | pending |

So roughly **153 MiB VmRSS is framework floor before any app UI or text**: GPUI + wgpu/Vulkan(GL) driver
libraries resident, eager system-font DB scan, 10 background workers + timer, llvmpipe/Mesa threads and
buffers. One Inter label adds only ~7 MiB VmRSS. The historical 198 MiB and close-out ~160–164 MiB
figures (`docs/migration/performance-report.md:35,76`) bracket the label/full-app range measured here.

Caveats on PSS: label runs 2–3 show `Private_Clean` 44,160/44,192 kB and `Shared_Clean` 23,456/23,440 kB
vs run 1 (17,120 / 50,464 kB) and empty runs (~16.5 MB / ~50.4 MB). ~27 MB of file-backed pages (system
font files / shared libs) flipped from shared-clean to private-clean accounting between runs, inflating
PSS by ~15 MB with no matching VmRSS change. PSS therefore cannot rank empty vs label; VmRSS and
Private_Dirty (nearly identical, +≈1.2 MiB mean for label) are the stable signals. Raw data:
`docs/performance/diag/measure-results.json`, script `docs/performance/diag/measure.py`.
Note VmRSS consistently exceeds smaps_rollup `Rss` by 33–39 MB in diag runs (and ~43 MB in profiler
raw runs); both metrics are reported as read, the gap is unexplained here (estimate: driver/GPU-buffer
accounting visible in `status` but not rollup). Do not sum them.

Full app: **pending per task rule** — `docs/performance/evidence/memory-profiler.md` did not exist at
measurement time, and production instances were already running (`pgrep` showed PIDs 540786, 541487,
547029 under `/work/…` and 645294 under this workspace), so I skipped my own production run as instructed.
Provisional cross-check only (not my measurement, profiler-owned): `raw-profiler/run1.json`–`run4.json`
at 10 s show production VmRSS 171,104 / 172,640 / 172,240 / 166,816 kB, VmHWM 170,912–177,760 kB,
28–37 threads — i.e. full app ≈ +4 to +9 MiB VmRSS over `diag-label`, ≈ +10 to +16 MiB over `diag-empty`.
Treat as pending until memory-profiler publishes its attribution.

## GPUI internals (inspected sources, registry `index.crates.io-1949cf8c6b5b557f`)

### Init path
- `gpui_platform::application()` = `gpui::Application::with_platform(current_platform(false))`
  (`gpui_platform-0.3.0/src/gpui_platform.rs:17-19`); on Linux that is
  `gpui_platform_linux::current_platform(false)` → `linux_platform(WindowingModes::all())` →
  `LinuxPlatform::new` (`gpui_platform_linux-0.3.0/src/linux.rs:40-54`, `linux/platform.rs:324-348`).
  Platform creation happens eagerly at the `application()` call in `main.rs:55`, before the run
  callback — including event-loop creation, executor sources, dispatcher threads, and text system.
- `App::new_app` pulls `platform.background_executor()/foreground_executor()`, wraps
  `platform.text_system()` in `gpui::TextSystem` (`gpui-0.3.0/src/app.rs:1090-1100`), and creates two
  1 MiB arenas (`app.rs:1186-1187`); `Arena::new` eagerly allocates its first chunk
  (`gpui-0.3.0/src/arena.rs:97-100`, chunk `alloc` in `Chunk::new`). Untouched arena pages should not
  RSS until touched (estimate, not measured per-arena).

### Renderer backend on Linux: wgpu, not Blade
- Linux windows construct `gpui_renderer_wgpu::WgpuRenderer` (`gpui_platform_linux-0.3.0/src/linux/x11/window.rs:783`,
  `…/wayland/window.rs:598`). No Blade crate exists in the Linux dependency graph.
- Instance: `Backends::VULKAN | Backends::GL` (`gpui_renderer_wgpu-0.3.0/src/wgpu_context.rs:492-494`);
  adapter enumeration over `Backends::all()`, sorted discrete > integrated > other > virtual > CPU,
  each candidate test-configured against the real surface (`wgpu_context.rs:523-547`, sort at `:615-…`);
  software (llvmpipe) adapters are *not* rejected on the normal path (`new`, `:133-140`; rejection only
  via `new_rejecting_software`, `:143-150`). Device uses `Limits::downlevel_defaults()` (`:462-464`).
- Surface: preferred `Bgra8Unorm`/`Rgba8Unorm`, size = window size clamped to
  `max_texture_dimension_2d` (`wgpu_renderer.rs:390-485`; clamp at `:455-460`), present mode `Fifo`
  fallback (`:479`), `desired_maximum_frame_latency: 2` (`:480`). At 1200×800 that is 3.66 MiB per
  surface image (estimate of GPU-side allocation; with llvmpipe it lands in process RAM).
- Renderer core preallocates a 2 MiB instance buffer/texture (`(2 * 1024 * 1024).min(…)`,
  `wgpu_renderer.rs:1227,1242`) and compiles all pipelines at creation (`create_pipelines` called
  from `WgpuRendererCore::new`, `:1193`). Shader/driver compilation cost is inside the empty-window floor.

### Threads spawned at startup
- `LinuxDispatcher::new` spawns `available_parallelism()` worker threads named `Worker-0…N` (min 2,
  `gpui_platform_linux-0.3.0/src/linux/dispatcher.rs:28-52`) plus one `Timer` thread with its own
  calloop loop (`dispatcher.rs:54-96`). On this 10-core host: **10 workers + 1 timer, eagerly**, created
  via `LinuxCommon::new` (`platform.rs:134-140`) during `LinuxPlatform::new`.
- Observed total 28–33 threads (diag) = main + 10 workers + timer + smol/blocking/async-io + 3× zbus
  (power/notification listeners; `smol::spawn` at `platform.rs:166-174`) + variable Mesa/llvmpipe
  threads (`agx-bo-cache`, `agx_sh*`, `disk$*`, `gdrv0`, count fluctuates run-to-run). Stack RSS for
  idle workers is part of Private_Dirty but not separable with available tools (no smem/heaptrack).

### Text system & fonts: eager system DB, lazy faces/glyphs
- With `wayland`/`x11` features, `LinuxCommon::new` builds `CosmicTextSystem::new("IBM Plex Sans")`
  (`platform.rs:127-128`; re-exported at `linux/text_system.rs:1`), otherwise `NoopTextSystem` (`:130`).
- `CosmicTextSystem::new` calls cosmic-text `FontSystem::new()` (`gpui_renderer_wgpu-0.3.0/src/cosmic_text_system.rs:131-132`)
  → `new_with_fonts(empty)` → `load_fonts` → **`db.load_system_fonts()` eagerly**
  (`cosmic-text-0.19.0/src/font/system.rs:191-196,434-438`). On Linux fontdb-0.23 scans fontconfig
  dirs or falls back to `/usr/share/fonts`, `/usr/local/share/fonts`, `$HOME/.fonts`,
  `$HOME/.local/share/fonts` (`fontdb-0.23.0/src/lib.rs:400,460-473,485-497`). This happens even for
  `diag-empty` with no text — a fixed startup cost in both time and resident file-backed pages
  (font face metadata; font file data itself is mmap/page-cache, hence the Shared_Clean swings).
- Faces are loaded lazily per family on first `font_id()` (`cosmic_text_system.rs:190-209,339-…`,
  cached in `font_ids_by_family_cache`, `:59`), and `add_fonts` only registers binary sources in the
  DB (`:329-336`) — parsing/rasterization happens on first use. Production call:
  `crates/gosh-app/src/main.rs:61-65` (`include_bytes!` Inter, 857 kB file).
- The `font-kit` feature on Linux only swaps the best-match scoring implementation
  (`cosmic_text_system.rs:950-976` vs non-font-kit fallback) using `zed-font-kit` types; it does not
  drive font discovery on Linux. (`gpui_platform`'s `font-kit` feature maps only to macOS:
  `gpui_platform-0.3.0/Cargo.toml` features table.)
- Recommended rendering mode is `Subpixel` (`cosmic_text_system.rs:277-283`).

### Atlas & glyph cache
- Default packed atlas texture: **1024×1024 device pixels** (`gpui_renderer_wgpu-0.3.0/src/wgpu_atlas.rs:18-21`),
  allocated lazily on first tile that fits; tiles >512 px in either dimension get dedicated textures
  (`:23-28`, allocation at `:390-423`, texture creation `:428-…`). Monochrome (R8Unorm) 1024² = 1.0 MiB,
  color/subpixel 1024² = 4.0 MiB per texture (byte math in `push_texture`). Max 16,384 packed tiles
  per texture (`:24`). Empty window allocates no atlas texture (no glyphs/images); one label allocates
  ≥1 monochrome atlas (and likely a subpixel color atlas) — estimates from code, GPU-side under wgpu/llvmpipe.
- Window glyph cache: `MAX_GLYPH_CACHE_ENTRIES = 16_384`, cleared wholesale on overflow
  (`gpui-0.3.0/src/window.rs:1447,1499-1501`); whole cache also cleared on scale-factor change or
  atlas invalidation (`window.rs:1455-1460`). No per-entry LRU eviction for glyphs.
- A reclaim-poll thread (`wgpu-atlas-reclaim`) is spawned on demand by the atlas, not at startup
  (`wgpu_atlas.rs:167-169`) — it did not appear in diag thread lists at 10 s idle.

## Diag apps & build

`docs/performance/diag/` is a standalone crate (`[workspace]` table in its `Cargo.toml`, does not join
the parent workspace; root `Cargo.toml` untouched). Bins: `diag-empty` (empty full-size div),
`diag-label` (same window + Inter via `add_fonts`, mirroring `main.rs:61-65`, one label). Dependencies
match production (`crates/gosh-app/Cargo.toml:16-17`): `gpui = 0.3.0`,
`gpui_platform = { features = ["font-kit","wayland","x11"] }`, `[profile.release] lto="thin", strip=true`,
plus production's `[patch.crates-io]` calloop/khronos-egl pins (root `Cargo.toml`). `Cargo.lock` copied
from production lock so transitive versions match (verified: first unpinned build resolved newer crates
and failed on missing `fontconfig.pc`; see build notes).

Build environment actually required on this host (not in `Cargo.toml`): `cc` absent → use zig shim
(`PATH=$HOME/zigshim:$HOME/.cargo/bin:$PATH`, `CC=cc CXX=c++`, shim forces `-target aarch64-linux-gnu`);
`RUST_FONTCONFIG_DLOPEN=1` (yeslogic-fontconfig-sys dlopen path, build.rs:2-8);
`RUSTFLAGS="-L native=$HOME/sysroot/usr/lib64"` for unversioned `libxcb.so`/`libxkbcommon.so` linker
names (system has only `.so.1`/`.so.0`). With those: `cargo build --release` succeeded in ~79 s
(incremental second phase), producing both bins. One benign warning: unused `Element` import in
`diag-empty.rs` (left as measured). Earlier failures preserved in session log: `linker cc not found`,
then fontconfig pkg-config panic, then xcb/xkbcommon link errors — all environmental, not code errors.

Measurement: `measure.py` launches each binary with a fresh temp `HOME`, ambient `DISPLAY=:0`/
Wayland env, samples `/proc/<pid>/status` + `smaps_rollup` + thread comms at 10 s, SIGTERMs only its
own PIDs. 3 runs each. No diag processes remained afterward. Production binary **not** measured (other
instances running; skipped per instructions).

## Unresolved / unavailable
- Full-app attribution pending `memory-profiler.md` (absent at measurement); raw-profiler numbers above are provisional cross-check only.
- Per-component split inside the 153 MiB floor (wgpu/Vulkan driver libs vs font DB vs thread stacks vs llvmpipe buffers vs surface) unavailable: no smem/heaptrack/valgrind/perf on host; smaps_rollup alone cannot attribute shared file-backed pages.
- VmRSS–smaps-Rss gap (33–43 MiB) unexplained; both series reported raw.
- Headless-engine (sway/llvmpipe) vs real-GPU split unavailable on this host; floor likely lower on hardware GPU (per `performance-report.md:51-53` caveat, unverified here).
- Atlas texture counts for label run inferred from code, not observed (no GPU-side accounting tool).
