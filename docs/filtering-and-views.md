# Search, filters and views

## Structured search

The Repositories search box accepts space-separated terms that
combine (AND) with each other and with the Owner/Language/
Visibility dropdowns:

| Term | Meaning |
|---|---|
| `lang:Rust` / `language:Rust` | Language bucket (`lang:none` or `lang:unknown` = no language) |
| `owner:login` | Owning user/org login |
| `is:private`, `is:public` | Visibility |
| `is:fork`, `is:source`, `is:archived` | Repository kind |
| `stars:>10`, `stars:>=10`, `stars:<10`, `stars:<=10`, `stars:10` | Star count |
| `size:>1024` (same operators) | Repository size in KiB |
| `pushed:<30d` | Pushed within the last 30 days |
| `pushed:>90d` | Not pushed for over 90 days |
| `pushed:>2025-01-01`, `pushed:<2025-01-01`, `pushed:2025-01-01` | Date bounds (bare date = on/after) |
| `is:backed-up`, `is:missing` (alias `is:not-backed-up`) | Local backup presence at the current destination |
| `topic:cli` | Repository topic (exact, case-insensitive) |
| `license:MIT` | SPDX id (exact) or license name (substring) |

Keys are case-insensitive. Anything else is a free-text word;
every word must appear in `full_name + " " + description`
(case-insensitive). A single plain word behaves exactly like the
original substring search. Unknown `key:value` terms fall back
to free text rather than erroring.

Implementation: `gosh_core::filter::parse_search` /
`SearchTerms::matches`, unit-tested in `gosh-core`.

## Presets

The **Presets** menu on the Repositories page applies a whole
filter combination (search text, owner, language, visibility,
sort, direction) in one click:

- Built-ins: Recently pushed, Private only, Forks, Archived,
  Most starred, Largest.
- **Save as preset…** stores the current filter under a name you
  type (saving the same name again updates it; built-in names
  are reserved). **Delete “…”** is in the menu while one of your
  presets is applied.

User presets persist as `settings.filterPresets` in the shared
profile JSON. Older builds (including the Godot app) keep the
key untouched, and profiles without presets don't gain the key.

## Details of a repository

Click a row, or press Enter on it, for the description,
visibility, language, stars, forks, size, default branch, license,
dates, topics, clone URL, and where its backup is. From there you
can select it, open it on GitHub, copy the clone URL, open the
backup folder and restore the backup. Escape closes the details
and puts the focus back into the table. A right click on a row
has the same actions.

## Table, tiles and columns

**Table** and **Tiles** switch the view, and the button beside
them chooses the columns: Visibility, Language, Stars, Size,
Updated and Backup. Both choices persist (`settings.repoViewMode`,
`settings.repoColumns`) and are only written when they differ from
the defaults. At least one of the columns always stays visible.

A click on the title of a column sorts by it. This is the same
order that a preset saves.

In a small window the filters are behind the funnel button, and
the view, the columns and the selection commands behind the menu
with the three dots.

The Backup column comes from the scan below.

## Coverage scan

`gosh_core::plan::backed_up_ids` stats every repository's
planned destination for the current options: a directory counts
as a backup when it is a worktree clone (`.git`) or a bare
mirror (`HEAD` + `objects/`). The scan refreshes on login, after
each backup, when the destination changes, and when opening the
Repositories or Overview pages. It runs in the background. It
drives the Backup column, `is:backed-up` / `is:missing`, and the
numbers on the Overview page.

## Tests

- `gosh-core`: parser terms, structured filtering, preset
  profile round-trip (including legacy profiles without the key).
- `gosh-app`, `ui/tests/browsing.rs`: typing a query, choosing,
  saving and deleting presets, selecting with pointer and keys,
  sorting, details, tiles, columns, the menu of a row.
- `gosh-core`: topic/license/backed-up terms, coverage scan
  over real temp directories.
