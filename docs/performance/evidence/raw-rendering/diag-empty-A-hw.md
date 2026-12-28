# Memory benchmark — diag-empty-A-hw

- Binary: `/home/gosh/github/Gosh-Github-Backup-Manager/docs/performance/diag/target/release/diag-empty` (25668768 bytes, sha256 `6713431ce178fb53…`)
- Git: `b9c652a25d5179701987969e411d35d1583a2e7a` dirty=True · Kernel: Linux 7.3.0-96.fc45.aurora.aarch64 aarch64 · CPUs: 10
- Display: DISPLAY=:0 WAYLAND_DISPLAY=wayland-0 · Profile: fresh-per-run · Runs: 3/3 · Samples (s): 10.0, 30.0

| t (s) | RSS med MiB | PSS med MiB | Private med MiB | VmHWM med MiB | Threads med | Idle CPU % (interval) |
|---|---|---|---|---|---|---|
| 10 | 121.1 | 101.6 | 98.3 | 154.1 | 30 | - |
| 30 | 121.1 | 101.7 | 98.6 | 153.5 | 30 | 0.0 |

Peak VmHWM across samples (median of per-run maxima): 154.1 MiB (min 153.0, max 154.6)
