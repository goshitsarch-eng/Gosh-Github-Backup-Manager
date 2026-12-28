# Rust audit

Every first-party file was read in full (10,948 lines at
baseline). Verdict up front: **no unsafe code, no production
`unwrap`/`expect`/`panic!`, no unbounded channels, no lock held
across IO** — the codebase was already disciplined. The defects
found were concentrated in integer edges, process lifecycle and
hostile-input bounds. All line numbers refer to the pre-fix tree;
each fix names its regression test.

## Correctness — integer overflow class (all fixed + tested)

- `filter::parse_comparison` (`n + 1` / `n - 1`): debug panic,
  release wrap, from ordinary typed search (`stars:>i64::MAX`).
- `filter::parse_pushed` (`d * 86_400`, `now - …`): same, via
  `pushed:<huge>d`.
- `format::parse_naive_unix`: `days * 86_400` overflow for extreme
  years; negative minute/second accepted; day-of-month not
  validated (Feb 31 silently became Mar 3). Now checked math +
  real calendar validation. Note: RFC3339 inputs still parse via
  the `time` crate first; only the naive fallback narrowed, and
  GitHub only ever sends valid dates.
- `format::humanize_size`: `div * 1024` overflowed u64 at the top
  magnitude; real inputs couldn't reach it (repo sizes), fixed by
  reordering the loop condition.
- `AutoBackup::is_due`: `now - last` overflow on hand-edited
  `lastRun`; invalid `time` ("25:99") meant never-fires. Now
  saturating + falls back to 03:00.
- Tests: `extreme_search_bounds_saturate_instead_of_overflowing`,
  `extreme_and_invalid_dates_are_rejected_not_wrapped`,
  `auto_backup_extreme_values_do_not_overflow`,
  `pushed_strictness_and_bound_intersection`. Each was observed
  failing (two hard panics) before its fix.

Search-semantics note: structured search never existed in the
Godot original, so making `pushed:` operators strictness-accurate
(and bounds intersect) has no parity cost.

## Concurrency / process lifecycle

- **Git cancellation killed only the direct child**; a stalled
  `git-remote-https` grandchild keeps pipes open and wedges the
  reader join. Children now spawn in their own Unix process group
  and cancellation kills the group. Verified out-of-tree with a
  shim `git` whose grandchild sleeps 60 s holding stdout: cancel
  returns in ~0.5 s (was ~60 s). Windows has no equivalent
  without Job Objects; direct-child kill remains (documented).
- **Login loads were uncancellable** (up to 1,000 pages × 30 s on
  a detached thread holding a token). Now polled between pages.
- **Window close** ignored running verify/restore; now gated.
- **Engine snapshot sink ran under the state mutex**; snapshot is
  built under the lock, sunk after release.
- Queued rows survived a worker panic as forever-Queued; the
  post-join sweep now settles them. Cancelled clones/fscks are no
  longer recorded as failures/corruption.

## Hostile / malformed input bounds

- Oversized repo pages (>100 items for `per_page=100`) rejected —
  ±16 MiB of `{}` can otherwise become ~10⁶ structs — and orgs
  now paginate with the same per-page bound.
- Explicit JSON `null` for `owner`/`topics`/`actor`/`repo` no
  longer fails whole-payload deserialization (`null_default`).
- Profile reads capped at 16 MiB; `ProfileStore::save` refuses to
  overwrite an existing file the instance never loaded.
- ZIP: non-UTF-8 filenames archived via OsStr paths instead of
  aborting; root `*.partial-*` staging files excluded; per-file
  copies capped at the size sampled at open; archive filename
  re-validated as a single component; owner sanitized for
  `zip_filename` (real GitHub logins unaffected).
- Inherited `GIT_*` environment (`GIT_DIR`,
  `GIT_CONFIG_COUNT`/KEY_n, object/index redirects) scrubbed
  before every git spawn — env config otherwise outranks the
  pinned `-c` hardening. Credentials redacted **before** error
  text is truncated to its tail.
- CSV export quotes CR and defangs spreadsheet-formula-leading
  fields. Device-flow `interval`/`expires_in` clamped; error
  descriptions no longer unbounded. `Authorization` header now
  scopes to the clone URL's host, so Enterprise remotes
  authenticate (github.com behavior covered by a new
  `--get-urlmatch` test).
- Preset unknown keys survive save/load (`extra` maps), matching
  the format's everywhere-else downgrade rule. History ids gained
  a random suffix (same-millisecond collisions).

## Data integrity spot-checks (no change needed)

Profile saves are temp-file + fsync + rename with `0600` on Unix
and corrupt-file preservation; backup clones stage + rename and
never delete a foreign directory; restore now does the same and
rewrites `origin` to the real remote (previously a restored
clone could `git push` back into the backup).

## Performance-relevant Rust

- `owners()`/`languages()`: O(n·distinct) `Vec::contains` +
  per-duplicate clone → borrowed-hashset dedup (called per frame
  from render).
- Name sort: lowercasing twice per comparison →
  `sort_by_cached_key` (stable in both directions via `Reverse`).
- Account parse: no deep clone of every repo object
  (`T::deserialize(&Value)`).
- Login selection retain: O(selected × repos) → hash set.
