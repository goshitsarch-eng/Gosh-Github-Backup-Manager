//! Repository search / filtering / sorting, replicating
//! `main.gd::_filtered` (the union with the iced implementation is
//! identical here except where noted in the audit).

use crate::format::parse_iso_unix;
use crate::types::GitHubRepo;

/// "Pushed in 30 days" window in seconds (30 * 24 * 3600), as in the
/// original.
pub const RECENT_PUSH_WINDOW_SECS: i64 = 2_592_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VisibilityFilter {
    #[default]
    All,
    Public,
    Private,
}

impl VisibilityFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Public => "Public",
            Self::Private => "Private",
        }
    }

    pub const ALL: [Self; 3] = [Self::All, Self::Public, Self::Private];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Updated,
    Name,
    Stars,
    Size,
}

impl SortKey {
    pub fn label(self) -> &'static str {
        match self {
            Self::Updated => "Updated",
            Self::Name => "Name",
            Self::Stars => "Stars",
            Self::Size => "Size",
        }
    }

    pub const ALL: [Self; 4] = [Self::Updated, Self::Name, Self::Stars, Self::Size];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoQuery {
    pub search: String,
    /// "All" or an owner login.
    pub owner: String,
    /// "All" or a language bucket ("Unknown" for missing languages).
    pub language: String,
    pub visibility: VisibilityFilter,
    pub sort: SortKey,
    pub descending: bool,
}

impl Default for RepoQuery {
    fn default() -> Self {
        Self {
            search: String::new(),
            owner: "All".to_string(),
            language: "All".to_string(),
            visibility: VisibilityFilter::All,
            sort: SortKey::Updated,
            descending: true,
        }
    }
}

/// Parsed form of the search box. Space-separated tokens; keys are
/// case-insensitive:
///
/// - `lang:Rust` / `language:Rust` — language bucket (`lang:none`
///   or `lang:unknown` matches repositories without a language)
/// - `owner:login`
/// - `is:private`, `is:public`, `is:fork`, `is:source`, `is:archived`
/// - `stars:>10`, `stars:>=10`, `stars:<10`, `stars:<=10`, `stars:10`
/// - `size:>1024` (KiB, same operators as `stars:`)
/// - `pushed:<30d` (within the last 30 days), `pushed:>90d` (older),
///   `pushed:>2025-01-01`, `pushed:<2025-01-01`, `pushed:2025-01-01`
///   (on/after that date)
///
/// Anything else is a free-text word; every word must appear in
/// `full_name + " " + description` (case-insensitive). Structured
/// terms combine (AND) with the dropdown filters in [`RepoQuery`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchTerms {
    pub text: Vec<String>,
    pub language: Option<String>,
    pub owner: Option<String>,
    pub private: Option<bool>,
    pub fork: Option<bool>,
    pub archived: Option<bool>,
    pub min_stars: Option<i64>,
    pub max_stars: Option<i64>,
    pub min_size_kib: Option<i64>,
    pub max_size_kib: Option<i64>,
    pub pushed_after_unix: Option<i64>,
    pub pushed_before_unix: Option<i64>,
    /// Local backup presence (`is:backed-up` / `is:missing`);
    /// evaluated by `filter_repos` against a coverage set.
    pub backed_up: Option<bool>,
    pub topic: Option<String>,
    pub license: Option<String>,
}

fn parse_comparison(value: &str) -> Option<(Option<i64>, Option<i64>)> {
    // Returns (min, max) bounds; "10" means exactly 10.
    if let Some(n) = value.strip_prefix(">=") {
        n.parse().ok().map(|n| (Some(n), None))
    } else if let Some(n) = value.strip_prefix('>') {
        n.parse::<i64>()
            .ok()
            .map(|n| (Some(n.saturating_add(1)), None))
    } else if let Some(n) = value.strip_prefix("<=") {
        n.parse().ok().map(|n| (None, Some(n)))
    } else if let Some(n) = value.strip_prefix('<') {
        n.parse::<i64>()
            .ok()
            .map(|n| (None, Some(n.saturating_sub(1))))
    } else {
        value.parse().ok().map(|n| (Some(n), Some(n)))
    }
}

