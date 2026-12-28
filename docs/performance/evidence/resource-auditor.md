# Resource auditor — assets, fonts, caches (idle-RSS / 160–198 MiB investigation)

Workspace at git `b9c652a`, clean tree. Read-only audit; no production source changed.
Method: `main.rs`, `theme.rs`, `components/mod.rs`, `components/text_input.rs` read in full;
`app.rs` (2925 lines) and `pages.rs` (1971 lines) read via full-text search over every
`include_bytes!`/`add_fonts`/`Image`/`font`/`HashMap`/`Vec` site plus targeted windows
around each hit (all hit sites inspected). GPUI 0.3.0 sources read under
`~/.cargo/registry/src/*/gpui-0.3.0`, `gpui_platform_linux-0.3.0`,
`gpui_renderer_wgpu-0.3.0`, `cosmic-text-0.19.0`, `fontdb-0.23.0` (the version in
`Cargo.lock` for cosmic-text). Font binaries parsed with a small Python/sfnt-table
reader and `fc-query` (fontTools not installed: `ModuleNotFoundError`).

## 1. Inventory

| Resource | Size on disk | Embedded / loaded / how | Decoded copies in RAM |
|---|---|---|---|
| `assets/fonts/Inter.ttf` | 876,576 B (857 KiB) | **Embedded + loaded at startup.** `include_bytes!` in `crates/gosh-app/src/main.rs:62`, passed as `Cow::Borrowed` to `cx.text_system().add_fonts(...)` at `main.rs:61-63`, before the window opens. Only font family the app requests: `FONT_FAMILY = "Inter"` (`theme.rs:60`), applied once at the root (`app.rs:2568`); weights used are only NORMAL (400) and MEDIUM/heading (`theme.rs:61-62`). | 1× in binary `.rodata` (857 KiB, file-backed pages touched at load). fontdb wraps it in `Source::Binary(Arc<…>)` (`cosmic_text_system.rs:333` in gpui_renderer_wgpu 0.3.0; `fontdb-0.23.0/src/lib.rs:203-229`) — at most one extra heap copy of the same 857 KiB. Face parsing is metadata-only (`parse_face_info`); the one variable face is then held as a swash `Font` borrowing that data. Glyphs are rasterised on demand into the wgpu atlas (see §3). |
| `assets/fonts/JetBrainsMono.ttf` | 187,208 B (183 KiB) | **Not embedded, not loaded, never referenced.** Zero hits for `JetBrains` in `crates/`, `Cargo.toml`, packaging, or scripts. The app's only family name is "Inter" (`theme.rs:60`). (The host happens to have a *different* JetBrains Mono Nerd Font installed system-wide; the app never requests it, so it is never turned into a `LoadedFont`.) | 0 |
| `assets/fonts/SpaceGrotesk.ttf` | 136,676 B (134 KiB) | **Not embedded, not loaded, never referenced.** Zero hits for `SpaceGrotesk`/`Space Grotesk` in `crates/` or packaging. | 0 |
| `desktop/icon.png` (512×512 RGBA) | 4,648 B | **Embedded + decoded.** `include_bytes!("../../../desktop/icon.png").to_vec()` → `Image::from_bytes(Png, …)` (`app.rs:334-337`), stored for the view's lifetime in `icon: Arc<Image>` (`app.rs:250`). Rendered once on the Connect page at 40 px (`pages.rs:254`: `img(self.icon.clone()).size(px(40.0))`). | Encoded Vec 4.6 KiB (CPU, persistent). On first Connect render decoded via `Image::to_image_data` → `decode_static_image` (`gpui-0.3.0/src/platform.rs:3752-3755, 3609-3617`): 512×512×4 = **1.0 MiB BGRA CPU** (`RenderImage`, kept in GPUI's asset cache while claimed) **plus a GPU/atlas copy** (~1.0 MiB in an atlas texture; under llvmpipe that is host RAM). So ~2 MiB total to show a 40×40 px picture. |
| `assets/icon.png` (512×512) | 4,648 B | Byte-identical duplicate of `desktop/icon.png` (`md5 b2d16b53…` both). Not referenced by any Rust code (the app embeds the `desktop/` copy). | 0 |
| `assets/32x32.png`, `128x128.png`, `128x128@2x.png` (256) | 232 B / 907 B / 1.9 KiB | **Packaging only.** Installed by `packaging/deb/rules:23-28` and `packaging/rpm/…spec:60-65` into hicolor icon dirs. Never embedded in the binary. | 0 (outside the process) |
| `assets/icon.ico` (13 KiB, 6 sizes) | 13 KiB | **Windows build only.** `crates/gosh-app/build.rs:8` (`resource.set_icon("../../assets/icon.ico")`, `#[cfg(windows)]`); no-op on Linux. | 0 on Linux |
| `assets/icon.icns` | 133,219 B | **macOS bundle only.** `scripts/bundle-macos.sh:33` copies it to `AppIcon.icns`. | 0 on Linux |
| `assets/icon_32x32.rgba` | 4,096 B (= 32×32×4 raw) | **Dead in current crates.** Only reference is legacy: `legacy/iced/src/main.rs:15`. No hit in `crates/`. | 0 |
| `screenshots/img1..img5.png` (1200×800 each) | 44K+74K+93K+66K+60K ≈ 337 KiB total | **Docs only.** Referenced by `README.md:13-17`. No reference in `crates/`. | 0 |
| `githubbackup.png` (1024×1024 RGB) | 219 KiB | **Docs/social only.** No reference in `crates/`, packaging manifests, or `desktop/*.gd` found. | 0 |
| `desktop/icon.png.import`, `desktop/*.gd` (Godot spec app) | — | `desktop/` is the legacy behavioural spec (`main.rs:3-4` says so); not loaded by the Rust binary except the one icon above. | 0 besides icon |

