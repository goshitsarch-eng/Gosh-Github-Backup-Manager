//! Backups, checks, restores, the schedule and the history.

use super::{Level, Model, ModelEvent, Note, guarded};
use gosh_core::plan::{eligible, plan, validate_start};
use gosh_core::profile::{BackupOptions, BackupPreset, HistoryEntry, history_csv};
use gosh_core::types::GitHubRepo;
use gosh_services::backup::{
    BackupControl, BackupRow, EngineSnapshot, RowStatus, VerifyRow, VerifyStatus, ZipProgress,
    restore_backup, run_backup, verify_backups,
};
use gosh_services::timeutil::{now_unix, now_unix_millis, utc_now_iso_z};
use goshui::kit::{AppContext as _, Context};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// How long people type before the disk is looked at.
const TYPING: Duration = Duration::from_millis(250);
/// How often a schedule is looked at. A fixed wait and not one until
/// the next backup is due: a computer that slept, or whose clock was
/// changed, would miss it.
const SCHEDULE_CHECK: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Idle,
    BackingUp,
    Verifying,
}

/// What the window does when people close it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAnswer {
    Now,
    /// A backup runs: people decide.
    Ask,
    /// Something ends first, and the application quits then.
    Later,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schedule {
    Daily,
    Weekly,
    Monthly,
}

impl Schedule {
    pub const ALL: [Self; 3] = [Self::Daily, Self::Weekly, Self::Monthly];

    pub fn label(self) -> &'static str {
        match self {
            Self::Daily => "Daily",
            Self::Weekly => "Weekly",
            Self::Monthly => "Monthly",
        }
    }

    /// The word in the profile.
    pub fn key(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }

    /// Unknown words mean weekly, as for the schedule itself.
    pub fn of(key: &str) -> Self {
        let known = Self::ALL.into_iter().find(|schedule| schedule.key() == key);
        known.unwrap_or(Self::Weekly)
    }
}

/// What a backup with the current selection and options would do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanSummary {
    pub selected: usize,
    /// Left out by "Include forks" and "Include archived".
    pub left_out: usize,
    pub new: usize,
    pub updates: usize,
    pub blocked: usize,
    pub bytes: u64,
    pub free: Option<u64>,
    /// Why the backup cannot start.
    pub problem: Option<&'static str>,
}

impl PlanSummary {
    pub fn total(&self) -> usize {
        self.new + self.updates + self.blocked
    }

    /// Sizes from GitHub are rough, so this is a warning and no reason
    /// to refuse.
    pub fn is_tight(&self) -> bool {
        self.new > 0 && self.free.is_some_and(|free| free < self.bytes)
    }
}

fn summarize(
    repos: &[GitHubRepo],
    selected: &HashSet<i64>,
    options: &BackupOptions,
) -> PlanSummary {
    let chosen: Vec<&GitHubRepo> = repos.iter().filter(|r| selected.contains(&r.id)).collect();
    let batch: Vec<GitHubRepo> = chosen
        .iter()
        .filter(|repo| eligible(repo, options))
        .map(|repo| (*repo).clone())
        .collect();
    let mut summary = PlanSummary {
        selected: chosen.len(),
        left_out: chosen.len() - batch.len(),
        problem: validate_start(options, batch.len()).err(),
        ..PlanSummary::default()
    };
    for item in plan(&batch, options) {
        if item.pre_failed.is_some() {
            summary.blocked += 1;
        } else if summary.problem.is_none() && item.path.exists() {
            summary.updates += 1;
        } else {
            summary.new += 1;
            // GitHub counts in KiB.
            summary.bytes = summary
                .bytes
                .saturating_add(item.repo.size.saturating_mul(1024));
        }
    }
    if summary.problem != Some(gosh_core::plan::ERR_DESTINATION) {
        summary.free = gosh_services::disk::free_space(options.destination.as_ref());
    }
    summary
}

fn repositories(count: usize) -> String {
    match count {
        1 => "1 repository".to_string(),
        count => format!("{count} repositories"),
    }
}

impl Model {
    // -----------------------------------------------------------------
    // Options
    // -----------------------------------------------------------------

