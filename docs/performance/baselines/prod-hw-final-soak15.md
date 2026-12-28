# Memory benchmark — prod-hw-final-soak15

- Binary: `/home/gosh/github/Gosh-Github-Backup-Manager/target/release/gosh-github-backup-manager` (32745360 bytes, sha256 `2b0485990edf0685…`)
- Git: `b9c652a25d5179701987969e411d35d1583a2e7a` dirty=True · Kernel: Linux 7.3.0-96.fc45.aurora.aarch64 aarch64 · CPUs: 10
- Display: DISPLAY=:0 WAYLAND_DISPLAY=wayland-0 · Profile: fresh-per-run · Runs: 1/1 · Samples (s): 60.0, 300.0, 900.0

| t (s) | RSS med MiB | PSS med MiB | Private med MiB | VmHWM med MiB | Threads med | Idle CPU % (interval) |
|---|---|---|---|---|---|---|
| 60 | 126.3 | 107.6 | 104.7 | 168.1 | 31 | - |
| 300 | 126.3 | 107.6 | 104.7 | 168.1 | 31 | 0.0 |
| 900 | 126.3 | 107.6 | 104.7 | 168.1 | 31 | 0.0 |

Peak VmHWM across samples (median of per-run maxima): 168.1 MiB (min 168.1, max 168.1)
