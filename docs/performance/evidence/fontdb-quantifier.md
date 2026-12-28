# Fontdb quantifier — cost of GPUI Linux eager system-font enumeration

Host: Linux aarch64, workspace git `b9c652a`. Versions pinned from root `Cargo.lock`:
**fontdb 0.23.0** (the copy cosmic-text 0.19.0 uses; root lock also carries fontdb 0.24.0 for
another dependent), **cosmic-text 0.19.0**, **gpui / gpui_platform_linux / gpui_renderer_wgpu 0.3.0**.
Harness: standalone project `docs/performance/diag-fontdb/` (empty `[workspace]`, bins
`fontdb-probe`), built with the framework-investigator build env
(`PATH=$HOME/zigshim:$HOME/.cargo/bin:$PATH CC=cc CXX=c++ RUST_FONTCONFIG_DLOPEN=1
RUSTFLAGS="-L native=$HOME/sysroot/usr/lib64"`); built in ~11 s. No production source touched.

## Headline verdict

**The enumeration retains ≈0.7 MiB PSS / 0.8 MiB VmRSS (median) on this host — under 0.5% of the
production app's 168 MiB RSS — and it is *not* avoidable from app code with any public GPUI 0.3.0
API.** The 183.5 MiB of font files is mmap'd transiently one file at a time and unmapped; it is
never retained as process RSS. Patching `gpui_platform_linux` to skip system fonts would buy
~1 MiB (≤2.7 MiB in the bimodal high mode below) at the cost of vendoring a crate via `[patch]`
and losing all system-font fallback (emoji/CJK/symbols render as .notdef unless the app ships
them). **Not worth a GPUI patch for memory on this host.** Startup *time* was not measured here;
that, not RSS, is the only plausible remaining reason to revisit.

## Correction to the inherited face count

Resource-auditor counted `fc-list` lines: **546**. That is not what fontdb loads. The probe
reports, identically in all 6 runs: **209 faces from 197 unique files**. Corroborated
independently: `find /usr/share/fonts ~/.local/share/fonts ~/.fonts /usr/local/share/fonts
-iname '*.ttf' -o '*.otf' -o '*.ttc' -o '*.otc'` = 197 files / 192,446,152 B ≈ **183.5 MiB**.
The gap is mechanical:

- fontdb's directory scan only loads `ttf|ttc|otf|otc` extensions
  (`fontdb-0.23.0/src/lib.rs:368-377` in `load_fonts_dir_impl`); the other ~35 files `fc-list`
  names (bitmap/pcf etc.) and extra `fc-list` lines per file are never parsed.
- 209 faces > 197 files because `.ttc` collections yield one `FaceInfo` per face
  (`lib.rs:236-251`, `fonts_in_collection`).

Production GPUI takes the identical code path with identical features (cosmic-text default
features include `fontconfig` → `fontdb/fontconfig`, `cosmic-text-0.19.0/Cargo.toml:34-42`), so
209 faces is also the production enumeration size on this host.

## Measured stages (medians of 3 runs, kB; harness reads /proc/self at each stage)

Probe stages: (0) start, (1) `Database::new()` + `load_system_fonts()`, (2) 10× `db.query()`
(Inter/SansSerif, Normal/Medium), (3) `drop(db)`, (4) `cosmic_text::FontSystem::new()`,
(5) `drop(FontSystem)`. Full JSON per run was printed by the harness; a runner paused the
process between stages (stdin ack) and snapshotted `/proc/<pid>/maps` + `smaps_rollup` at
stage 1 of run 1.

| Stage | VmRSS | VmHWM | PSS | Private (Clean+Dirty) | Anonymous | Shared_Clean |
|---|---:|---:|---:|---:|---:|---:|
| 0-start | 2,144 | 2,144 | 729 | 720 | 288 | 1,424 |
| 1-after-load_system_fonts | 2,976 | 2,976 | 1,434 | 1,424 | 816 | 1,552 |
| 2-after-query×10 | 2,976 | 2,976 | 1,434 | 1,424 | 816 | 1,552 |
| 3-after-drop(db) | 2,976 | 2,976 | 1,434 | 1,424 | 816 | 1,552 |
| 4-after-cosmic-FontSystem::new() | 3,088 | 3,088 | 1,530 | 1,520 | 912 | 1,568 |
| 5-after-drop(FontSystem) | 3,088 | 3,088 | 1,530 | 1,520 | 912 | 1,568 |

Deltas (stage1 − stage0): **VmRSS +832 kB (0.81 MiB), PSS +705 kB (0.69 MiB), Private +704 kB,
Anonymous +528 kB (0.52 MiB), Shared_Clean +128 kB, Private_Clean +0.** Stage2 adds exactly 0.
Stage4 over stage3 adds +112 kB VmRSS / +96 kB Anonymous / +96 kB PSS — cosmic-text's own
overhead beyond the DB (locale/fallback tables, `monospace_font_ids` scan; `system.rs:217-267`).