    pub fn change_options(
        &mut self,
        change: impl FnOnce(&mut BackupOptions),
        cx: &mut Context<Self>,
    ) {
        let before = self.options.clone();
        change(&mut self.options);
        if self.options == before {
            return;
        }
        let place = |options: &BackupOptions| {
            (
                options.destination.clone(),
                options.split_by.clone(),
                options.clone_type.clone(),
            )
        };
        if place(&self.options) != place(&before) {
            self.scan_coverage_after(TYPING, cx);
        }
        self.replan_after(TYPING, cx);
        cx.notify();
    }

    /// The folder of this backup. The first one that people choose is
    /// also the default, or they would have to choose it at every start.
    pub fn choose_destination(&mut self, folder: String, cx: &mut Context<Self>) {
        self.change_options(|options| options.destination.clone_from(&folder), cx);
        cx.emit(ModelEvent::OptionsReplaced);
        if self.settings().default_backup_location.is_empty() {
            self.change_settings(|s| s.default_backup_location.clone_from(&folder), cx);
            let note = Note::new(
                Level::Info,
                "folder",
                "This is your default backup folder now",
            )
            .text(folder);
            self.note(note, cx);
        }
    }

    /// The folder for the next start and for the schedule. The backup
    /// that people prepare follows it, unless it has a folder of its own.
    pub fn set_default_folder(&mut self, folder: String, cx: &mut Context<Self>) {
        let follows = self.options.destination.is_empty()
            || self.options.destination == self.settings().default_backup_location;
        self.change_settings(|s| s.default_backup_location.clone_from(&folder), cx);
        if follows {
            self.change_options(|options| options.destination = folder, cx);
            cx.emit(ModelEvent::OptionsReplaced);
        }
    }

    pub(super) fn replan(&mut self, cx: &mut Context<Self>) {
        self.replan_after(Duration::ZERO, cx);
    }

