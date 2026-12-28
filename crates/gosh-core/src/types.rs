//! GitHub API data types.
//!
//! Deserialization is deliberately lenient (`#[serde(default)]` on
//! everything the UI can live without): the original Godot app works
//! with untyped dictionaries and the test fixture returns partial
//! objects, so a missing optional field must never fail a whole
//! account load. Fields the app cannot function without (repo id,
//! names, clone URL) default to empty rather than crashing; behaviour
//! for such degenerate rows matches the Godot app (empty strings).

use serde::{Deserialize, Deserializer, Serialize};

/// Like `#[serde(default)]`, but also accepts an explicit `null`
/// (serde's default handling covers missing fields only, and
/// GitHub/Enterprise payloads do emit nulls for nested objects).
fn null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GitHubUser {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub login: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub avatar_url: String,
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub company: Option<String>,
    #[serde(default)]
    pub blog: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub public_repos: u32,
    #[serde(default)]
    pub total_private_repos: Option<u32>,
    #[serde(default)]
    pub owned_private_repos: Option<u32>,
    #[serde(default)]
    pub followers: u32,
    #[serde(default)]
    pub following: u32,
    #[serde(default)]
    pub disk_usage: Option<u64>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GitHubOwner {
    #[serde(default)]
    pub login: String,
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub avatar_url: String,
    #[serde(default, rename = "type")]
    pub owner_type: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GitHubRepo {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub full_name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub fork: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub clone_url: String,
    #[serde(default)]
    pub ssh_url: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub stargazers_count: u32,
    #[serde(default)]
    pub watchers_count: u32,
    #[serde(default)]
    pub forks_count: u32,
    #[serde(default)]
    pub open_issues_count: u32,
    /// Repository size in KiB, as reported by the GitHub API.
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub default_branch: String,
    #[serde(default)]
    pub visibility: Option<String>,
    #[serde(default)]
    pub pushed_at: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default, deserialize_with = "null_default")]
    pub topics: Vec<String>,
    #[serde(default)]
    pub license: Option<GitHubLicense>,
    #[serde(default, deserialize_with = "null_default")]
    pub owner: GitHubOwner,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitHubLicense {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub spdx_id: Option<String>,
}

impl GitHubRepo {
    /// Short license label: SPDX id when known, else the API name.
    pub fn license_label(&self) -> Option<String> {
        let license = self.license.as_ref()?;
        match license.spdx_id.as_deref() {
            Some(spdx) if !spdx.is_empty() && spdx != "NOASSERTION" => Some(spdx.to_string()),
            _ if !license.name.is_empty() => Some(license.name.clone()),
            _ => None,
        }
    }

    /// Language bucket used by filtering ("Unknown" when the API
    /// reports none), matching the original.
    pub fn language_bucket(&self) -> &str {
        if self.language.as_deref().unwrap_or("").is_empty() {
            "Unknown"
        } else {
            self.language.as_deref().unwrap_or("Unknown")
        }
    }

    /// Human-readable size. The API size is KiB; the Godot app shows
    /// `humanize_size(size * 1024)`. (The iced app printed the KiB
    /// value labelled as MB; that defect is not reproduced.)
    pub fn display_size(&self) -> String {
        crate::format::humanize_size(self.size.saturating_mul(1024))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GitHubOrg {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub login: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub avatar_url: String,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GitHubEventActor {
    #[serde(default)]
    pub login: String,
    #[serde(default)]
    pub avatar_url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GitHubEventRepo {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GitHubEvent {
    #[serde(default)]
    pub id: String,
    #[serde(default, rename = "type")]
    pub event_type: String,
    #[serde(default, deserialize_with = "null_default")]
    pub actor: GitHubEventActor,
    #[serde(default, deserialize_with = "null_default")]
    pub repo: GitHubEventRepo,
    #[serde(default)]
    pub payload: serde_json::Value,
    #[serde(default)]
    pub created_at: String,
}

/// Dashboard totals computed from the loaded repositories.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RepoStats {
    pub repositories: usize,
    pub stars: u64,
    pub forks: u64,
}

pub fn repo_stats(repos: &[GitHubRepo]) -> RepoStats {
    RepoStats {
        repositories: repos.len(),
        stars: repos.iter().map(|r| u64::from(r.stargazers_count)).sum(),
        forks: repos.iter().map(|r| u64::from(r.forks_count)).sum(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn partial_repo_from_fixture_parses() {
        // Shape returned by tests/github_fixture.py (many fields absent).
        let json = r#"{"id": 100, "name": "fixture-0", "full_name": "fixture/repo-0",
            "owner": {"login": "fixture"}, "forks_count": 0, "stargazers_count": 1,
            "size": 1, "language": "GDScript", "private": false, "description": "",
            "updated_at": "2026-01-01", "pushed_at": "2026-01-01"}"#;
        let repo: GitHubRepo = serde_json::from_str(json).unwrap();
        assert_eq!(repo.id, 100);
        assert_eq!(repo.owner.login, "fixture");
        assert_eq!(repo.clone_url, "");
        assert_eq!(repo.language_bucket(), "GDScript");
        assert_eq!(repo.display_size(), "1024 B");
    }

    #[test]
    fn explicit_nulls_do_not_fail_whole_payload() {
        let repo: GitHubRepo = serde_json::from_str(
            r#"{"id":1,"name":"x","owner":null,"topics":null,"license":null}"#,
        )
        .unwrap();
        assert_eq!(repo.owner.login, "");
        assert!(repo.topics.is_empty());
        let event: GitHubEvent = serde_json::from_str(r#"{"actor":null,"repo":null}"#).unwrap();
        assert_eq!(event.actor.login, "");
        assert_eq!(event.repo.name, "");
    }

    #[test]
    fn minimal_user_parses() {
        let user: GitHubUser = serde_json::from_str(r#"{"login":"fixture"}"#).unwrap();
        assert_eq!(user.login, "fixture");
        assert_eq!(user.id, 0);
    }

    #[test]
    fn stats_sum() {
        let repos: Vec<GitHubRepo> = serde_json::from_str(
            r#"[{"stargazers_count":2,"forks_count":3},{"stargazers_count":5}]"#,
        )
        .unwrap();
        assert_eq!(
            repo_stats(&repos),
            RepoStats {
                repositories: 2,
                stars: 7,
                forks: 3
            }
        );
        assert_eq!(repos[0].language_bucket(), "Unknown");
    }
}
