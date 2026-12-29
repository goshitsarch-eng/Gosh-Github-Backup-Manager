//! What the application knows and does, without any interface.
//!
//! One [`Model`] belongs to the application. The pages read it and
//! call its methods; it never touches a window. Work that reads the
//! network, the disk or runs git happens on GPUI's background
//! executor. Its task lives in a field of the model, so replacing or
//! dropping the field ends what nobody waits for any more.

mod account;
mod library;
mod run;
#[cfg(test)]
pub(crate) mod tests;

use gosh_core::filter::RepoQuery;
use gosh_core::profile::{BackupOptions, Profile, Settings};
use gosh_services::ServiceResult;
use gosh_services::backup::{BackupControl, EngineSnapshot, VerifyRow};
use gosh_services::github::Account;
use gosh_services::http::GitHubClient;
use gosh_services::store::ProfileStore;
use goshui::kit::{AppContext as _, Context, EventEmitter, Task};
use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};

pub use account::{DeviceSession, SignIn};
#[cfg(test)]
use library::FilterPresetError;
pub use run::{Activity, CloseAnswer, PlanSummary, Schedule};

/// Makes a client for a token. Tests put a loopback server here.
pub type Connect = Arc<dyn Fn(&str) -> GitHubClient + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Success,
    Info,
    Warning,
    Error,
}

/// Something that people should hear about, wherever they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub level: Level,
    pub title: String,
    pub text: String,
    /// A newer note with the same key takes the place of the older one.
    pub key: &'static str,
    /// A folder worth opening from the note.
    pub folder: Option<PathBuf>,
}

