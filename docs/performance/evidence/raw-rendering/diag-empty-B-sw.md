# Memory benchmark — diag-empty-B-sw

- Binary: `/home/gosh/github/Gosh-Github-Backup-Manager/docs/performance/diag/target/release/diag-empty` (25668768 bytes, sha256 `6713431ce178fb53…`)
- Git: `b9c652a25d5179701987969e411d35d1583a2e7a` dirty=True · Kernel: Linux 7.3.0-96.fc45.aurora.aarch64 aarch64 · CPUs: 10
- Display: DISPLAY=:0 WAYLAND_DISPLAY=wayland-0 · Profile: fresh-per-run · Runs: 3/3 · Samples (s): 10.0, 30.0

| t (s) | RSS med MiB | PSS med MiB | Private med MiB | VmHWM med MiB | Threads med | Idle CPU % (interval) |
|---|---|---|---|---|---|---|
| 10 | 209.8 | 182.0 | 161.7 | 209.8 | 42 | - |
| 30 | 209.8 | 182.0 | 161.7 | 209.8 | 42 | 0.0 |

Peak VmHWM across samples (median of per-run maxima): 209.8 MiB (min 209.5, max 209.9)
