# Memory investigation — engineering log

Mission: investigate the reported ~198 MiB footprint of Gosh GitHub
Backup Manager (Rust + GPUI), find verified root causes, implement
safe optimizations, and prove the improvement with reproducible
benchmarks. No functionality, visual quality, accessibility, or
platform support may be traded away.

## How this mission is staffed

- Lead (this session's model): architecture, prioritization,
  integration, final acceptance.
- Investigators and implementers: Muse Code workflow children
  pinned per-call to `muse-ember-1.1` (medium/high effort per role).
  Reusable definitions live in `.agents/agents/`; note they load at
  session start, so in the session that created them the per-call
  workflow pin — verified in the session record via `muse export`
  (`workflow_child_lifecycle` … `model_id: muse-ember-1.1`) — is
  what guarantees the assignment.
- Independent reviewer: lead model, high effort, no implementation
  involvement (final phase).

## Log

- 2026-12-27 — Mission start. Workspace at git `b9c652a`, clean
  tree. Stack verified: Rust 1.101.0, GPUI 0.3.0,
  `gpui_platform` (font-kit, wayland, x11), release binary
  `target/release/gosh-github-backup-manager` (32.8 MB, stripped,
  aarch64). The 198 MiB figure traces to
  `docs/migration/performance-report.md`: VmRSS after 5 s idle,
  release build, headless sway + Mesa llvmpipe, fresh profile.
- 2026-12-27 — Model gate: `muse model-profile muse-ember-1.1`
  resolves at medium/high; single-child workflow probe on
  `muse-ember-1.1` (medium) completed and its model assignment was
  confirmed in the session record. No fallback to the lead model.
- 2026-12-27 — Six investigators dispatched in one parallel
  workflow (memory-profiler/high, dependency-auditor/medium,
  resource-auditor/medium, lifecycle-auditor/high,
  framework-investigator/high, benchmark-engineer/medium), all
  read-only on production source with disjoint evidence outputs
  under `docs/performance/evidence/`.
- 2026-12-27 — Mission extended (running agents not interrupted):
  (1) hardware-vs-llvmpipe comparison for the full app and the
  minimal GPUI reference apps; (2) overhead separation across
  app / framework / driver / compositor / software rendering;
  (3) deep investigation of the unbounded channels at
  `app.rs:1489` (VerifyEvent) and `app.rs:1579` (BackupEvent) —
  queue depth, throughput, retained payloads, sustained load; no
  bounded-channel swap without backpressure/deadlock/semantics
  analysis; (4) memory attribution waterfall; (5) reusable guide
  `docs/performance/GPUI-MEMORY-GUIDE.md` for other GoshApps
  repositories. RSS and PSS will both be reported throughout;
  a lower PSS alone never counts as optimizing the 198 MiB RSS.
  Host capability probed by lead: GNOME Wayland on Apple M5 GPU
  (`glxinfo`: Apple M5 (G17G C0), direct rendering), Vulkan ICDs
  include `lvp` (llvmpipe) and `aurora` (hardware), so both
  configurations are exercisable here by ICD/env selection, with
  the engaged backend verified from `/proc/<pid>/maps`, not
  assumed from environment variables.
- 2026-12-27 — Wave 1 complete (6/6 on `muse-ember-1.1`,
  verified via `muse export`). Baseline written to
  MEMORY-BASELINE.md. Headlines: prod idle 168.3 MiB RSS /
  106.1 PSS; empty-window floor 152.9 RSS; libLLVM ~22 MiB
  from unused-adapter enumeration; channels carry O(n²)
  verify clones.
- 2026-12-27 — Wave 2 complete: llvmpipe costs +69.6 MiB RSS
  (prod) vs hardware; `WGPU_BACKEND` ignored by GPUI;
  `MALLOC_ARENA_MAX=2` recovers ~12.7 MiB PSS; font
  enumeration only ~0.8 MiB (do not patch); channel harness
  proves bounded(1)+try_send/blocking-terminal design.
  Root causes consolidated in MEMORY-ROOT-CAUSES.md; reusable
  guide drafted as GPUI-MEMORY-GUIDE.md.
- 2026-12-27 — Wave 3 dispatched (sequential): optimizer-core
  (verify throttle + bounded channels + plan de-clone +
  disconnect release + icon + env_logger, with maintained
  tests), then optimizer-allocator (mimalloc diag gate →
  adopt only on ≥4 MiB proven win).
- 2026-12-27 — Wave 3 complete: six core fixes in (tests
  first for verify throttling), mimalloc rejected on measured
  +6 MiB regression. Lead review added reliable-final-payload
  guards to both channels and shipped `MALLOC_ARENA_MAX=2`
  via Linux packaging (.desktop + Flatpak, -12 MiB PSS).
- 2026-12-27 — Wave 4 complete: CI gate green (85 tests),
  15-min soak drift 0 KiB, no perf regression >5% confirmed;
  driven-GUI flows remain unverified (no input driver).
  Independent review (lead model): no correctness blocker;
  two documentation fixes applied (drop-newest wording,
  stale figures) plus N=0/64/cancel edge tests. Model audit
  via `muse export`: 15 children on `muse-ember-1.1`,
  reviewer on lead model, zero fallbacks. Final report in
  MEMORY-FINAL-REPORT.md.
- (entries appended as phases complete)

## Environment (baseline host)

- Linux aarch64 (10 cores), 21 GiB RAM, `DISPLAY=:0`.
- Available: `pmap`, Python 3, `/proc` smaps. Unavailable: `smem`,
  Heaptrack, Valgrind, `perf`, Xvfb. GPU memory tooling: none —
  GPU figures will be marked unavailable rather than estimated.
