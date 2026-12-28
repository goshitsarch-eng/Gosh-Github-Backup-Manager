# Memory benchmark — audit-final

- Binary: `/home/gosh/github/Gosh-Github-Backup-Manager/target/release/gosh-github-backup-manager` (33249448 bytes, sha256 `81ed5a3b04be3db4…`)
- Git: `402498c14157a8b599c35fdb8729b7a5a473499a` dirty=True · Kernel: Linux 7.3.0-96.fc45.aurora.aarch64 aarch64 · CPUs: 10
- Display: DISPLAY=:0 WAYLAND_DISPLAY=wayland-0 · Profile: fresh-per-run · Runs: 5/5 · Samples (s): 2.0, 5.0, 10.0, 20.0

| t (s) | RSS med MiB | PSS med MiB | Private med MiB | VmHWM med MiB | Threads med | Idle CPU % (interval) |
|---|---|---|---|---|---|---|
| 2 | 124.3 | 96.7 | 82.8 | 173.2 | 31 | - |
| 5 | 124.3 | 96.7 | 82.8 | 169.4 | 31 | 0.0 |
| 10 | 124.3 | 96.7 | 82.8 | 169.4 | 31 | 0.0 |
| 20 | 124.3 | 96.7 | 82.8 | 169.4 | 31 | 0.0 |

Peak VmHWM across samples (median of per-run maxima): 173.2 MiB (min 172.7, max 175.5)