fn parse_pushed(value: &str, now_unix: i64, terms: &mut SearchTerms) -> bool {
    let (op, rest) = if let Some(r) = value.strip_prefix("<=") {
        ("<=", r)
    } else if let Some(r) = value.strip_prefix(">=") {
        (">=", r)
    } else if let Some(r) = value.strip_prefix('<') {
        ("<", r)
    } else if let Some(r) = value.strip_prefix('>') {
        (">", r)
    } else {
        (">=", value)
    };
    let instant = if let Some(days) = rest.strip_suffix('d') {
        days.parse::<i64>()
            .ok()
            .map(|d| now_unix.saturating_sub(d.saturating_mul(86_400)))
    } else if rest.len() == 10 && rest.as_bytes().get(4) == Some(&b'-') {
        parse_iso_unix(&format!("{rest}T00:00:00Z"))
    } else {
        None
    };
    let Some(instant) = instant else { return false };
    // pushed:<30d reads "age less than 30 days" (after cutoff);
    // pushed:>2025-01-01 reads "pushed after that date". For the
    // Nd form the operator flips meaning, so normalize here:
    // both "<Nd" and ">=date" set the lower bound. Strict forms
    // offset by one second (one day for date forms, whose instant
    // is the day's start) so `>` and `>=` stay distinguishable.
    // Repeated bounds intersect instead of overwriting.
    let is_days = rest.ends_with('d');
    let set_after = |terms: &mut SearchTerms, value: i64| {
        terms.pushed_after_unix = Some(terms.pushed_after_unix.map_or(value, |old| old.max(value)));
    };
    let set_before = |terms: &mut SearchTerms, value: i64| {
        terms.pushed_before_unix =
            Some(terms.pushed_before_unix.map_or(value, |old| old.min(value)));
    };
    match (op, is_days) {
        ("<", true) => set_after(terms, instant.saturating_add(1)),
        ("<=", true) => set_after(terms, instant),
        (">", true) => set_before(terms, instant.saturating_sub(1)),
        (">=", true) => set_before(terms, instant),
        ("<", false) => set_before(terms, instant.saturating_sub(1)),
        ("<=", false) => set_before(terms, instant.saturating_add(86_399)),
        (">", false) => set_after(terms, instant.saturating_add(86_400)),
        _ => set_after(terms, instant),
    }
    true
}

pub fn parse_search(input: &str, now_unix: i64) -> SearchTerms {
    let mut terms = SearchTerms::default();
    for token in input.split_whitespace() {
        let Some((key, value)) = token.split_once(':') else {
            terms.text.push(token.to_lowercase());
            continue;
        };
        let handled = match key.to_lowercase().as_str() {
            "lang" | "language" if !value.is_empty() => {
                terms.language = Some(value.to_string());
                true
            }
            "owner" if !value.is_empty() => {
                terms.owner = Some(value.to_string());
                true
            }
            "is" => match value.to_lowercase().as_str() {
                "private" => {
                    terms.private = Some(true);
                    true
                }
                "public" => {
                    terms.private = Some(false);
                    true
                }
                "fork" => {
                    terms.fork = Some(true);
                    true
                }
                "source" => {
                    terms.fork = Some(false);
                    true
                }
                "archived" => {
                    terms.archived = Some(true);
                    true
                }
                "backed-up" | "backedup" => {
                    terms.backed_up = Some(true);
                    true
                }
                "missing" | "not-backed-up" => {
                    terms.backed_up = Some(false);
                    true
                }
                _ => false,
            },
            // Repeated bounds intersect (tightest wins) rather
            // than the last one silently replacing earlier ones.
            "stars" => match parse_comparison(value) {
                Some((min, max)) => {
                    if let Some(min) = min {
                        terms.min_stars = Some(terms.min_stars.map_or(min, |old| old.max(min)));
                    }
                    if let Some(max) = max {
                        terms.max_stars = Some(terms.max_stars.map_or(max, |old| old.min(max)));
                    }
                    true
                }
                None => false,
            },
            "size" => match parse_comparison(value) {
                Some((min, max)) => {
                    if let Some(min) = min {
                        terms.min_size_kib =
                            Some(terms.min_size_kib.map_or(min, |old| old.max(min)));
                    }
                    if let Some(max) = max {
                        terms.max_size_kib =
                            Some(terms.max_size_kib.map_or(max, |old| old.min(max)));
                    }
                    true
                }
                None => false,
            },
            "pushed" => parse_pushed(value, now_unix, &mut terms),
            "topic" if !value.is_empty() => {
                terms.topic = Some(value.to_string());
                true
            }
            "license" if !value.is_empty() => {
                terms.license = Some(value.to_string());
                true
            }
            _ => false,
        };
        if !handled {
            terms.text.push(token.to_lowercase());
        }
    }
    terms
}