### Is Inter fully parsed into RAM?

Inter is a **variable font**: sfnt table directory (parsed directly) contains
`fvar`, `gvar`, `avar`, `HVAR`, `MVAR`, `STAT` — 21 tables total. Largest tables:
`gvar` 421,860 B, `GSUB` 385,276 B, `GPOS` 231,504 B, `GDEF` 223,204 B, `STAT` via
`gvar` region, `cmap` only 12,300 B, `glyf` 49,912 B (offsets from the table
directory; several variable-font tables share the tail of the file, so they are
not additive). `fc-query` reports 9 named instances (Thin…Black) but fontdb
creates **one face** for this file (`fonts_in_collection` = 1 for a non-TTC
`load_font_source`, `fontdb-0.23.0/src/lib.rs:205-215`).

What reaches RAM at startup is therefore: the 857 KiB of font bytes (binary
`.rodata`, plus possibly one `Arc` copy in fontdb), one `FaceInfo` record, and —
when "Inter" is first shaped — one cosmic `Font` (swash, borrowing the bytes)
per requested family/weight key in `loaded_fonts`
(`cosmic_text_system.rs:387-443`, `load_family` filters db faces by family
name, lines 387-393). Glyph outlines are **not** pre-decoded; swash rasterises
per glyph/size/subpixel-variant on demand (`render_glyph_image`,
`cosmic_text_system.rs:516-558`) into atlas tiles. So "fully parsed" is true at
the *file-bytes* level (the whole variable font, including the 422 KiB `gvar`
for weights the app never uses, is resident/touched) but false at the
*glyph* level. Absolute size is small: ≤ ~1.7 MiB worst case (two copies),
~0.9 MiB if the `Arc` wraps the borrowed slice without copying.

## 2. System-font enumeration — the big startup exposure

Confirmed: **yes, startup enumerates and parses every system font**, and there
is no app-level switch to turn it off. The chain, all read in source:

1. `gpui_platform::application()` → `LinuxCommon::new()` unconditionally builds
   `CosmicTextSystem::new("IBM Plex Sans")` (`gpui_platform_linux-0.3.0/src/linux/platform.rs:128`
   — the `#[cfg(any(feature = "wayland", feature = "x11"))]` branch; both features
   are enabled in `crates/gosh-app/Cargo.toml:17`).
