//! The backup engine, replicating `backup.gd`:
//! bounded-concurrency clone/update with per-repository statuses,
//! optional ZIP afterwards, and one history entry describing the run.
//!
//! Runs synchronously on the caller's thread (spawning its own
//! workers); the app calls it from a worker thread and receives
//! snapshots through `on_change`. Cancellation kills any active
//! git child and skips everything still queued.

use crate::ServiceResult;
use crate::archive::{self, ZipStep};
use crate::git::{git_problem, run_git, run_git_cancellable, run_git_cancellable_for_url};
use crate::timeutil::{now_unix_millis, random_hex, utc_now_iso_z, utc_today};
use gosh_core::plan::{PlannedRepo, final_status, zip_filename};
use gosh_core::profile::{BackupOptions, HistoryEntry};
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowStatus {
    Queued,
    Cloning,
    Updating,
    Complete,
    Failed,
    Cancelled,
}

impl RowStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Cloning => "Cloning",
            Self::Updating => "Updating",
            Self::Complete => "Complete",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }

    pub fn is_finished(self) -> bool {
        matches!(self, Self::Complete | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRow {
    pub repo_id: i64,
    pub full_name: String,
    pub status: RowStatus,
    pub error: String,
}

/// Shared run controls for a backup (or verify) run. Cancellation
/// kills the active git child (so a hung clone cannot wedge the
/// run) and skips queued work; pausing holds workers between
/// repositories (an active clone/update still finishes its repo), and
/// in the middle of the ZIP.
#[derive(Debug, Clone, Default)]
pub struct BackupControl {
    pub cancel: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Default)]
pub struct EngineSnapshot {
    pub rows: Vec<BackupRow>,
    pub message: String,
    pub running: bool,
    pub started_millis: i64,
    /// Only while the ZIP is written, after the last repository.
    pub zip: Option<ZipProgress>,
    /// The repositories are saved, and there is no ZIP of them. The message
    /// says why.
    pub zip_failed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZipProgress {
    pub step: ZipStep,
    /// When this step began.
    pub since_millis: i64,
}

impl ZipProgress {
    fn start() -> Self {
        Self {
            step: ZipStep::Counting { files: 0 },
            since_millis: now_unix_millis(),
        }
    }

    fn advance(&mut self, step: ZipStep) {
        if std::mem::discriminant(&step) != std::mem::discriminant(&self.step) {
            self.since_millis = now_unix_millis();
        }
        self.step = step;
    }
}

impl EngineSnapshot {
    pub fn finished_count(&self) -> usize {
        self.rows.iter().filter(|r| r.status.is_finished()).count()
    }
}

struct Shared {
    rows: Vec<BackupRow>,
    message: String,
    queue: VecDeque<usize>,
    /// Rows whose folder is a copy of their repository, also when the
    /// update failed. A folder that was there before and is something
    /// else is not in here.
    copies: HashSet<usize>,
    zip: Option<ZipProgress>,
    zip_failed: bool,
}

/// Runs one backup to completion (or cancellation), blocks until
/// done, and returns the history entry for the run. Every status
/// change is reported through `on_change` as a full snapshot; a final
/// snapshot with `running == false` is always sent last.
pub fn run_backup(
    planned: Vec<PlannedRepo>,
    options: BackupOptions,
    token: String,
    control: BackupControl,
    mut on_change: impl FnMut(EngineSnapshot) + Send,
) -> HistoryEntry {
    let cancel = Arc::clone(&control.cancel);
    let started = Instant::now();
    let started_millis = now_unix_millis();

    let mut rows: Vec<BackupRow> = Vec::with_capacity(planned.len());
    let mut queue: VecDeque<usize> = VecDeque::new();
    for (index, item) in planned.iter().enumerate() {
        let (status, error) = match &item.pre_failed {
            Some(error) => (RowStatus::Failed, error.clone()),
            None => {
                queue.push_back(index);
                (RowStatus::Queued, String::new())
            }
        };
        rows.push(BackupRow {
            repo_id: item.repo.id,
            full_name: item.repo.full_name.clone(),
            status,
            error,
        });
    }

    let shared = Arc::new(Mutex::new(Shared {
        rows,
        message: String::new(),
        queue,
        copies: HashSet::new(),
        zip: None,
        zip_failed: false,
    }));
    let planned = Arc::new(planned);
    let options_ref = Arc::new(options.clone());
    let token_ref = Arc::new(token);

    let emit = {
        let shared = Arc::clone(&shared);
        move |running: bool, sink: &mut dyn FnMut(EngineSnapshot)| {
            // Build the snapshot under the lock, then release it
            // before calling the sink: a slow consumer must not
            // stall workers trying to update row state.
            let snapshot = {
                let Ok(state) = shared.lock() else { return };
                EngineSnapshot {
                    rows: state.rows.clone(),
                    message: state.message.clone(),
                    running,
                    started_millis,
                    zip: state.zip,
                    zip_failed: state.zip_failed,
                }
            };
            sink(snapshot);
        }
    };
    emit(true, &mut on_change);

    // Re-emit snapshots from workers through a channel so `on_change`
    // (not Sync) is only ever called from this thread.
    let (tx, rx) = std::sync::mpsc::sync_channel::<()>(64);
    let workers = usize::from(options.max_concurrent.clamp(1, 8));
    let mut handles = Vec::new();
    for _ in 0..workers {
        let shared = Arc::clone(&shared);
        let planned = Arc::clone(&planned);
        let options = Arc::clone(&options_ref);
        let token = Arc::clone(&token_ref);
        let control = control.clone();
        let tx = tx.clone();
        handles.push(std::thread::spawn(move || {
            worker(shared, planned, options, token, control, tx);
        }));
    }
    drop(tx);

    // Forward worker notifications; also wake twice a second so
    // elapsed-time displays stay fresh even between status changes.
    let mut workers_done = false;
    while !workers_done {
        match rx.recv_timeout(std::time::Duration::from_millis(500)) {
            Ok(()) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => workers_done = true,
        }
        emit(true, &mut on_change);
        if handles.iter().all(|h| h.is_finished()) {
            workers_done = true;
        }
    }
    for handle in handles {
        let _ = handle.join();
    }
    // A panicked worker could leave rows in an active (or still
    // queued) state; never let such a row count as finished or
    // wedge the final status computation.
    {
        let mut state = shared.lock().unwrap_or_else(|p| p.into_inner());
        let was_cancelled = cancel.load(Ordering::Relaxed);
        for row in &mut state.rows {
            if matches!(
                row.status,
                RowStatus::Cloning | RowStatus::Updating | RowStatus::Queued
            ) {
                if was_cancelled {
                    row.status = RowStatus::Cancelled;
                } else {
                    row.status = RowStatus::Failed;
                    row.error = "Worker stopped unexpectedly.".to_string();
                }
            }
        }
    }
    emit(true, &mut on_change);

    // Optional ZIP of the repositories of this backup.
    let (done, failed_names) = {
        let state = shared.lock().unwrap_or_else(|p| p.into_inner());
        let done = state
            .rows
            .iter()
            .filter(|r| r.status == RowStatus::Complete)
            .count();
        let failed: Vec<String> = state
            .rows
            .iter()
            .filter(|r| r.status == RowStatus::Failed)
            .map(|r| r.full_name.clone())
            .collect();
        (done, failed)
    };

    let mut archive_error = String::new();
    // From here on, people cancel the ZIP. The repositories are saved, so
    // that is no cancelled backup.
    let cancelled = cancel.load(Ordering::Relaxed);
    if options.create_zip
        && done > 0
        && !cancelled
        && let Some(first) = planned.first()
    {
        let filename = zip_filename(&first.repo.owner.login, &utc_today());
        let root = Path::new(&options.destination).to_path_buf();
        let folders: Vec<PathBuf> = {
            let mut state = shared.lock().unwrap_or_else(|p| p.into_inner());
            state.zip = Some(ZipProgress::start());
            let copies = planned
                .iter()
                .enumerate()
                .filter(|(index, _)| state.copies.contains(index));
            copies
                .filter_map(|(_, item)| item.path.strip_prefix(&root).ok())
                .map(Path::to_path_buf)
                .collect()
        };
        emit(true, &mut on_change);
        let shared_zip = Arc::clone(&shared);
        let mut report = move |step: ZipStep| {
            if let Ok(mut state) = shared_zip.lock()
                && let Some(zip) = &mut state.zip
            {
                zip.advance(step);
            }
        };
        // Emit while archiving: run the archive on a side thread.
        let (ztx, zrx) = std::sync::mpsc::channel::<ServiceResult<()>>();
        let options_zip = options.clone();
        let control_zip = control.clone();
        let handle = std::thread::spawn(move || {
            let result = archive::create_archive(
                &root,
                &filename,
                &folders,
                options_zip.zip_compression,
                &options_zip.exclude_patterns,
                &control_zip,
                &mut report,
            );
            let _ = ztx.send(result);
        });
        loop {
            match zrx.recv_timeout(std::time::Duration::from_millis(120)) {
                Ok(result) => {
                    if let Err(error) = result {
                        archive_error = error;
                    }
                    break;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    emit(true, &mut on_change);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    archive_error = archive::ERR_WRITE.to_string();
                    break;
                }
            }
        }
        let _ = handle.join();
    }

    let status = final_status(
        cancelled,
        done,
        !failed_names.is_empty(),
        !archive_error.is_empty(),
    );
    let message = if archive_error.is_empty() {
        format!("Backup {status}")
    } else {
        archive_error.clone()
    };
    if let Ok(mut state) = shared.lock() {
        state.message = message;
        state.zip = None;
        state.zip_failed = !archive_error.is_empty();
    }

    let entry = HistoryEntry::new(
        // Millisecond ids collide for two runs finishing in the
        // same millisecond (or across a clock step back); the
        // random suffix keeps history ids unique.
        format!("{}-{}", now_unix_millis(), random_hex(4)),
        utc_now_iso_z(),
        planned.len() as i64,
        0,
        started.elapsed().as_millis() as i64,
        options.destination.clone(),
        status,
        failed_names,
        &options.to_stored(),
    );
    emit(false, &mut on_change);
    entry
}

fn worker(
    shared: Arc<Mutex<Shared>>,
    planned: Arc<Vec<PlannedRepo>>,
    options: Arc<BackupOptions>,
    token: Arc<String>,
    control: BackupControl,
    notify: std::sync::mpsc::SyncSender<()>,
) {
    let cancel = &control.cancel;
    let ping = |shared: &Arc<Mutex<Shared>>| {
        let _ = shared;
        let _ = notify.try_send(());
    };
    loop {
        // Pause between repositories (never mid-clone).
        while control.paused.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let index = {
            let Ok(mut state) = shared.lock() else { return };
            match state.queue.pop_front() {
                Some(index) => index,
                None => return,
            }
        };
        if cancel.load(Ordering::Relaxed) {
            set_row(&shared, index, RowStatus::Cancelled, "");
            ping(&shared);
            continue;
        }
        set_row(&shared, index, RowStatus::Cloning, "");
        ping(&shared);

        let item = &planned[index];
        let on_updating = {
            let shared = Arc::clone(&shared);
            let notify = notify.clone();
            move || {
                set_row(&shared, index, RowStatus::Updating, "");
                add_copy(&shared, index);
                let _ = notify.try_send(());
            }
        };
        let problem = backup_one(item, &options, &token, cancel, on_updating);
        // A clone killed by cancellation is not a failure of the
        // repository; record it as cancelled so history's failed
        // list (and Retry-failed) only blames real failures.
        let status = if problem.is_empty() {
            RowStatus::Complete
        } else if cancel.load(Ordering::Relaxed) {
            RowStatus::Cancelled
        } else {
            RowStatus::Failed
        };
        if status == RowStatus::Complete {
            add_copy(&shared, index);
        }
        set_row(&shared, index, status, &problem);
        ping(&shared);
    }
}

fn add_copy(shared: &Arc<Mutex<Shared>>, index: usize) {
    if let Ok(mut state) = shared.lock() {
        state.copies.insert(index);
    }
}

fn set_row(shared: &Arc<Mutex<Shared>>, index: usize, status: RowStatus, error: &str) {
    if let Ok(mut state) = shared.lock()
        && let Some(row) = state.rows.get_mut(index)
    {
        row.status = status;
        if !error.is_empty() || status != RowStatus::Updating {
            row.error = error.to_string();
        }
    }
}

/// Clones or updates one repository; returns "" on success or the
/// user-facing problem text (`backup.gd::_run_repo`).
fn backup_one(
    item: &PlannedRepo,
    options: &BackupOptions,
    token: &str,
    cancel: &AtomicBool,
    mut on_updating: impl FnMut(),
) -> String {
    let path = &item.path;
    let url = &item.repo.clone_url;
    if !clone_url_allowed(url) {
        return "Repository clone URL is not allowed.".to_string();
    }
    let mirror = options.is_mirror();

    if let Some(parent) = path.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return "Cannot create destination.".to_string();
    }

    if path.is_dir() {
        let path_str = path.to_string_lossy();
        // Local probes never need the token in their environment.
        let origin = run_git(
            &[
                "-C",
                &path_str,
                "config",
                "--local",
                "--get",
                "remote.origin.url",
            ],
            "",
        );
        let bare = run_git(&["-C", &path_str, "rev-parse", "--is-bare-repository"], "");
        let expected_bare = if mirror { "true" } else { "false" };
        if origin.code != 0
            || normalize_remote(&origin.text) != normalize_remote(url)
            || bare.text.trim() != expected_bare
        {
            return "The existing folder is not a matching clone.".to_string();
        }
        on_updating();
        let args: &[&str] = if mirror {
            &["-C", &path_str, "remote", "update", "--prune"]
        } else {
            &["-C", &path_str, "pull", "--ff-only"]
        };
        let update = run_git_cancellable_for_url(args, token, url, Some(cancel));
        if update.code != 0 && !mirror && is_empty_on_both_sides(&path_str, token, url, cancel) {
            return String::new();
        }
        return git_problem(&update);
    }

    let stage = format!("{}.partial-{}", path.to_string_lossy(), random_hex(8));
    let mut args: Vec<&str> = vec!["clone"];
    if mirror {
        args.push("--mirror");
    }
    args.extend(["--", url, &stage]);
    let mut problem = git_problem(&run_git_cancellable_for_url(
        &args,
        token,
        url,
        Some(cancel),
    ));
    if problem.is_empty() && fs::rename(&stage, path).is_err() {
        problem = "Cannot move completed clone into place.".to_string();
    }
    if !problem.is_empty() && Path::new(&stage).is_dir() {
        let _ = fs::remove_dir_all(&stage);
    }
    problem
}

/// Whether a repository has no commit yet, neither here nor on GitHub. Git
/// calls it an error to pull from one, and there is nothing to save. When
/// only the one on GitHub is empty, its commits were lost, and that is a
/// failure that people have to hear about.
fn is_empty_on_both_sides(path: &str, token: &str, url: &str, cancel: &AtomicBool) -> bool {
    /// What `ls-remote --exit-code` answers when it could look and there was
    /// nothing. No access and no connection are 128.
    const NOTHING_THERE: i32 = 2;
    let here = run_git(
        &["-C", path, "rev-parse", "--verify", "--quiet", "HEAD"],
        "",
    );
    if here.code == 0 || cancel.load(Ordering::Relaxed) {
        return false;
    }
    let args = ["-C", path, "ls-remote", "--exit-code", "origin"];
    run_git_cancellable_for_url(&args, token, url, Some(cancel)).code == NOTHING_THERE
}

// ---------------------------------------------------------------------
// Verify + restore (post-migration additions)
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyStatus {
    Ok,
    Missing,
    NotARepo,
    WrongRemote,
    Corrupt,
    Cancelled,
}

impl VerifyStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Missing => "Missing",
            Self::NotARepo => "Not a repository",
            Self::WrongRemote => "Wrong remote",
            Self::Corrupt => "Corrupt",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyRow {
    pub repo_id: i64,
    pub full_name: String,
    pub status: VerifyStatus,
    pub detail: String,
}

/// Clone sources the app will fetch from: `https://` remotes and
/// plain local filesystem paths (fixture/test origins). Everything
/// with another scheme — `ext::`, `ssh://`, `git://`, `http://`,
/// scp-like `git@host:` — is rejected before git ever sees it.
fn clone_url_allowed(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    if url.is_empty() || url.starts_with('-') || url.contains("://") || url.contains("::") {
        return false;
    }
    // Reject scp-like and drive-relative forms; allow plain paths.
    let is_path = url.starts_with(['/', '.', '~'])
        || (url.len() > 2
            && url.as_bytes()[1] == b':'
            && matches!(url.as_bytes()[2], b'/' | b'\\'));
    is_path && !url.contains('@')
}

fn normalize_remote(url: &str) -> String {
    // Compare like with like: no userinfo, scheme/host case-folded
    // (hosts are case-insensitive; paths are not, so they stay
    // exact), no trailing slash or `.git` suffix.
    let trimmed = redact_remote(url.trim());
    let trimmed = trimmed.trim_end_matches('/');
    let trimmed = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    match trimmed.split_once("://") {
        Some((scheme, rest)) => match rest.split_once('/') {
            Some((host, path)) => {
                format!(
                    "{}://{}/{path}",
                    scheme.to_ascii_lowercase(),
                    host.to_ascii_lowercase()
                )
            }
            None => format!(
                "{}://{}",
                scheme.to_ascii_lowercase(),
                rest.to_ascii_lowercase()
            ),
        },
        None => trimmed.to_string(),
    }
}

/// A remote URL safe to show in the UI: any `user:pass@` userinfo a
/// user may have planted in their clone config is stripped first.
fn redact_remote(url: &str) -> String {
    let url = url.trim();
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    match rest.split_once('@') {
        Some((_, host_and_path)) => format!("{scheme}://{host_and_path}"),
        None => url.to_string(),
    }
}

/// The longest time that people wait to see how far a slow check is.
const VERIFY_REPORT_EVERY: std::time::Duration = std::time::Duration::from_millis(500);

/// Checks every planned backup on disk: presence, "is a git
/// repository", origin remote identity, and `git fsck`
/// connectivity. Sequential by design (fsck is disk-heavy).
/// `on_progress` receives the growing result list in batches of
/// 64 repos, or after `VERIFY_REPORT_EVERY` when `git fsck` is slow
/// (plus a final emit if rows changed since the last one): a
/// per-repo clone is O(n^2) traffic for fast batches.
pub fn verify_backups(
    planned: &[PlannedRepo],
    control: &BackupControl,
    mut on_progress: impl FnMut(Vec<VerifyRow>) + Send,
) -> Vec<VerifyRow> {
    let mut rows: Vec<VerifyRow> = Vec::with_capacity(planned.len());
    let mut since_emit = 0usize;
    let mut last_emit = Instant::now();
    for item in planned {
        if control.cancel.load(Ordering::Relaxed) {
            break;
        }
        let row = verify_one(item, &control.cancel);
        rows.push(row);
        since_emit += 1;
        if since_emit >= 64 || last_emit.elapsed() >= VERIFY_REPORT_EVERY {
            on_progress(rows.clone());
            since_emit = 0;
            last_emit = Instant::now();
        }
    }
    if since_emit > 0 {
        on_progress(rows.clone());
    }
    rows
}

fn verify_one(item: &PlannedRepo, cancel: &AtomicBool) -> VerifyRow {
    let base = |status: VerifyStatus, detail: String| VerifyRow {
        repo_id: item.repo.id,
        full_name: item.repo.full_name.clone(),
        status,
        detail,
    };
    if let Some(error) = &item.pre_failed {
        return base(VerifyStatus::Missing, error.clone());
    }
    let path = &item.path;
    if !path.is_dir() {
        return base(
            VerifyStatus::Missing,
            format!("No backup at {}", path.display()),
        );
    }
    if !gosh_core::plan::is_backup_dir(path) {
        return base(
            VerifyStatus::NotARepo,
            format!("{} is not a git backup", path.display()),
        );
    }
    let path_arg = path.to_string_lossy().into_owned();
    let probe = run_git(&["-C", &path_arg, "rev-parse", "--git-dir"], "");
    if probe.code != 0 {
        return base(VerifyStatus::NotARepo, git_problem(&probe));
    }
    if !item.repo.clone_url.is_empty() {
        // The address as it is stored, as in the update of a backup.
        // `git remote get-url` applies `url.*.insteadOf` of the person,
        // and a good backup would have the wrong remote.
        let stored = ["config", "--local", "--get", "remote.origin.url"];
        let remote = run_git(&[&["-C", path_arg.as_str()][..], &stored[..]].concat(), "");
        if remote.code != 0 {
            return base(VerifyStatus::WrongRemote, "No origin remote.".to_string());
        }
        if normalize_remote(&remote.text) != normalize_remote(&item.repo.clone_url) {
            return base(
                VerifyStatus::WrongRemote,
                format!("Origin is {}", redact_remote(&remote.text)),
            );
        }
    }
    let fsck = run_git_cancellable(
        &[
            "-C",
            &path_arg,
            "fsck",
            "--connectivity-only",
            "--no-progress",
        ],
        "",
        Some(cancel),
    );
    if fsck.code != 0 {
        // A cancelled fsck exits non-zero; that says nothing about
        // the repository's health.
        if cancel.load(Ordering::Relaxed) {
            return base(VerifyStatus::Cancelled, "Verification stopped.".to_string());
        }
        return base(VerifyStatus::Corrupt, git_problem(&fsck));
    }
    base(VerifyStatus::Ok, path.display().to_string())
}

/// Clones a local backup into `target_dir` (the exact new folder,
/// which must not exist yet) so it can be worked on or pushed.
/// The clone happens in a sibling staging folder that is renamed
/// into place on success, so a failed restore can never delete a
/// directory this function did not create. When `clone_url` is an
/// allowed remote, the restored clone's `origin` is pointed at it
/// (otherwise origin is removed): a later `git push` must never
/// silently write back into the pristine backup.
pub fn restore_backup(
    local_path: &Path,
    target_dir: &Path,
    clone_url: Option<&str>,
) -> ServiceResult<std::path::PathBuf> {
    // The final component comes from an API-supplied repository
    // name; refuse anything that could escape the chosen folder
    // (the same guard `plan` applies to backup paths).
    let name_ok = target_dir
        .file_name()
        .map(|name| name.to_string_lossy())
        .is_some_and(|name| {
            !name.is_empty()
                && !name.contains('/')
                && !name.contains('\\')
                && name != ".."
                && name != "."
        });
    if !name_ok {
        return Err("Repository name is not a safe folder name.".to_string());
    }
    if !gosh_core::plan::is_backup_dir(local_path) {
        return Err(format!("{} is not a git backup.", local_path.display()));
    }
    if target_dir.exists() {
        return Err(format!(
            "Destination already exists: {}",
            target_dir.display()
        ));
    }
    if let Some(parent) = target_dir.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return Err("Cannot create destination.".to_string());
    }
    let stage = format!("{}.partial-{}", target_dir.to_string_lossy(), random_hex(8));
    let local_arg = local_path.to_string_lossy().into_owned();
    let output = run_git(&["clone", "--quiet", "--", &local_arg, &stage], "");
    if output.code != 0 {
        let _ = fs::remove_dir_all(&stage);
        return Err(format!("Restore failed: {}", git_problem(&output)));
    }
    // Point origin at the real remote (or drop it) before the
    // rename, while the folder is still ours alone.
    let remote_ok = match clone_url.filter(|url| clone_url_allowed(url)) {
        Some(url) => run_git(&["-C", &stage, "remote", "set-url", "origin", url], "").code == 0,
        None => run_git(&["-C", &stage, "remote", "remove", "origin"], "").code == 0,
    };
    if !remote_ok {
        // Never hand back a clone whose origin still points at the
        // backup; removing the remote is the safe fallback.
        let _ = run_git(&["-C", &stage, "remote", "remove", "origin"], "");
    }
    if fs::rename(&stage, target_dir).is_err() {
        let _ = fs::remove_dir_all(&stage);
        return Err("Cannot move restored clone into place.".to_string());
    }
    Ok(target_dir.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::{clone_url_allowed, normalize_remote, redact_remote};

    #[test]
    fn remote_userinfo_is_redacted_for_display() {
        assert_eq!(
            redact_remote("https://user:s3cret@github.com/fixture/repo.git\n"),
            "https://github.com/fixture/repo.git"
        );
        assert_eq!(
            redact_remote("https://github.com/fixture/repo.git"),
            "https://github.com/fixture/repo.git"
        );
        assert_eq!(redact_remote("/tmp/origins/demo"), "/tmp/origins/demo");
    }

    #[test]
    fn clone_url_allowlist() {
        assert!(clone_url_allowed("https://github.com/fixture/repo.git"));
        assert!(clone_url_allowed("/tmp/origins/demo-repo-0"));
        assert!(clone_url_allowed("./relative/origin"));
        assert!(!clone_url_allowed("ext::sh -c id"));
        assert!(!clone_url_allowed("ssh://git@github.com/fixture/repo"));
        assert!(!clone_url_allowed("git@github.com:fixture/repo.git"));
        assert!(!clone_url_allowed("http://github.com/fixture/repo.git"));
        assert!(!clone_url_allowed("--upload-pack=touch /tmp/pwn"));
        assert!(!clone_url_allowed(""));
    }

    #[test]
    fn normalize_remote_unifies_update_and_verify() {
        assert_eq!(
            normalize_remote("https://github.com/a/b.git\n"),
            normalize_remote("https://github.com/a/b")
        );
        // Host case and planted userinfo do not change identity;
        // path case still distinguishes repositories.
        assert_eq!(
            normalize_remote("HTTPS://GitHub.COM/a/b"),
            normalize_remote("https://github.com/a/b")
        );
        assert_eq!(
            normalize_remote("https://user:pw@github.com/a/b.git"),
            normalize_remote("https://github.com/a/b")
        );
        assert_ne!(
            normalize_remote("https://github.com/a/B"),
            normalize_remote("https://github.com/a/b")
        );
        // Local paths stay byte-exact.
        assert_ne!(
            normalize_remote("/tmp/Origin"),
            normalize_remote("/tmp/origin")
        );
    }
}
