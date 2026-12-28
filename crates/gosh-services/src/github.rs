//! Account loading replicating `desktop/github.gd::account`:
//! `/user` is mandatory; repositories, organizations and events fail
//! soft into `warnings` + `unavailable` so the UI can keep previously
//! loaded data on refresh.

use crate::ServiceResult;
use crate::http::GitHubClient;
use gosh_core::types::{GitHubEvent, GitHubOrg, GitHubRepo, GitHubUser};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountSection {
    Repos,
    Orgs,
    Events,
}

#[derive(Debug, Clone, Default)]
pub struct Account {
    pub user: GitHubUser,
    pub repos: Vec<GitHubRepo>,
    pub orgs: Vec<GitHubOrg>,
    pub events: Vec<GitHubEvent>,
    pub warnings: Vec<String>,
    pub unavailable: Vec<AccountSection>,
}

impl Account {
    /// After a refresh of the *same* account, sections that failed
    /// this time keep their previous data (main.gd `login`).
    pub fn inherit_unavailable_from(&mut self, previous: &Account) {
        if previous.user.login != self.user.login {
            return;
        }
        for section in &self.unavailable {
            match section {
                AccountSection::Repos => self.repos.clone_from(&previous.repos),
                AccountSection::Orgs => self.orgs.clone_from(&previous.orgs),
                AccountSection::Events => self.events.clone_from(&previous.events),
            }
        }
    }
}

fn section_name(section: AccountSection) -> &'static str {
    match section {
        AccountSection::Repos => "Repositories",
        AccountSection::Orgs => "orgs",
        AccountSection::Events => "events",
    }
}

fn parse_array<T: serde::de::DeserializeOwned>(value: &Value) -> Option<Vec<T>> {
    // Deserialize from a reference: cloning each item first would
    // deep-copy every repository object on every page.
    value
        .as_array()?
        .iter()
        .map(|item| T::deserialize(item).ok())
        .collect()
}

/// Loads the whole account. `Err` carries the user-facing text for a
/// failed identity request; section failures are reported inside the
/// returned `Account`. `cancel` is polled between requests (each
/// individual request is bounded by the 30 s HTTP timeout) so a
/// superseded login does not keep paging through a large account
/// on a detached worker thread.
pub fn fetch_account(client: &GitHubClient, cancel: &AtomicBool) -> ServiceResult<Account> {
    let cancelled = || cancel.load(Ordering::Relaxed);
    if cancelled() {
        return Err("Cancelled.".to_string());
    }
    let api = &client.api_root;
    let user_value = client.request_json(&format!("{api}/user"), None)?;
    let has_login = user_value
        .get("login")
        .and_then(Value::as_str)
        .is_some_and(|login| !login.is_empty());
    if !user_value.is_object() || !has_login {
        return Err("GitHub returned an invalid account.".to_string());
    }
    let user: GitHubUser = serde_json::from_value(user_value)
        .map_err(|_| "GitHub returned an invalid account.".to_string())?;

    let mut account = Account {
        user,
        ..Default::default()
    };

    // Repositories: paginate 100 at a time until a short page. Any
    // failure discards the partial list (original behaviour). The
    // page cap (100k repositories) bounds the detached login worker
    // if a server keeps returning full pages forever; the Godot
    // original instead relied on its session-token change guard.
    const MAX_REPO_PAGES: u32 = 1000;
    let mut repos: Vec<GitHubRepo> = Vec::new();
    let mut page = 1u32;
    loop {
        if cancelled() {
            return Err("Cancelled.".to_string());
        }
        if page > MAX_REPO_PAGES {
            account.unavailable.push(AccountSection::Repos);
            account
                .warnings
                .push("Repositories: Too many pages.".to_string());
            break;
        }
        let url = format!(
            "{api}/user/repos?visibility=all&affiliation=owner,collaborator,organization_member&sort=updated&per_page=100&page={page}"
        );
        match client.request_json(&url, None) {
            Ok(value) => match parse_array::<GitHubRepo>(&value) {
                // A page larger than requested cannot come from
                // GitHub (per_page=100); accepting it would let a
                // hostile endpoint multiply memory far beyond the
                // per-response body cap (millions of `{}` items).
                Some(batch) if batch.len() > 100 => {
                    account.unavailable.push(AccountSection::Repos);
                    account
                        .warnings
                        .push("Repositories: Unexpected response.".to_string());
                    break;
                }
                Some(batch) => {
                    let short_page = batch.len() < 100;
                    repos.extend(batch);
                    if short_page {
                        account.repos = repos;
                        break;
                    }
                    page += 1;
                }
                None => {
                    account.unavailable.push(AccountSection::Repos);
                    account
                        .warnings
                        .push("Repositories: Unexpected response.".to_string());
                    break;
                }
            },
            Err(error) => {
                account.unavailable.push(AccountSection::Repos);
                account.warnings.push(format!("Repositories: {error}"));
                break;
            }
        }
    }

    if cancelled() {
        return Err("Cancelled.".to_string());
    }
    // Organizations paginate like repositories (a user can belong
    // to more than 100); capped well past any real membership.
    {
        const MAX_ORG_PAGES: u32 = 20;
        let mut orgs: Vec<GitHubOrg> = Vec::new();
        let mut page = 1u32;
        let orgs_result: Result<(), String> = loop {
            if cancelled() {
                return Err("Cancelled.".to_string());
            }
            if page > MAX_ORG_PAGES {
                break Err("Too many pages.".to_string());
            }
            match client.request_json(&format!("{api}/user/orgs?per_page=100&page={page}"), None) {
                Ok(value) => match parse_array::<GitHubOrg>(&value) {
                    Some(batch) if batch.len() <= 100 => {
                        let short = batch.len() < 100;
                        orgs.extend(batch);
                        if short {
                            break Ok(());
                        }
                        page += 1;
                    }
                    _ => break Err("Unexpected response.".to_string()),
                },
                Err(error) => break Err(error),
            }
        };
        match orgs_result {
            Ok(()) => account.orgs = orgs,
            Err(error) => {
                account.unavailable.push(AccountSection::Orgs);
                account.warnings.push(format!("orgs: {error}"));
            }
        }
    }
    let login_encoded = percent_encode(&account.user.login);
    for (section, path) in [(
        AccountSection::Events,
        format!("/users/{login_encoded}/events?per_page=20"),
    )] {
        let name = section_name(section);
        match client.request_json(&format!("{api}{path}"), None) {
            Ok(value) => {
                let parsed = match section {
                    AccountSection::Orgs => parse_array::<GitHubOrg>(&value).map(|orgs| {
                        account.orgs = orgs;
                    }),
                    AccountSection::Events => parse_array::<GitHubEvent>(&value).map(|events| {
                        account.events = events;
                    }),
                    // Repos are loaded by the paginated loop above;
                    // this loop only visits Orgs/Events.
                    AccountSection::Repos => None,
                };
                if parsed.is_none() {
                    account.unavailable.push(section);
                    account
                        .warnings
                        .push(format!("{name}: Unexpected response."));
                }
            }
            Err(error) => {
                account.unavailable.push(section);
                account.warnings.push(format!("{name}: {error}"));
            }
        }
    }

    Ok(account)
}

/// Percent-encoding for a single URL path segment (the login), like
/// GDScript's `uri_encode`.
fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