2. `CosmicTextSystem::new` calls cosmic-text `FontSystem::new()`
   (`gpui_renderer_wgpu-0.3.0/src/cosmic_text_system.rs:131-145`) whose doc
   comment explicitly warns it "allows access to any installed system fonts"
   and "can take up to a second" (`cosmic-text-0.19.0/src/font/system.rs:184-193`).
3. `FontSystem::new` → `load_fonts` → `db.load_system_fonts()`
   (`cosmic-text…/system.rs:196-209, 434-450`).
4. On Linux, `load_system_fonts` parses fontconfig config and calls
   `load_fonts_dir_impl` for **every** font dir (`fontdb-0.23.0/src/lib.rs:461-476, 503-576`),
   falling back to `/usr/share/fonts`, `/usr/local/share/fonts`, `~/.fonts`,
   `~/.local/share/fonts` (`lib.rs:485-495`).
5. Each font file is **memory-mapped** (`fontdb…/lib.rs:267-273`, `memmap2`
   branch) and `parse_face_info` extracts family names, style/weight/stretch,
   postscript name, coverage etc. for every face (`lib.rs:233-252`).

The `font-kit` feature the app enables (`gosh-app/Cargo.toml:17`) is a red
herring for this cost: in gpui_renderer_wgpu 0.3.0 it only swaps the
best-match scoring algorithm (`cosmic_text_system.rs:950-974` vs 976-1021);
it does no font discovery. `new_without_system_fonts` exists
(`cosmic_text_system.rs:147-164`, empty `Database::new()`) but
gpui_platform_linux never calls it, and the app cannot reach it through
`gpui_platform::application()`.

**Host measurement (this machine):** `fc-list | wc -l` = **546 faces**;
232 unique font files (`fc-list : file | sort -u | wc -l`), totalling
196,926,610 B ≈ **187.8 MiB on disk** (228 files / 178.0 MiB under
`/usr/share/fonts`; the rest in `~/.local/share/fonts`).
`find /usr/share/fonts ~/.fonts ~/.local/share/fonts -type f | wc -l` = 274 files.

RAM interpretation (mark as **estimate**, not measured — no smem/heaptrack on
host): font file *bytes* are mmap'd, not copied, so the 188 MiB is not resident
as such; pages touched during parsing are file-backed and reclaimable. The
persistent cost is one `FaceInfo` per face (546 × (strings + coverage ranges),
order **a few MiB**) plus the transient mmap page touches and CPU. The
dominant, certain cost is **startup time** (cosmic-text's own doc: up to ~1 s
release) and page-cache pollution, not steady-state RSS. It cannot explain
more than a small single-digit MiB of the 160–198 MiB idle figure, but it is
the largest *avoidable* startup exposure and it scales with whatever fonts
the user has installed.

## 3. GPUI-internal caches and CPU/GPU duplication (all framework-level)

These live in GPUI 0.3.0 / gpui_renderer_wgpu, apply to any GPUI app, and are
the plausible bulk of idle RSS. None is controllable from app code except by
using fewer glyphs/images.

- **Glyph atlas (wgpu).** `WgpuAtlas` storage keeps per-kind texture lists
  (monochrome / subpixel / polychrome) + a `pending_uploads` hash map
  (`wgpu_atlas.rs:49-79, 559-562`). Default atlas texture is 1024×1024
  (`wgpu_atlas.rs:18-21`); at 4 B/px that is **4 MiB per texture**, allocated
  on demand up to `max_texture_dimension_2d`, with tiles packed up to
  16,384/texture (`wgpu_atlas.rs:22-24`). On llvmpipe these textures are host
  RAM and count toward VmRSS. Three kinds × several textures ≈ **12 MiB+**
  once text has rendered (estimate from constants; actual count not measured).
- **CPU glyph staging.** `pending_glyph_images: FxHashMap<RenderGlyphParams, swash::Image>`
  (`cosmic_text_system.rs:53`) holds rasterised glyphs between bounds and
  rasterise calls; entries are removed on use (`:489`), so transient, but
  subpixel rendering expands a mask to RGBA×4 (`:504-513`: `flat_map(|&a| [a,a,a,a])`).
