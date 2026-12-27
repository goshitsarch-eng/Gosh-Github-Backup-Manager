# Filtering & Views (post-migration feature pack)

Branch: `feat/filtering-views` (stacked on `rust-gpui-migration`).
Everything here is additive: the original filters, sorting, and
profile compatibility are unchanged.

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

Keys are case-insensitive. Anything else is a free-text word;
every word must appear in `full_name + " " + description`
(case-insensitive). A single plain word behaves exactly like the
original substring search. Unknown `key:value` terms fall back
to free text rather than erroring.

Implementation: `gosh_core::filter::parse_search` /
`SearchTerms::matches`, unit-tested in `gosh-core`.

## Presets

The **Preset** dropdown on the Repositories page applies a whole
filter combination (search text, owner, language, visibility,
sort, direction) in one click:

- Built-ins: Recently pushed, Private only, Forks, Archived,
  Most starred, Largest.
- **Save preset** stores the current filter under a name you
  type (saving the same name again updates it; built-in names
  are reserved). **Delete preset** appears while one of your
  presets is applied.

User presets persist as `settings.filterPresets` in the shared
profile JSON. Older builds (including the Godot app) keep the
key untouched, and profiles without presets don't gain the key.

## Repository detail drawer

Clicking a repository name (or focusing it and pressing
Enter/Space) opens a detail drawer with description, visibility,
fork/archived badges, language, stars, forks, size, default
branch, created/updated/pushed dates, clone URL, and whether a
backup already exists at the current destination. Actions:
Select/Deselect for backup, Open on GitHub, Copy clone URL,
Open backup folder (when one exists), Close (button, backdrop
click, or Escape).

## Not in this slice

Grid/card view, column show/hide/resizing, topic/license
filters (need extra API fields surfaced in the table), and
"not backed up" bulk scanning are candidates for the next
slice; the drawer already answers the per-repository backup
question.

## Tests

- `gosh-core`: parser terms, structured filtering, preset
  profile round-trip (including legacy profiles without the key).
- `gosh-app` interaction tests (GPUI test harness): typed
  structured query filters the list; built-in preset applies via
  the dropdown; user preset save/delete; detail drawer
  open/select/close.
