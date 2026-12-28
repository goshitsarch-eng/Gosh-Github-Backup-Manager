# Memory benchmark — diag-label-B-sw

- Binary: `/home/gosh/github/Gosh-Github-Backup-Manager/docs/performance/diag/target/release/diag-label` (26730528 bytes, sha256 `e4df594d1aa0c98a…`)
- Git: `b9c652a25d5179701987969e411d35d1583a2e7a` dirty=True · Kernel: Linux 7.3.0-96.fc45.aurora.aarch64 aarch64 · CPUs: 10
- Display: DISPLAY=:0 WAYLAND_DISPLAY=wayland-0 · Profile: fresh-per-run · Runs: 3/3 · Samples (s): 10.0, 30.0

| t (s) | RSS med MiB | PSS med MiB | Private med MiB | VmHWM med MiB | Threads med | Idle CPU % (interval) |
|---|---|---|---|---|---|---|
| 10 | 225.5 | 197.6 | 177.3 | 225.5 | 42 | - |
| 30 | 225.5 | 197.6 | 177.3 | 225.5 | 42 | 0.0 |

Peak VmHWM across samples (median of per-run maxima): 225.5 MiB (min 218.1, max 225.8)
