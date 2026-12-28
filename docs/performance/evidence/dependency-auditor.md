# Dependency audit — Gosh GitHub Backup Manager (b9c652a)

Auditor: dependency-auditor. Read-only on production source; no Cargo.toml/lock edited.
Baseline for context: release binary 32,829,200 bytes (31.3 MiB, stripped, aarch64);
198 MiB VmRSS figure is from `docs/migration/performance-report.md` (headless sway +
Mesa llvmpipe, freshly isolated profile). This audit measures **dependency structure
and binary-size contribution only**. Binary size != runtime RSS: code/data that is
never touched at idle does not become resident, so most findings below are
binary/build savings with ~0 idle-RSS effect. Runtime relevance is claimed only
where an eager init call site was read in `crates/` source (task 4).

## Method and limits

- `cargo tree --offline` (cargo 1.101.0), Linux aarch64 target, normal+build edges
  unless stated. Plain `--offline` was required: host network/download incomplete.
- `cargo metadata --format-version 1 --offline` **failed**: `accesskit_macos v0.26.3`
  not in local cache. Lockfile counts below come from parsing `Cargo.lock`
  (720 packages, 655 names) with python3 `tomllib` instead — equivalent for
  name/version census.
- Per-crate compiled sizes are **unavailable on this host**: `target/release/deps/`
  does not exist (artifacts cleaned; only `libgosh_core.rlib` 1.7 MB and
  `libgosh_services.rlib` 2.2 MB remain), and `size`/`nm`/`readelf`/`objdump`
  are absent (`command -v` found only python3). Estimates below use registry
  `.crate` tarball sizes as a rough proxy and are labelled **ESTIMATE**; they are
  source sizes, not compiled code, and must not be read as RSS.
- ELF sections were parsed with python3 (see Appendix C).

## Tree census

| Scope | Packages | Unique (name,ver) | Names | Duplicate names |
|---|---|---|---|---|
| `Cargo.lock` (all platforms) | 720 | — | 655 | 54 |
| `cargo tree` all-platform, default edges (incl. dev) | 1331 edges | 491 | 463 | 24 |
| `cargo tree --target aarch64-unknown-linux-gnu`, normal+build | 1277 edges | 471 | 448 | 19 |

The 54-name lockfile duplicate set shrinks to 19 on Linux normal+build edges:
the rest are macOS (`block2`, `objc2*`), Windows (`windows*`, `jni-sys`), or
dev-only (`proptest` chain via `gpui/test-support`, `rand 0.10.5`) crates that
never reach the Linux release binary. `cargo tree -d` output (808 lines) is
dominated by proc-macro/build-only duplicates (`syn`, `thiserror`, `hashbrown`
via `toml_edit` proc-macro-crate) with zero binary contribution.

## Stack inventory (Linux, normal+build)

- **Async/executors — no tokio.** `cargo tree -i tokio` returns nothing on Linux.
  Co-linked executors: GPUI's own (calloop-based, patched in root `Cargo.toml:47`)
  + `futures` family (via gpui/http_client trait types) + `pollster 0.4.0`
  (gpui block_on) + the **smol stack** (`smol`, `async-executor`, `async-io`,
  `async-process`, `async-fs`, `async-net`, `blocking`, `futures-lite`) pulled by
  `gpui_platform_linux` unconditionally (`oo7` with `async-std` feature, and
  `smol` direct dep in `gpui_platform_linux-0.3.0/Cargo.toml.orig`).
  App code itself uses only `async-channel` (`app.rs:880,975,1064,1247,1489,1579`).
  The smol runtime is never driven by app code — binary cost only, ~0 idle RSS.
- **TLS/crypto — exactly one stack. Good.** `rustls 0.23.49` + `ring 0.17.14` +
  `rustls-webpki` + `webpki-roots`, shared by direct dep `gosh-services` and
  `ureq 3.6.1` (`rustls-no-provider`, root `Cargo.toml:24-25`). No aws-lc-rs,
  openssl, native-tls, or boringssl anywhere in the Linux tree. Crypto-adjacent
  extras are small: `sha2`/`hmac`/`digest` (oo7 secret-service crypto), `untrusted` (ring dep).
