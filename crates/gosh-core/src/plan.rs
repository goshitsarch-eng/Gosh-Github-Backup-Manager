//! Backup planning and validation, replicating `main.gd::_start`
//! and the destination layout in `backup.gd::start`.

use crate::format::is_absolute_path;
use crate::profile::BackupOptions;
use crate::types::GitHubRepo;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const ERR_DESTINATION: &str = "Choose an absolute destination folder.";
pub const ERR_EMPTY_BATCH: &str = "No selected repositories match your backup options.";
pub const ERR_DUPLICATE: &str = "Duplicate destination. Group by owner or select one repository.";
pub const ERR_INVALID_NAME: &str = "Invalid repository name.";

/// Whether a selected repository survives the fork/archived options.
pub fn eligible(repo: &GitHubRepo, options: &BackupOptions) -> bool {
    !(repo.fork && !options.include_forks) && !(repo.archived && !options.include_archived)
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlannedRepo {
    pub repo: GitHubRepo,
    /// Final on-disk destination for this repository.
    pub path: PathBuf,
    /// Set when planning itself already failed this row (duplicate
    /// destination); the engine reports it without touching the disk.
    pub pre_failed: Option<String>,
}

/// Builds the destination plan for a batch. Layout:
/// `<destination>/[<owner>/]<name>` ("Group by owner" controls the
/// middle component). Duplicate destinations (compared
/// case-insensitively, as in the original) fail the later rows.
/// Destination path and planning failure for one repo, updating
/// the duplicate-detection set. Shared by `plan` (which clones the
/// repo into the result) and `backed_up_ids` (which must not).
fn planned_path(
    repo: &GitHubRepo,
    options: &BackupOptions,
    seen: &mut HashSet<String>,
) -> (PathBuf, Option<String>) {
    let mut path = PathBuf::from(&options.destination);
    if options.split_by_owner() {
        path.push(&repo.owner.login);
    }
    path.push(&repo.name);
    let key = path.to_string_lossy().to_lowercase();
    // Hardening (not a parity change for real GitHub data,
    // whose logins/names cannot contain these): never let an
    // API-supplied owner/name escape the destination folder. Only
    // components actually pushed are checked — in flat layout the
    // owner is not part of the path, so an empty/odd owner must
    // not pre-fail an otherwise valid repository.
    let bad =
        |c: &str| c.is_empty() || c.contains('/') || c.contains('\\') || c == ".." || c == ".";
    let unsafe_component = bad(&repo.name) || (options.split_by_owner() && bad(&repo.owner.login));
    let pre_failed = if unsafe_component {
        Some(ERR_INVALID_NAME.to_string())
    } else if seen.insert(key) {
        None
    } else {
        Some(ERR_DUPLICATE.to_string())
    };
    (path, pre_failed)
}

pub fn plan(batch: &[GitHubRepo], options: &BackupOptions) -> Vec<PlannedRepo> {
    let mut seen: HashSet<String> = HashSet::new();
    batch
        .iter()
        .map(|repo| {
            let (path, pre_failed) = planned_path(repo, options, &mut seen);
            PlannedRepo {
                repo: repo.clone(),
                path,
                pre_failed,
            }
        })
        .collect()
}

/// Whether `path` looks like one of our backups: a worktree clone
/// (`.git` present) or a bare mirror (`HEAD` + `objects/`).
pub fn is_backup_dir(path: &Path) -> bool {
    path.is_dir()
        && (path.join(".git").exists()
            || (path.join("HEAD").is_file() && path.join("objects").is_dir()))
}

/// Ids of repositories that already have a backup at the planned
/// destination for `options` (cheap filesystem stats only).
pub fn backed_up_ids(
    repos: &[GitHubRepo],
    options: &BackupOptions,
) -> std::collections::HashSet<i64> {
    // No `plan()` call: that deep-clones every repo just to stat
    // its destination (this runs per destination keystroke).
    let mut seen: HashSet<String> = HashSet::new();
    repos
        .iter()
        .filter_map(|repo| {
            let (path, pre_failed) = planned_path(repo, options, &mut seen);
            (pre_failed.is_none() && is_backup_dir(&path)).then_some(repo.id)
        })
        .collect()
}

/// Start-button validation with the original error texts. `batch_len`
/// is the selection size *after* fork/archived filtering.
pub fn validate_start(options: &BackupOptions, batch_len: usize) -> Result<(), &'static str> {
    if options.destination.is_empty() || !is_absolute_path(&options.destination) {
        return Err(ERR_DESTINATION);
    }
    if batch_len == 0 {
        return Err(ERR_EMPTY_BATCH);
    }
    Ok(())
}

