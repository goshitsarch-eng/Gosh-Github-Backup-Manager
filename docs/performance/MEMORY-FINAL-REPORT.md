# Memory investigation — final report

## Answer to the original question

The reported **198 MiB** was VmRSS at 5 s idle of a release
build under headless sway with Mesa **llvmpipe software
rendering** — shared pages at full weight plus CPU-side
software-render buffers. It was never the app's private
memory. On a hardware-rendered session the same metric is
**167.8 MiB** (PSS 106.3, Private 103.2), and an *empty GPUI
window* already accounts for 154.1 MiB of it. The application
adds ~9 MiB RSS over a one-label window at idle. The mission
therefore had two honest battlegrounds: small idle wins
against a measured framework floor, and large *load-time*
wins in the app's verify/backup plumbing, where real defects
(O(n²) cloning, unbounded snapshot queues) were found and
fixed. Full evidence trail in `evidence/`; methodology in
[MEMORY-BASELINE.md](MEMORY-BASELINE.md).

## Final comparison (measured, same host/harness)

Idle Connect screen, fresh profile, hardware rendering.
Before = pre-fix binary (`prod-hw-b9c652a.json`, 5 runs);
After = final binary (`prod-hw-final.json`, 5 runs);
After+packaged = final binary launched as Linux packages do
(`MALLOC_ARENA_MAX=2`, 3 runs). Shipped rebuild differs from
the benched final binary only by comment/test changes (same
size; 1-run check `prod-hw-shipped-check.json` within noise).

| Metric | Before | After | After+packaged | Change (After) |
|---|---:|---:|---:|---:|
| Startup peak (VmHWM median) | 168.4 MiB | 166.2 MiB | 154.2 MiB | -2.2 (-1.3%) |
| VmRSS idle @60 s | 167.8 MiB | 165.5 MiB | 153.2 MiB @10 s | -2.3 (-1.4%) |
| Idle @15 min | not measured pre-fix | 168.1 VmHWM, drift 0 KiB* | — | — |
| Private memory @60 s | 103.2 MiB | 102.3 MiB | 90.3 MiB | -0.9 (-0.8%) |
| PSS @60 s | 106.3 MiB | 105.3 MiB | 93.3 MiB | -1.0 (-1.0%) |
| smaps RSS @60 s | 125.8 MiB | 124.0 MiB | 111.9 MiB | -1.8 (-1.5%) |
| Active-use peak | unavailable (no GUI driver) | unavailable | — | — |
| Memory after repeated ops | verify x20: n/a pre-fix harness | 0 KiB growth (probe loop) | — | — |
| GPU memory | unavailable (no tooling) | unavailable | — | — |
| Cold startup time | 0.33–0.62 s first-frame (old harness, not comparable) | 51.8 ms launch→VmRSS≥100 MiB proxy | inconclusive Δ | no delta claimed |
| Warm startup time | unavailable | unavailable | — | — |
| Idle CPU | 0.0% median | 0.0% median | 0.0% | none |
| Thread count | 29 (28–30) | 30 (28–33) | 29 | none |
| Executable size | 32,829,200 B | 32,745,360 B | same | -83,840 B |

*Single-run soak at a ~1 MiB higher level than the 5-run
median (session variance); the *drift* claim is 0 KiB.

Vs the provisional targets (150/120/100/75/50 MiB on the
198 MiB metric): on its own llvmpipe terms the current stack
measures 237.4 MiB VmRSS — the old 198 figure came from a
different container/compositor/Mesa, so target-chasing
against it would be metric fraud. On the controlled metric
set: PSS 106.3 → 105.3 (code) → **93.3 MiB** (packaged
launch) is a -12% fairly-charged reduction, and VmHWM peak
168.4 → **154.2 MiB** packaged is -8.4%. The framework floor
(empty window PSS ~102/93 MiB class) is documented with
measurements in MEMORY-ROOT-CAUSES.md; going materially
below it needs GPUI-level changes (wgpu backend selection)
that we measured, costed, and deliberately did not hack in.

## Load-time results (where the big wins are)

- Verify n=1000: emissions 1000 → 16; cloned rows 500,500 →
  8,680; cloned bytes 81.1 MB → 1.41 MB; wall 13.47 →
  ~1.5–2.4 ms.
- Channel worst-case retention: ~77 MiB (verify burst) /
  38.65 MiB per 60 s stall (backup) → ≤1 queued payload
  (≤162 KiB / ≤81 KiB at n=1000), independent of stall.
- Per-keystroke coverage refresh no longer deep-clones the
  repo set; disconnect releases O(n) caches.

## Implemented / rejected / deferred

See [MEMORY-OPTIMIZATIONS.md](MEMORY-OPTIMIZATIONS.md).
Rejected with measurements: mimalloc (+6 MiB), font-
enumeration patch (0.8 MiB prize, breaks fallback),
`WGPU_BACKEND` forcing (ignored by GPUI). Independent
review found no correctness blocker; its two FIX-REQUIRED
documentation items (drop-newest wording, stale figures)
are resolved, and its residual risks are carried below.

## Agent assignments and verified model usage

Lead `muse-wonder-full-1.0`; 15 workflow children on
`muse-ember-1.1` (probe medium; wave 1: profiler high,
dependency/resource/benchmark medium, lifecycle/framework
high; wave 2: rendering/channel high, fontdb medium;
wave 3: optimizer-core/allocator high; wave 4: three
regression testers medium) and 1 independent reviewer on
`muse-wonder-full-1.0` high — all verified from
`workflow_child_lifecycle` model_id fields via `muse export`
(16 children: 15× ember, 1× wonder, zero silent fallbacks).
Reusable definitions in `.agents/agents/`.

## Remaining limitations and next opportunities

1. Driven-GUI verification (connect/backup/dashboard,
   repeated window ops) unverified — no input driver on
   host; fixture is HTTP-only.
2. ~42 MiB VmRSS-only GPU-charged gap unattributed at VMA
   level (debugfs denied); allocation-level heap split
   unavailable (no heaptrack/valgrind).
3. Arena-cap contention under heavy backup load and its
   startup effect are inconclusive (n=3 proxy); the
   packaging env is one-line removable if load data objects.
4. Windows/macOS unverified in this mission (CI jobs exist;
   changes are platform-neutral except Linux packaging env).
5. Opportunities: GPUI wgpu single-backend (~28 MiB PSS
   enumeration), binary-size trims (image formats, font
   stack dedup), static Inter instances, GUI soak driver.