    fn replan_after(&mut self, delay: Duration, cx: &mut Context<Self>) {
        let Some(account) = self.account.clone() else {
            return;
        };
        let (selected, options) = (self.selected.clone(), self.options.clone());
        self.plan_task = Some(cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let count = cx.background_spawn(async move {
                guarded(|| summarize(&account.repos, &selected, &options))
            });
            let summary = count.await;
            this.update(cx, |this, cx| {
                if this.plan != summary {
                    this.plan = summary;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    pub fn apply_backup_preset(&mut self, name: &str, cx: &mut Context<Self>) {
        let presets = &self.settings().backup_presets;
        let Some(preset) = presets.iter().find(|preset| preset.name == name).cloned() else {
            return;
        };
        let destination = preset
            .options
            .destination
            .clone()
            .filter(|destination| !destination.is_empty())
            .unwrap_or_else(|| self.settings().default_backup_location.clone());
        self.options = preset.options.resolve(&destination);
        let wanted: HashSet<&str> = preset.repos.iter().map(String::as_str).collect();
        let found = self
            .repos()
            .iter()
            .filter(|r| wanted.contains(r.full_name.as_str()));
        self.selected = found.map(|repo| repo.id).collect();
        self.backup_preset = Some(preset.name.clone());
        self.scan_coverage(cx);
        self.replan(cx);
        let count = self.selected.len();
        let missing = wanted.len().saturating_sub(count);
        let mut text = format!("{} selected.", repositories(count));
        if missing > 0 {
            text += &format!(" {missing} of the preset are not in this account any more.");
        }
        let title = format!("Preset \u{201c}{}\u{201d} applied", preset.name);
        let level = if missing > 0 {
            Level::Warning
        } else {
            Level::Success
        };
        self.note(Note::new(level, "preset", title).text(text), cx);
        cx.emit(ModelEvent::OptionsReplaced);
        cx.notify();
    }

    /// Returns false when the name is missing.
    pub fn save_backup_preset(&mut self, name: &str, cx: &mut Context<Self>) -> bool {
        let name = name.trim().to_string();
        if name.is_empty() {
            return false;
        }
        let chosen = self
            .repos()
            .iter()
            .filter(|repo| self.selected.contains(&repo.id));
        let mut preset = BackupPreset {
            name: name.clone(),
            options: self.options.to_stored(),
            repos: chosen.map(|repo| repo.full_name.clone()).collect(),
            extra: Default::default(),
        };
        let count = preset.repos.len();
        self.backup_preset = Some(name.clone());
        self.change_settings(
            |settings| {
                let presets = &mut settings.backup_presets;
                match presets.iter_mut().find(|preset| preset.name == name) {
                    Some(existing) => {
                        preset.extra = std::mem::take(&mut existing.extra);
                        *existing = preset;
                    }
                    None => presets.push(preset),
                }
            },
            cx,
        );
        let title = format!("Preset \u{201c}{name}\u{201d} saved");
        let text = format!("The options and {}.", repositories(count));
        self.note(Note::new(Level::Success, "preset", title).text(text), cx);
        cx.notify();
        true
    }

    pub fn delete_backup_preset(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.backup_preset.take() else {
            return;
        };
        self.change_settings(
            |settings| settings.backup_presets.retain(|preset| preset.name != name),
            cx,
        );
        let title = format!("Preset \u{201c}{name}\u{201d} deleted");
        self.note(Note::new(Level::Info, "preset", title), cx);
        cx.notify();
    }

    // -----------------------------------------------------------------
    // Backup
    // -----------------------------------------------------------------

    pub fn is_busy(&self) -> bool {
        self.activity != Activity::Idle
    }

    pub fn is_stopping(&self) -> bool {
        self.is_busy() && self.control.cancel.load(Ordering::Relaxed)
    }

    pub fn failed_count(&self) -> usize {
        let rows = self.run.rows.iter();
        rows.filter(|row| row.status == RowStatus::Failed).count()
    }

    pub fn start_backup(&mut self, cx: &mut Context<Self>) {
        let batch = self.batch(&self.selected, &self.options);
        if let Err(problem) = self.launch(batch, self.options.clone(), cx) {
            let note = Note::new(Level::Error, "backup", "The backup did not start").text(problem);
            self.note(note, cx);
        }
    }

    /// Runs the failed ones again, with the options of that backup. The
    /// selection of people stays as it is.
    pub fn retry_failed(&mut self, cx: &mut Context<Self>) {
        let failed: HashSet<i64> = self
            .run
            .rows
            .iter()
            .filter(|row| row.status == RowStatus::Failed)
            .map(|row| row.repo_id)
            .collect();
        if failed.is_empty() {
            return;
        }
        let options = self.run_options.clone();
        let batch = self.batch(&failed, &options);
        if let Err(problem) = self.launch(batch, options, cx) {
            let note = Note::new(Level::Error, "backup", "The backup did not start").text(problem);
            self.note(note, cx);
        }
    }

    fn batch(&self, ids: &HashSet<i64>, options: &BackupOptions) -> Vec<GitHubRepo> {
        let repos = self.repos().iter();
        repos
            .filter(|repo| ids.contains(&repo.id) && eligible(repo, options))
            .cloned()
            .collect()
    }

    fn launch(
        &mut self,
        batch: Vec<GitHubRepo>,
        options: BackupOptions,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if self.is_busy() {
            return Err("Something else is still running.");
        }
        validate_start(&options, batch.len())?;
        let planned = plan(&batch, &options);
        self.run = EngineSnapshot {
            rows: planned
                .iter()
                .map(|item| BackupRow {
                    repo_id: item.repo.id,
                    full_name: item.repo.full_name.clone(),
                    status: match item.pre_failed {
                        Some(_) => RowStatus::Failed,
                        None => RowStatus::Queued,
                    },
                    error: item.pre_failed.clone().unwrap_or_default(),
                })
                .collect(),
            message: String::new(),
            running: true,
            started_millis: now_unix_millis(),
            zip: None,
            zip_failed: false,
        };
        self.run_options = options.clone();
        self.control = BackupControl::default();
        self.activity = Activity::BackingUp;

        // One place in the channel, and the newest snapshot takes it: a
        // window that is slow sees fewer steps, and nothing piles up.
        let (send, receive) = async_channel::bounded::<EngineSnapshot>(1);
        let (control, token) = (self.control.clone(), self.secret());
        let work = cx.background_spawn(async move {
            guarded(move || {
                let mut last = None;
                let entry = run_backup(planned, options, token, control, |snapshot| {
                    if snapshot.running {
                        send.force_send(snapshot).ok();
                    } else {
                        last = Some(snapshot);
                    }
                });
                (entry, last)
            })
        });
        self.work = Some(cx.spawn(async move |this, cx| {
            while let Ok(snapshot) = receive.recv().await {
                let shown = this.update(cx, |this, cx| this.show_progress(snapshot, cx));
                if shown.is_err() {
                    return;
                }
            }
            let result = work.await;
            this.update(cx, |this, cx| this.backup_ended(result, cx))
                .ok();
        }));
        cx.emit(ModelEvent::BackupStarted);
        cx.notify();
        Ok(())
    }

    pub fn show_progress(&mut self, snapshot: EngineSnapshot, cx: &mut Context<Self>) {
        self.run = snapshot;
        cx.notify();
    }

    fn backup_ended(
        &mut self,
        result: Option<(HistoryEntry, Option<EngineSnapshot>)>,
        cx: &mut Context<Self>,
    ) {
        self.activity = Activity::Idle;
        let Some((entry, last)) = result else {
            self.run.running = false;
            let note = Note::new(Level::Error, "backup", "Backup stopped unexpectedly.")
                .text("What was finished before is on the disk.");
            self.note(note, cx);
            self.idle_again(cx);
            return;
        };
        if let Some(last) = last {
            self.run = last;
        }
        self.run.running = false;
        let status = entry.status();
        let count = usize::try_from(entry.repo_count()).unwrap_or(0);
        let failed = entry.failed_repos().len();
        let folder = entry.destination();
        self.profile.push_history(entry);
        if self.profile.settings.auto_backup.enabled {
            self.profile.settings.auto_backup.last_run = Some(utc_now_iso_z());
        }
        self.save(cx);
        self.scan_coverage(cx);
        self.replan(cx);
        let level = match (status.as_str(), failed) {
            ("complete", 0) => Level::Success,
            ("cancelled", _) => Level::Info,
            _ => Level::Warning,
        };
        let done = count.saturating_sub(failed);
        let zip_failed = self.run.zip_failed;
        let mut text = match (level, failed) {
            (_, 0) if level == Level::Success || zip_failed => match count {
                1 => "1 repository is backed up.".to_string(),
                count => format!("{count} repositories are backed up."),
            },
            (_, 0) => self.run.message.clone(),
            _ => format!("{done} of {}, {failed} failed.", repositories(count)),
        };
        if zip_failed {
            text = format!("{text} {}", self.run.message);
        }
        let note = Note::new(level, "backup", format!("Backup {status}"))
            .text(text)
            .folder(folder);
        self.note(note, cx);
        cx.emit(ModelEvent::BackupFinished {
            text: format!("Backup {status}: {}", repositories(count)),
        });
        self.idle_again(cx);
    }

    /// Asks the control that the engine obeys. A snapshot can be older than
    /// the last click, and must not say otherwise.
    pub fn is_paused(&self) -> bool {
        self.activity == Activity::BackingUp && self.control.paused.load(Ordering::Relaxed)
    }

    /// The ZIP that is being written, after the last repository.
    pub fn zip(&self) -> Option<ZipProgress> {
        self.run
            .zip
            .filter(|_| self.activity == Activity::BackingUp)
    }

    pub fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        if self.activity == Activity::BackingUp {
            self.control.paused.fetch_xor(true, Ordering::Relaxed);
            cx.notify();
        }
    }

    /// What people cancel right now, for the buttons and the menu.
    pub fn cancel_label(&self) -> &'static str {
        match self.activity {
            Activity::Verifying => "Cancel verifying",
            _ if self.zip().is_some() => "Cancel ZIP",
            _ => "Cancel backup",
        }
    }

    /// Ends the backup, its ZIP or the check that runs.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.control.cancel.store(true, Ordering::Relaxed);
        cx.notify();
    }

    // -----------------------------------------------------------------
    // Verify and restore
    // -----------------------------------------------------------------

    pub fn healthy_count(&self) -> usize {
        let rows = self.verify_rows.iter();
        rows.filter(|row| row.status == VerifyStatus::Ok).count()
    }

    pub fn start_verify(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() || self.account.is_none() {
            return;
        }
        let refuse = |text: &str| Note::new(Level::Error, "verify", text);
        if self.options.destination.is_empty() {
            self.note(refuse("Choose a backup destination first."), cx);
            return;
        }
        let repos = self
            .repos()
            .iter()
            .filter(|repo| eligible(repo, &self.options));
        let repos: Vec<GitHubRepo> = repos.cloned().collect();
        if repos.is_empty() {
            self.note(refuse("No repositories to verify."), cx);
            return;
        }
        let planned = plan(&repos, &self.options);
        self.verify_rows.clear();
        self.verify_total = planned.len();
        self.control = BackupControl::default();
        self.activity = Activity::Verifying;
        let control = self.control.clone();
        let (send, receive) = async_channel::bounded::<Vec<VerifyRow>>(1);
        let work = cx.background_spawn(async move {
            guarded(move || {
                verify_backups(&planned, &control, |rows| {
                    send.force_send(rows).ok();
                })
            })
        });
        self.work = Some(cx.spawn(async move |this, cx| {
            while let Ok(rows) = receive.recv().await {
                let shown = this.update(cx, |this, cx| {
                    this.verify_rows = rows;
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
            let result = work.await;
            this.update(cx, |this, cx| this.verify_ended(result, cx))
                .ok();
        }));
        cx.notify();
    }

    fn verify_ended(&mut self, rows: Option<Vec<VerifyRow>>, cx: &mut Context<Self>) {
        self.activity = Activity::Idle;
        match rows {
            Some(rows) => {
                self.verify_rows = rows;
                let (healthy, checked) = (self.healthy_count(), self.verify_rows.len());
                let stopped = checked < self.verify_total;
                let note = if stopped {
                    Note::new(Level::Info, "verify", "Check stopped")
                } else if healthy == checked {
                    Note::new(Level::Success, "verify", "All backups are healthy")
                } else {
                    Note::new(Level::Warning, "verify", "Some backups need attention")
                };
                let text = format!("{healthy} of {checked} checked backups are healthy.");
                self.note(note.text(text), cx);
            }
            None => {
                let note = Note::new(Level::Error, "verify", "Verification stopped unexpectedly.");
                self.note(note, cx);
            }
        }
        self.scan_coverage(cx);
        self.idle_again(cx);
    }

    pub fn is_restoring(&self) -> bool {
        self.restore_task.is_some()
    }

    /// Clones a backup into a new folder inside `parent`.
    pub fn restore(&mut self, id: i64, parent: PathBuf, cx: &mut Context<Self>) {
        if self.is_restoring() {
            return;
        }
        let Some(repo) = self.repo(id) else { return };
        let (name, url) = (repo.name.clone(), repo.clone_url.clone());
        let (local, target) = (self.local_path(repo), parent.join(&name));
        let work = cx.background_spawn(async move {
            guarded(|| restore_backup(&local, &target, Some(&url)))
                .unwrap_or_else(|| Err("The restore stopped unexpectedly.".to_string()))
        });
        let title = format!("Restoring {name}\u{2026}");
        self.note(Note::new(Level::Info, "restore", title), cx);
        self.restore_task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.restore_task = None;
                let note = match result {
                    Ok(path) => Note::new(Level::Success, "restore", format!("{name} restored"))
                        .text(path.display().to_string())
                        .folder(path),
                    Err(error) => {
                        Note::new(Level::Error, "restore", format!("{name} was not restored"))
                            .text(error)
                    }
                };
                this.note(note, cx);
                this.idle_again(cx);
            })
            .ok();
        }));
        cx.notify();
    }

