# Memory root causes and attribution

Consolidated by the lead from wave-1/wave-2 evidence in
[evidence/](evidence/). Measured values only; estimates are
labelled. RSS = VmRSS unless stated.

## Attribution — incremental view (measured apps, HW rendering)

Medians at 10 s idle, same host/session (rendering-comparator):

| Step | VmRSS MiB | PSS MiB | Private MiB | Δ VmRSS |
|---|---:|---:|---:|---:|
| diag-empty (empty GPUI window) | 154.1 | 101.6 | 98.3 | — framework floor |
| diag-label (+ text + bundled Inter) | 159.0 | 101.9 | 98.7 | +4.9 |
| production app (Connect screen) | 167.8 | 106.3 | 103.2 | +8.8 |

So: framework+renderer+driver initialization ≈ 154 MiB RSS,
text/fonts add ≈ 5 MiB, and the entire application (view tree,
services, profile store, icon) adds ≈ 9 MiB at idle. The
198 MiB observation is therefore ~92% platform/framework cost
under software rendering, not application state.

## Attribution — VMA view (production, run-1 smaps @60 s, PSS)

Anonymous+heap 49.7 MiB; libLLVM 22.4 MiB; executable text/rodata
19.7 MiB; Vulkan ICDs (aurora+lvp) 6.1 MiB; libgallium 4.7 MiB;
everything else ~3 MiB; total PSS 105.6 MiB. Plus, in RSS only:
shared pages above PSS weight and the ~41.9 MiB counter gap with
no CPU-VMA owner (inferred GPU buffer objects, unproven).
Do not sum the two views — they partition the same bytes
differently.

## Software vs hardware rendering (wave 2, controlled)

| Binary | HW VmRSS/PSS/Priv | llvmpipe VmRSS/PSS/Priv | Δ (SW−HW) |
|---|---|---|---|
| production | 167.8 / 106.3 / 103.2 | 237.4 / 209.5 / 189.5 | +69.6 / +103.2 / +86.3 |
| diag-empty | 154.1 / 101.6 / 98.3 | 209.8 / 182.0 / 161.7 | +55.7 / +80.4 / +63.4 |
| diag-label | 159.0 / 101.9 / 98.7 | 225.5 / 197.6 / 177.3 | +66.5 / +95.7 / +78.6 |

Backend engagement proven from `/proc/<pid>/maps` + adapter
logs. Under llvmpipe the VmRSS−smaps gap vanishes (buffers are
CPU-visible), which inflates the RSS delta relative to PSS
honesty — hence all three metrics above. Of the production
software-rendering penalty, ~56–80 MiB (metric-dependent) is
already present in an empty window: framework/driver, not app.
This also explains the original 198 MiB: it was measured under
llvmpipe in a container; its hardware-rendered equivalent on
that stack is only estimable (~130–145 MiB by delta transfer,
not a controlled re-measurement).

`WGPU_BACKEND=gl|vulkan` is **ignored** by GPUI 0.3.0 on Linux
(instance backends VULKAN|GL are hardcoded; maps identical), so
the ~22 MiB libLLVM + ~6 MiB ICD enumeration cost cannot be
switched off from the app without patching GPUI. That is a
measured framework-floor component, not an assumption.

## Ranked root causes

| # | Component | Size (evidence) | Confidence | App-controllable? |
|---|---|---|---|---|
| 1 | wgpu/Mesa driver stack + GPU buffers (incl. enumeration of unused adapters, libLLVM) | ~28 MiB PSS libs + ~42 MiB RSS-only gap; SW adds +56..103 | High (smaps, maps, A/B) | No (GPUI patch only) |
| 2 | Heap/anonymous working set of framework (scene, atlases, caches) + allocator retention | ~50 MiB PSS; `MALLOC_ARENA_MAX=2` recovers 12.7 PSS / 12.8 Priv (all anonymous) | High (A/B config E) | Partly: allocator choice |
| 3 | Executable + library text pages (32.8 MB binary; .text 21.5 MiB) | ~20 MiB PSS | High | Weakly: feature trims (binary-size proxies, est.) |
| 4 | Thread infrastructure (~32 threads: 10 GPUI workers + Mesa/zbus/smol) | stacks inside anon; arena multiplier for #2 | High (thread census) | No (GPUI dispatcher = available_parallelism) |
| 5 | Text system + fonts (system-font enumeration 0.81 MiB measured; Inter 857 KiB embedded; glyph/atlas in #2) | label increment +4.9 RSS / +0.3 PSS | High (fontdb-probe) | Enumeration: no (0.8 MiB — not worth GPUI patch + losing system fallback) |
| 6 | App idle state (Connect screen) | ~9 MiB RSS over label app | High | Small items: 512² icon decode ~1 MiB CPU (+~1 GPU) |
| 7 | **Load-time: verify/backup event plumbing** | verify clones O(n²) rows (N=1000: 500,500 rows ≈ 81 MB churn; worst-case unbounded-queue retention ~77 MiB burst); backup snapshots 81 KiB @N=1000, unbounded retention up to ~39 MiB per 60 s UI stall @120 ms ZIP cadence | High (channel-probe harness on real services code) | **Yes — top app fix** |
| 8 | Load-time: repo-set cloning (`plan()` per keystroke via `backed_up_ids`, 3× pipeline duplication) | O(n) deep clones per destination keystroke; churn, arena high-water risk | High (source) | Yes |
| 9 | Disconnect retention (`verify_rows`, `backed_up`, detail repo kept) | O(n) retained after logout | High (source) | Yes (small) |

Explicitly **not** causes: Tokio (absent), second TLS stack
(single rustls/ring), unused direct dependencies (none;
`rustls` direct dep is the intentional ring-provider pin),
JetBrainsMono/SpaceGrotesk fonts (never loaded, 0 runtime),
unbounded app caches at idle (all bounded/empty), Entity
reference cycles (none found; single AppView, weak close
handler correct), idle leaks (flat 10 s→60 s in all runs).

## Unattributed / unresolved

Owner of the ~42 MiB VmRSS-only gap (inferred AGX BOs);
allocation-level split inside the ~50 MiB anon/heap (no
heaptrack/valgrind on host); per-crate binary-size attribution
(rlibs cleaned, no binutils — dependency savings are estimates);
GPU memory totals; run-2 gap-halving anomaly. None of these
block the optimizations below, and none are filled with
invented numbers.
