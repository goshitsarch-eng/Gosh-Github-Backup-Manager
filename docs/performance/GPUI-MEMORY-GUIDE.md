# GPUI memory engineering guide (for GoshApps repositories)

Reusable findings from the Gosh GitHub Backup Manager memory
investigation (GPUI 0.3.0, Linux/Wayland+X11, wgpu renderer).
Numbers are from that app/host; the *methods and mechanisms*
transfer. Re-measure in your repo before acting.

## 1. Know your floor before blaming your app

Build two throwaway bins beside your app (same gpui version,
features, release profile): an empty window, and a window with
one label in your production font. On our host those measured
153 / 160 MiB VmRSS while the full app measured 168 MiB — the
application was ~5% of its own footprint at idle. Without this
comparison you will spend weeks optimizing the wrong 5%.

## 2. Report RSS, PSS, and Private together — always

- VmRSS (status/statm/`ps`) counts shared driver/library pages
  at full weight and, on some GPU drivers, includes tens of MiB
  with **no CPU VMA owner** (we proved a constant ~42 MiB gap
  vs smaps on Apple AGX; it vanishes under llvmpipe because
  software buffers are CPU-visible).
- PSS moves ~13 MiB when *other* desktop processes map the same
  Mesa libraries. It is a fair-share metric, not a regression
  gate by itself.
- Private (clean+dirty) is the most stable per-process signal.
A change that only lowers PSS may have done nothing.

## 3. Software rendering is a different app, memory-wise

Forcing llvmpipe (Vulkan `lvp` ICD only + `LIBGL_ALWAYS_SOFTWARE=1`)
cost **+70 MiB RSS / +103 MiB PSS** on the full app and +56/+80
on an empty window, and raised thread count 29 → 42. Never
compare a headless/CI llvmpipe number against a hardware number,
and verify the engaged backend from `/proc/<pid>/maps`
(which ICD/driver .so is mapped), not from env vars.

## 4. GPUI 0.3.0 Linux specifics that cost memory

- **wgpu instance backends are VULKAN|GL, hardcoded.**
  `WGPU_BACKEND` is ignored (proven: identical maps/logs).
  Both Vulkan ICDs and libLLVM (~22 MiB PSS) get faulted in
  during adapter enumeration even when GL renders. Removing
  this needs a GPUI patch; budget it as floor.
- **System fonts are enumerated eagerly** (`CosmicTextSystem::new`
  → fontdb `load_system_fonts`), but it is cheap: fontdb mmaps
  each file only to parse headers and retains ~0.8 MiB total
  for 209 faces on our host. Don't patch GPUI for this; you'd
  lose system font fallback for <1 MiB.
- **Atlas**: 1024×1024 textures (1 MiB mono / 4 MiB color),
  lazily allocated, per kind; glyph cache cap 16384 with
  clear-all eviction. Large images (>512 px) get dedicated
  textures — shipping a 512² icon to draw at 40 px costs
  ~1 MiB CPU decode + ~1 MiB GPU. Ship display-sized assets
  (2–3× logical size for HiDPI is plenty).
- **Threads**: the Linux dispatcher eagerly spawns
  `available_parallelism` workers + timer; with Mesa/zbus/smol
  we saw ~30 threads in an empty window. Thread stacks are
  mostly virtual, but thread count multiplies glibc arenas
  (next item).
- Two 1 MiB arenas are allocated eagerly per app. Trivial
  next to the above; noted so nobody re-discovers it.

## 5. The allocator is a first-class memory lever

