# Memory benchmark — diag-label-A-hw

- Binary: `/home/gosh/github/Gosh-Github-Backup-Manager/docs/performance/diag/target/release/diag-label` (26730528 bytes, sha256 `e4df594d1aa0c98a…`)
- Git: `b9c652a25d5179701987969e411d35d1583a2e7a` dirty=True · Kernel: Linux 7.3.0-96.fc45.aurora.aarch64 aarch64 · CPUs: 10
- Display: DISPLAY=:0 WAYLAND_DISPLAY=wayland-0 · Profile: fresh-per-run · Runs: 3/3 · Samples (s): 10.0, 30.0

| t (s) | RSS med MiB | PSS med MiB | Private med MiB | VmHWM med MiB | Threads med | Idle CPU % (interval) |
|---|---|---|---|---|---|---|
| 10 | 121.3 | 101.9 | 98.7 | 159.0 | 29 | - |
| 30 | 121.4 | 101.9 | 98.7 | 159.0 | 29 | 0.0 |

Peak VmHWM across samples (median of per-run maxima): 159.0 MiB (min 159.0, max 160.1)