**Bimodality (important caveat):** across 6 total runs (two batches of 3), 2 runs landed in a
high mode at stage 1: Anonymous 2,832/2,736 kB, VmRSS 4,976/4,912 kB (delta ≈ +2.5 MiB
Anonymous / +2.7 MiB VmRSS vs stage 0); the other 4 runs cluster at the median above. The mode
is allocator behaviour (glibc retaining freed heap pages from fontconfig parsing + Vec growth),
not file-backed pages: Shared_Clean and Private_Clean are unchanged in high mode too. Medians
(2984 kB VmRSS over 6 runs) are unaffected in kind. Report both: **typical retained ≈0.8 MiB
VmRSS, worst observed ≈2.7 MiB**.

**Retained after drop = 100% of the stage-1 delta.** Stage 3 and stage 5 are byte-identical to
stages 1 and 4 in every run: glibc does not return the freed heap pages to the OS. So in the
production app the enumeration's heap footprint is permanently resident (but it is the same
pages GPUI would reuse for later allocations; skipping enumeration would show up as a smaller
RSS only until the allocator grows into that space anyway).

**Transient/mmap category: zero retained, and peak-capped.** `VmHWM == VmRSS` at every stage in
all 6 runs, so the during-parse peak never exceeded the post-load RSS. The stage-1
`/proc/<pid>/maps` snapshot contains **no font-file mappings at all** (only the probe binary's
own segments), and `smaps_rollup` shows `Pss_File` ≈ binary only. Mapped-then-unmapped file
pages live in the page cache (system RAM, shared, not process PSS/RSS); they can inflate
*other* processes' Shared_Clean accounting transiently (the framework-investigator saw exactly
that swing), but they are not a per-process cost GPUI retains.

Query stage note: `query_hits` was 0/10 — "Inter" is not installed system-wide (the app bundles
it) and no face matched the configured SansSerif family name on this host; the calls still
exercise the full candidate scan (`fontdb lib.rs:661-669`) and retain nothing.

## What fontdb retains per face (source-inspected)

`load_font_file_impl` (memmap feature, which cosmic-text enables via `fontdb/memmap`):
`fontdb-0.23.0/src/lib.rs:267-273` opens the file, mmaps it into a temporary `Mmap`,
calls `load_fonts_from_file(path, data)`, and the mapping is dropped when the function returns.
`load_fonts_from_file` (`lib.rs:233-234`) stores **`Source::File(path)` — a `PathBuf` only** —
in each `FaceInfo`. There is no retained mmap and no retained file bytes for system fonts
(`Source::SharedFile` with a live `Arc<Mmap>` is only created on demand by
`make_shared_face_data`, `lib.rs:741-777`, which the enumeration path never calls).
The non-memmap build reads the file into a `Vec` and likewise drops it (`lib.rs:288-293`).

Retained per face is one `FaceInfo` (`lib.rs:811-857`): `id`, `source: Source::File(PathBuf)`,
`index: u32`, `families: Vec<(String, Language)>`, `post_script_name: String`, and
`style/weight/stretch/monospaced` scalars. Parsing touches only the sfnt directory + `name`,
`OS/2`, and `post` tables (`parse_face_info`, `lib.rs:1034-1055`) — no cmap/glyf traversal, no
coverage ranges are stored in fontdb 0.23 `FaceInfo`. Measured payload over all 209 faces:
family strings 3,309 B + PostScript names 3,964 B + unique source paths 11,346 B ≈ **18 KiB**.
The rest of the ~0.5 MiB median Anonymous delta is `SlotMap`/`Vec` overhead, allocator rounding
and fragmentation, plus fontconfig-parser transients retained by the allocator (hence the
bimodal high mode). `Database` itself is just the `SlotMap<InnerId, FaceInfo>` plus five generic
family strings (`lib.rs:152-159`).

Binary sources differ: GPUI `add_fonts` loads the bundled Inter as `Source::Binary(Arc<bytes>)`
(`gpui_renderer_wgpu-0.3.0/src/cosmic_text_system.rs:329-336`) — that 857 KiB *is* retained,
but it is the app's chosen font, not enumeration cost.

## Is it avoidable from app code? No (public GPUI 0.3.0 API)

Call chain, all defaults hard-coded:

1. `gpui_platform::application()` → `current_platform(false)`
   (`gpui_platform-0.3.0/src/gpui_platform.rs:17-19,84-105`).
2. → `gpui_platform_linux::current_platform(headless)` → `linux_platform(allowed_modes)`
   (`gpui_platform_linux-0.3.0/src/linux.rs:40-54`). The only parameter anywhere is
   `headless: bool` / `WindowingModes`.
3. → `LinuxPlatform::new(allowed_modes)` (`linux/platform.rs:324-348`) →
   `LinuxCommon::new(signal)` (`platform.rs:332`).
