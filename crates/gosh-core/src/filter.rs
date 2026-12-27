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

pub fn filter_repos<'a>(repos: &'a [GitHubRepo], query: &RepoQuery) -> Vec<&'a GitHubRepo> {
    let search = query.search.to_lowercase();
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
            if !search.is_empty() {
                // Godot searches `full_name + " " + description`.
                // A null description contributes "" here (GDScript's
                // str(null) == "null" quirk is not reproduced; see
                // data-compatibility.md).
                let haystack = format!(
                    "{} {}",
                    repo.full_name,
                    repo.description.as_deref().unwrap_or("")
                )
                .to_lowercase();
                if !haystack.contains(&search) {
                    return false;
                }
            }
            true
        })
        .collect();

    out.sort_by(|a, b| {
        let ord = match query.sort {
            // ISO 8601 strings sort lexicographically in chronological
            // order, exactly as both originals compare them.
            SortKey::Updated => a.updated_at.cmp(&b.updated_at),
            SortKey::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortKey::Stars => a.stargazers_count.cmp(&b.stargazers_count),
            SortKey::Size => a.size.cmp(&b.size),
        };
        if query.descending { ord.reverse() } else { ord }
    });
    out
}

/// Distinct owner logins, sorted (the UI prepends "All").
pub fn owners(repos: &[GitHubRepo]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for repo in repos {
        if !out.contains(&repo.owner.login) {
            out.push(repo.owner.login.clone());
        }
    }
    out.sort();
    out
}

/// Distinct language buckets, sorted (the UI prepends "All").
pub fn languages(repos: &[GitHubRepo]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for repo in repos {
        let bucket = repo.language_bucket().to_string();
        if !out.contains(&bucket) {
            out.push(bucket);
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
        .is_some_and(|pushed| pushed >= now_unix - window_secs)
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
        assert_eq!(filter_repos(&repos, &q).len(), 1);

        q.visibility = VisibilityFilter::Public;
        assert!(
            filter_repos(&repos, &q).is_empty(),
            "private hidden by public filter"
        );

        q = RepoQuery::default();
        q.language = "Python".into();
        assert!(filter_repos(&repos, &q).is_empty(), "language filtering");

        q = RepoQuery::default();
        q.owner = "another-owner".into();
        assert!(filter_repos(&repos, &q).is_empty(), "owner filtering");

        q = RepoQuery::default();
        q.search = "FIXTURE/EXAMPLE".into();
        assert_eq!(filter_repos(&repos, &q).len(), 1, "case-insensitive search");

        q.search = "FIXTURE".into(); // also matches the description
        assert_eq!(filter_repos(&repos, &q).len(), 1);
        q.search = "unrelated".into();
        assert!(filter_repos(&repos, &q).is_empty());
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
            filter_repos(&repos, q)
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
}
