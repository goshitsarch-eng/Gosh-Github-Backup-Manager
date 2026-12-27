//! The backup engine, replicating `backup.gd`:
//! bounded-concurrency clone/update with per-repository statuses,
//! optional ZIP afterwards, and one history entry describing the run.
//!
//! Runs synchronously on the caller's thread (spawning its own
//! workers); the app calls it from a worker thread and receives
//! snapshots through `on_change`. Cancellation lets active git
//! operations finish and skips everything still queued.

use crate::git::{git_problem, run_git};
use crate::timeutil::{now_unix_millis, random_hex, utc_now_iso_z, utc_today};
use crate::{ServiceResult, archive};
use gosh_core::plan::{PlannedRepo, final_status, zip_filename};
use gosh_core::profile::{BackupOptions, HistoryEntry};
use std::collections::VecDeque;
use std::fs;
use std::path::Path;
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

#[derive(Debug, Clone, Default)]
pub struct EngineSnapshot {
    pub rows: Vec<BackupRow>,
    pub message: String,
    pub running: bool,
    pub started_millis: i64,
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
}

/// Runs one backup to completion (or cancellation), blocks until
/// done, and returns the history entry for the run. Every status
/// change is reported through `on_change` as a full snapshot; a final
/// snapshot with `running == false` is always sent last.
pub fn run_backup(
    planned: Vec<PlannedRepo>,
    options: BackupOptions,
    token: String,
    cancel: Arc<AtomicBool>,
    mut on_change: impl FnMut(EngineSnapshot) + Send,
) -> HistoryEntry {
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
    }));
    let planned = Arc::new(planned);
    let options_ref = Arc::new(options.clone());
    let token_ref = Arc::new(token);

    let emit = {
        let shared = Arc::clone(&shared);
        move |running: bool, sink: &mut dyn FnMut(EngineSnapshot)| {
            if let Ok(state) = shared.lock() {
                sink(EngineSnapshot {
                    rows: state.rows.clone(),
                    message: state.message.clone(),
                    running,
                    started_millis,
                });
            }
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
        let cancel = Arc::clone(&cancel);
        let tx = tx.clone();
        handles.push(std::thread::spawn(move || {
            worker(shared, planned, options, token, cancel, tx);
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
    // A panicked worker could leave its current row in an active
    // state; never let such a row count as finished or wedge the
    // final status computation.
    {
        let mut state = shared.lock().unwrap_or_else(|p| p.into_inner());
        for row in &mut state.rows {
            if matches!(row.status, RowStatus::Cloning | RowStatus::Updating) {
                row.status = RowStatus::Failed;
                row.error = "Worker stopped unexpectedly.".to_string();
            }
        }
    }
    emit(true, &mut on_change);

    // Optional ZIP over the whole destination.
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
    if options.create_zip
        && done > 0
        && !cancel.load(Ordering::Relaxed)
        && let Some(first) = planned.first()
    {
        let filename = zip_filename(&first.repo.owner.login, &utc_today());
        let root = Path::new(&options.destination).to_path_buf();
        let shared_zip = Arc::clone(&shared);
        let mut report = move |message: String| {
            if let Ok(mut state) = shared_zip.lock() {
                state.message.clone_from(&message);
            }
        };
        // Emit while archiving: run the archive on a side thread.
        let (ztx, zrx) = std::sync::mpsc::channel::<ServiceResult<()>>();
        let options_zip = options.clone();
        let cancel_zip = Arc::clone(&cancel);
        let handle = std::thread::spawn(move || {
            let result = archive::create_archive(
                &root,
                &filename,
                options_zip.zip_compression,
                &options_zip.exclude_patterns,
                &cancel_zip,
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

    let cancelled = cancel.load(Ordering::Relaxed);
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
    }

    let entry = HistoryEntry::new(
        now_unix_millis().to_string(),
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
    cancel: Arc<AtomicBool>,
    notify: std::sync::mpsc::SyncSender<()>,
) {
    let ping = |shared: &Arc<Mutex<Shared>>| {
        let _ = shared;
        let _ = notify.try_send(());
    };
    loop {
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
                let _ = notify.try_send(());
            }
        };
        let problem = backup_one(item, &options, &token, on_updating);
        let status = if problem.is_empty() {
            RowStatus::Complete
        } else {
            RowStatus::Failed
        };
        set_row(&shared, index, status, &problem);
        ping(&shared);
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
    mut on_updating: impl FnMut(),
) -> String {
    let path = &item.path;
    let url = &item.repo.clone_url;
    let mirror = options.is_mirror();

    if let Some(parent) = path.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return "Cannot create destination.".to_string();
    }

    if path.is_dir() {
        let path_str = path.to_string_lossy();
        let origin = run_git(
            &[
                "-C",
                &path_str,
                "config",
                "--local",
                "--get",
                "remote.origin.url",
            ],
            token,
        );
        let bare = run_git(
            &["-C", &path_str, "rev-parse", "--is-bare-repository"],
            token,
        );
        let expected_bare = if mirror { "true" } else { "false" };
        if origin.code != 0 || origin.text.trim() != url || bare.text.trim() != expected_bare {
            return "The existing folder is not a matching clone.".to_string();
        }
        on_updating();
        let args: &[&str] = if mirror {
            &["-C", &path_str, "remote", "update", "--prune"]
        } else {
            &["-C", &path_str, "pull", "--ff-only"]
        };
        return git_problem(&run_git(args, token));
    }

    let stage = format!("{}.partial-{}", path.to_string_lossy(), random_hex(8));
    let mut args: Vec<&str> = vec!["clone"];
    if mirror {
        args.push("--mirror");
    }
    args.extend(["--", url, &stage]);
    let mut problem = git_problem(&run_git(&args, token));
    if problem.is_empty() && fs::rename(&stage, path).is_err() {
        problem = "Cannot move completed clone into place.".to_string();
    }
    if !problem.is_empty() && Path::new(&stage).is_dir() {
        let _ = fs::remove_dir_all(&stage);
    }
    problem
}
