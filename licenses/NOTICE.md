# Third-party notices

Gosh GitHub Backup Manager is licensed under AGPL-3.0-only (see `LICENSE`).
The program also contains the work of others.

| What | Whose | License |
| --- | --- | --- |
| [GoshUI-GPUI](https://github.com/goshitsarch-eng/GoshUI-GPUI) 1.0.1, the controls and the look of the window | goshitsarch-eng | Private. It has no public license, see "Access to GoshUI-GPUI" in `README.md` |
| [Carbon Design System](https://github.com/carbon-design-system/carbon) 11.122.1: design tokens, icons, and icons that follow them | IBM Corp. and contributors | Apache-2.0, `Carbon.txt` |
| [IBM Plex](https://github.com/IBM/plex) Sans 1.1.0, unmodified font files | IBM Corp., reserved font name "Plex" | OFL-1.1, `Plex-sans.txt` |
| IBM Plex Mono 1.1.0, unmodified font files | IBM Corp., reserved font name "Plex" | OFL-1.1, `Plex-mono.txt` |
| [GPUI](https://crates.io/crates/gpui) 0.3.0, windows and drawing | Zed Industries | Apache-2.0 |
| [GPUI Kit](https://crates.io/crates/gpui-kit) 1.1.0 with Lucide icons | Longbridge, Lucide contributors | Apache-2.0, ISC |
| Several hundred other Rust packages | Their authors | `rust-packages.txt` in each archive |

`python scripts/licenses.py <folder>` puts these files together with
`rust-packages.txt`, which it writes from the packages that this version is
built from. The scripts in `scripts/` and `packaging/` run it for every
archive.

This project is not affiliated with IBM, GitHub, Zed Industries or
Longbridge, and none of them endorses it.