impl SearchTerms {
    /// Matches every term except `backed_up`, which needs the
    /// caller's coverage set and is applied by [`filter_repos`].
    /// Direct callers must check `backed_up` themselves.
    pub fn matches(&self, repo: &GitHubRepo) -> bool {
        if let Some(language) = &self.language {
            let bucket = repo.language_bucket();
            let wanted = if language.eq_ignore_ascii_case("none") {
                "Unknown"
            } else {
                language
            };
            if !bucket.eq_ignore_ascii_case(wanted) {
                return false;
            }
        }
        if let Some(owner) = &self.owner
            && !repo.owner.login.eq_ignore_ascii_case(owner)
        {
            return false;
        }
        if self.private.is_some_and(|p| p != repo.private)
            || self.fork.is_some_and(|f| f != repo.fork)
            || self.archived.is_some_and(|a| a != repo.archived)
        {
            return false;
        }
        let stars = i64::from(repo.stargazers_count);
        let size_kib = i64::try_from(repo.size).unwrap_or(i64::MAX);
        if self.min_stars.is_some_and(|m| stars < m)
            || self.max_stars.is_some_and(|m| stars > m)
            || self.min_size_kib.is_some_and(|m| size_kib < m)
            || self.max_size_kib.is_some_and(|m| size_kib > m)
        {
            return false;
        }
        if self.pushed_after_unix.is_some() || self.pushed_before_unix.is_some() {
            let Some(pushed) = parse_iso_unix(repo.pushed_at.as_deref().unwrap_or("")) else {
                return false;
            };
            if self.pushed_after_unix.is_some_and(|t| pushed < t)
                || self.pushed_before_unix.is_some_and(|t| pushed > t)
            {
                return false;
            }
        }
        if let Some(topic) = &self.topic
            && !repo.topics.iter().any(|t| t.eq_ignore_ascii_case(topic))
        {
            return false;
        }
        if let Some(wanted) = &self.license {
            let label_ok = repo
                .license_label()
                .is_some_and(|l| l.eq_ignore_ascii_case(wanted));
            let name_ok = repo
                .license
                .as_ref()
                .is_some_and(|l| l.name.to_lowercase().contains(&wanted.to_lowercase()));
            if !label_ok && !name_ok {
                return false;
            }
        }
        if !self.text.is_empty() {
            let haystack = format!(
                "{} {}",
                repo.full_name,
                repo.description.as_deref().unwrap_or("")
            )
            .to_lowercase();
            if !self.text.iter().all(|word| haystack.contains(word)) {
                return false;
            }
        }
        true
    }
}

/// One-click filter presets shipped with the app. Applying one sets
/// the search text + sort and resets the dropdown filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinPreset {
    pub name: &'static str,
    pub search: &'static str,
    pub sort: SortKey,
    pub descending: bool,
}