`MALLOC_ARENA_MAX=2` recovered **12.7 MiB PSS / 12.8 MiB
Private** (all anonymous) at idle — glibc per-thread arenas
retaining freed pages across ~30 threads. Options, in order
of intrusiveness: (a) measure with the env var to size the
prize; (b) ship it via packaging (`.desktop` `Exec=env …`,
Flatpak env) for Linux; (c) replace the Rust global allocator
(e.g. mimalloc `#[global_allocator]`) — but note that only
covers Rust allocations, while Mesa's C allocations stay on
glibc unless you interpose (`override`), which needs its own
validation. Never paper over retention with periodic
`malloc_trim`/working-set trimming — fix the allocation or
the allocator configuration. Our measured adoption decision
is recorded in `evidence/optimizer-allocator.md`.

## 6. Event channels: snapshots are not events

The pattern `thread → unbounded channel → cx.spawn consumer
that replaces state` hides two costs: (1) producers that clone
a growing `Vec` into the channel per item are O(n²) (we
measured 500,500 cloned rows for n=1000); (2) an unbounded
queue of full snapshots retains depth × O(n) bytes whenever
the UI stalls. Rules that worked for us:

- Throttle/coalesce at the **producer** (emit every K items or
  T ms, always emit final state). This kills the clone CPU,
  which a bounded queue alone does not.
- Intermediate snapshots are droppable coalescing state:
  `bounded(1)` + `try_send` drops the *newest* payload when
  the slot is full (the queued older one is delivered next);
  convergence comes from subsequent emits, and the final
  payload must be sent reliably like the terminal.
- Terminal messages (Done/Finished) must use a blocking send:
  with `bounded(1)`, a `try_send` terminal loses the race
  against the final snapshot occupying the slot — we measured
  100% terminal loss in that design. Blocking send is safe
  here because a dropped receiver (shutdown) makes it return
  `Err` instead of deadlocking.
- Never blocking-send while holding a lock the consumer path
  needs (our backup emitter holds the state mutex across the
  sink — another reason intermediates must be `try_send`).

## 7. Cloning discipline in render-adjacent code

- Routing a per-keystroke handler through a function that
  deep-clones the whole model (`plan()` cloning every repo
  just to stat paths) turns typing into O(n) churn and raises
  the allocator high-water mark. Compute paths/ids from
  borrows; reserve owned clones for data that crosses threads.
- Cloning per visible row in a virtualized list is churn, not
  retention — profile before refactoring it.
- On logout/navigation-away, actually release capacity
  (`Vec::new()` assignment), not just `clear()`, for
  O(n) buffers you won't reuse.

## 8. Dependencies: binary size ≠ RSS

Our audit found duplicated font stacks, dual wgpu backends,
15 image formats for a PNG-only app — worth ~2–5 MB of binary
each but ≈0 idle RSS because unused code is never faulted in.
Trim defaults for binary size and supply-chain hygiene
(e.g. `env_logger` without regex/humantime), but measure RSS
before claiming a memory win. What does cost RSS is whatever
*initializes eagerly*: loggers, text system, icon decode,
profile load — audit `main()` → first window.

## 9. Benchmark harness (copy ours)

`scripts/memory-bench/memory_bench.py` (stdlib-only) launches
a binary with isolated HOME, samples status + smaps_rollup,
emits JSON + Markdown, compares runs, and gates budgets.
Gate on medians of ≥5 runs with ≥10% tolerance, separately
per platform/backend (hardware vs llvmpipe baselines differ
by ~70 MiB — one budget cannot serve both). Pin baselines by
git revision + binary sha256, which the tool records.

## 10. Checklist for a new GPUI app

1. Measure empty-window and label-only floors on target HW.
2. Baseline RSS/PSS/Private/VmHWM/threads on HW **and**
   llvmpipe; store both JSONs.
3. Size the allocator prize with `MALLOC_ARENA_MAX=2`.
4. Audit eager init (main → first frame) and embedded assets
   (fonts: subset/static instances if you ship a variable
   font for two weights; icons: display-sized).
5. Design progress channels as coalescing state from day one
   (throttled producer, bounded(1), reliable final + terminal).
6. Add repeated-operation soak tests (open/close ×100) —
   idle flatness proves nothing about load-time retention.
