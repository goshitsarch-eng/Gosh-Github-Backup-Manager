# Memory benchmark — prod-D-vulkan-only

- Binary: `/home/gosh/github/Gosh-Github-Backup-Manager/target/release/gosh-github-backup-manager` (32829200 bytes, sha256 `5cdd4cff4f323df7…`)
- Git: `b9c652a25d5179701987969e411d35d1583a2e7a` dirty=True · Kernel: Linux 7.3.0-96.fc45.aurora.aarch64 aarch64 · CPUs: 10
- Display: DISPLAY=:0 WAYLAND_DISPLAY=wayland-0 · Profile: fresh-per-run · Runs: 3/3 · Samples (s): 10.0, 30.0

| t (s) | RSS med MiB | PSS med MiB | Private med MiB | VmHWM med MiB | Threads med | Idle CPU % (interval) |
|---|---|---|---|---|---|---|
| 10 | 126.5 | 106.9 | 103.8 | 168.9 | 28 | - |
| 30 | 126.5 | 106.8 | 103.5 | 168.9 | 28 | 0.0 |

Peak VmHWM across samples (median of per-run maxima): 168.9 MiB (min 168.7, max 169.5)