- **Font caches.** `loaded_fonts: Vec<LoadedFont>` grows monotonically per
  distinct (database face × features) ever requested, never evicted
  (`cosmic_text_system.rs:55, 434-443`); fallback fonts are appended lazily
  for non-Latin glyphs (`:560-581`). `font_ids_by_family_cache` and
  `loaded_font_ids_by_key` are unbounded `FxHashMap`s keyed by family
  (`:57-59, 197-209`) — entry count is per-family, so small in practice.
  cosmic-text itself caps its matches cache at 256 (`system.rs:183`).
- **Image duplication.** The app's icon exists three times when shown:
  encoded bytes in `Arc<Image>` (4.6 KiB) + decoded `RenderImage` CPU frames
  (1 MiB, `platform.rs:3584-3591, 3752-3770`) + atlas/GPU texture (~1 MiB).
  GPUI's default `RetainAllImageCache` never evicts by size
  (`image_cache.rs:214-256`: `clear`/`remove` are explicit opt-ins the app
  never calls — but with a single 512² image this is ~1–2 MiB, not a growth risk).
  `Image` decode itself swaps RGBA→BGRA in place (`platform.rs:3612-3615`),
  no extra full copy.

## 4. App-level caches and buffers (gosh-app / gosh-core / gosh-services)

No unbounded, preload-everything, or grow-only cache exists in app code.
Everything below is bounded by account size or an explicit cap:

- `selected: HashSet<i64>`, `repo_index_by_id: HashMap<i64,usize>`,
  `filtered: Vec<usize>`, `backed_up: HashSet<i64>` (`app.rs:209, 239-241`).
  Rebuilt wholesale — `recompute_filtered` replaces `filtered`
  (`app.rs:833-846`), `rebuild_repo_index` clears then refills the map
  (`app.rs:860-868`), `refresh_coverage` replaces `backed_up` (`app.rs:851-858`).
  Size ∝ repos loaded; the loader caps pages at 1000 × 100
  (`gosh-services/src/github.rs:87-97`). Negligible at Connect screen (no
  account yet: all empty, `app.rs:309-325`).
- `Account { repos, orgs, events }` held for the session
  (`github.rs:18-26`); `inherit_unavailable_from` clones previous sections on
  partial refresh (`github.rs:31-42`) — one transient duplicate of the prior
  account, then dropped.
- Backup engine: `EngineSnapshot.rows.clone()` on **every** emit
  (`gosh-services/src/backup.rs:130-144`), and emit runs on every worker
  notification **and** every 500 ms poll (`backup.rs:165-178`). Transient
  O(rows) duplication while a backup runs; not idle-state. `verify_rows`
  (`app.rs:214`) is replaced wholesale and cleared on start (`app.rs:1483, 1502`).
- `backup_history` is hard-capped: `HISTORY_LIMIT = 50`, truncated on insert
  (`gosh-core/src/profile.rs:23, 812-813`).
- Text inputs: 7 `TextInput` entities created eagerly at startup
  (`app.rs:270-285`) — each holds only its string + last shaped line
  (`text_input.rs:46-64, 57`); `ShapedLine` retained per input (`:817`).
  Eager but tiny; this is preload of *widgets*, not of data.
- Repo lists render through `uniform_list` with `Vec::with_capacity(range.len())`
  per visible range (`pages.rs:668-682, 1016-1021, 1563-1568, 1730-1735`) —
  virtualised, no full-list widget tree. Good.
- Services buffers are all capped/streamed: git stdout+stderr tail buffer
  capped at 64 KiB with drain (`gosh-services/src/git.rs:96-97, 156-164`;
  note the drain is O(n) per 8 KiB chunk — CPU, not RAM), HTTP body capped at
  32 MiB then held as both `String` and parsed `Value` (~2× transient,
  `http.rs:16, 94-113`), ZIP uses one 1 MiB buffer (`archive.rs:154, 172-180`)
  but first collects the whole file/path list for the tree being archived
  (`archive.rs:103-105, 135-138`) — grows with the backup set, freed after.
  Profile store reads the whole JSON file as a string (`store.rs:52`) — file
  is settings-sized.