pub const BUILTIN_PRESETS: &[BuiltinPreset] = &[
    BuiltinPreset {
        name: "Recently pushed",
        search: "pushed:<30d",
        sort: SortKey::Updated,
        descending: true,
    },
    BuiltinPreset {
        name: "Private only",
        search: "is:private",
        sort: SortKey::Updated,
        descending: true,
    },
    BuiltinPreset {
        name: "Forks",
        search: "is:fork",
        sort: SortKey::Updated,
        descending: true,
    },
    BuiltinPreset {
        name: "Archived",
        search: "is:archived",
        sort: SortKey::Updated,
        descending: true,
    },
    BuiltinPreset {
        name: "Most starred",
        search: "",
        sort: SortKey::Stars,
        descending: true,
    },
    BuiltinPreset {
        name: "Largest",
        search: "",
        sort: SortKey::Size,
        descending: true,
    },
];

pub fn filter_repos<'a>(
    repos: &'a [GitHubRepo],
    query: &RepoQuery,
    now_unix: i64,
    backed_up_ids: Option<&std::collections::HashSet<i64>>,
) -> Vec<&'a GitHubRepo> {
    let terms = parse_search(&query.search, now_unix);
    let mut out: Vec<&GitHubRepo> = repos
        .iter()
        .filter(|repo| {
            if query.owner != "All" && query.owner != repo.owner.login {
                return false;
            }
            if query.language != "All" && query.language != repo.language_bucket() {
                return false;
            }
            match query.visibility {
                VisibilityFilter::Public if repo.private => return false,
                VisibilityFilter::Private if !repo.private => return false,
                _ => {}
            }
            if let Some(want_backed) = terms.backed_up {
                let has = backed_up_ids.is_some_and(|set| set.contains(&repo.id));
                if has != want_backed {
                    return false;
                }
            }
            // Structured search terms (lang:/is:/stars:/...) plus
            // free-text words. Godot searches
            // `full_name + " " + description` with one substring; a
            // single free-text word here behaves identically, while
            // several words must all match. A null description
            // contributes "" (GDScript's str(null) == "null" quirk
            // is not reproduced; see data-compatibility.md).
            terms.matches(repo)
        })
        .collect();

    if query.sort == SortKey::Name {
        // Lowercasing inside the comparator allocates twice per
        // comparison; cache the keys instead. `Reverse` keeps the
        // sort stable, so equal names retain input order in both
        // directions exactly as the comparator form did.
        if query.descending {
            out.sort_by_cached_key(|r| std::cmp::Reverse(r.name.to_lowercase()));
        } else {
            out.sort_by_cached_key(|r| r.name.to_lowercase());
        }
    } else {
        out.sort_by(|a, b| {
            let ord = match query.sort {
                // ISO 8601 strings sort lexicographically in
                // chronological order, exactly as both originals
                // compare them.
                SortKey::Updated => a.updated_at.cmp(&b.updated_at),
                SortKey::Name => a.name.cmp(&b.name), // handled above
                SortKey::Stars => a.stargazers_count.cmp(&b.stargazers_count),
                SortKey::Size => a.size.cmp(&b.size),
            };
            if query.descending { ord.reverse() } else { ord }
        });
    }
    out
}

/// Distinct owner logins, sorted (the UI prepends "All").
pub fn owners(repos: &[GitHubRepo]) -> Vec<String> {
    distinct_sorted(repos.iter().map(|repo| repo.owner.login.as_str()))
}

/// Distinct language buckets, sorted (the UI prepends "All").
pub fn languages(repos: &[GitHubRepo]) -> Vec<String> {
    distinct_sorted(repos.iter().map(GitHubRepo::language_bucket))
}

/// Distinct values sorted. Borrows first so the common duplicate
/// case never allocates; only first occurrences are cloned.
/// (Called from render, so it runs on every frame of the
/// Repositories page.)
fn distinct_sorted<'a>(values: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for value in values {
        if seen.insert(value) {
            out.push(value.to_string());
        }
    }
    out.sort();
    out
}