    // -----------------------------------------------------------------
    // Quit
    // -----------------------------------------------------------------

    /// Work with git below it has to end before the application does.
    pub fn close_requested(&mut self, cx: &mut Context<Self>) -> CloseAnswer {
        match self.activity {
            Activity::BackingUp if self.quit_when_idle => CloseAnswer::Later,
            Activity::BackingUp => CloseAnswer::Ask,
            // Reading only, and quickly over: nobody has to be asked.
            Activity::Verifying => {
                self.quit_when_idle = true;
                self.stop(cx);
                CloseAnswer::Later
            }
            Activity::Idle if self.is_restoring() => {
                self.quit_when_idle = true;
                let note = Note::new(
                    Level::Info,
                    "restore",
                    "Finishing restore before quitting\u{2026}",
                );
                self.note(note, cx);
                CloseAnswer::Later
            }
            Activity::Idle => CloseAnswer::Now,
        }
    }

    pub fn stop_and_quit(&mut self, cx: &mut Context<Self>) {
        self.quit_when_idle = true;
        self.stop(cx);
        if !self.is_busy() {
            // It ended while people were reading the question.
            self.idle_again(cx);
        }
    }

    fn idle_again(&mut self, cx: &mut Context<Self>) {
        if self.quit_when_idle && !self.is_busy() && !self.is_restoring() {
            cx.quit();
        }
        cx.notify();
    }

