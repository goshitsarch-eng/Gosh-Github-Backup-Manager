# Working on this repository

For people and for coding agents. `README.md` says what the application does,
`docs/ARCHITECTURE.md` how it is built.

## Before you change the interface

**Look up GoshUI-GPUI in Context7 first.** This is a permanent rule. The
library is private and young, so nobody knows its interface by heart, and what
you remember about GPUI is probably about another version.

1. Ask the Context7 MCP server for the library `/goshitsarch-eng/goshui-gpui`,
   version `1.0.1`, language Rust. It is private, so the server has to be
   signed in with an account that may see it. An anonymous connection answers
   that the library does not exist.
2. Ask one narrow question at a time: "DataGrid checkboxes and
   activate_on_click", not "tables".
3. If the answer is incomplete, read the source of the version in
   `Cargo.lock`. Cargo has it in `$CARGO_HOME/git/checkouts/goshui-gpui-*`.
4. **Never invent a function, and never guess an argument.** If it is in
   neither place, it does not exist.

Do the same for GPUI, GPUI Kit and other packages whose interface you do not
have in front of you.

Do not copy text or code from GoshUI-GPUI into this repository. It is private,
and this repository is public. Do not change the library from here either:
write what you find into `docs/upstream-notes.md`.

## Versions that belong together

| Package | Version | Rule |
| --- | --- | --- |
| GoshUI-GPUI | tag `v1.0.1` | Changes by hand, with a look at every page |
| GPUI Kit | `=1.1.0` | The one that GoshUI-GPUI is built on, not the newest |
| GPUI | 0.3.0 | Comes with the two above. Never add it as a dependency |
| Rust | 1.101.0 | `rust-toolchain.toml`, `ci.yml` and `README.md` say the same |

## Rules for the code

- **Layers.** `gosh-core` does no input or output. `gosh-services` knows no
  window. In `gosh-app`, `model/` decides and `ui/` shows.
- **Never wait on the thread of the window.** Network, disk and git go through
  `cx.background_spawn`. A plain thread that wakes a task breaks the tests.
- **A task lives in a field.** Dropping it cancels the work that nobody waits
  for any more.
- **No `unwrap` or `expect`** outside of tests; Clippy stops them. People get a
  sentence that says what happened and what they can do.
- **No `unsafe`.** The workspace forbids it.
- **Use what GoshUI has** before you draw something yourself. Colors, type and
  sizes come from the Carbon tokens (`cx.carbon()`, `type_style`, `scaled`).
  No literal colors, and no `px` where people can change the size.
- **Every control has a name** for screen readers, and every element with an
  `id` has one that no other element in its parent has.
- **Never log or show the token**, and keep it out of arguments, addresses and
  error texts.
- **The profile file is shared** with older versions. Never rename or remove a
  key. Write a new one only when it differs from the default.
- Do not notify a view while it is drawn. GPUI ignores that; use
  `window.defer`.

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy -p gosh-app --features capture --locked -- -D warnings   # Windows, macOS
cargo test --workspace --locked
cargo deny check licenses bans sources
cargo audit
```

- A fault gets a test that fails without the fix.
- Never weaken or remove a test to make a build pass.
- `ui/tests.rs` has the helpers: click, type, listen to what a screen reader
  gets. `every_page_fits_everywhere_and_has_names` draws every page in every
  theme, at three scales and five sizes.

## Running it without touching anybody's data

Set `GOSH_BACKUP_PROFILE_DIR` to an empty folder before you start a build by
hand. Otherwise it uses the real profile, with the real token. For a GitHub
without an account, make the git repositories `demo-repo-0`, `demo-repo-1` and
`demo-repo-2` in a folder, run `python tests/gui_fixture.py <folder>`, and set `GOSH_GITHUB_API_ROOT` and `GOSH_GITHUB_DEVICE_ROOT`
to `http://127.0.0.1:18080`. The token is `fixture-session`.

After a change that people can see, look at it:

```sh
cargo run -p gosh-app --features capture -- docs/screenshots "C:\Users\Public\GitHub backups"
```

This takes the pictures of the documentation from the real window. It does not
take the focus, and it does not move the pointer. `docs/screenshots/README.md`
has the details.

## Documents

Write what is true now. Say which system something was tried on, and do not
write "supported" for one where it only compiled. `docs/README.md` lists which
documents are current and which are records of an earlier time; the records
stay as they are.