- **HTTP — one real client.** `ureq` (blocking) in `gosh-services`
  (`http.rs:10,117-130`). GPUI's `gpui_http_client` is a trait+types crate only
  (deps: anyhow/bytes/http/http-body/futures/url/serde — no reqwest/hyper/tokio);
  the app never constructs a GPUI http client. `url`/`idna` pull the ICU4X data
  crates (below) as a side effect.
- **Image — maximal.** `image 0.25.10` via `gpui` with 15 formats enabled:
  bmp, dds, exr, ff, gif, hdr, ico, jpeg, png, pnm, qoi, rayon, tga, tiff, webp
  (`gpui-0.3.0/Cargo.toml` `[dependencies.image]`; feature tree extract in
  Appendix A). Plus `resvg`/`usvg`/`tiny-skia` (SVG, via gpui) and
  `zune-jpeg`, `color_quant`, `imagesize`, `qoi`, `exr`, `tiff`. App code decodes
  exactly one format: PNG (`app.rs:334-337`, `ImageFormat::Png`).
- **Font/text — three overlapping stacks, all inside GPUI:**
  (1) rendering text: `cosmic-text 0.19.0` → `fontdb 0.23.0`, `harfrust 0.5.2`,
  `read-fonts 0.37.0`, `skrifa 0.40.0`, `swash`, `ttf-parser`;
  (2) SVG text: `usvg 0.49` → `fontdb 0.24.0`, `harfrust 0.12.0`,
  `read-fonts 0.41.0`, `skrifa` (via resvg chain);
  (3) system font discovery: `zed-font-kit` (`font-kit` crate) → `dirs 6.0.0`,
  `fontconfig-parser`.
  Three versions of `read-fonts` (0.37/0.41/0.47), three of `skrifa`
  (0.40/0.44/0.50), two of `harfrust`, two of `fontdb`, two of `font-types`.
  ICU4X 2.4 (`icu_normalizer`, `icu_properties`, `icu_segmenter` + `*_data`)
  enters via `url`/`idna_adapter` and `unicode-*` helpers; data tables are
  `static` rodata touched on first use.
