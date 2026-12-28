//! Application state and behavior for the GPUI shell.
//!
//! Rendering of individual pages lives in `pages.rs`; this module
//! owns state transitions, async work (GitHub account loading, OAuth
//! device flow, backups), persistence, and shared control builders.

use crate::components::text_input::{InputEvent, TextInput};
use crate::theme::{self, Palette};
use async_channel::Receiver;
use gosh_core::filter::{RepoQuery, filter_repos};
use gosh_core::plan::{eligible, plan, validate_start};
use gosh_core::profile::{BackupOptions, HistoryEntry, Profile};
use gosh_core::types::GitHubRepo;
use gosh_services::backup::{EngineSnapshot, run_backup};
use gosh_services::github::{Account, fetch_account};
use gosh_services::http::GitHubClient;
use gosh_services::oauth::{DeviceCode, PollOutcome, poll_for_token, request_device_code};
use gosh_services::store::ProfileStore;
use gosh_services::timeutil::now_unix_millis;
use gpui::{
    App, ClipboardItem, Context, Entity, FocusHandle, Image, ImageFormat, PathPromptOptions,
    SharedString, Stateful, Subscription, Window, actions, div, hsla, prelude::*, px,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

actions!(gosh_app, [Tab, TabPrev]);

pub const PROJECT: &str = "https://github.com/goshitsarch-eng/Gosh-Github-Backup-Manager";
pub const DOCS: &str = "https://docs.goshapps.com/7/gosh-github-backup-manager";
const TOKEN_URL: &str = "https://github.com/settings/tokens/new?scopes=repo,read:user,read:org";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Connect,
    Dashboard,
    Repositories,
    Backup,
    Settings,
    About,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Self::Connect => "Connect",
            Self::Dashboard => "Dashboard",
            Self::Repositories => "Repositories",
            Self::Backup => "Backup",
            Self::Settings => "Settings",
            Self::About => "About",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthMethod {
    Token,
    Device,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupTab {
    Options,
    Progress,
    History,
    Verify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropdownKind {
    Owner,
    Language,
    Visibility,
    Sort,
    CloneType,
    SplitBy,
    Theme,
    Preset,
    BackupPreset,
    AutoSchedule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmKind {
    Disconnect,
    ClearHistory,
    StopAndQuit,
}

impl ConfirmKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Disconnect => "Disconnect account?",
            Self::ClearHistory => "Clear backup history?",
            Self::StopAndQuit => "Stop backup and quit?",
        }
    }

    pub fn body(self) -> &'static str {
        match self {
            Self::Disconnect => "This removes the saved token from this computer.",
            Self::ClearHistory => "Local backups will stay on disk.",
            Self::StopAndQuit => "Active clones will be stopped; incomplete clones are discarded.",
        }
    }
}

#[derive(Debug, Clone)]
pub enum UiAction {
    Navigate(Page),
    SetAuthMethod(AuthMethod),
    Connect,
    OpenUrl(String),
    StartOAuth,
    CopyDeviceCode,
    OpenDeviceVerification,
    CancelOAuth,
    RefreshAccount,
    AskConfirm(ConfirmKind),
    ConfirmDialog,
    CancelDialog,
    SelectFiltered,
    SelectRecent,
    ClearSelection,
    ToggleDescending,
    ToggleRepo(i64),
    ToggleDropdown(DropdownKind),
    Pick(DropdownKind, String),
    SetBackupTab(BackupTab),
    BrowseDestination,
    BrowseDefaultFolder,
    StepConcurrent(i32),
    StepCompression(i32),
    ToggleIncludeForks,
    ToggleIncludeArchived,
    ToggleCreateZip,
    ToggleNotifications,
    StartBackup,
    StopBackup,
    OpenFolder(PathBuf),
    ToggleSavePreset,
    SavePreset,
    DeletePreset,
    ShowRepoDetail(i64),
    CloseRepoDetail,
    CopyText(String),
    SetViewMode(String),
    ToggleColumn(String),
    ToggleSaveBackupPreset,
    SaveBackupPreset,
    DeleteBackupPreset,
    TogglePauseBackup,
    RetryFailed,
    PreviewPlan,
    StartVerify,
    StopVerify,
    ExportHistory,
    RestoreRepo,
    ToggleAutoBackup,
}

/// What a folder-picker result should be used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FolderPurpose {
    Destination,
    DefaultFolder,
    ExportHistory,
    RestoreInto,
}

/// Snapshot shown in the repository detail drawer.
#[derive(Clone)]
pub(crate) struct RepoDetail {
    repo: gosh_core::types::GitHubRepo,
    local_path: PathBuf,
    local_exists: bool,
}

#[derive(Clone)]
struct DeviceSession {
    code: DeviceCode,
    deadline_millis: i64,
}

enum BackupEvent {
    Snapshot(EngineSnapshot),
    Finished(HistoryEntry),
}

enum VerifyEvent {
    Rows(Vec<gosh_services::backup::VerifyRow>),
    Done,
}

pub struct AppView {
    pub(crate) root_focus: FocusHandle,
    /// Focus to return to when the modal dialog or detail drawer
    /// closes (whatever was focused when it opened).
    return_focus: Option<FocusHandle>,
    detail_close_focus: FocusHandle,
    dialog_cancel_focus: FocusHandle,
    dialog_confirm_focus: FocusHandle,
    pub(crate) preset_name_input: Entity<TextInput>,
    pub(crate) show_save_preset: bool,
    pub(crate) applied_preset: Option<String>,
    pub(crate) detail: Option<RepoDetail>,
    /// Repo ids with a local backup at the current destination
    /// (coverage scan; see `refresh_coverage`).
    pub(crate) backed_up: std::collections::HashSet<i64>,
    /// Bumped on every coverage-scan request; scan results from an
    /// older generation are discarded so background filesystem
    /// probing can never overwrite newer state.
    coverage_generation: u64,
    pub(crate) backup_preset_name_input: Entity<TextInput>,
    pub(crate) show_save_backup_preset: bool,
    pub(crate) applied_backup_preset: Option<String>,
    pub(crate) plan_preview: Option<String>,
    pub(crate) verify_rows: Vec<gosh_services::backup::VerifyRow>,
    pub(crate) verify_running: bool,
    pub(crate) verify_control: Option<gosh_services::backup::BackupControl>,
    pub(crate) auto_time_input: Entity<TextInput>,
    /// (local backup path, repository name, clone URL) awaiting a
    /// restore folder.
    pub(crate) pending_restore: Option<(PathBuf, String, String)>,
    pub(crate) restore_running: bool,
    quit_after_verify: bool,
    quit_after_restore: bool,
    pub(crate) store: ProfileStore,
    pub(crate) profile: Profile,
    pub(crate) palette: Palette,
    pub(crate) page: Page,
    pub(crate) feedback: String,
    /// True when `feedback` reports a failure, so it renders in the
    /// danger colour instead of looking like a success message.
    pub(crate) feedback_error: bool,
    pub(crate) busy: bool,
    auth_generation: u64,
    /// Cancellation flag for the in-flight account load; replaced
    /// (and the old one set) whenever the auth generation bumps,
    /// so a superseded login stops paging instead of running to
    /// completion on its detached worker thread.
    auth_cancel: Arc<std::sync::atomic::AtomicBool>,
    pub(crate) auth_method: AuthMethod,
    current_token: String,
    pub(crate) account: Option<Account>,
    device: Option<DeviceSession>,
    pub(crate) token_input: Entity<TextInput>,
    pub(crate) search_input: Entity<TextInput>,
    pub(crate) destination_input: Entity<TextInput>,
    pub(crate) excludes_input: Entity<TextInput>,
    pub(crate) query: RepoQuery,
    pub(crate) selected: HashSet<i64>,
    pub(crate) filtered: Vec<usize>,
    repo_index_by_id: HashMap<i64, usize>,
    pub(crate) open_dropdown: Option<DropdownKind>,
    pub(crate) options: BackupOptions,
    pub(crate) backup_tab: BackupTab,
    pub(crate) snapshot: EngineSnapshot,
    pub(crate) backup_running: bool,
    backup_control: Option<gosh_services::backup::BackupControl>,
    quit_after_backup: bool,
    pub(crate) confirm: Option<ConfirmKind>,
    pub(crate) icon: Arc<Image>,
    _subscriptions: Vec<Subscription>,
}