impl Note {
    pub fn new(level: Level, key: &'static str, title: impl Into<String>) -> Self {
        Self {
            level,
            title: title.into(),
            text: String::new(),
            key,
            folder: None,
        }
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    pub fn folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.folder = Some(folder.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelEvent {
    Note(Note),
    SignedIn,
    SignedOut,
    /// The first sign-in of this start failed; people have to act.
    SignInFailed,
    /// A preset replaced the filter, so the fields have to show it.
    QueryReplaced,
    /// A preset replaced the options, so the fields have to show them.
    OptionsReplaced,
    BackupStarted,
    /// With one line for people who are in another program by now.
    BackupFinished {
        text: String,
    },
}

/// The profile on the disk. A counter keeps a slow, older write from
/// replacing a newer one.
struct Disk {
    store: ProfileStore,
    written: u64,
}

impl Disk {
    fn write(disk: &Mutex<Self>, version: u64, profile: &Profile) -> ServiceResult<()> {
        let mut disk = disk.lock().unwrap_or_else(PoisonError::into_inner);
        if version <= disk.written {
            return Ok(());
        }
        disk.store.save(profile)?;
        disk.written = version;
        Ok(())
    }
}

pub struct Model {
    disk: Arc<Mutex<Disk>>,
    /// Counts the changes of the profile.
    version: u64,
    /// The profile file could not be read. It is kept, and nothing is
    /// saved over it.
    pub problem: Option<String>,
    pub folder: PathBuf,
    pub profile: Profile,
    save_task: Option<Task<()>>,

    connect: Connect,
    pub account: Option<Arc<Account>>,
    token: String,
    pub sign_in: SignIn,
    pub sign_in_error: Option<String>,
    sign_in_task: Option<Task<()>>,
    sign_in_cancel: Arc<AtomicBool>,
    countdown: Option<Task<()>>,

    pub query: RepoQuery,
    /// The repositories that the filter lets through.
    pub shown: HashSet<i64>,
    pub selected: HashSet<i64>,
    pub backed_up: HashSet<i64>,
    coverage_task: Option<Task<()>>,
    pub owners: Vec<String>,
    pub languages: Vec<String>,
    pub filter_preset: Option<String>,

    pub options: BackupOptions,
    pub backup_preset: Option<String>,
    pub plan: Option<PlanSummary>,
    plan_task: Option<Task<()>>,

    pub activity: Activity,
    /// The backup that runs, or the last one.
    pub run: EngineSnapshot,
    run_options: BackupOptions,
    pub verify_rows: Vec<VerifyRow>,
    pub verify_total: usize,
    control: BackupControl,
    work: Option<Task<()>>,
    restore_task: Option<Task<()>>,
    quit_when_idle: bool,

    schedule_task: Option<Task<()>>,
    /// Why the backup that is due cannot start.
    pub schedule_problem: Option<String>,
}

impl EventEmitter<ModelEvent> for Model {}

impl Model {
    pub fn new(mut store: ProfileStore, connect: Connect, cx: &mut Context<Self>) -> Self {
        let profile = store.load();
        let problem = store.problem().map(str::to_string);
        let folder = store.path().parent().map(PathBuf::from).unwrap_or_default();
        let options = profile.settings.starting_options();
        // Saving happens on another thread. What it did not get to is
        // written here, while the application still exists.
        cx.on_app_quit(|this, _| {
            if let Err(error) = this.save_now() {
                log::warn!("The profile was not saved: {error}");
            }
            async {}
        })
        .detach();
        let mut this = Self {
            disk: Arc::new(Mutex::new(Disk { store, written: 0 })),
            version: 0,
            problem,
            folder,
            profile,
            save_task: None,
            connect,
            account: None,
            token: String::new(),
            sign_in: SignIn::Idle,
            sign_in_error: None,
            sign_in_task: None,
            sign_in_cancel: Arc::default(),
            countdown: None,
            query: RepoQuery::default(),
            shown: HashSet::new(),
            selected: HashSet::new(),
            backed_up: HashSet::new(),
            coverage_task: None,
            owners: Vec::new(),
            languages: Vec::new(),
            filter_preset: None,
            options: options.clone(),
            backup_preset: None,
            plan: None,
            plan_task: None,
            activity: Activity::Idle,
            run: EngineSnapshot::default(),
            run_options: options,
            verify_rows: Vec::new(),
            verify_total: 0,
            control: BackupControl::default(),
            work: None,
            restore_task: None,
            quit_when_idle: false,
            schedule_task: None,
            schedule_problem: None,
        };
        this.watch_schedule(cx);
        this
    }

    /// Signs in with the token of the last time, if there is one.
    pub fn resume(&mut self, cx: &mut Context<Self>) {
        if let Some(token) = self.profile.token().map(str::to_string) {
            self.sign_in_with(&token, cx);
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.profile.settings
    }

    /// Changes the settings and saves them.
    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let before = self.profile.settings.clone();
        change(&mut self.profile.settings);
        if self.profile.settings == before {
            return;
        }
        if self.profile.settings.auto_backup != before.auto_backup
            || self.profile.settings.default_backup_location != before.default_backup_location
        {
            self.schedule_problem = None;
            self.watch_schedule(cx);
        }
        self.save(cx);
        cx.notify();
    }

    fn note(&self, note: Note, cx: &mut Context<Self>) {
        cx.emit(ModelEvent::Note(note));
    }

    /// Writes the profile on another thread. Changes that come in the
    /// same moment are written once.
    fn save(&mut self, cx: &mut Context<Self>) {
        self.version += 1;
        let (disk, version, profile) = (Arc::clone(&self.disk), self.version, self.profile.clone());
        let write = cx.background_spawn(async move { Disk::write(&disk, version, &profile).err() });
        self.save_task = Some(cx.spawn(async move |this, cx| {
            let Some(error) = write.await else { return };
            this.update(cx, |this, cx| {
                // What cannot be read has its own notice in the window.
                if this.problem.is_none() {
                    let note = Note::new(Level::Error, "profile", "Your settings were not saved")
                        .text(error);
                    this.note(note, cx);
                }
            })
            .ok();
        }));
    }

    fn save_now(&self) -> ServiceResult<()> {
        if self.version == 0 {
            return Ok(());
        }
        Disk::write(&self.disk, self.version, &self.profile)
    }

    /// The text of a link that may leave the application. Anything but
    /// `https://` stays: an address from a server must not be able to
    /// open a file or another program.
    pub fn safe_link(url: &str) -> Option<&str> {
        url.starts_with("https://").then_some(url)
    }

    pub fn link_refused(&self, cx: &mut Context<Self>) {
        let note = Note::new(Level::Error, "link", "That link could not be opened")
            .text("Only https addresses are opened.");
        self.note(note, cx);
    }

    pub fn folder_missing(&self, folder: &Path, cx: &mut Context<Self>) {
        let note = Note::new(Level::Error, "folder", "That folder is not there")
            .text(folder.display().to_string());
        self.note(note, cx);
    }

    pub fn folder_dialog_failed(&self, error: &dyn std::fmt::Display, cx: &mut Context<Self>) {
        let note = Note::new(Level::Error, "folder", "The folder dialog did not open")
            .text(error.to_string());
        self.note(note, cx);
    }
}

/// Runs work that may panic, for example in a library that reads a
/// broken file. `None` means that it did, and that the model has to go
/// back to a state in which people can go on.
fn guarded<R>(work: impl FnOnce() -> R) -> Option<R> {
    catch_unwind(AssertUnwindSafe(work)).ok()
}