- **Windowing — both backends always linked.** `gpui_platform` features
  `wayland` + `x11` (app `crates/gosh-app/Cargo.toml:17`) forward to
  `gpui_platform_linux-0.3.0/Cargo.toml.orig`:
  - `wayland` adds: `wayland-client/backend/cursor/protocols(+plasma/wlr)`,
    `calloop-wayland-source`, `filedescriptor`, `xkbcommon/wayland`,
    `ashpd/wayland`, `accesskit_unix`, `gpui_renderer_wgpu`, `uuid/v5`.
  - `x11` adds: `x11rb` (randr/xinput/dri3/xkb/cursor/resource_manager/sync),
    `as-raw-xcb-connection`, `zed-xim` (xim), `xkbcommon/x11`, `ashpd`,
    `accesskit_unix`, `gpui_renderer_wgpu`.
  - `font-kit` on `gpui_platform` forwards **only to macOS**
    (`gpui_platform-0.3.0/Cargo.toml:37`); on Linux it is a no-op. Linux font-kit
    is hardwired: `gpui_platform_linux` depends on `gpui_renderer_wgpu` with
    `features=["font-kit"]`, enabling `dep:font-kit` (zed-font-kit) regardless
    of the app's feature choice.
  - Renderer: `gpui_renderer_wgpu` on Linux enables wgpu features
    `std, metal, gles, vulkan, wgsl, webgpu` (metal/webgpu backends are
    cfg'd out on Linux but the feature set is upstream-hardwired). Present in
    tree: `wgpu 31.0.1`, `wgpu-core`, `wgpu-hal`, `naga 31.0.1`, `ash` (Vulkan),
    `glow` (GLES), `gpu-allocator`, `khronos-egl` (patched, root `Cargo.toml:50`).
    One of Vulkan/GLES backends is selected at runtime; both are compiled in.
- **D-Bus (portal/secret/a11y) — duplicated.** `ashpd` twice (0.13.13 direct from
  `gpui_platform_linux`; 0.14.3 via `oo7`), `zbus` twice (5.19.0 via
  accesskit_unix/ashpd-0.13/atspi; 6.9.0 via oo7/ashpd-0.14/notify-rust),
  `oo7 0.7.3` is a **non-optional** dep of `gpui_platform_linux` ("Always used"),
  plus `accesskit`/`accesskit_unix`/`atspi` (AT-SPI accessibility over D-Bus)
  whenever either windowing backend is on, and `notify-rust` (notifications).
- **Compression — shared, one dup.** `flate2 1.1.11` serves zip (deflate-flate2),
  ureq gzip, png/tiff/usvg. `miniz_oxide` twice at runtime: 0.9.1 (flate2,
  backtrace) and 0.8.9 (png, exr). No zopfli/bzip2/xz/zstd in tree.

## Direct dependencies: usage check (task 5)

Every direct dep is referenced in `crates/*/src` **except `rustls`**, which has
zero `rustls::` uses. It is a deliberate provider pin: root `Cargo.toml:22-25`
sets ureq `rustls-no-provider` and supplies `ring` via the direct `rustls` dep,
because ureq's default aws-lc-rs provider needs CMake. Removing it would leave
ureq with no process-level CryptoProvider (first TLS handshake fails/panics).
**Verdict: keep; not unused.** No other unused direct deps found:
serde (types.rs:11), serde_json (24 hits), time (format.rs:3, timeutil.rs:5),
dirs (store.rs:27), log (6 hits), ureq (http.rs:10), zip (archive.rs:17-18,83),
async-channel (app.rs:880+), env_logger (main.rs:54), unicode-segmentation
(text_input.rs:18), gpui/gpui_platform (66 hits).

## Default-features left on (task 3) — exact trims

Already trimmed by the workspace (good): `ureq` (root `:24`), `rustls` (`:25`),
`zip` (`:28`). Still on:

1. **`env_logger = "0.11"`** (root `:29`, via gosh-app). Defaults pull `regex`,
   `humantime`→`jiff 1.1.1`, `anstream`/`color`. ESTIMATE saving 0.5–1.5 MB binary,
   ~0 RSS. Change: `env_logger = { version = "0.11", default-features = false }`.
   Risk LOW–MED: `RUST_LOG` regex filters stop matching (literal directives only),
   timestamps disappear from log lines. `Builder::from_env(...).default_filter_or("info")`
   (`main.rs:54`) still works.
2. **`serde_json` `preserve_order`** (`gosh-core/Cargo.toml:10`) pulls `indexmap`
   into the normal tree. Change: drop `features = ["preserve_order"]` (workspace
   def, root `:16`, has no features). Risk LOW: `serde_json::Map` becomes sorted;
   profile JSON key order changes once; GitHub API parsing is order-insensitive.
   ESTIMATE 0.1–0.3 MB binary, ~0 RSS.
3. **`gpui = "0.3.0"` defaults on** (`gosh-app/Cargo.toml:16`). GPUI defaults =
   `font-kit, wayland, x11, windows-manifest` (`gpui-0.3.0/Cargo.toml.orig`
   `[features]`). On Linux the first three are empty markers (real work is in
   `gpui_platform_linux`, which independently enables `gpui/wayland`);
   `windows-manifest` pulls `embed-resource`→`toml 1.2.3`/`winnow` as **build**
   deps only. Change: `gpui = { version = "0.3.0", default-features = false, features = ["wayland", "x11"] }`.
   Linux binary saving ≈ 0; build-time saving small. Risk LOW on Linux;
   re-check Windows manifest embedding before shipping on Windows.
4. **`gpui_platform` `font-kit` feature** (`gosh-app/Cargo.toml:17`): no-op on
   Linux (macOS-only forward, `gpui_platform/Cargo.toml:37`). Removing it saves
   0 on Linux and risks macOS font fallback. **Do not remove for Linux savings.**
5. **`time` defaults**: workspace enables `formatting, parsing, serde` (root `:17`);
   default adds `std` (already needed). No large trim available; `parsing` is used
   (RFC3339 parse path). Leave.

Not trimmable from app manifests (upstream-hardwired, needs `[patch]` or upstream
change): `image` 15 formats (gpui dep spec), wgpu backend feature set
(`gpui_renderer_wgpu` Linux cfg), `oo7`/`accesskit_unix`/`notify-rust`
(non-optional in `gpui_platform_linux`), cosmic-text default features.

## Eager init vs lazy (task 4 runtime relevance)

Read init paths: `crates/gosh-app/src/main.rs:53-94`, `app.rs:254-347`,
`gosh-services/src/http.rs:50-57,117-130`, `store.rs:27,51`.

- **Eager at startup (idle RSS relevant):** `env_logger::init()` (`main.rs:54`,
  trivial); GPUI `application().run(...)` + `open_window` (`main.rs:55-92`) —
  creates the wgpu renderer (Vulkan/GLES instance via dlopen'd system drivers)
  and the text system; `add_fonts(Inter.ttf)` parses the bundled 857 KiB font
  (`main.rs:61-63`); icon PNG decode (`app.rs:334-337`, 4.5 KiB); `store.load()`
  (`app.rs:264`) is plain file IO. Font-system construction (cosmic-text FontSystem
  + fontdb + zed-font-kit system scan) happens inside GPUI on first text use —
  this is where duplicated fontdb/read-fonts copies (finding 3) can hold
  resident font data at idle. Exact split needs a heap profiler; marked unknown.
- **Lazy (linked but untouched at idle Connect screen):** ureq Agent is built only
  in `GitHubClient::with_roots` (`http.rs:50-57`) — `AppView::new` constructs no
  client, so rustls/ring/webpki-roots pages stay non-resident until first request.
  zip/flate2 (archive only), oo7/ashpd portals (on use), AT-SPI (on a11y enable),
  smol stack (never driven by app code), unused image decoders, ICU data
  (first URL/segmentation use). For all of these, binary trims save disk/build
  size, not the 198 MiB idle RSS.

## Ranked findings

Savings are ESTIMATEs from `.crate` tarball proxies (see Method); "RSS" means
idle VmRSS effect. All binary estimates are unverified against compiled sizes.

| # | Finding | Evidence | Saving (binary / RSS) | Risk |
|---|---|---|---|---|
| 1 | wgpu dual backend (Vulkan `ash` + GLES `glow`) + `naga` shader compiler always compiled; backend chosen at runtime | `gpui_renderer_wgpu` Linux cfg: wgpu features `std,metal,gles,vulkan,wgsl,webgpu`; tree has ash+glow+naga+gpu-allocator | EST 2–5 MB / unknown (driver libs are system, llvmpipe on test host); renderer init is eager (`main.rs:68`) | HIGH — needs `[patch]` of gpui_renderer_wgpu or upstream; dropping GLES breaks strict-Windows-style fallbacks, dropping Vulkan breaks most Linux desktops |
| 2 | Font/text stack triplication: cosmic-text(fontdb 0.23, read-fonts 0.37, harfrust 0.5) vs usvg(fontdb 0.24, read-fonts 0.41, harfrust 0.12) vs zed-font-kit; read-fonts ×3, skrifa ×3 versions | `cargo tree -i fontdb@0.23.0`→cosmic-text; `-i fontdb@0.24.0`→usvg/resvg/gpui; dup list §Census | EST 1–2 MB dup code+data / POSSIBLE idle RSS (fontdb copies resident after eager text-system init) — amount unknown | HIGH — inside gpui/gpui_renderer_wgpu; only upstream convergence or patching fixes it |
| 3 | `image` 15 formats via gpui; app decodes PNG only | gpui `[dependencies.image]` features bmp…webp (15); app use: `app.rs:334` PNG only | EST 1–3 MB (exr/tiff/hdr/dds/qoi/pnm/tga decoders) / ~0 (never called at idle) | HIGH — requires `[patch.crates-io] image` with reduced features; gpui `img()` elements may expect jpeg/gif/webp at runtime |
| 4 | D-Bus duplication: ashpd ×2, zbus ×2 (5.19+6.9), oo7 non-optional, accesskit/atspi always linked with either backend | `-i ashpd@0.13.13` (platform_linux) vs `@0.14.3` (oo7); `-i zbus@5.19.0` vs `@6.9.0`; `gpui_platform_linux/Cargo.toml.orig` "Always used: oo7" | EST 1–2 MB / ~0–low (portal/secret/a11y connect lazily) | HIGH for app: upstream-hardwired in gpui_platform_linux; removing a11y needs patch |
| 5 | Both Wayland and X11 backends compiled (`wayland`+`x11` features) | `gosh-app/Cargo.toml:17`; feature expansions §Stack inventory | EST 0.5–1.5 MB per dropped backend / ~0 (only selected backend initializes) | MED — product decision: drops a whole display-server session type; sway/Wayland test host needs wayland kept |
| 6 | `env_logger` defaults: regex + humantime/jiff 1.1.1 + anstream color | Root `Cargo.toml:29`; feature tree: default→regex/humantime/auto-color; `-i jiff@1.1.1`→env_logger only | EST 0.5–1.5 MB / ~0 | LOW–MED — exact change §3.1; log format/filter semantics change |
| 7 | `serde_json/preserve_order` → indexmap in binary | `gosh-core/Cargo.toml:10`; `indexmap v2.15.0` in normal tree | EST 0.1–0.3 MB / ~0 | LOW — §3.2; profile key order churn once |
| 8 | `miniz_oxide` ×2 at runtime (0.8.9 png/exr, 0.9.1 flate2) | `-i miniz_oxide@0.8.9` vs `@0.9.1` | EST 0.1–0.2 MB / ~0 | LOW–MED — fix is upstream (png/flate2 version alignment), `_deflate-any` already shared |
| 9 | ICU4X data crates via url/idna (gpui_http_client trait dep) | Tree: icu_normalizer/properties/segmenter+data 2.4.0 (12 crates) | EST 0.3–0.8 MB rodata / ~0 until first URL parse | MED — comes from gpui's http_client dep; app could avoid url via gpui only by patching gpui |
| 10 | `gpui` defaults incl. `windows-manifest` build chain (toml 1.2.3/winnow/embed-resource) | `gpui/Cargo.toml.orig` default=[font-kit,wayland,x11,windows-manifest]; `-i toml@1.2.3`→embed-resource [build] | ~0 binary on Linux; build-time only / 0 | LOW — §3.3; verify Windows before applying |
| 11 | smol executor stack co-linked (smol/async-io/async-process/blocking/futures-lite) via oo7 async-std + platform_linux | `-i smol`→gpui_platform_linux only; no tokio in tree | EST 0.3–0.8 MB / 0 (never driven by app code) | HIGH — upstream-hardwired; noting only |
| 12 | Small dup tail: dirs 6/7, getrandom ×3, hashbrown ×3 (0.17 build-only), rand ×2 (0.10 non-Linux), syn/thiserror ×2 (proc-macro), spin, rustc-hash | §Census dup lists; `-i hashbrown@0.17.2`→toml_edit proc-macro-crate (build) | EST <0.3 MB total / 0 | LOW — mostly build-time; dirs 6 vs 7 is gpui-internal |

Positive confirmations: single TLS stack (rustls+ring, no aws-lc/openssl);
single real HTTP client (ureq blocking); no tokio; zip already on
`deflate-flate2` (no zopfli); ureq already `default-features=false`;
no unused direct deps (rustls is a provider pin, keep it).

Adjacent non-dependency note (not ranked): stripped binary still carries
`.eh_frame` 2.58 MiB + `.gcc_except_table` 1.13 MiB (Appendix C); a
`panic = "abort"` profile would reclaim much of that — profile change, out of
this audit's scope, flagged for the profile owner.

## Unresolved / unavailable

- Per-crate compiled `.rlib` sizes and `size`/`nm` symbol attribution:
  unavailable (deps artifacts cleaned, binutils absent). All MB figures above
  are tarball-proxy ESTIMATEs — replace by rebuilding release and summing
  `target/release/deps/*.rlib` before acting on rank order 1–3.
- Idle-RSS split of the duplicated font stacks (finding 2) needs a heap/resident
  profiler (`smem`/heaptrack absent on host; `pmap`/`/proc smaps` available to
  the measurer agent).
- `cargo metadata` offline failure (accesskit_macos) — lockfile parse used;
  no effect on Linux conclusions.
- Dev-only tree (`proptest` etc. via gpui test-support) excluded from binary
  findings; verified via `--edges normal,build`.

## Appendix A — feature-tree extracts (summarized)

Command pattern: `cargo tree --offline --edges normal,build -e features -i <crate> --target aarch64-unknown-linux-gnu` (78 lines for gpui, 12 for gpui_platform).

- `gpui_platform`: features `default`→`multithreaded`; `font-kit`→macos only;
  `wayland`/`x11`→`gpui_platform_linux/*`. (Full extract in scratch `gpuiplat-feat.txt`.)
- `gpui_platform_linux` features expand to: wayland = accesskit_unix +
  gpui_renderer_wgpu + ashpd/wayland + calloop-wayland-source + wayland-* +
  filedescriptor + xkbcommon/wayland + open + gpui/wayland + uuid/v5;
  x11 = accesskit_unix + gpui_renderer_wgpu + ashpd + as-raw-xcb-connection +
  x11rb + xkbcommon/x11 + xim + open. (`gpui_platform_linux-0.3.0/Cargo.toml.orig` `[features]`.)
- `gpui_renderer_wgpu`: `default = []`; `font-kit = [dep:font-kit]`;
  Linux wgpu = `std, metal, gles, vulkan, wgsl, webgpu`; `cosmic-text = "0.19.0"`
  unconditional; `image` optional (bench/test-support only).
- `image` features enabled (via gpui): bmp, dds, exr, ff, gif, hdr, ico, jpeg,
  png, pnm, qoi, rayon, tga, tiff, webp.
- `serde_json` features: alloc, default, indexmap, preserve_order, raw_value, std.
- `env_logger` features: anstream, auto-color, color, default, humantime, regex.
- `ureq`: _rustls, _tls, gzip, rustls-no-provider, rustls-webpki-roots (no defaults ✓).
- `rustls`: log/logging, ring, std, tls12 (no defaults ✓).
- `zip`: _deflate-any, deflate-flate2 (no defaults ✓).
- `time`: alloc, std, default, formatting, parsing, serde.
- `gpui` (own features): default, font-kit, wayland, windows-manifest, x11
  (+ test-support→proptest, dev-only).

## Appendix B — duplicate census detail

Linux normal+build duplicates (19 names): ashpd 0.13.13/0.14.3, dirs 6.0.0/7.0.0,
font-types 0.11.3/0.12.7, fontdb 0.23.0/0.24.0, getrandom 0.2.17/0.3.4/0.4.4,
harfrust 0.12.0/0.5.2, hashbrown 0.14.5/0.16.1/0.17.2, jiff 0.2.46/1.1.1,
jiff-core 0.1.8/1.1.1, miniz_oxide 0.8.9/0.9.1, read-fonts 0.37.0/0.41.0/0.47.0,
rustc-hash 1.1.0/2.1.5, skrifa 0.40.0/0.44.0/0.50.0, spin 0.10.1/0.9.9,
syn 2.0.119/3.0.11, thiserror(+impl) 1.0.69/2.0.24, zbus(+macros) 5.19.0/6.9.0.

Key inverted trees (normal+build, linux): ashpd@0.13.13→gpui_platform_linux;
ashpd@0.14.3→oo7→gpui_platform_linux; zbus@5.19.0→accesskit_unix/ashpd0.13/atspi;
zbus@6.9.0→ashpd0.14/notify-rust/oo7; fontdb@0.23.0→cosmic-text→gpui_renderer_wgpu;
fontdb@0.24.0→usvg→gpui/resvg; dirs@6.0.0→zed-font-kit; dirs@7.0.0→gosh-services;
getrandom@0.2.17→ring; @0.3.4→rand_core/rand 0.9.5 (gpui, oo7);
@0.4.4→ashpd×2/oo7/uuid/accesskit; miniz_oxide@0.8.9→exr/png; @0.9.1→flate2/backtrace;
jiff@1.1.1→env_logger only; jiff@0.2.46→gpui; toml@1.2.3→embed-resource [build only];
rand@0.10.5→nothing on linux (other-platform only); hashbrown@0.17.2→indexmap→
toml_edit→proc-macro-crate [build only]; flate2→png/tiff/ureq/usvg/zip (5 parents, shared ✓);
ring→rustls+rustls-webpki (single ✓); tokio→absent ✓; smol→gpui_platform_linux only.

Lockfile-only duplicates (not in Linux binary): objc2/block2 (macOS),
windows* ×11 names (Windows), jni-sys, heck, itertools, pastey, rand 0.8.8,
rand_core 0.6.4, rand_chacha 0.3.1, r-efi, serde_spanned, toml 0.8.23,
toml_datetime/edit, winnow, windows-link.

## Appendix C — binary sections (python3 ELF parse, stripped release)

File 32,829,200 bytes. Sections ≥0.01 MiB: `.text` 21.47 MiB, `.rodata` 3.23 MiB
(contains bundled Inter.ttf 857 KiB via `main.rs:62` include_bytes, icon.png 4.5 KiB
via `app.rs:336`, webpki roots, ICU data), `.eh_frame` 2.58 MiB, `.gcc_except_table`
1.13 MiB, `.rela.dyn` 1.32 MiB, `.data.rel.ro` 1.10 MiB, `.data` 0.13 MiB.
No symbol table (stripped) → per-crate attribution impossible from the binary alone.

Registry `.crate` tarball sizes (proxy only, KiB): gpui 5368, cosmic-text 2893,
ring 1467, read-fonts-0.47 916, naga 901, jiff-1.1.1 704, jiff-0.2.46 686,
zbus-6.9 612, read-fonts-0.41 554, wgpu-hal 532, icu_normalizer 524, wgpu 445,
wgpu-core 411, read-fonts-0.37 408, rustls 381, skrifa-0.50 342, image 297,
harfrust-0.12 285, exr 278, time 273, harfrust-0.5 270, tiny-skia 262, zip 260,
zune-jpeg 226, x11rb 215, ureq 209, webpki-roots 196, zbus-5.19 183–190,
icu_properties_data 183, regex 159, serde_json 157, usvg 144, ashpd-0.14 132,
ashpd-0.13 128, fontdb-0.24 116, fontdb-0.23 106, tiff 100, flate2-1.1.11 87,
oo7 85, resvg 77, miniz_oxide ≈66–69 each, wayland-client 66, env_logger 32.
Workspace rlibs present: libgosh_core.rlib 1,714,008 B; libgosh_services.rlib
2,205,474 B (pre-LTO-link intermediates; not additive into final binary).

## Appendix D — commands run (reproducibility)

```
export PATH="$HOME/.cargo/bin:$PATH"
cargo tree --offline                                   # 1352 lines, default edges
cargo tree --offline -d                                # 808 lines
cargo tree --offline --edges normal,build --prefix none          # 1279 lines
cargo tree --offline --target aarch64-unknown-linux-gnu --prefix none  # 1369 lines
cargo tree --offline -e features -i gpui|gpui_platform|ureq|rustls|zip|image|serde_json|time|env_logger|gpui_platform_linux|cosmic-text|wgpu|gpui_http_client
cargo tree --offline --edges normal,build -i <crate[@ver]> --target aarch64-unknown-linux-gnu  # ~30 inverted trees
cargo metadata --format-version 1 --offline            # FAILED: accesskit_macos not cached → Cargo.lock tomllib parse (720 pkgs)
grep -rn '<dep>::|use <dep>' crates/*/src/            # usage check, all direct deps
ls target/release/deps/*.rlib                          # EMPTY (cleaned) → estimates only
python3 ELF section parse of target/release/gosh-github-backup-manager
```
Scratch outputs were kept outside the repo (mktemp dir) and are summarized above;
full 1352-line tree available on request by re-running the commands.