/// True when the repo's `pushed_at` is within `window_secs` before
/// `now_unix`. Missing or unparseable dates never count as recent.
pub fn pushed_within(repo: &GitHubRepo, window_secs: i64, now_unix: i64) -> bool {
    repo.pushed_at
        .as_deref()
        .and_then(parse_iso_unix)
        .is_some_and(|pushed| pushed >= now_unix.saturating_sub(window_secs))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn fixture_repo() -> GitHubRepo {
        // The repo dictionary from tests/migration.gd.
        serde_json::from_str(
            r#"{"id":1,"name":"example","full_name":"fixture/example",
                "owner":{"login":"fixture"},"clone_url":"/tmp/origin",
                "visibility":"private","private":true,"fork":false,
                "language":"GDScript","description":"fixture","archived":false,
                "stargazers_count":7,"size":4,"updated_at":"2026-01-01",
                "pushed_at":"2026-06-15T12:00:00Z"}"#,
        )
        .unwrap()
    }

    #[test]
    fn ported_godot_filter_checks() {
        let repos = vec![fixture_repo()];
        let mut q = RepoQuery::default();
        assert_eq!(filter_repos(&repos, &q, 0, None).len(), 1);

        q.visibility = VisibilityFilter::Public;
        assert!(
            filter_repos(&repos, &q, 0, None).is_empty(),
            "private hidden by public filter"
        );

        q = RepoQuery::default();
        q.language = "Python".into();
        assert!(
            filter_repos(&repos, &q, 0, None).is_empty(),
            "language filtering"
        );

        q = RepoQuery::default();
        q.owner = "another-owner".into();
        assert!(
            filter_repos(&repos, &q, 0, None).is_empty(),
            "owner filtering"
        );

        q = RepoQuery::default();
        q.search = "FIXTURE/EXAMPLE".into();
        assert_eq!(
            filter_repos(&repos, &q, 0, None).len(),
            1,
            "case-insensitive search"
        );

        q.search = "FIXTURE".into(); // also matches the description
        assert_eq!(filter_repos(&repos, &q, 0, None).len(), 1);
        q.search = "unrelated".into();
        assert!(filter_repos(&repos, &q, 0, None).is_empty());
    }

    #[test]
    fn recent_push_selection() {
        let repo = fixture_repo();
        let pushed = parse_iso_unix(repo.pushed_at.as_deref().unwrap()).unwrap();
        assert!(pushed_within(&repo, RECENT_PUSH_WINDOW_SECS, pushed + 60));
        assert!(pushed_within(
            &repo,
            RECENT_PUSH_WINDOW_SECS,
            pushed + RECENT_PUSH_WINDOW_SECS
        ));
        assert!(!pushed_within(
            &repo,
            RECENT_PUSH_WINDOW_SECS,
            pushed + RECENT_PUSH_WINDOW_SECS + 1
        ));
        let mut no_push = repo.clone();
        no_push.pushed_at = None;
        assert!(!pushed_within(&no_push, RECENT_PUSH_WINDOW_SECS, pushed));
    }

    #[test]
    fn sorting_and_direction() {
        let repos: Vec<GitHubRepo> = serde_json::from_str(
            r#"[{"id":1,"name":"beta","full_name":"o/beta","stargazers_count":1,"size":30,"updated_at":"2026-01-02"},
                {"id":2,"name":"Alpha","full_name":"o/Alpha","stargazers_count":9,"size":10,"updated_at":"2026-01-03"},
                {"id":3,"name":"gamma","full_name":"o/gamma","stargazers_count":5,"size":20,"updated_at":"2026-01-01"}]"#,
        )
        .unwrap();
        let names = |q: &RepoQuery| -> Vec<String> {
            filter_repos(&repos, q, 0, None)
                .iter()
                .map(|r| r.name.clone())
                .collect()
        };
        let mut q = RepoQuery::default(); // Updated desc
        assert_eq!(names(&q), ["Alpha", "beta", "gamma"]);
        q.descending = false;
        assert_eq!(names(&q), ["gamma", "beta", "Alpha"]);
        q.sort = SortKey::Name;
        assert_eq!(names(&q), ["Alpha", "beta", "gamma"]); // case-insensitive
        q.sort = SortKey::Stars;
        q.descending = true;
        assert_eq!(names(&q), ["Alpha", "gamma", "beta"]);
        q.sort = SortKey::Size;
        q.descending = false;
        assert_eq!(names(&q), ["Alpha", "gamma", "beta"]);
    }

    #[test]
    fn owner_and_language_lists() {
        let repos: Vec<GitHubRepo> = serde_json::from_str(
            r#"[{"owner":{"login":"zoe"},"language":"Rust"},
                {"owner":{"login":"amy"},"language":null},
                {"owner":{"login":"zoe"},"language":"Rust"}]"#,
        )
        .unwrap();
        assert_eq!(owners(&repos), ["amy", "zoe"]);
        assert_eq!(languages(&repos), ["Rust", "Unknown"]);
    }

    #[test]
    fn parse_search_structured_terms() {
        let now = 1_767_225_600; // 2026-01-01T00:00:00Z
        let terms = parse_search(
            "backup lang:Rust owner:Demo is:private is:source stars:>5 size:<=2048 pushed:<30d",
            now,
        );
        assert_eq!(terms.text, vec!["backup".to_string()]);
        assert_eq!(terms.language.as_deref(), Some("Rust"));
        assert_eq!(terms.owner.as_deref(), Some("Demo"));
        assert_eq!(terms.private, Some(true));
        assert_eq!(terms.fork, Some(false));
        assert_eq!(terms.min_stars, Some(6));
        assert_eq!(terms.max_size_kib, Some(2048));
        // `pushed:<30d` is strict: strictly after the cutoff second.
        assert_eq!(terms.pushed_after_unix, Some(now - 30 * 86_400 + 1));

        // Unknown keys and unparseable values fall back to free text.
        let terms = parse_search("foo:bar stars:banana plain", now);
        assert_eq!(terms.text.len(), 3);
        assert_eq!(terms.min_stars, None);

        // Date form: bare date means on/after.
        let terms = parse_search("pushed:2025-06-15", now);
        assert_eq!(
            terms.pushed_after_unix,
            crate::format::parse_iso_unix("2025-06-15T00:00:00Z")
        );
    }

    #[test]
    fn structured_search_filters() {
        let now = crate::format::parse_iso_unix("2026-01-31T00:00:00Z").unwrap_or(0);
        let make = |json: &str| -> GitHubRepo { serde_json::from_str(json).unwrap() };
        let repos = vec![
            make(
                r#"{"id":1,"name":"rusty","full_name":"alice/rusty",
                    "owner":{"login":"alice"},"language":"Rust","private":false,
                    "fork":false,"archived":false,"stargazers_count":42,"size":10,
                    "pushed_at":"2026-01-20T00:00:00Z","updated_at":"2026-01-20T00:00:00Z"}"#,
            ),
            make(
                r#"{"id":2,"name":"forked","full_name":"bob/forked",
                    "owner":{"login":"bob"},"language":"Go","private":true,
                    "fork":true,"archived":false,"stargazers_count":0,"size":5,
                    "pushed_at":"2024-01-01T00:00:00Z","updated_at":"2024-01-01T00:00:00Z"}"#,
            ),
        ];

        let mut q = RepoQuery {
            search: "lang:rust stars:>10 pushed:<30d".to_string(),
            ..Default::default()
        };
        assert_eq!(filter_repos(&repos, &q, now, None).len(), 1);

        q.search = "is:fork".to_string();
        assert_eq!(filter_repos(&repos, &q, now, None).len(), 1);

        q.search = "lang:none".to_string();
        assert!(filter_repos(&repos, &q, now, None).is_empty());

        // Multi-word free text: every word must match.
        q.search = "alice rusty".to_string();
        assert_eq!(filter_repos(&repos, &q, now, None).len(), 1);
        q.search = "alice missing".to_string();
        assert!(filter_repos(&repos, &q, now, None).is_empty());
    }

    #[test]
    fn pushed_strictness_and_bound_intersection() {
        let now = 1_767_225_600; // 2026-01-01T00:00:00Z
        let day = crate::format::parse_iso_unix("2025-06-15T00:00:00Z");
        // Date forms: > means the following day, <= includes the day.
        assert_eq!(
            parse_search("pushed:>2025-06-15", now).pushed_after_unix,
            day.map(|d| d + 86_400)
        );
        assert_eq!(
            parse_search("pushed:<=2025-06-15", now).pushed_before_unix,
            day.map(|d| d + 86_399)
        );
        assert_eq!(
            parse_search("pushed:<2025-06-15", now).pushed_before_unix,
            day.map(|d| d - 1)
        );
        // Repeated bounds intersect.
        let terms = parse_search("stars:>5 stars:>10 stars:<100 stars:<50", now);
        assert_eq!(terms.min_stars, Some(11));
        assert_eq!(terms.max_stars, Some(49));
        let terms = parse_search("pushed:>2025-01-01 pushed:>2025-06-15", now);
        assert_eq!(terms.pushed_after_unix, day.map(|d| d + 86_400));
    }

    #[test]
    fn extreme_search_bounds_saturate_instead_of_overflowing() {
        // Typed search text must never panic (debug) or wrap (release).
        let terms = parse_search("stars:>9223372036854775807", 0);
        assert_eq!(terms.min_stars, Some(i64::MAX));
        let terms = parse_search("stars:<-9223372036854775808", 0);
        assert_eq!(terms.max_stars, Some(i64::MIN));
        let terms = parse_search("size:>9223372036854775807", 0);
        assert_eq!(terms.min_size_kib, Some(i64::MAX));
        // A huge relative window saturates to the far past/future
        // (days * 86_400 saturates at i64::MAX).
        let terms = parse_search("pushed:<106751991167301d", 1_700_000_000);
        assert_eq!(
            terms.pushed_after_unix,
            Some(1_700_000_000i64 - i64::MAX + 1),
            "strict `<Nd` adds one second to the saturated cutoff"
        );
        let terms = parse_search("pushed:>-106751991167301d", 1_700_000_000);
        assert_eq!(
            terms.pushed_before_unix,
            Some(i64::MAX - 1),
            "strict `>Nd` subtracts one second from the saturated cutoff"
        );
    }

    #[test]
    fn topic_license_and_backed_up_terms() {
        let make = |json: &str| -> GitHubRepo { serde_json::from_str(json).unwrap() };
        let repos = vec![
            make(
                r#"{"id":1,"name":"a","full_name":"o/a","owner":{"login":"o"},
                    "topics":["cli","backup"],"license":{"name":"MIT License","spdx_id":"MIT"},
                    "pushed_at":"2026-01-01T00:00:00Z"}"#,
            ),
            make(
                r#"{"id":2,"name":"b","full_name":"o/b","owner":{"login":"o"},
                    "topics":[],"license":{"name":"Apache License 2.0","spdx_id":"Apache-2.0"},
                    "pushed_at":"2026-01-01T00:00:00Z"}"#,
            ),
        ];
        let backed: std::collections::HashSet<i64> = [2].into_iter().collect();
        let mut q = RepoQuery {
            search: "topic:backup".to_string(),
            ..Default::default()
        };
        assert_eq!(filter_repos(&repos, &q, 0, None).len(), 1);
        q.search = "license:MIT".to_string();
        assert_eq!(filter_repos(&repos, &q, 0, None).len(), 1);
        q.search = "license:apache".to_string();
        assert_eq!(filter_repos(&repos, &q, 0, None).len(), 1);
        q.search = "is:backed-up".to_string();
        assert_eq!(filter_repos(&repos, &q, 0, Some(&backed)).len(), 1);
        q.search = "is:missing".to_string();
        assert_eq!(filter_repos(&repos, &q, 0, Some(&backed)).len(), 1);
        // Without a coverage set nothing counts as backed up.
        q.search = "is:backed-up".to_string();
        assert!(filter_repos(&repos, &q, 0, None).is_empty());
    }
}