    // -----------------------------------------------------------------
    // Schedule
    // -----------------------------------------------------------------

    /// Looks at the clock as long as a schedule is on.
    pub(super) fn watch_schedule(&mut self, cx: &mut Context<Self>) {
        if !self.settings().auto_backup.enabled {
            self.schedule_task = None;
            return;
        }
        if self.schedule_task.is_some() {
            return;
        }
        self.schedule_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SCHEDULE_CHECK).await;
                if this.update(cx, |this, cx| this.check_schedule(cx)).is_err() {
                    return;
                }
            }
        }));
    }

    /// Starts the backup that is due: every repository, with the default
    /// folder and the default options. The selection and the options that
    /// people are working on stay as they are.
    pub(super) fn check_schedule(&mut self, cx: &mut Context<Self>) {
        let ready = self.account.is_some() && !self.is_signing_in() && !self.is_busy();
        if !ready || !self.settings().auto_backup.is_due(now_unix()) {
            return;
        }
        let options = self.settings().starting_options();
        let everything = self.repos().iter().map(|repo| repo.id).collect();
        let result = if options.destination.is_empty() {
            Err("Choose a default backup folder in the settings.")
        } else {
            let batch = self.batch(&everything, &options);
            self.launch(batch, options, cx)
        };
        match result {
            Ok(()) => {
                self.schedule_problem = None;
                let note = Note::new(Level::Info, "schedule", "Scheduled backup started")
                    .text("Every repository, with your default folder and options.");
                self.note(note, cx);
            }
            // It is still due in a minute. Say it once and not each time.
            Err(problem) if self.schedule_problem.as_deref() != Some(problem) => {
                self.schedule_problem = Some(problem.to_string());
                let note = Note::new(
                    Level::Error,
                    "schedule",
                    "The scheduled backup cannot start",
                )
                .text(problem);
                self.note(note, cx);
                cx.notify();
            }
            Err(_) => {}
        }
    }

    // -----------------------------------------------------------------
    // History
    // -----------------------------------------------------------------

    pub fn clear_history(&mut self, cx: &mut Context<Self>) {
        self.profile.backup_history.clear();
        self.save(cx);
        cx.notify();
    }

    pub fn export_history(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        let csv = history_csv(&self.profile.backup_history);
        cx.spawn(async move |this, cx| {
            let path = file.clone();
            let write = cx.background_spawn(async move { goshui::platform::write_file(path, csv) });
            let result = write.await;
            this.update(cx, |this, cx| {
                let note = match result {
                    Ok(()) => {
                        let note = Note::new(Level::Success, "export", "History exported")
                            .text(file.display().to_string());
                        match file.parent() {
                            Some(folder) => note.folder(folder),
                            None => note,
                        }
                    }
                    Err(error) => Note::new(Level::Error, "export", "Could not export history")
                        .text(error.to_string()),
                };
                this.note(note, cx);
            })
            .ok();
        })
        .detach();
    }
}
