# Memory benchmark — prod-A-hw-default

- Binary: `/home/gosh/github/Gosh-Github-Backup-Manager/target/release/gosh-github-backup-manager` (32829200 bytes, sha256 `5cdd4cff4f323df7…`)
- Git: `b9c652a25d5179701987969e411d35d1583a2e7a` dirty=True · Kernel: Linux 7.3.0-96.fc45.aurora.aarch64 aarch64 · CPUs: 10
- Display: DISPLAY=:0 WAYLAND_DISPLAY=wayland-0 · Profile: fresh-per-run · Runs: 5/5 · Samples (s): 5.0, 10.0, 30.0, 60.0

| t (s) | RSS med MiB | PSS med MiB | Private med MiB | VmHWM med MiB | Threads med | Idle CPU % (interval) |
|---|---|---|---|---|---|---|
| 5 | 125.8 | 106.3 | 103.2 | 168.4 | 29 | - |
| 10 | 125.8 | 106.3 | 103.2 | 168.4 | 29 | 0.0 |
| 30 | 125.8 | 106.3 | 103.2 | 168.4 | 29 | 0.0 |
| 60 | 125.8 | 106.3 | 103.2 | 168.4 | 29 | 0.0 |

Peak VmHWM across samples (median of per-run maxima): 168.4 MiB (min 167.2, max 171.3)