**Idle-state conclusion for app code:** at the fresh Connect screen (the
198 MiB measurement condition) app-level data structures are essentially
empty. Nothing in `crates/` preloads repositories, images, or fonts beyond
Inter + the Connect icon. The idle RSS must be framework/runtime:
binary code+rodata (~32.8 MiB binary), wgpu/llvmpipe driver + atlas textures,
cosmic-text fontdb, GPUI element/request state, and allocator arenas.

## 5. Ranked waste findings

1. **System-font enumeration at startup (framework, not app-switchable).**
   546 faces / 232 files / 187.8 MiB on disk mmap'd + parsed on every launch
   (`platform.rs:128` → `cosmic…/system.rs:438` →
   `fontdb…/lib.rs:400-476, 267-273`). Persistent RSS likely only a few MiB
   (FaceInfo metadata, estimate), but startup CPU/page-cache cost is the
   largest avoidable item and grows with the user's font install base.
   Fix requires a gpui_platform_linux text-system option (e.g. exposing
   `new_without_system_fonts`, `cosmic_text_system.rs:147`); not doable from
   app code today.
2. **Inter variable font shipped whole for 2 weights.** 857 KiB embedded
   (`main.rs:62`), of which `gvar` alone is 422 KiB for weight/grade axes the
   app never requests (only 400 + 500, `theme.rs:61-62`); `GSUB`+`GPOS`+`GDEF`
   ≈ 840 KiB of table data (overlapping tails — see §1 caveat). A subset
   static Regular+Medium (or a variable font instanced to those weights)
   would cut binary size and resident font bytes by roughly half or more —
   but in absolute terms this is **≤ ~1 MiB of RSS**, immaterial against
   160 MiB. Worth doing for binary size, not for RSS.
3. **512×512 icon decoded to display at 40 px.** 1 MiB CPU + ~1 MiB GPU for a
   40×40 px rendering (`app.rs:334-337` → `pages.rs:254`). A 64×64 or 128×128
   embedded variant would cut this ~16–64× (~1–2 MiB saved). Minor.
4. **Dead font assets (JetBrainsMono 183 KiB + SpaceGrotesk 134 KiB).**
   Zero runtime/binary cost — not embedded, not loaded (§1). Pure repo
   bloat; remove or document. Same for `assets/icon_32x32.rgba` (only used by
   `legacy/iced`) and the duplicate `assets/icon.png`.
5. **Not waste (verified bounded):** git 64 KiB tail cap, HTTP 32 MiB cap,
   history limit 50, `uniform_list` virtualisation, snapshot clones only
   during active backups. No app cache grows without bound; no
   preload-everything beyond the 7 empty text inputs and the Inter font.

## 6. Unresolved / not measurable here

- Exact RSS split (fontdb FaceInfos vs wgpu atlas textures vs llvmpipe vs
  allocator retention) was **not measured**: host lacks smem/heaptrack/perf;
  `/proc/<pid>/smaps` sampling of a *running* instance was out of scope for
  this read-only pass (no process was started by this auditor). Estimates
  above are labelled as such.
- Whether the `Arc<[u8]>` in fontdb copies the borrowed Inter bytes
  (`cosmic_text_system.rs:333` wraps the `Cow`; the copy-vs-borrow detail
  depends on fontdb's `Source::Binary` constructor) — bounded either way by
  857 KiB, so it does not change any ranking.
- Whether mmap'd system-font pages remain resident after parsing depends on
  page-cache pressure; assumed reclaimable, not verified.
- `pages.rs`/`app.rs` were audited by exhaustive search + targeted reads of
  every asset/cache/font site rather than line-by-line narration of all
  4,896 lines; glyph-level GPUI behaviour was read in the vendored 0.3.0
  sources cited.