impl AppView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_store(ProfileStore::default_location(), window, cx)
    }

    pub(crate) fn with_store(
        mut store: ProfileStore,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let profile = store.load();
        let feedback = store.problem().unwrap_or_default().to_string();
        let feedback_error = !feedback.is_empty();
        let options = profile.settings.starting_options();
        let palette = palette_for(&profile, window);

        let token_input = cx.new(|cx| TextInput::new(cx, "Enter your GitHub token", true, palette));
        let search_input = cx.new(|cx| {
            TextInput::new(
                cx,
                "Search\u{2026} lang:Rust is:private stars:>5 pushed:<30d",
                false,
                palette,
            )
        });
        let destination_input =
            cx.new(|cx| TextInput::new(cx, "Select a backup folder", false, palette));
        let excludes_input = cx.new(|cx| TextInput::new(cx, "node_modules, *.tmp", false, palette));
        let preset_name_input = cx.new(|cx| TextInput::new(cx, "Preset name", false, palette));
        let backup_preset_name_input =
            cx.new(|cx| TextInput::new(cx, "Backup preset name", false, palette));
        let auto_time_input = cx.new(|cx| TextInput::new(cx, "HH:MM (UTC)", false, palette));

        let saved_token = profile.token().unwrap_or_default().to_string();
        let mut this = Self {
            root_focus: cx.focus_handle(),
            return_focus: None,
            detail_close_focus: cx.focus_handle(),
            dialog_cancel_focus: cx.focus_handle(),
            dialog_confirm_focus: cx.focus_handle(),
            preset_name_input,
            show_save_preset: false,
            applied_preset: None,
            detail: None,
            backed_up: std::collections::HashSet::new(),
            coverage_generation: 0,
            backup_preset_name_input,
            show_save_backup_preset: false,
            applied_backup_preset: None,
            plan_preview: None,
            verify_rows: Vec::new(),
            verify_running: false,
            verify_control: None,
            auto_time_input,
            pending_restore: None,
            restore_running: false,
            quit_after_verify: false,
            quit_after_restore: false,
            store,
            profile,
            palette,
            page: Page::Connect,
            feedback,
            feedback_error,
            busy: false,
            auth_generation: 0,
            auth_cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            auth_method: AuthMethod::Token,
            current_token: String::new(),
            account: None,
            device: None,
            token_input,
            search_input,
            destination_input,
            excludes_input,
            query: RepoQuery::default(),
            selected: HashSet::new(),
            filtered: Vec::new(),
            repo_index_by_id: HashMap::new(),
            open_dropdown: None,
            options,
            backup_tab: BackupTab::Options,
            snapshot: EngineSnapshot::default(),
            backup_running: false,
            backup_control: None,
            quit_after_backup: false,
            confirm: None,
            icon: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../../assets/128x128@2x.png").to_vec(),
            )),
            _subscriptions: Vec::new(),
        };

        this.destination_input.update(cx, |input, cx| {
            input.set_text(this.options.destination.clone(), window, cx);
        });
        let excludes = this.options.exclude_patterns.join(", ");
        this.excludes_input.update(cx, |input, cx| {
            input.set_text(excludes, window, cx);
        });

        let mut subs: Vec<Subscription> = Vec::new();
        subs.push(cx.subscribe_in(
            &this.token_input,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Changed => cx.notify(),
                InputEvent::Submitted => {
                    let raw = input.read(cx).text();
                    this.start_login(raw, window, cx);
                }
            },
        ));
        subs.push(
            cx.subscribe(&this.search_input, |this, input, event: &InputEvent, cx| {
                if *event == InputEvent::Changed {
                    this.query.search = input.read(cx).text();
                    this.recompute_filtered();
                    cx.notify();
                }
            }),
        );
        subs.push(cx.subscribe(
            &this.destination_input,
            |this, input, event: &InputEvent, cx| {
                if *event == InputEvent::Changed {
                    this.options.destination = input.read(cx).text();
                    this.refresh_coverage(cx);
                    this.recompute_filtered();
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe(
            &this.excludes_input,
            |this, input, event: &InputEvent, cx| {
                if *event == InputEvent::Changed {
                    this.options.exclude_patterns = input
                        .read(cx)
                        .text()
                        .split(',')
                        .map(|part| part.trim().to_string())
                        .filter(|part| !part.is_empty())
                        .collect();
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe(
            &this.preset_name_input,
            |this, _input, event: &InputEvent, cx| {
                if *event == InputEvent::Submitted {
                    this.save_preset(cx);
                }
            },
        ));
        subs.push(cx.subscribe(
            &this.backup_preset_name_input,
            |this, _input, event: &InputEvent, cx| {
                if *event == InputEvent::Submitted {
                    this.save_backup_preset(cx);
                }
            },
        ));
        subs.push(cx.subscribe(
            &this.auto_time_input,
            |this, input, event: &InputEvent, cx| {
                if *event == InputEvent::Submitted {
                    let text = input.read(cx).text();
                    this.apply_auto_time(&text, cx);
                }
            },
        ));
        subs.push(cx.observe_window_appearance(window, |this, window, cx| {
            this.refresh_palette(window, cx);
        }));
        this._subscriptions = subs;

        let initial_auto_time = this.profile.settings.auto_backup.time.clone();
        this.auto_time_input.update(cx, |input, cx| {
            input.set_text(initial_auto_time, window, cx);
        });

        // Auto-backup scheduler: checked once a minute while the
        // app runs (there is no background daemon — documented).
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(60))
                    .await;
                let alive = this
                    .update_in(cx, |this, window, cx| {
                        this.check_auto_backup(window, cx);
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        window.focus(&this.root_focus, cx);
        if !saved_token.is_empty() {
            this.start_login(saved_token, window, cx);
        }
        this
    }

    pub(crate) fn refresh_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let palette = palette_for(&self.profile, window);
        if palette == self.palette {
            // Appearance re-notifications fire for many reasons;
            // don't push a no-op palette into every input.
            return;
        }
        self.palette = palette;
        for input in [
            self.token_input.clone(),
            self.search_input.clone(),
            self.destination_input.clone(),
            self.excludes_input.clone(),
            self.preset_name_input.clone(),
            self.backup_preset_name_input.clone(),
            self.auto_time_input.clone(),
        ] {
            input.update(cx, |input, cx| input.set_palette(self.palette, cx));
        }
        cx.notify();
    }

    fn apply_preset(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        use gosh_core::filter::{BUILTIN_PRESETS, SortKey, VisibilityFilter};
        let (search, owner, language, visibility, sort, descending) =
            if let Some(builtin) = BUILTIN_PRESETS.iter().find(|b| b.name == name) {
                (
                    builtin.search.to_string(),
                    "All".to_string(),
                    "All".to_string(),
                    VisibilityFilter::All,
                    builtin.sort,
                    builtin.descending,
                )
            } else if let Some(preset) = self
                .profile
                .settings
                .filter_presets
                .iter()
                .find(|preset| preset.name == name)
                .cloned()
            {
                (
                    preset.search,
                    preset.owner,
                    preset.language,
                    match preset.visibility.as_str() {
                        "Public" => VisibilityFilter::Public,
                        "Private" => VisibilityFilter::Private,
                        _ => VisibilityFilter::All,
                    },
                    match preset.sort.as_str() {
                        "Name" => SortKey::Name,
                        "Stars" => SortKey::Stars,
                        "Size" => SortKey::Size,
                        _ => SortKey::Updated,
                    },
                    preset.descending,
                )
            } else {
                return;
            };
        self.query.search.clone_from(&search);
        self.query.owner = owner;
        self.query.language = language;
        self.query.visibility = visibility;
        self.query.sort = sort;
        self.query.descending = descending;
        self.search_input.update(cx, |input, cx| {
            input.set_text(&search, window, cx);
        });
        self.applied_preset = Some(name.to_string());
        self.recompute_filtered();
        cx.notify();
    }

    fn save_preset(&mut self, cx: &mut Context<Self>) {
        use gosh_core::filter::BUILTIN_PRESETS;
        use gosh_core::profile::FilterPreset;
        let name = self.preset_name_input.read(cx).text().trim().to_string();
        if name.is_empty() {
            self.set_feedback("Enter a name for the preset.".to_string(), true);
            cx.notify();
            return;
        }
        if BUILTIN_PRESETS.iter().any(|b| b.name == name) {
            self.set_feedback(format!("\"{name}\" is a built-in preset name."), true);
            cx.notify();
            return;
        }
        let preset = FilterPreset {
            name: name.clone(),
            search: self.query.search.clone(),
            owner: self.query.owner.clone(),
            language: self.query.language.clone(),
            visibility: self.query.visibility.label().to_string(),
            sort: self.query.sort.label().to_string(),
            descending: self.query.descending,
            extra: Default::default(),
        };
        let presets = &mut self.profile.settings.filter_presets;
        if let Some(existing) = presets.iter_mut().find(|p| p.name == name) {
            // Keep unknown keys a newer version may have written.
            let extra = existing.extra.clone();
            *existing = preset;
            existing.extra = extra;
        } else {
            presets.push(preset);
        }
        self.applied_preset = Some(name);
        self.show_save_preset = false;
        self.persist();
        if self.feedback.is_empty() {
            self.set_feedback("Preset saved.".to_string(), false);
        }
        cx.notify();
    }

    fn delete_preset(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.applied_preset.clone() else {
            return;
        };
        let before = self.profile.settings.filter_presets.len();
        self.profile
            .settings
            .filter_presets
            .retain(|p| p.name != name);
        if self.profile.settings.filter_presets.len() != before {
            self.applied_preset = None;
            self.persist();
            if self.feedback.is_empty() {
                self.set_feedback("Preset deleted.".to_string(), false);
            }
        }
        cx.notify();
    }

    /// Returns keyboard focus to whatever had it before the
    /// dialog/drawer opened (falling back to the window root).
    fn restore_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self
            .return_focus
            .take()
            .unwrap_or_else(|| self.root_focus.clone());
        window.focus(&handle, cx);
    }

    fn show_repo_detail(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = self.account.as_ref() else {
            return;
        };
        let Some(repo) = account.repos.iter().find(|r| r.id == id).cloned() else {
            return;
        };
        let mut options = self.options.clone();
        let typed = self.destination_input.read(cx).text();
        if !typed.trim().is_empty() {
            options.destination = typed.trim().to_string();
        }
        let planned = gosh_core::plan::plan(std::slice::from_ref(&repo), &options);
        let local_path = planned.first().map(|p| p.path.clone()).unwrap_or_default();
        let local_exists = local_path.is_dir();
        self.detail = Some(RepoDetail {
            repo,
            local_path,
            local_exists,
        });
        // Move focus into the drawer (its Close button) and
        // remember where to return it on close.
        self.return_focus = window.focused(cx);
        let handle = self.detail_close_focus.clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    fn detail_drawer(&self, cx: &mut Context<Self>) -> Option<gpui::Stateful<gpui::Div>> {
        let detail = self.detail.as_ref()?;
        let repo = &detail.repo;
        let p = self.palette;
        let selected = self.selected.contains(&repo.id);

        let field = |label: &'static str, value: String| {
            let value = if value.is_empty() {
                "\u{2014}".to_string()
            } else {
                value
            };
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(
                    div()
                        .w(px(110.0))
                        .text_size(px(13.0))
                        .text_color(p.muted)
                        .child(label),
                )
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(px(14.0))
                        .text_color(p.ink)
                        .child(value),
                )
        };
        let date = |value: &str| value.split('T').next().unwrap_or(value).to_string();
        let mut badges = if repo.private { "Private" } else { "Public" }.to_string();
        if repo.fork {
            badges.push_str(" · Fork");
        }
        if repo.archived {
            badges.push_str(" · Archived");
        }

        let mut panel = div()
            .id("repo-detail")
            .w(px(430.0))
            .max_w_full()
            .h_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .border_l_1()
            .border_color(p.edge)
            .bg(p.panel)
            .shadow_lg()
            .overflow_y_scroll()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .child(
                div()
                    .text_size(px(20.0))
                    .font_weight(theme::FONT_WEIGHT_HEADING)
                    .text_color(p.ink)
                    .child(repo.full_name.clone()),
            )
            .child(
                div().text_size(px(14.0)).text_color(p.muted).child(
                    repo.description
                        .clone()
                        .filter(|d| !d.is_empty())
                        .unwrap_or_else(|| "No description.".to_string()),
                ),
            )
            .child(field("Visibility", badges))
            .child(field("Language", repo.language_bucket().to_string()))
            .child(field("Stars", repo.stargazers_count.to_string()))
            .child(field("Forks", repo.forks_count.to_string()))
            .child(field("Size", repo.display_size()))
            .child(field("Default branch", repo.default_branch.clone()))
            .child(field("Created", date(&repo.created_at)))
            .child(field("Updated", date(&repo.updated_at)))
            .child(field(
                "Pushed",
                date(repo.pushed_at.as_deref().unwrap_or("")),
            ))
            .when(!repo.topics.is_empty(), |d| {
                d.child(field("Topics", repo.topics.join(", ")))
            })
            .when(repo.license_label().is_some(), |d| {
                d.child(field("License", repo.license_label().unwrap_or_default()))
            })
            .child(field("Clone URL", repo.clone_url.clone()))
            .child(field(
                "Local backup",
                if detail.local_exists {
                    format!("Backed up at {}", detail.local_path.display())
                } else {
                    format!("Not at {}", detail.local_path.display())
                },
            ));

        let mut actions = div().flex().flex_col().gap_2().mt_2();
        actions = actions.child(self.button(
            cx,
            "detail-toggle-select",
            if selected {
                "Deselect"
            } else {
                "Select for backup"
            },
            ButtonKind::Primary,
            false,
            UiAction::ToggleRepo(repo.id),
        ));
        if !repo.html_url.is_empty() {
            actions = actions.child(self.button(
                cx,
                "detail-open-github",
                "Open on GitHub",
                ButtonKind::Normal,
                false,
                UiAction::OpenUrl(repo.html_url.clone()),
            ));
        }
        actions = actions.child(self.button(
            cx,
            "detail-copy-clone-url",
            "Copy clone URL",
            ButtonKind::Normal,
            repo.clone_url.is_empty(),
            UiAction::CopyText(repo.clone_url.clone()),
        ));
        if detail.local_exists {
            actions = actions.child(self.button(
                cx,
                "detail-open-folder",
                "Open backup folder",
                ButtonKind::Normal,
                false,
                UiAction::OpenFolder(detail.local_path.clone()),
            ));
            actions = actions.child(self.button(
                cx,
                "detail-restore",
                "Restore to…",
                ButtonKind::Normal,
                false,
                UiAction::RestoreRepo,
            ));
        }
        actions = actions.child(
            self.button(
                cx,
                "detail-close",
                "Close",
                ButtonKind::Normal,
                false,
                UiAction::CloseRepoDetail,
            )
            .track_focus(&self.detail_close_focus),
        );
        panel = panel.child(actions);

        Some(
            div()
                .id("detail-backdrop")
                .debug_selector(|| "detail-backdrop".to_string())
                .absolute()
                .inset_0()
                .flex()
                .flex_row()
                .justify_end()
                .bg(hsla(0.0, 0.0, 0.0, 0.35))
                .on_click(cx.listener(|this, _event, window, cx| {
                    this.dispatch(UiAction::CloseRepoDetail, window, cx);
                }))
                .child(panel),
        )
    }

    /// Sets the one-line page feedback. `is_error` marks failures
    /// so they do not render in the success/accent colour.
    pub(crate) fn set_feedback(&mut self, message: String, is_error: bool) {
        self.feedback_error = is_error && !message.is_empty();
        self.feedback = message;
    }

    pub(crate) fn persist(&mut self) {
        if let Err(error) = self.store.save(&self.profile) {
            let message = match self.store.problem() {
                Some(problem) if !problem.is_empty() => problem.to_string(),
                _ => format!("Could not save preferences: {error}"),
            };
            self.set_feedback(message, true);
        }
    }

    pub(crate) fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        if matches!(page, Page::Repositories | Page::Dashboard) {
            self.refresh_coverage(cx);
            self.recompute_filtered();
        }
        self.set_feedback(String::new(), false);
        self.open_dropdown = None;
        self.focus_for_page(window, cx);
        cx.notify();
    }

    fn focus_for_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = match self.page {
            Page::Connect if self.account.is_none() => {
                Some(self.token_input.read(cx).focus_handle_ref())
            }
            Page::Repositories => Some(self.search_input.read(cx).focus_handle_ref()),
            _ => None,
        };
        if let Some(handle) = handle {
            window.focus(&handle, cx);
        }
    }

    pub(crate) fn repo_at_filtered(&self, filtered_index: usize) -> Option<&GitHubRepo> {
        let account = self.account.as_ref()?;
        let index = self.filtered.get(filtered_index)?;
        account.repos.get(*index)
    }

    pub(crate) fn recompute_filtered(&mut self) {
        let Some(account) = self.account.as_ref() else {
            self.filtered.clear();
            return;
        };
        self.filtered = filter_repos(
            &account.repos,
            &self.query,
            gosh_services::timeutil::now_unix(),
            Some(&self.backed_up),
        )
        .iter()
        .filter_map(|repo| self.repo_index_by_id.get(&repo.id).copied())
        .collect();
    }

    /// Re-scan which repositories already have a local backup at
    /// the current destination (`stat`s per planned path). Runs on
    /// GPUI's background executor: this fires on every destination
    /// keystroke, and filesystem probing (especially on slow or
    /// network mounts) must never block the UI thread. (A raw
    /// std::thread + channel works in production but wakes
    /// foreground tasks cross-thread, which GPUI's test scheduler
    /// aborts on — the executor is the portable path.) Results
    /// apply only if no newer scan was requested in the meantime.
    pub(crate) fn refresh_coverage(&mut self, cx: &mut Context<Self>) {
        self.coverage_generation += 1;
        let generation = self.coverage_generation;
        let Some(account) = self.account.as_ref() else {
            self.backed_up = std::collections::HashSet::new();
            return;
        };
        if account.repos.is_empty() {
            self.backed_up = std::collections::HashSet::new();
            return;
        }
        let repos = account.repos.clone();
        let options = self.options.clone();
        let scan =
            cx.background_spawn(async move { gosh_core::plan::backed_up_ids(&repos, &options) });
        cx.spawn(async move |this, cx| {
            let ids = scan.await;
            let _ = this.update(cx, |this, cx| {
                if generation == this.coverage_generation {
                    this.backed_up = ids;
                    this.recompute_filtered();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn rebuild_repo_index(&mut self) {
        self.repo_index_by_id.clear();
        if let Some(account) = self.account.as_ref() {
            for (index, repo) in account.repos.iter().enumerate() {
                self.repo_index_by_id.insert(repo.id, index);
            }
        }
        self.recompute_filtered();
    }

    /// Bumps the auth generation and cancels any in-flight
    /// account load from the previous generation.
    fn bump_auth_generation(&mut self) -> u64 {
        self.auth_cancel.store(true, Ordering::Relaxed);
        self.auth_cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.auth_generation += 1;
        self.auth_generation
    }

    pub fn start_login(&mut self, raw: String, window: &mut Window, cx: &mut Context<Self>) {
        let token = raw.trim().to_string();
        if token.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        let generation = self.bump_auth_generation();
        self.set_feedback("Loading your GitHub account…".to_string(), false);

        let (tx, rx) = async_channel::bounded(1);
        let client = GitHubClient::from_env(&token);
        let cancel = Arc::clone(&self.auth_cancel);
        std::thread::spawn(move || {
            let result = fetch_account(&client, &cancel);
            let _ = tx.send_blocking(result);
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = match rx.recv().await {
                Ok(result) => result,
                Err(_) => Err("Connection to GitHub failed.".to_string()),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.finish_login(generation, token, result, window, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_login(
        &mut self,
        generation: u64,
        token: String,
        result: gosh_services::ServiceResult<Account>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if generation != self.auth_generation {
            return;
        }
        self.busy = false;
        match result {
            Err(error) => {
                if self.account.is_none() {
                    self.current_token.clear();
                    self.page = Page::Connect;
                    self.token_input.update(cx, |input, cx| {
                        input.set_text("", window, cx);
                    });
                    let handle = self.token_input.read(cx).focus_handle_ref();
                    window.focus(&handle, cx);
                }
                self.set_feedback(error, true);
                cx.notify();
            }
            Ok(mut account) => {
                if let Some(previous) = self.account.as_ref() {
                    account.inherit_unavailable_from(previous);
                }
                let warnings = account.warnings.join("\n");
                let live_ids: HashSet<i64> = account.repos.iter().map(|repo| repo.id).collect();
                self.selected.retain(|id| live_ids.contains(id));
                self.account = Some(account);
                self.current_token.clone_from(&token);
                self.profile.set_token(Some(token));
                // Do not keep the typed secret in the input widget.
                self.token_input.update(cx, |input, cx| {
                    input.set_text("", window, cx);
                });
                self.page = Page::Dashboard;
                let root = self.root_focus.clone();
                window.focus(&root, cx);
                self.device = None;
                let has_warnings = !warnings.is_empty();
                self.set_feedback(warnings, has_warnings);
                self.rebuild_repo_index();
                self.refresh_coverage(cx);
                self.recompute_filtered();
                self.persist();
                cx.notify();
            }
        }
    }

    fn auth_failure(&mut self, reason: String, cx: &mut Context<Self>) {
        self.device = None;
        self.busy = false;
        self.set_feedback(reason, true);
        cx.notify();
    }

    fn auth_still_current(&self, generation: u64) -> bool {
        generation == self.auth_generation && self.device.is_some()
    }

    pub fn start_oauth(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let generation = self.bump_auth_generation();
        self.set_feedback(String::new(), false);

        let (tx, rx) = async_channel::bounded(1);
        let client = GitHubClient::from_env("");
        std::thread::spawn(move || {
            let _ = tx.send_blocking(request_device_code(&client));
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = match rx.recv().await {
                Ok(result) => result,
                Err(_) => Err("Device authorization failed.".to_string()),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if generation != this.auth_generation {
                    return;
                }
                match result {
                    Ok(code) => {
                        let deadline_millis = now_unix_millis()
                            .saturating_add((code.expires_in as i64).saturating_mul(1000));
                        let interval = code.interval.max(1);
                        this.device = Some(DeviceSession {
                            code,
                            deadline_millis,
                        });
                        cx.notify();
                        this.spawn_oauth_poller(generation, interval, window, cx);
                        this.spawn_oauth_ticker(generation, window, cx);
                    }
                    Err(error) => this.auth_failure(error, cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn spawn_oauth_ticker(&mut self, generation: u64, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            // The countdown label has one-second granularity; only
            // invalidate when the displayed second actually flips
            // instead of re-rendering the whole app twice a second.
            let mut last_label = String::new();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let label = this.update_in(cx, |this, _window, _cx| {
                    this.auth_still_current(generation)
                        .then(|| this.device_expiry_label())
                });
                match label {
                    Ok(Some(label)) => {
                        if label != last_label {
                            last_label = label;
                            let _ = this.update_in(cx, |_this, _window, cx| cx.notify());
                        }
                    }
                    _ => break,
                }
            }
        })
        .detach();
    }

    fn spawn_oauth_poller(
        &mut self,
        generation: u64,
        interval_secs: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.device.clone() else {
            return;
        };
        let device_code = session.code.device_code.clone();
        let deadline = session.deadline_millis;
        cx.spawn_in(window, async move |this, cx| {
            let mut interval = interval_secs.max(1);
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(interval))
                    .await;
                let current = this
                    .update_in(cx, |this, _window, _cx| this.auth_still_current(generation))
                    .unwrap_or(false);
                if !current {
                    return;
                }
                if now_unix_millis() >= deadline {
                    break;
                }
                let (tx, rx): (
                    async_channel::Sender<gosh_services::ServiceResult<PollOutcome>>,
                    Receiver<gosh_services::ServiceResult<PollOutcome>>,
                ) = async_channel::bounded(1);
                let code = device_code.clone();
                std::thread::spawn(move || {
                    let client = GitHubClient::from_env("");
                    let _ = tx.send_blocking(poll_for_token(&client, &code));
                });
                let outcome = match rx.recv().await {
                    Ok(outcome) => outcome,
                    Err(_) => Err("Connection to GitHub failed.".to_string()),
                };
                let current = this
                    .update_in(cx, |this, _window, _cx| this.auth_still_current(generation))
                    .unwrap_or(false);
                if !current {
                    return;
                }
                match outcome {
                    Ok(PollOutcome::Token(token)) => {
                        let _ = this.update_in(cx, |this, window, cx| {
                            this.busy = false;
                            this.device = None;
                            this.start_login(token, window, cx);
                        });
                        return;
                    }
                    Ok(PollOutcome::Pending) => {}
                    Ok(PollOutcome::SlowDown) => interval += 5,
                    Err(error) => {
                        let _ = this.update_in(cx, |this, _window, cx| {
                            this.auth_failure(error, cx);
                        });
                        return;
                    }
                }
            }
            let _ = this.update_in(cx, |this, _window, cx| {
                if this.auth_still_current(generation) {
                    this.auth_failure("Device code expired. Request a new code.".to_string(), cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn device_code(&self) -> Option<&DeviceCode> {
        self.device.as_ref().map(|session| &session.code)
    }

    pub(crate) fn device_expiry_label(&self) -> String {
        match &self.device {
            Some(session) => {
                gosh_core::format::expiry_text(session.deadline_millis - now_unix_millis())
            }
            None => String::new(),
        }
    }

    fn change_auth_method(
        &mut self,
        method: AuthMethod,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.bump_auth_generation();
        self.busy = false;
        self.device = None;
        self.auth_method = method;
        self.go(Page::Connect, window, cx);
    }

    fn logout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.profile.token().map(str::to_string);
        self.profile.set_token(None);
        if let Err(error) = self.store.save(&self.profile) {
            self.profile.set_token(previous);
            let _ = error;
            self.set_feedback("Could not remove the saved token.".to_string(), true);
            cx.notify();
            return;
        }
        self.bump_auth_generation();
        self.busy = false;
        self.current_token.clear();
        self.account = None;
        self.selected.clear();
        self.snapshot = EngineSnapshot::default();
        self.device = None;
        // Godot keeps the sort field/direction across disconnects.
        let (sort, descending) = (self.query.sort, self.query.descending);
        self.query = RepoQuery::default();
        self.query.sort = sort;
        self.query.descending = descending;
        self.search_input.update(cx, |input, cx| {
            input.set_text("", window, cx);
        });
        self.token_input.update(cx, |input, cx| {
            input.set_text("", window, cx);
        });
        self.filtered.clear();
        self.repo_index_by_id.clear();
        // Release per-repo caches retained from the session (assign
        // fresh containers so the old allocations are freed, not
        // just cleared): verify rows, coverage set, open detail.
        self.verify_rows = Vec::new();
        self.backed_up = std::collections::HashSet::new();
        self.detail = None;
        self.go(Page::Connect, window, cx);
    }

    fn browse_folder(&mut self, for_default: bool, window: &mut Window, cx: &mut Context<Self>) {
        let purpose = if for_default {
            FolderPurpose::DefaultFolder
        } else {
            FolderPurpose::Destination
        };
        self.browse_for(purpose, window, cx);
    }

    fn browse_for(&mut self, purpose: FolderPurpose, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = match purpose {
            FolderPurpose::ExportHistory => "Select folder for backup-history.csv",
            FolderPurpose::RestoreInto => "Select folder to restore into",
            _ => "Select backup destination",
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = receiver.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        this.folder_chosen(purpose, path, window, cx);
                    }
                }
                Ok(Ok(None)) => {}
                Ok(Err(error)) => {
                    this.set_feedback(error.to_string(), true);
                    cx.notify();
                }
                Err(_) => {}
            });
        })
        .detach();
    }

    fn folder_chosen(
        &mut self,
        purpose: FolderPurpose,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match purpose {
            FolderPurpose::DefaultFolder => {
                self.profile.settings.default_backup_location = path.to_string_lossy().into_owned();
                self.persist();
            }
            FolderPurpose::Destination => {
                let text = path.to_string_lossy().into_owned();
                self.options.destination.clone_from(&text);
                self.destination_input.update(cx, |input, cx| {
                    input.set_text(text, window, cx);
                });
                self.refresh_coverage(cx);
                self.recompute_filtered();
            }
            FolderPurpose::ExportHistory => {
                let file = path.join("backup-history.csv");
                let csv = gosh_core::profile::history_csv(&self.profile.backup_history);
                match std::fs::write(&file, csv) {
                    Ok(()) => {
                        self.set_feedback(format!("History exported to {}", file.display()), false)
                    }
                    Err(error) => {
                        self.set_feedback(format!("Could not export history: {error}"), true)
                    }
                }
            }
            FolderPurpose::RestoreInto => {
                let Some((local, name, clone_url)) = self.pending_restore.take() else {
                    return;
                };
                let target = path.join(&name);
                self.set_feedback(format!("Restoring {name}…"), false);
                self.restore_running = true;
                cx.notify();
                let (tx, rx) = async_channel::bounded::<Result<PathBuf, String>>(1);
                std::thread::spawn(move || {
                    let result =
                        gosh_services::backup::restore_backup(&local, &target, Some(&clone_url));
                    let _ = tx.send_blocking(result);
                });
                cx.spawn_in(window, async move |this, cx| {
                    if let Ok(result) = rx.recv().await {
                        let _ = this.update_in(cx, |this, _window, cx| {
                            this.restore_running = false;
                            match result {
                                Ok(path) => this
                                    .set_feedback(format!("Restored to {}", path.display()), false),
                                Err(error) => this.set_feedback(error, true),
                            }
                            if this.quit_after_restore {
                                cx.quit();
                                return;
                            }
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn apply_backup_preset(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(preset) = self
            .profile
            .settings
            .backup_presets
            .iter()
            .find(|preset| preset.name == name)
            .cloned()
        else {
            return;
        };
        let destination = preset
            .options
            .destination
            .clone()
            .filter(|dest| !dest.is_empty())
            .unwrap_or_else(|| self.profile.settings.default_backup_location.clone());
        self.options = preset.options.resolve(&destination);
        let dest_text = self.options.destination.clone();
        self.destination_input.update(cx, |input, cx| {
            input.set_text(dest_text, window, cx);
        });
        let excludes_text = self.options.exclude_patterns.join(", ");
        self.excludes_input.update(cx, |input, cx| {
            input.set_text(excludes_text, window, cx);
        });
        let mut matched = 0;
        self.selected.clear();
        if let Some(account) = self.account.as_ref() {
            for repo in &account.repos {
                if preset.repos.iter().any(|name| name == &repo.full_name) {
                    self.selected.insert(repo.id);
                    matched += 1;
                }
            }
        }
        self.applied_backup_preset = Some(preset.name.clone());
        self.plan_preview = None;
        self.refresh_coverage(cx);
        self.recompute_filtered();
        self.set_feedback(
            format!(
                "Backup preset \"{}\" applied — {matched} repositories selected.",
                preset.name
            ),
            false,
        );
        cx.notify();
    }

    pub(crate) fn save_backup_preset(&mut self, cx: &mut Context<Self>) {
        let name = self.backup_preset_name_input.read(cx).text();
        let name = name.trim();
        if name.is_empty() {
            self.set_feedback("Give the backup preset a name first.".to_string(), true);
            cx.notify();
            return;
        }
        let mut repos: Vec<String> = Vec::new();
        if let Some(account) = self.account.as_ref() {
            for repo in &account.repos {
                if self.selected.contains(&repo.id) {
                    repos.push(repo.full_name.clone());
                }
            }
        }
        let preset = gosh_core::profile::BackupPreset {
            name: name.to_string(),
            options: self.options.to_stored(),
            repos,
            extra: Default::default(),
        };
        let count = preset.repos.len();
        if let Some(existing) = self
            .profile
            .settings
            .backup_presets
            .iter_mut()
            .find(|preset| preset.name == name)
        {
            let extra = existing.extra.clone();
            *existing = preset;
            existing.extra = extra;
        } else {
            self.profile.settings.backup_presets.push(preset);
        }
        self.applied_backup_preset = Some(name.to_string());
        self.show_save_backup_preset = false;
        self.persist();
        self.set_feedback(
            format!("Backup preset \"{name}\" saved ({count} repositories)."),
            false,
        );
        cx.notify();
    }

    pub(crate) fn apply_auto_time(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = text.trim();
        let valid = text.split_once(':').is_some_and(|(h, m)| {
            h.parse::<u32>().is_ok_and(|h| h < 24)
                && m.len() == 2
                && m.parse::<u32>().is_ok_and(|m| m < 60)
        });
        if valid {
            self.profile.settings.auto_backup.time = text.to_string();
            self.persist();
            self.set_feedback("Auto-backup time saved.".to_string(), false);
        } else {
            self.set_feedback(
                "Enter the auto-backup time as HH:MM (UTC), then press Enter.".to_string(),
                true,
            );
        }
        cx.notify();
    }

    fn check_auto_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.account.is_none() || self.busy || self.backup_running || self.verify_running {
            return;
        }
        if !self
            .profile
            .settings
            .auto_backup
            .is_due(gosh_services::timeutil::now_unix())
        {
            return;
        }
        let options = self.profile.settings.starting_options();
        if options.destination.is_empty() {
            return;
        }
        self.options = options;
        let dest_text = self.options.destination.clone();
        self.destination_input.update(cx, |input, cx| {
            input.set_text(dest_text, window, cx);
        });
        // Auto-backup covers every repository, but it must not
        // silently replace the user's own selection: start_backup
        // snapshots the batch synchronously, so restore right after.
        let user_selection = std::mem::take(&mut self.selected);
        if let Some(account) = self.account.as_ref() {
            self.selected = account.repos.iter().map(|repo| repo.id).collect();
        }
        self.start_backup(window, cx);
        self.selected = user_selection;
        if self.backup_running {
            self.set_feedback("Scheduled auto-backup started.".to_string(), false);
        }
        cx.notify();
    }

    fn toggle_plan_preview(&mut self, cx: &mut Context<Self>) {
        if self.plan_preview.is_some() {
            self.plan_preview = None;
            cx.notify();
            return;
        }
        let Some(account) = self.account.as_ref() else {
            return;
        };
        let batch: Vec<GitHubRepo> = account
            .repos
            .iter()
            .filter(|repo| self.selected.contains(&repo.id) && eligible(repo, &self.options))
            .cloned()
            .collect();
        if let Err(error) = validate_start(&self.options, batch.len()) {
            self.set_feedback(error.to_string(), true);
            cx.notify();
            return;
        }
        let planned = plan(&batch, &self.options);
        let (mut fresh, mut updates, mut blocked) = (0, 0, 0);
        for item in &planned {
            if item.pre_failed.is_some() {
                blocked += 1;
            } else if item.path.exists() {
                updates += 1;
            } else {
                fresh += 1;
            }
        }
        let est_kib: u64 = batch.iter().map(|repo| repo.size).sum();
        let mut text = format!(
            "{fresh} new clones · {updates} updates · {blocked} cannot be placed\nEstimated size ≈ {} (GitHub-reported repository sizes)",
            gosh_core::format::humanize_size(est_kib * 1024)
        );
        if let Some(free) = destination_free_space(&self.options.destination) {
            text += &format!("\nFree space at destination ≈ {free}");
        }
        self.plan_preview = Some(text);
        cx.notify();
    }

    fn start_verify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.verify_running || self.backup_running {
            return;
        }
        if self.options.destination.is_empty() {
            self.set_feedback("Choose a backup destination first.".to_string(), true);
            cx.notify();
            return;
        }
        let Some(account) = self.account.as_ref() else {
            return;
        };
        let repos: Vec<GitHubRepo> = account
            .repos
            .iter()
            .filter(|repo| eligible(repo, &self.options))
            .cloned()
            .collect();
        if repos.is_empty() {
            self.set_feedback("No repositories to verify.".to_string(), true);
            cx.notify();
            return;
        }
        let planned = plan(&repos, &self.options);
        let control = gosh_services::backup::BackupControl::default();
        self.verify_control = Some(control.clone());
        self.verify_rows.clear();
        self.verify_running = true;
        self.backup_tab = BackupTab::Verify;
        self.set_feedback(String::new(), false);
        cx.notify();

        // Bounded(1): intermediate Rows are droppable (consumer
        // replaces `verify_rows` wholesale), so try_send drop-newest
        // coalescing caps queue retention at one payload; the queued
        // (older) payload is delivered next and state converges on
        // the following emits. The terminal Done is
        // reliable via send_blocking (Err only if receiver dropped).
        let (tx, rx) = async_channel::bounded::<VerifyEvent>(1);
        std::thread::spawn(move || {
            let tx_rows = tx.clone();
            let rows = gosh_services::backup::verify_backups(&planned, &control, move |rows| {
                let _ = tx_rows.try_send(VerifyEvent::Rows(rows));
            });
            // Reliable final rows: the last try_send above may have
            // been dropped when the slot still held a stale payload,
            // and the Done handler does not refetch rows. Blocking
            // sends fall out with Err if the receiver is gone.
            let _ = tx.send_blocking(VerifyEvent::Rows(rows));
            let _ = tx.send_blocking(VerifyEvent::Done);
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                match event {
                    VerifyEvent::Rows(rows) => {
                        let _ = this.update_in(cx, |this, _window, cx| {
                            this.verify_rows = rows;
                            cx.notify();
                        });
                    }
                    VerifyEvent::Done => {
                        let _ = this.update_in(cx, |this, _window, cx| {
                            this.verify_running = false;
                            this.verify_control = None;
                            this.refresh_coverage(cx);
                            this.recompute_filtered();
                            if this.quit_after_verify {
                                cx.quit();
                                return;
                            }
                            cx.notify();
                        });
                    }
                }
            }
            // Worker thread died without finishing: never stay wedged.
            let _ = this.update_in(cx, |this, _window, cx| {
                if this.verify_running {
                    this.verify_running = false;
                    this.verify_control = None;
                    this.set_feedback("Verification stopped unexpectedly.".to_string(), true);
                    if this.quit_after_verify {
                        cx.quit();
                        return;
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn start_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.backup_running {
            return;
        }
        let Some(account) = self.account.as_ref() else {
            return;
        };
        let batch: Vec<GitHubRepo> = account
            .repos
            .iter()
            .filter(|repo| self.selected.contains(&repo.id) && eligible(repo, &self.options))
            .cloned()
            .collect();
        if let Err(error) = validate_start(&self.options, batch.len()) {
            self.set_feedback(error.to_string(), true);
            cx.notify();
            return;
        }
        self.backup_tab = BackupTab::Progress;
        self.set_feedback(String::new(), false);
        self.open_dropdown = None;

        let planned = plan(&batch, &self.options);
        let options = self.options.clone();
        let token = self.current_token.clone();
        let control = gosh_services::backup::BackupControl::default();
        self.backup_control = Some(control.clone());
        self.backup_running = true;
        self.snapshot = EngineSnapshot {
            rows: planned
                .iter()
                .map(|item| gosh_services::backup::BackupRow {
                    repo_id: item.repo.id,
                    full_name: item.repo.full_name.clone(),
                    status: if item.pre_failed.is_some() {
                        gosh_services::backup::RowStatus::Failed
                    } else {
                        gosh_services::backup::RowStatus::Queued
                    },
                    error: item.pre_failed.clone().unwrap_or_default(),
                })
                .collect(),
            message: String::new(),
            paused: false,
            running: true,
            started_millis: now_unix_millis(),
        };
        cx.notify();

        // Bounded(1): intermediate Snapshots are droppable
        // (consumer replaces `snapshot` wholesale), so try_send
        // drop-newest coalescing caps retention at one payload. The
        // terminal Finished is reliable via send_blocking.
        let (tx, rx) = async_channel::bounded::<BackupEvent>(1);
        std::thread::spawn(move || {
            let tx_snapshots = tx.clone();
            let entry = run_backup(planned, options, token, control, move |snapshot| {
                // The engine always sends a last snapshot with
                // running == false; that one carries final row
                // statuses and must not be dropped, unlike the
                // intermediate coalescing snapshots.
                if snapshot.running {
                    let _ = tx_snapshots.try_send(BackupEvent::Snapshot(snapshot));
                } else {
                    let _ = tx_snapshots.send_blocking(BackupEvent::Snapshot(snapshot));
                }
            });
            let _ = tx.send_blocking(BackupEvent::Finished(entry));
        });

        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                match event {
                    BackupEvent::Snapshot(snapshot) => {
                        let _ = this.update_in(cx, |this, _window, cx| {
                            this.snapshot = snapshot;
                            cx.notify();
                        });
                    }
                    BackupEvent::Finished(entry) => {
                        let _ = this.update_in(cx, |this, _window, cx| {
                            this.backup_finished(entry, cx);
                        });
                        break;
                    }
                }
            }
            // If the engine thread died without a Finished event,
            // never leave the app believing a backup still runs
            // (that would block new backups and window close).
            let _ = this.update_in(cx, |this, _window, cx| {
                if this.backup_running {
                    this.backup_running = false;
                    this.backup_control = None;
                    this.set_feedback("Backup stopped unexpectedly.".to_string(), true);
                    // A pending Stop-and-quit must still quit even
                    // when the engine died without finishing.
                    if this.quit_after_backup {
                        cx.quit();
                        return;
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn backup_finished(&mut self, entry: HistoryEntry, cx: &mut Context<Self>) {
        self.backup_running = false;
        // The final engine snapshot (running=false) may have been
        // dropped by the bounded(1) channel; clear the flag here so
        // the view never shows a finished run as still running.
        self.snapshot.running = false;
        self.refresh_coverage(cx);
        self.recompute_filtered();
        self.backup_control = None;
        let status = entry.status();
        let count = usize::try_from(entry.repo_count()).unwrap_or(0);
        self.profile.push_history(entry);
        if self.profile.settings.auto_backup.enabled {
            self.profile.settings.auto_backup.last_run =
                Some(gosh_services::timeutil::utc_now_iso_z());
        }
        self.persist();
        if self.profile.settings.notifications {
            gosh_services::notify::backup_finished(&status, count);
        }
        if self.quit_after_backup {
            cx.quit();
            return;
        }
        cx.notify();
    }

    /// Window-close interception (Godot `_close_requested`). Returns
    /// false to keep the window open while work that owns child
    /// processes (backup clones, verify fsck, restore clone) runs,
    /// so quitting cannot orphan them mid-operation.
    pub fn should_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.backup_running {
            if !self.quit_after_backup {
                self.confirm = Some(ConfirmKind::StopAndQuit);
                cx.notify();
            }
            return false;
        }
        if self.verify_running {
            // No dialog: verification is read-only and cancels
            // quickly (fsck is killed via the cancel flag).
            if let Some(control) = &self.verify_control {
                control.cancel.store(true, Ordering::Relaxed);
            }
            self.quit_after_verify = true;
            cx.notify();
            return false;
        }
        if self.restore_running {
            self.quit_after_restore = true;
            self.set_feedback("Finishing restore before quitting…".to_string(), false);
            cx.notify();
            return false;
        }
        true
    }

    pub(crate) fn backup_cancel_requested(&self) -> bool {
        self.backup_control
            .as_ref()
            .is_some_and(|control| control.cancel.load(Ordering::Relaxed))
    }
}

/// Approximate free space at the destination (Unix `df` only;
/// `None` when unknown so the preview simply omits the line).
#[cfg(unix)]
fn destination_free_space(destination: &str) -> Option<String> {
    let mut path = PathBuf::from(destination);
    while !path.exists() {
        if !path.pop() {
            return None;
        }
    }
    let output = std::process::Command::new("df")
        .args(["-Pk", &path.to_string_lossy()])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().nth(1)?;
    let avail_kib: u64 = line.split_whitespace().nth(3)?.parse().ok()?;
    Some(gosh_core::format::humanize_size(avail_kib * 1024))
}

#[cfg(not(unix))]
fn destination_free_space(_destination: &str) -> Option<String> {
    None
}

pub fn palette_for(profile: &Profile, window: &Window) -> Palette {
    let system_dark = Some(theme::appearance_is_dark(window.appearance()));
    if profile.settings.is_light(system_dark) {
        Palette::light()
    } else {
        Palette::dark()
    }
}

impl AppView {
    /// Opens a server-supplied URL in the browser. Only `https://`
    /// is handed to the OS handler — a configured or compromised
    /// endpoint must not be able to make a click open a `file:` or
    /// custom-scheme URL.
    fn open_external(&mut self, url: &str, cx: &mut Context<Self>) {
        if url.starts_with("https://") {
            cx.open_url(url);
        } else {
            self.set_feedback("That link could not be opened.".to_string(), true);
            cx.notify();
        }
    }

    pub(crate) fn dispatch(
        &mut self,
        action: UiAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Modal guard: while a confirmation dialog is open, background
        // controls (mouse or keyboard) must not act — Godot uses a
        // native modal ConfirmationDialog for these.
        if self.confirm.is_some()
            && !matches!(action, UiAction::CancelDialog | UiAction::ConfirmDialog)
        {
            return;
        }
        match action {
            UiAction::Navigate(page) => self.go(page, window, cx),
            UiAction::SetAuthMethod(method) => self.change_auth_method(method, window, cx),
            UiAction::Connect => {
                let raw = self.token_input.read(cx).text();
                self.start_login(raw, window, cx);
            }
            UiAction::OpenUrl(url) => self.open_external(&url, cx),
            UiAction::StartOAuth => self.start_oauth(window, cx),
            UiAction::CopyDeviceCode => {
                if let Some(code) = self.device_code().map(|code| code.user_code.clone()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(code));
                }
            }
            UiAction::OpenDeviceVerification => {
                let url = self
                    .device_code()
                    .map(|code| code.verification_uri.clone())
                    .unwrap_or_else(|| "https://github.com/login/device".to_string());
                self.open_external(&url, cx);
            }
            UiAction::CancelOAuth => {
                let method = self.auth_method;
                self.change_auth_method(method, window, cx);
            }
            UiAction::RefreshAccount => {
                let token = self.current_token.clone();
                self.start_login(token, window, cx);
            }
            UiAction::AskConfirm(kind) => {
                self.confirm = Some(kind);
                self.return_focus = window.focused(cx);
                let handle = self.dialog_cancel_focus.clone();
                window.focus(&handle, cx);
                cx.notify();
            }
            UiAction::CancelDialog => {
                self.confirm = None;
                self.restore_focus(window, cx);
                cx.notify();
            }
            UiAction::ConfirmDialog => {
                let Some(kind) = self.confirm.take() else {
                    return;
                };
                // Confirming usually navigates or quits; only the
                // in-place outcomes restore the invoker's focus.
                if matches!(kind, ConfirmKind::ClearHistory) {
                    self.restore_focus(window, cx);
                } else {
                    self.return_focus = None;
                }
                match kind {
                    ConfirmKind::Disconnect => self.logout(window, cx),
                    ConfirmKind::ClearHistory => {
                        self.profile.backup_history.clear();
                        self.persist();
                        cx.notify();
                    }
                    ConfirmKind::StopAndQuit => {
                        self.quit_after_backup = true;
                        if let Some(control) = &self.backup_control {
                            control.cancel.store(true, Ordering::Relaxed);
                        }
                        self.backup_tab = BackupTab::Progress;
                        self.page = Page::Backup;
                        cx.notify();
                    }
                }
            }
            UiAction::SelectFiltered => {
                let ids: Vec<i64> = self
                    .filtered
                    .iter()
                    .filter_map(|index| {
                        self.account.as_ref()?.repos.get(*index).map(|repo| repo.id)
                    })
                    .collect();
                self.selected.extend(ids);
                cx.notify();
            }
            UiAction::SelectRecent => {
                let now = gosh_services::timeutil::now_unix();
                let mut ids = Vec::new();
                if let Some(account) = self.account.as_ref() {
                    for index in &self.filtered {
                        if let Some(repo) = account.repos.get(*index)
                            && gosh_core::filter::pushed_within(
                                repo,
                                gosh_core::filter::RECENT_PUSH_WINDOW_SECS,
                                now,
                            )
                        {
                            ids.push(repo.id);
                        }
                    }
                }
                self.selected.extend(ids);
                cx.notify();
            }
            UiAction::ClearSelection => {
                self.selected.clear();
                cx.notify();
            }
            UiAction::ToggleDescending => {
                self.query.descending = !self.query.descending;
                self.recompute_filtered();
                cx.notify();
            }
            UiAction::ToggleRepo(id) => {
                if !self.selected.remove(&id) {
                    self.selected.insert(id);
                }
                cx.notify();
            }
            UiAction::ToggleDropdown(kind) => {
                self.open_dropdown = if self.open_dropdown == Some(kind) {
                    None
                } else {
                    Some(kind)
                };
                cx.notify();
            }
            UiAction::Pick(kind, value) => self.pick(kind, value, window, cx),
            UiAction::SetBackupTab(tab) => {
                self.backup_tab = tab;
                self.set_feedback(String::new(), false);
                self.page = Page::Backup;
                cx.notify();
            }
            UiAction::BrowseDestination => self.browse_folder(false, window, cx),
            UiAction::BrowseDefaultFolder => self.browse_folder(true, window, cx),
            UiAction::StepConcurrent(delta) => {
                self.options.max_concurrent =
                    (i32::from(self.options.max_concurrent) + delta).clamp(1, 8) as u8;
                cx.notify();
            }
            UiAction::StepCompression(delta) => {
                self.options.zip_compression =
                    (i32::from(self.options.zip_compression) + delta).clamp(0, 9) as u8;
                cx.notify();
            }
            UiAction::ToggleIncludeForks => {
                self.options.include_forks = !self.options.include_forks;
                cx.notify();
            }
            UiAction::ToggleIncludeArchived => {
                self.options.include_archived = !self.options.include_archived;
                cx.notify();
            }
            UiAction::ToggleCreateZip => {
                self.options.create_zip = !self.options.create_zip;
                cx.notify();
            }
            UiAction::ToggleNotifications => {
                self.profile.settings.notifications = !self.profile.settings.notifications;
                self.persist();
                cx.notify();
            }
            UiAction::StartBackup => self.start_backup(window, cx),
            UiAction::StopBackup => {
                if let Some(control) = &self.backup_control {
                    control.cancel.store(true, Ordering::Relaxed);
                }
                cx.notify();
            }
            UiAction::SetViewMode(mode) => {
                self.profile.settings.repo_view_mode = mode;
                self.persist();
                cx.notify();
            }
            UiAction::ToggleColumn(column) => {
                let columns = &mut self.profile.settings.repo_columns;
                if let Some(pos) = columns.iter().position(|c| *c == column) {
                    if columns.len() > 1 {
                        columns.remove(pos);
                    }
                } else {
                    columns.push(column);
                    columns.sort_by_key(|c| {
                        gosh_core::profile::REPO_COLUMNS
                            .iter()
                            .position(|known| known == c)
                            .unwrap_or(usize::MAX)
                    });
                }
                self.persist();
                cx.notify();
            }
            UiAction::ToggleSaveBackupPreset => {
                self.show_save_backup_preset = !self.show_save_backup_preset;
                if self.show_save_backup_preset {
                    let handle = self.backup_preset_name_input.read(cx).focus_handle_ref();
                    window.focus(&handle, cx);
                }
                cx.notify();
            }
            UiAction::SaveBackupPreset => self.save_backup_preset(cx),
            UiAction::DeleteBackupPreset => {
                if let Some(name) = self.applied_backup_preset.take() {
                    self.profile
                        .settings
                        .backup_presets
                        .retain(|preset| preset.name != name);
                    self.persist();
                    self.set_feedback(format!("Backup preset \"{name}\" deleted."), false);
                    cx.notify();
                }
            }
            UiAction::TogglePauseBackup => {
                if let Some(control) = &self.backup_control {
                    let now = !control.paused.load(Ordering::Relaxed);
                    control.paused.store(now, Ordering::Relaxed);
                }
                cx.notify();
            }
            UiAction::RetryFailed => {
                let failed: std::collections::HashSet<i64> = self
                    .snapshot
                    .rows
                    .iter()
                    .filter(|row| row.status == gosh_services::backup::RowStatus::Failed)
                    .map(|row| row.repo_id)
                    .collect();
                if !failed.is_empty() && !self.backup_running {
                    self.selected = failed;
                    self.start_backup(window, cx);
                }
            }
            UiAction::PreviewPlan => self.toggle_plan_preview(cx),
            UiAction::StartVerify => self.start_verify(window, cx),
            UiAction::StopVerify => {
                if let Some(control) = &self.verify_control {
                    control.cancel.store(true, Ordering::Relaxed);
                }
                cx.notify();
            }
            UiAction::ExportHistory => {
                if self.profile.backup_history.is_empty() {
                    self.set_feedback("No backup history to export yet.".to_string(), true);
                    cx.notify();
                } else {
                    self.browse_for(FolderPurpose::ExportHistory, window, cx);
                }
            }
            UiAction::RestoreRepo => {
                if let Some(detail) = &self.detail
                    && detail.local_exists
                {
                    self.pending_restore = Some((
                        detail.local_path.clone(),
                        detail.repo.name.clone(),
                        detail.repo.clone_url.clone(),
                    ));
                    self.browse_for(FolderPurpose::RestoreInto, window, cx);
                }
            }
            UiAction::ToggleAutoBackup => {
                self.profile.settings.auto_backup.enabled =
                    !self.profile.settings.auto_backup.enabled;
                self.persist();
                cx.notify();
            }
            UiAction::OpenFolder(path) => cx.open_with_system(&path),
            UiAction::ToggleSavePreset => {
                self.show_save_preset = !self.show_save_preset;
                if self.show_save_preset {
                    let handle = self.preset_name_input.read(cx).focus_handle_ref();
                    window.focus(&handle, cx);
                }
                cx.notify();
            }
            UiAction::SavePreset => self.save_preset(cx),
            UiAction::DeletePreset => self.delete_preset(cx),
            UiAction::ShowRepoDetail(id) => self.show_repo_detail(id, window, cx),
            UiAction::CloseRepoDetail => {
                self.detail = None;
                self.restore_focus(window, cx);
                cx.notify();
            }
            UiAction::CopyText(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.set_feedback("Copied to clipboard.".to_string(), false);
                cx.notify();
            }
        }
    }

    fn pick(
        &mut self,
        kind: DropdownKind,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_dropdown = None;
        match kind {
            DropdownKind::Owner => self.query.owner = value,
            DropdownKind::Language => self.query.language = value,
            DropdownKind::Visibility => {
                self.query.visibility = match value.as_str() {
                    "Public" => gosh_core::filter::VisibilityFilter::Public,
                    "Private" => gosh_core::filter::VisibilityFilter::Private,
                    _ => gosh_core::filter::VisibilityFilter::All,
                }
            }
            DropdownKind::Sort => {
                self.query.sort = match value.as_str() {
                    "Name" => gosh_core::filter::SortKey::Name,
                    "Stars" => gosh_core::filter::SortKey::Stars,
                    "Size" => gosh_core::filter::SortKey::Size,
                    _ => gosh_core::filter::SortKey::Updated,
                }
            }
            DropdownKind::CloneType => self.options.clone_type = value,
            DropdownKind::SplitBy => self.options.split_by = value,
            DropdownKind::Theme => {
                self.profile.settings.theme = value;
                self.persist();
                self.refresh_palette(window, cx);
            }
            DropdownKind::Preset => self.apply_preset(&value, window, cx),
            DropdownKind::BackupPreset => self.apply_backup_preset(&value, window, cx),
            DropdownKind::AutoSchedule => {
                self.profile.settings.auto_backup.schedule = match value.as_str() {
                    "Daily" => "daily".to_string(),
                    "Monthly" => "monthly".to_string(),
                    _ => "weekly".to_string(),
                };
                self.persist();
                cx.notify();
            }
        }
        if matches!(
            kind,
            DropdownKind::Owner
                | DropdownKind::Language
                | DropdownKind::Visibility
                | DropdownKind::Sort
        ) {
            self.recompute_filtered();
        }
        cx.notify();
    }

    pub(crate) fn token_connect_disabled(&self, cx: &App) -> bool {
        self.busy || self.token_input.read(cx).is_blank()
    }

    pub(crate) fn create_token_url() -> &'static str {
        TOKEN_URL
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ButtonKind {
    Normal,
    Primary,
}

impl AppView {
    pub(crate) fn button(
        &self,
        cx: &mut Context<Self>,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        kind: ButtonKind,
        disabled: bool,
        action: UiAction,
    ) -> Stateful<gpui::Div> {
        let p = self.palette;
        let click_action = action;
        let id: gpui::ElementId = id.into();
        // Lets GPUI interaction tests find buttons by their string id
        // (recorded only in debug/test frames; a no-op in release).
        let selector = match &id {
            gpui::ElementId::Name(name) => Some(name.to_string()),
            gpui::ElementId::NamedInteger(name, n) => Some(format!("{name}-{n}")),
            _ => None,
        };
        let label: SharedString = label.into();
        let mut el = div()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .h(theme::CONTROL_HEIGHT)
            .px(theme::CONTROL_PADDING)
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::CONTROL_RADIUS)
            .border_1()
            .text_size(px(15.0))
            .child(label);
        if let Some(selector) = selector {
            el = el.debug_selector(move || selector.clone());
        }
        el = match kind {
            ButtonKind::Primary => el.bg(p.accent).border_color(p.accent).text_color(p.ground),
            ButtonKind::Normal => el.bg(p.panel).border_color(p.edge).text_color(p.ink),
        };
        if disabled {
            el.opacity(0.5)
        } else {
            // GPUI: tab_stop alone does not make an element
            // focusable; focusable() is what creates the focus
            // handle Tab navigation and keyboard clicks rely on.
            el.focusable()
                .tab_stop(true)
                .cursor_pointer()
                .hover(move |style| {
                    style.bg(if kind == ButtonKind::Primary {
                        p.accent
                    } else {
                        p.edge
                    })
                })
                .focus_visible(move |style| style.border_2().border_color(p.accent))
                // No manual Enter/Space handling: GPUI synthesizes a
                // click on key-up for focused clickable elements, so
                // dispatching on key-down as well would fire twice.
                .on_click(cx.listener(move |this, _event, window, cx| {
                    this.dispatch(click_action.clone(), window, cx);
                }))
        }
    }

    pub(crate) fn label(
        &self,
        text: impl Into<SharedString>,
        size: f32,
        color: gpui::Hsla,
    ) -> gpui::Div {
        div()
            .text_size(px(size))
            .text_color(color)
            .child(text.into())
    }

    pub(crate) fn card(&self) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .p(theme::CARD_PADDING)
            .rounded(theme::CARD_RADIUS)
            .border_1()
            .border_color(self.palette.edge)
            .bg(self.palette.panel)
    }

    pub(crate) fn checkbox(
        &self,
        cx: &mut Context<Self>,
        id: impl Into<gpui::ElementId>,
        label: &'static str,
        checked: bool,
        action: UiAction,
    ) -> Stateful<gpui::Div> {
        let p = self.palette;
        let click_action = action;
        let id: gpui::ElementId = id.into();
        // Same test-addressability as buttons (see `button`).
        let selector = match &id {
            gpui::ElementId::Name(name) => Some(name.to_string()),
            gpui::ElementId::NamedInteger(name, n) => Some(format!("{name}-{n}")),
            _ => None,
        };
        div()
            .id(id)
            .role(gpui::Role::CheckBox)
            .aria_label(label)
            .aria_toggled(gpui::Toggled::from(checked))
            .when_some(selector, |el, selector| {
                el.debug_selector(move || selector.clone())
            })
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .h(theme::CONTROL_HEIGHT)
            .cursor_pointer()
            .focusable()
            .tab_stop(true)
            .focus_visible(move |style| style.border_2().border_color(p.accent))
            .on_click(cx.listener(move |this, _event, window, cx| {
                this.dispatch(click_action.clone(), window, cx);
            }))
            .child(
                div()
                    .size(px(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(if checked { p.accent } else { p.edge })
                    .bg(if checked { p.accent } else { p.ground })
                    .text_color(p.ground)
                    .text_size(px(14.0))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(div().text_size(px(15.0)).text_color(p.ink).child(label))
    }

    pub(crate) fn dropdown(
        &self,
        cx: &mut Context<Self>,
        id_prefix: &'static str,
        kind: DropdownKind,
        current: String,
        options: Vec<String>,
    ) -> gpui::Stateful<gpui::Div> {
        let p = self.palette;
        let open = self.open_dropdown == Some(kind);
        let mut root = div()
            .id(("dropdown-root", kind as usize))
            .relative()
            .min_w(px(150.0))
            .flex()
            .flex_col();
        // Note: no click-outside dismissal — the menu overflows the
        // root's layout bounds, so an on_mouse_down_out on the root
        // also fires for clicks on the options themselves and would
        // close the menu before the pick registers. Escape, the
        // toggle button, and picking an option close it.
        root = root.child(
            self.button(
                cx,
                id_prefix,
                format!("{current}  ▾"),
                ButtonKind::Normal,
                false,
                UiAction::ToggleDropdown(kind),
            )
            .aria_expanded(open),
        );
        if open {
            let mut menu = div()
                .id(("dropdown-menu", kind as usize))
                .absolute()
                .top(px(42.0))
                .left_0()
                .right_0()
                .max_h(px(260.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .p_1()
                .gap_1()
                .rounded(theme::CONTROL_RADIUS)
                .border_1()
                .border_color(p.edge)
                .bg(p.panel)
                .shadow_lg();
            for (index, value) in options.into_iter().enumerate() {
                let selected = value == current;
                let pick_value = value.clone();
                menu = menu.child(
                    div()
                        .id((id_prefix, index))
                        .role(gpui::Role::MenuItem)
                        .aria_selected(selected)
                        .debug_selector(move || format!("{id_prefix}-option-{index}"))
                        .h(px(32.0))
                        .px_2()
                        .flex()
                        .items_center()
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .focusable()
                        .tab_stop(true)
                        .bg(if selected { p.edge } else { p.panel })
                        .text_color(p.ink)
                        .text_size(px(14.0))
                        .hover(move |style| style.bg(p.edge))
                        .focus_visible(move |style| style.border_2().border_color(p.accent))
                        .on_click(cx.listener(move |this, _event, window, cx| {
                            this.dispatch(UiAction::Pick(kind, pick_value.clone()), window, cx);
                        }))
                        .on_key_down(cx.listener(
                            move |_this, event: &gpui::KeyDownEvent, window, cx| {
                                match event.keystroke.key.as_str() {
                                    // Options are sequential tab stops, so
                                    // focus_next/prev moves within the menu.
                                    "down" => {
                                        window.focus_next(cx);
                                        cx.stop_propagation();
                                    }
                                    "up" => {
                                        window.focus_prev(cx);
                                        cx.stop_propagation();
                                    }
                                    _ => {}
                                }
                            },
                        ))
                        .child(value),
                );
            }
            root = root.child(menu);
        }
        root
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn stepper(
        &self,
        cx: &mut Context<Self>,
        label: &'static str,
        value: u8,
        minus_id: &'static str,
        plus_id: &'static str,
        minus: UiAction,
        plus: UiAction,
        at_min: bool,
        at_max: bool,
    ) -> gpui::Div {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(div().flex_1().text_color(self.palette.ink).child(label))
            .child(self.button(cx, minus_id, "−", ButtonKind::Normal, at_min, minus))
            .child(
                div()
                    .w(px(44.0))
                    .flex()
                    .justify_center()
                    .text_color(self.palette.ink)
                    .child(value.to_string()),
            )
            .child(self.button(cx, plus_id, "+", ButtonKind::Normal, at_max, plus))
    }
}

impl AppView {
    fn on_tab(&mut self, _: &Tab, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm.is_some() {
            // Focus trap: while the modal is open, Tab only cycles
            // between its Cancel and OK buttons.
            let next = if self.dialog_cancel_focus.is_focused(window) {
                self.dialog_confirm_focus.clone()
            } else {
                self.dialog_cancel_focus.clone()
            };
            window.focus(&next, cx);
            return;
        }
        window.focus_next(cx);
    }

    fn on_tab_prev(&mut self, _: &TabPrev, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm.is_some() {
            let prev = if self.dialog_confirm_focus.is_focused(window) {
                self.dialog_cancel_focus.clone()
            } else {
                self.dialog_confirm_focus.clone()
            };
            window.focus(&prev, cx);
            return;
        }
        window.focus_prev(cx);
    }

    fn on_root_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" {
            if self.confirm.is_some() {
                self.confirm = None;
                self.restore_focus(window, cx);
                cx.notify();
            } else if self.detail.is_some() {
                self.detail = None;
                self.restore_focus(window, cx);
                cx.notify();
            } else if self.open_dropdown.is_some() {
                self.open_dropdown = None;
                cx.notify();
            }
        }
    }

    fn feedback_block(&self) -> Option<gpui::Div> {
        if self.feedback.is_empty() {
            return None;
        }
        let color = if self.feedback_error {
            self.palette.danger
        } else {
            self.palette.accent
        };
        let mut block = div().flex().flex_col().gap_1();
        for line in self.feedback.lines() {
            if !line.is_empty() {
                block = block.child(
                    div()
                        .text_size(px(15.0))
                        .text_color(color)
                        .child(line.to_string()),
                );
            }
        }
        Some(block)
    }

    fn confirm_overlay(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let kind = self.confirm?;
        let p = self.palette;
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(hsla(0.0, 0.0, 0.0, 0.45))
                .child(
                    div()
                        .w(px(440.0))
                        .max_w_full()
                        .m_4()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .p(theme::CARD_PADDING)
                        .rounded(theme::CARD_RADIUS)
                        .border_1()
                        .border_color(p.edge)
                        .bg(p.panel)
                        .shadow_lg()
                        .child(
                            div()
                                .text_size(px(20.0))
                                .font_weight(theme::FONT_WEIGHT_HEADING)
                                .text_color(p.ink)
                                .child(kind.title()),
                        )
                        .child(
                            div()
                                .text_size(px(15.0))
                                .text_color(p.muted)
                                .child(kind.body()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap_2()
                                .justify_end()
                                .child(
                                    self.button(
                                        cx,
                                        "dialog-cancel",
                                        "Cancel",
                                        ButtonKind::Normal,
                                        false,
                                        UiAction::CancelDialog,
                                    )
                                    .track_focus(&self.dialog_cancel_focus),
                                )
                                .child(
                                    self.button(
                                        cx,
                                        "dialog-confirm",
                                        "OK",
                                        ButtonKind::Primary,
                                        false,
                                        UiAction::ConfirmDialog,
                                    )
                                    .track_focus(&self.dialog_confirm_focus),
                                ),
                        ),
                ),
        )
    }
}

impl gpui::Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let p = self.palette;
        let connected = self.account.is_some();

        let page_content = match self.page {
            Page::Connect => self.render_connect(window, cx),
            Page::Dashboard => self.render_dashboard(window, cx),
            Page::Repositories => self.render_repositories(window, cx),
            Page::Backup => self.render_backup(window, cx),
            Page::Settings => self.render_settings(window, cx),
            Page::About => self.render_about(window, cx),
        };

        let mut content_column = div().flex().flex_col().gap_4().w_full();
        if let Some(feedback) = self.feedback_block() {
            content_column = content_column.child(feedback);
        }
        content_column = content_column.child(page_content);

        let inner = if self.page == Page::Connect && !connected {
            div()
                .min_h_full()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .p(theme::PAGE_MARGIN)
                .child(div().w_full().max_w(px(640.0)).child(content_column))
        } else {
            div().w_full().p(theme::PAGE_MARGIN).child(content_column)
        };

        let mut main_area = div().relative().flex_1().min_w_0().h_full().flex().child(
            div()
                .id("main-scroll")
                .flex_1()
                .h_full()
                .overflow_y_scroll()
                .child(inner),
        );
        if let Some(drawer) = self.detail_drawer(cx) {
            main_area = main_area.child(drawer);
        }
        if let Some(overlay) = self.confirm_overlay(cx) {
            main_area = main_area.child(overlay);
        }

        let mut layout = div().flex().flex_row().flex_1().min_h_0().w_full();
        if connected {
            layout = layout.child(self.render_sidebar(cx));
        }
        layout = layout.child(main_area);

        div()
            .id("app")
            .key_context("GoshApp")
            .track_focus(&self.root_focus)
            .on_action(cx.listener(Self::on_tab))
            .on_action(cx.listener(Self::on_tab_prev))
            .on_key_down(cx.listener(Self::on_root_key_down))
            .size_full()
            .flex()
            .flex_col()
            .bg(p.ground)
            .text_color(p.ink)
            .font_family(theme::FONT_FAMILY)
            .font_weight(theme::FONT_WEIGHT_NORMAL)
            .text_size(px(16.0))
            .child(layout)
    }
}

#[cfg(test)]
mod interaction_tests {
    use super::*;
    use gosh_core::types::{GitHubOwner, GitHubRepo, GitHubUser};
    use gosh_services::github::Account;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    fn temp_store(test: &str) -> ProfileStore {
        let dir = std::env::temp_dir().join(format!("gosh-app-test-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        ProfileStore::at(dir.join("gosh-github-backup-manager.json"))
    }

    fn repo(id: i64, name: &str) -> GitHubRepo {
        let (language, private, pushed_at) = match id {
            1 => (Some("Rust".to_string()), false, "2026-12-20T00:00:00Z"),
            2 => (Some("Python".to_string()), true, "2024-01-01T00:00:00Z"),
            _ => (None, false, "2026-12-25T00:00:00Z"),
        };
        GitHubRepo {
            id,
            name: name.to_string(),
            full_name: format!("demo/{name}"),
            owner: GitHubOwner {
                login: "demo".to_string(),
                ..Default::default()
            },
            language,
            private,
            pushed_at: Some(pushed_at.to_string()),
            updated_at: pushed_at.to_string(),
            ..Default::default()
        }
    }

    fn open<'a>(
        cx: &'a mut TestAppContext,
        test: &str,
    ) -> (gpui::Entity<AppView>, &'a mut VisualTestContext) {
        let store = temp_store(test);
        cx.add_window_view(|window, cx| AppView::with_store(store, window, cx))
    }

    fn inject_account(view: &gpui::Entity<AppView>, cx: &mut VisualTestContext) {
        let account = Account {
            user: GitHubUser {
                login: "demo".to_string(),
                ..Default::default()
            },
            repos: vec![repo(1, "alpha"), repo(2, "beta"), repo(3, "gamma")],
            orgs: Vec::new(),
            events: Vec::new(),
            warnings: Vec::new(),
            unavailable: Vec::new(),
        };
        view.update(cx, |this, cx| {
            this.account = Some(account);
            this.current_token = "test-token".to_string();
            this.page = Page::Dashboard;
            this.rebuild_repo_index();
            cx.notify();
        });
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("element not found: {selector}"));
        cx.simulate_click(bounds.center(), Modifiers::default());
    }

    #[gpui::test]
    fn connect_tabs_and_token_typing(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, "connect");
        assert_eq!(
            view.read_with(cx, |this, _| this.auth_method),
            AuthMethod::Token
        );

        click(cx, "auth-method-device");
        assert_eq!(
            view.read_with(cx, |this, _| this.auth_method),
            AuthMethod::Device
        );

        click(cx, "auth-method-token");
        assert_eq!(
            view.read_with(cx, |this, _| this.auth_method),
            AuthMethod::Token
        );

        let handle = view.read_with(cx, |this, cx| this.token_input.read(cx).focus_handle_ref());
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.simulate_input("demo-token");
        let text = view.read_with(cx, |this, cx| this.token_input.read(cx).text());
        assert_eq!(text, "demo-token");
    }

    #[gpui::test]
    fn navigation_selection_and_configure(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, "navigation");
        inject_account(&view, cx);

        click(cx, "nav-repositories");
        assert_eq!(view.read_with(cx, |this, _| this.page), Page::Repositories);

        click(cx, "repo-check-0");
        assert_eq!(view.read_with(cx, |this, _| this.selected.len()), 1);

        click(cx, "select-filtered");
        assert_eq!(view.read_with(cx, |this, _| this.selected.len()), 3);

        click(cx, "clear-selection");
        assert_eq!(view.read_with(cx, |this, _| this.selected.len()), 0);

        click(cx, "select-filtered");
        click(cx, "configure-backup");
        assert_eq!(view.read_with(cx, |this, _| this.page), Page::Backup);

        click(cx, "nav-settings");
        assert_eq!(view.read_with(cx, |this, _| this.page), Page::Settings);

        click(cx, "nav-dashboard");
        assert_eq!(view.read_with(cx, |this, _| this.page), Page::Dashboard);
    }

    #[gpui::test]
    fn disconnect_dialog_cancel_and_confirm(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, "disconnect");
        inject_account(&view, cx);

        click(cx, "nav-disconnect");
        assert!(view.read_with(cx, |this, _| this.confirm.is_some()));

        // Background actions are blocked while the dialog is open.
        click(cx, "dialog-cancel");
        assert!(view.read_with(cx, |this, _| this.confirm.is_none()));
        assert!(view.read_with(cx, |this, _| this.account.is_some()));

        click(cx, "nav-disconnect");
        click(cx, "dialog-confirm");
        assert!(view.read_with(cx, |this, _| this.account.is_none()));
        assert_eq!(view.read_with(cx, |this, _| this.page), Page::Connect);
    }

    #[gpui::test]
    fn structured_search_and_presets(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, "presets");
        inject_account(&view, cx);
        click(cx, "nav-repositories");
        assert_eq!(view.read_with(cx, |this, _| this.filtered.len()), 3);

        // Structured query typed into the real search field.
        let handle = view.read_with(cx, |this, cx| this.search_input.read(cx).focus_handle_ref());
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.simulate_input("lang:Rust");
        assert_eq!(view.read_with(cx, |this, _| this.filtered.len()), 1);

        // Built-in preset via the dropdown replaces the query.
        click(cx, "filter-preset");
        click(cx, "filter-preset-option-0"); // Recently pushed
        assert_eq!(
            view.read_with(cx, |this, _| this.query.search.clone()),
            "pushed:<30d"
        );
        assert_eq!(view.read_with(cx, |this, _| this.filtered.len()), 2);

        // Save the current filter as a user preset, then delete it.
        click(cx, "save-preset-toggle");
        let handle = view.read_with(cx, |this, cx| {
            this.preset_name_input.read(cx).focus_handle_ref()
        });
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.simulate_input("My preset");
        click(cx, "save-preset");
        assert_eq!(
            view.read_with(cx, |this, _| this.profile.settings.filter_presets.len()),
            1
        );
        assert_eq!(
            view.read_with(cx, |this, _| this.applied_preset.clone()),
            Some("My preset".to_string())
        );

        click(cx, "delete-preset");
        assert!(view.read_with(cx, |this, _| {
            this.profile.settings.filter_presets.is_empty()
        }));
    }

    #[gpui::test]
    fn repo_detail_drawer(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, "detail");
        inject_account(&view, cx);
        click(cx, "nav-repositories");

        click(cx, "repo-name-0");
        let detail_id = view.read_with(cx, |this, _| this.detail.as_ref().map(|d| d.repo.id));
        assert!(detail_id.is_some());

        click(cx, "detail-toggle-select");
        assert_eq!(view.read_with(cx, |this, _| this.selected.len()), 1);

        click(cx, "detail-close");
        assert!(view.read_with(cx, |this, _| this.detail.is_none()));
    }

    #[gpui::test]
    fn grid_view_and_column_toggles(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, "grid");
        inject_account(&view, cx);
        click(cx, "nav-repositories");
        assert!(cx.debug_bounds("repo-check-0").is_some());

        click(cx, "view-grid");
        assert_eq!(
            view.read_with(cx, |this, _| this.profile.settings.repo_view_mode.clone()),
            "grid"
        );
        assert!(cx.debug_bounds("repo-grid-check-0").is_some());

        click(cx, "repo-grid-check-0");
        assert_eq!(view.read_with(cx, |this, _| this.selected.len()), 1);

        click(cx, "view-table");
        click(cx, "column-stars");
        assert!(!view.read_with(cx, |this, _| {
            this.profile
                .settings
                .repo_columns
                .iter()
                .any(|c| c == "Stars")
        }));
    }

    #[gpui::test]
    fn backup_preset_preview_verify_and_auto_settings(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, "backupfeatures");
        inject_account(&view, cx);
        click(cx, "nav-repositories");
        click(cx, "select-filtered");
        click(cx, "configure-backup");

        // Folder prompts aren't drivable in tests; set the
        // destination state directly, then drive the real buttons.
        view.update(cx, |this, cx| {
            this.options.destination = std::env::temp_dir().to_string_lossy().into_owned();
            cx.notify();
        });
        click(cx, "preview-plan");
        let preview = view.read_with(cx, |this, _| this.plan_preview.clone());
        assert!(
            preview.as_deref().is_some_and(|t| t.contains("new clones")),
            "expected plan preview, got: {preview:?}"
        );
        click(cx, "preview-plan");
        assert!(view.read_with(cx, |this, _| this.plan_preview.is_none()));

        click(cx, "save-backup-preset-toggle");
        let handle = view.read_with(cx, |this, cx| {
            this.backup_preset_name_input.read(cx).focus_handle_ref()
        });
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.simulate_input("Weekly");
        click(cx, "save-backup-preset");
        assert_eq!(
            view.read_with(cx, |this, _| this.profile.settings.backup_presets.len()),
            1
        );

        view.update(cx, |this, cx| {
            this.selected.clear();
            cx.notify();
        });
        click(cx, "backup-preset");
        click(cx, "backup-preset-option-0");
        let (selected, applied, feedback, saved_repos) = view.read_with(cx, |this, _| {
            (
                this.selected.len(),
                this.applied_backup_preset.clone(),
                this.feedback.clone(),
                this.profile
                    .settings
                    .backup_presets
                    .first()
                    .map(|preset| preset.repos.clone()),
            )
        });
        assert_eq!(
            selected, 3,
            "applied={applied:?} feedback={feedback:?} saved_repos={saved_repos:?}"
        );

        click(cx, "tab-verify");
        assert!(cx.debug_bounds("start-verify").is_some());

        click(cx, "nav-settings");
        click(cx, "settings-auto-backup");
        assert!(view.read_with(cx, |this, _| this.profile.settings.auto_backup.enabled));
        click(cx, "settings-auto-schedule");
        click(cx, "settings-auto-schedule-option-0");
        assert_eq!(
            view.read_with(cx, |this, _| this
                .profile
                .settings
                .auto_backup
                .schedule
                .clone()),
            "daily"
        );
    }

    #[gpui::test]
    fn keyboard_activation_toggles_once(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, "keyactivate");
        inject_account(&view, cx);
        click(cx, "nav-repositories");
        // Hover first (focus transfers on mouse-down only to the
        // hovered element), then click: selects and focuses it.
        let center = cx
            .debug_bounds("repo-check-0")
            .map(|bounds| bounds.center());
        assert!(center.is_some(), "repo-check-0 must be rendered");
        if let Some(center) = center {
            cx.simulate_mouse_move(center, None, gpui::Modifiers::default());
        }
        click(cx, "repo-check-0");
        assert_eq!(view.read_with(cx, |this, _| this.selected.len()), 1);
        let probe = view.update_in(cx, |this, window, cx| {
            let search_focused = this
                .search_input
                .read(cx)
                .focus_handle_ref()
                .is_focused(window);
            let root_focused = this.root_focus.is_focused(window);
            (search_focused, root_focused, window.focused(cx).is_some())
        });
        assert!(
            probe.2 && !probe.0 && !probe.1,
            "probe search/root/any: {probe:?}"
        );
        // Force a redraw so the focused frame (which registers
        // GPUI's keyboard-click synthesis) is the dispatch target.
        let _ = cx.debug_bounds("repo-check-0");
        // One Space press-release must toggle exactly once. GPUI
        // synthesizes a click on key-up for focused clickable
        // elements; dispatching manually on key-down as well toggles
        // twice. (`simulate_keystrokes` sends key-down only, so send
        // the full platform event pair like GPUI's own tests do.)
        let press_release = |cx: &mut VisualTestContext, key: &'static str| {
            let keystroke = gpui::Keystroke {
                modifiers: gpui::Modifiers::default(),
                key: key.to_string(),
                key_char: None,
            };
            cx.simulate_event(gpui::KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            });
            cx.simulate_event(gpui::KeyUpEvent { keystroke });
        };
        press_release(cx, "space");
        assert_eq!(
            view.read_with(cx, |this, _| this.selected.len()),
            0,
            "one Space activation must toggle the checkbox exactly once"
        );
        press_release(cx, "enter");
        assert_eq!(view.read_with(cx, |this, _| this.selected.len()), 1);
    }

    #[gpui::test]
    fn coverage_scan_applies_asynchronously(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, "coverage");
        inject_account(&view, cx);
        // Back up "alpha" (id 1, owner demo) on disk only.
        let root =
            std::env::temp_dir().join(format!("gosh-app-test-coverage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        assert!(std::fs::create_dir_all(root.join("demo/alpha/.git")).is_ok());
        view.update(cx, |this, cx| {
            this.options.destination = root.to_string_lossy().into_owned();
            this.refresh_coverage(cx);
        });
        // The scan runs on GPUI's background executor, so the test
        // scheduler can drive it deterministically to completion.
        cx.run_until_parked();
        assert!(view.read_with(cx, |this, _| this.backed_up.contains(&1)));
        assert_eq!(view.read_with(cx, |this, _| this.backed_up.len()), 1);
        let _ = std::fs::remove_dir_all(&root);
    }
    #[gpui::test]
    fn auto_backup_preserves_user_selection(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, "autobackupsel");
        inject_account(&view, cx);
        // A relative destination passes the scheduler's non-empty
        // check but fails start validation synchronously (no worker
        // threads start, which the GPUI test scheduler requires).
        view.update(cx, |this, _cx| {
            this.selected = [2].into_iter().collect();
            this.profile.settings.default_backup_location = "relative/path".to_string();
            this.profile.settings.auto_backup.enabled = true;
            this.profile.settings.auto_backup.time = "00:00".to_string();
            this.profile.settings.auto_backup.last_run = None;
        });
        view.update_in(cx, |this, window, cx| {
            this.check_auto_backup(window, cx);
        });
        // The scheduler selected every repo for its batch attempt,
        // but the user's own selection is restored afterwards.
        assert!(!view.read_with(cx, |this, _| this.backup_running));
        assert_eq!(
            view.read_with(cx, |this, _| this.feedback.clone()),
            gosh_core::plan::ERR_DESTINATION
        );
        assert_eq!(
            view.read_with(cx, |this, _| this.selected.clone()),
            [2].into_iter().collect::<std::collections::HashSet<i64>>()
        );
    }

    #[gpui::test]
    #[allow(
        clippy::reversed_empty_ranges,
        reason = "reversed ranges are the IME input under test"
    )]
    fn text_inputs_have_unique_ids_and_reversed_ime_ranges_do_not_panic(cx: &mut TestAppContext) {
        use gpui::EntityInputHandler;
        let (view, cx) = open(cx, "text-inputs");

        let ids = view.read_with(cx, |this, cx| {
            [
                this.token_input.read(cx).element_id().to_string(),
                this.search_input.read(cx).element_id().to_string(),
                this.destination_input.read(cx).element_id().to_string(),
                this.excludes_input.read(cx).element_id().to_string(),
                this.preset_name_input.read(cx).element_id().to_string(),
                this.backup_preset_name_input
                    .read(cx)
                    .element_id()
                    .to_string(),
                this.auto_time_input.read(cx).element_id().to_string(),
            ]
        });
        let unique: std::collections::HashSet<&String> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len(), "input ids must be unique: {ids:?}");

        // A reversed range from an IME must be clamped/ordered, not
        // panic on slicing.
        let text = view.update_in(cx, |this, window, cx| {
            this.search_input.update(cx, |input, cx| {
                input.set_text("hello", window, cx);
                input.set_selected_text_range(4..1, window, cx);
                let mut actual = None;
                input.text_for_range(3..0, &mut actual, window, cx)
            })
        });
        assert_eq!(text.as_deref(), Some("hel"));
    }
}