/// `<owner>-backup-<YYYY-MM-DD>.zip`, the archive name both originals
/// use (owner of the first repository in the batch, UTC date). The
/// owner is API-supplied, so keep the result a single safe filename
/// component: anything outside GitHub's login alphabet
/// (`[A-Za-z0-9-]`, plus `.`/`_` seen on some Enterprise installs)
/// becomes `-`. Real GitHub logins are unaffected.
pub fn zip_filename(owner_login: &str, utc_date: &str) -> String {
    let owner: String = owner_login
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let owner = if owner.is_empty() { "backup" } else { &owner };
    format!("{owner}-backup-{utc_date}.zip")
}

/// Overall history status from the run outcome, as in `backup.gd`.
pub fn final_status(
    cancelled: bool,
    completed: usize,
    any_failed: bool,
    archive_failed: bool,
) -> &'static str {
    if cancelled {
        "cancelled"
    } else if completed == 0 {
        "failed"
    } else if any_failed || archive_failed {
        "partial"
    } else {
        "complete"
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::profile::BackupOptions;

    fn repo(name: &str, owner: &str) -> GitHubRepo {
        serde_json::from_str(&format!(
            r#"{{"name":"{name}","full_name":"{owner}/{name}","owner":{{"login":"{owner}"}}}}"#
        ))
        .unwrap()
    }

    fn options() -> BackupOptions {
        BackupOptions {
            destination: "/backups".into(),
            ..BackupOptions::default()
        }
    }

    #[test]
    fn layout_groups_by_owner() {
        let batch = vec![repo("example", "fixture")];
        let planned = plan(&batch, &options());
        assert_eq!(planned[0].path, PathBuf::from("/backups/fixture/example"));
        assert_eq!(planned[0].pre_failed, None);

        let mut flat = options();
        flat.split_by = "none".into();
        let planned = plan(&batch, &flat);
        assert_eq!(planned[0].path, PathBuf::from("/backups/example"));
    }

    #[test]
    fn duplicate_destinations_fail_later_rows() {
        // Same repo name from two owners collides when not grouping.
        let batch = vec![repo("same", "alice"), repo("same", "bob")];
        let mut flat = options();
        flat.split_by = "none".into();
        let planned = plan(&batch, &flat);
        assert_eq!(planned[0].pre_failed, None);
        assert_eq!(planned[1].pre_failed.as_deref(), Some(ERR_DUPLICATE));

        // Case-insensitive like the original.
        let batch = vec![repo("Same", "alice"), repo("SAME", "alice")];
        let planned = plan(&batch, &options());
        assert_eq!(planned[1].pre_failed.as_deref(), Some(ERR_DUPLICATE));
    }

    #[test]
    fn eligibility_policies() {
        let mut r = repo("x", "o");
        let o = options(); // forks in, archived out
        assert!(eligible(&r, &o));
        r.archived = true;
        assert!(!eligible(&r, &o));
        r.archived = false;
        r.fork = true;
        assert!(eligible(&r, &o));
        let mut no_forks = options();
        no_forks.include_forks = false;
        assert!(!eligible(&r, &no_forks));
    }

    #[test]
    fn start_validation_texts() {
        let mut o = options();
        assert_eq!(validate_start(&o, 1), Ok(()));
        assert_eq!(validate_start(&o, 0), Err(ERR_EMPTY_BATCH));
        o.destination = "relative".into();
        assert_eq!(validate_start(&o, 1), Err(ERR_DESTINATION));
        o.destination = "".into();
        assert_eq!(validate_start(&o, 1), Err(ERR_DESTINATION));
        o.destination = "C:\\Backups".into();
        assert_eq!(validate_start(&o, 2), Ok(()));
    }

    #[test]
    fn names_and_statuses() {
        assert_eq!(
            zip_filename("fixture", "2026-01-01"),
            "fixture-backup-2026-01-01.zip"
        );
        // API-supplied owners cannot smuggle path separators (or a
        // leading dot-dot) into the archive filename.
        assert_eq!(
            zip_filename("a/b\\../c", "2026-01-01"),
            "a-b-..-c-backup-2026-01-01.zip"
        );
        assert_eq!(
            zip_filename("", "2026-01-01"),
            "backup-backup-2026-01-01.zip"
        );
        assert_eq!(final_status(true, 3, false, false), "cancelled");
        assert_eq!(final_status(false, 0, true, false), "failed");
        assert_eq!(final_status(false, 2, true, false), "partial");
        assert_eq!(final_status(false, 2, false, true), "partial");
        assert_eq!(final_status(false, 2, false, false), "complete");
    }

    #[test]
    fn unsafe_path_components_are_prefailed() {
        let repo = GitHubRepo {
            name: "../escape".to_string(),
            owner: crate::types::GitHubOwner {
                login: "owner".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        let planned = plan(&[repo], &BackupOptions::default());
        assert_eq!(planned[0].pre_failed.as_deref(), Some(ERR_INVALID_NAME));

        let repo = GitHubRepo {
            name: "fine".to_string(),
            owner: crate::types::GitHubOwner {
                login: "a/b".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        let planned = plan(&[repo], &BackupOptions::default());
        assert_eq!(planned[0].pre_failed.as_deref(), Some(ERR_INVALID_NAME));
    }

    #[test]
    fn flat_layout_does_not_prefail_on_owner() {
        // With split_by=none the owner never enters the path, so an
        // odd owner must not block a valid repository name.
        let repo = GitHubRepo {
            name: "fine".to_string(),
            owner: crate::types::GitHubOwner {
                login: String::new(),
                ..Default::default()
            },
            ..Default::default()
        };
        let flat = BackupOptions {
            split_by: "none".into(),
            ..Default::default()
        };
        let planned = plan(&[repo], &flat);
        assert_eq!(planned[0].pre_failed, None);
    }

    #[test]
    fn backed_up_ids_scans_planned_paths() {
        let root = std::env::temp_dir().join(format!("gosh-coverage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let worktree = root.join("owner").join("alpha");
        std::fs::create_dir_all(worktree.join(".git")).unwrap();
        let bare = root.join("owner").join("beta");
        std::fs::create_dir_all(bare.join("objects")).unwrap();
        std::fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::create_dir_all(root.join("owner").join("gamma")).unwrap();

        let make = |id: i64, name: &str| GitHubRepo {
            id,
            name: name.to_string(),
            owner: crate::types::GitHubOwner {
                login: "owner".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        let repos = vec![make(1, "alpha"), make(2, "beta"), make(3, "gamma")];
        let options = BackupOptions {
            destination: root.to_string_lossy().to_string(),
            ..BackupOptions::default()
        };
        let ids = backed_up_ids(&repos, &options);
        assert!(ids.contains(&1) && ids.contains(&2) && !ids.contains(&3));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn backed_up_ids_excludes_duplicate_destination_even_if_dir_exists() {
        // Pins preserved `plan()` semantics: a later repo whose
        // destination duplicates an earlier repo's is pre-failed,
        // so its id is excluded even though the dir exists on disk.
        let root = std::env::temp_dir().join(format!("gosh-coverage-dup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let shared = root.join("same");
        std::fs::create_dir_all(shared.join(".git")).unwrap();

        let make = |id: i64, owner: &str| GitHubRepo {
            id,
            name: "same".to_string(),
            owner: crate::types::GitHubOwner {
                login: owner.to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        let repos = vec![make(1, "alice"), make(2, "bob")];
        let mut options = BackupOptions {
            destination: root.to_string_lossy().to_string(),
            ..BackupOptions::default()
        };
        options.split_by = "none".into();
        let ids = backed_up_ids(&repos, &options);
        assert!(ids.contains(&1));
        assert!(!ids.contains(&2), "duplicate destination must be excluded");
        let _ = std::fs::remove_dir_all(&root);
    }
}
