# The pictures

They show the real application in its real window. Nothing is drawn or changed
afterwards, except that the files are compressed without loss.

A build with the feature `capture` opens the window, uses it, and saves what
the system shows in it:

```sh
cargo run -p gosh-app --features capture -- docs/screenshots "C:\Users\Public\GitHub backups"
```

The second folder is where the demonstration backs up to. It appears in the
pictures, must not exist yet, and is deleted at the end. A third argument,
`all`, also takes pictures of other sizes, themes and scales, for checking the
layout. Their names begin with `x-`, and they do not belong in this folder.

- **The data is invented**: the account, the organization, the repositories
  and the numbers. A small server in the program plays GitHub, and git makes
  real backups of small repositories.
- **Your data is not touched.** The profile is in a temporary folder. The
  window does not take the focus, and clicks go only to it.
- All pictures have 1200 × 760 points. These were taken on a display at
  150 %, so they have 1800 × 1140 pixels.
- It works on Windows, and is meant to on macOS. GPUI cannot read a window
  back on Linux.