4. `LinuxCommon::new` constructs the text system eagerly:
   `Arc::new(crate::linux::CosmicTextSystem::new("IBM Plex Sans"))` (`platform.rs:127-128`;
   else-branch is `NoopTextSystem` only when neither wayland nor x11 feature is on, `:129-130`).
5. `CosmicTextSystem::new` (`gpui_renderer_wgpu-0.3.0/src/cosmic_text_system.rs:131-132`) calls
   cosmic-text `FontSystem::new()` → `load_fonts` → `db.load_system_fonts()`
   (`cosmic-text-0.19.0/src/font/system.rs:191-196,434-438`).

`CosmicTextSystem::new_without_system_fonts` **does exist and is public**
(`cosmic_text_system.rs:147-164`: `FontSystem::new_with_locale_and_db("en-US", Database::new())`,
an empty DB that `add_fonts` can later populate), and `CosmicTextSystem` is re-exported
(`pub use cosmic_text_system::*`, `gpui_renderer_wgpu.rs:6`). It is used by GPUI's own tests
(`cosmic_text_system.rs:1213,1232,1324,1367`) and by `bench_text_system`… no — bench also
hardcodes `::new` (`gpui_platform.rs:96`). But it is **unreachable from an app**: the
`gpui_platform_linux` root exports only `current_platform`/`linux_platform`
(`gpui_platform_linux.rs:4`); `LinuxPlatform`/`LinuxCommon` are `pub(crate)`
(`platform.rs:87,291`); and `Platform::text_system()` (`platform.rs:584-586`) returns the
pre-built `Arc` stored in `LinuxCommon`. `gpui::Application::with_platform(Rc<dyn Platform>)`
(`gpui-0.3.0/src/app.rs:247`) is public, but using it means implementing the whole `Platform`
trait (41 fn items in `gpui-0.3.0/src/platform.rs:394-…`) around a `LinuxPlatform` the app
cannot construct. There is no env var, feature flag, or constructor argument in 0.3.0 that
selects `new_without_system_fonts` (verified by grepping all five crates: the only
`CosmicTextSystem::new(` call sites are `platform.rs:128` and `gpui_platform.rs:96`).

## Patch size if `gpui_platform_linux` were patched anyway

Two shapes:

- **Minimal hard-coded patch (1 file, 1 line + vendoring):** `platform.rs:128`
  `CosmicTextSystem::new` → `::new_without_system_fonts`. Removes enumeration for every Linux
  user of the patched crate; no API surface. Real cost is not the line — it is carrying the
  crate via `[patch.crates-io]` (as the workspace already does for calloop/khronos-egl) and
  rebasing it on every GPUI bump. Behavioural cost: zero system fallback — emoji, CJK, symbols,
  and any family the app doesn't bundle render as missing glyphs.
- **Proper plumbed API (~6 files, ~40-80 lines incl. call-site updates):** thread a
  `use_system_fonts: bool` through `LinuxCommon::new(signal, …)` (`platform.rs:118-128`),
  `LinuxPlatform::new(allowed_modes, …)` (`platform.rs:324-332`, plus internal callers at
  `platform.rs:1773,2171`), `linux_platform`/`current_platform` (`linux.rs:40-54`, root
  re-export in `gpui_platform_linux.rs:4`), `gpui_platform::current_platform`/`application`/
  `linux`/`bench_text_system` (`gpui_platform.rs:17-19,84-105`), and the app call site
  (`crates/gosh-app/src/main.rs:55` `application()` → a `with_platform` variant). An env-var
  gate inside `LinuxCommon::new` (~3 lines) is the cheap middle ground but makes production
  behaviour environment-dependent.

Either shape saves a median **0.81 MiB VmRSS / 0.69 MiB PSS** (worst observed run 2.7 MiB)
against production RSS 168.3 MiB — and less in practice, because freed heap pages would be
reused by later allocations. **Recommendation: do not patch for memory.** Revisit only with
startup-time measurements if font enumeration shows up there (cosmic-text warns `FontSystem::new`
"can take up to a second", `system.rs:184-193`; this probe did not time it).

## Reproduction

```
# build (env per framework-investigator.md: zig shim + RUST_FONTCONFIG_DLOPEN=1 + sysroot -L)
cargo build --release --manifest-path docs/performance/diag-fontdb/Cargo.toml
# run: prints one JSON line per stage; FONTDB_PROBE_PAUSE=1 pauses on stdin between stages
FONTDB_PROBE_PAUSE=1 docs/performance/diag-fontdb/target/release/fontdb-probe
```

## Unresolved

- Bimodal high mode (~+1.9 MiB extra Anonymous in 2/6 runs): attributed to glibc allocator
  retention by elimination (no file-backed category moves), but not proven with a heap profiler
  (none available on host).
- Startup time of enumeration not measured (out of assigned scope; RSS only).
- Whether the production allocator (same glibc, but GPUI allocates heavily around platform
  creation) retains the same footprint coherently — inferred from the probe, not observed
  in-process in the real binary.
