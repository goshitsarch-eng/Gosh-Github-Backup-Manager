//! The frame around the pages, and what belongs to the whole window.

use super::backup::BackupPage;
use super::connect::ConnectPage;
use super::history::HistoryPage;
use super::overview::OverviewPage;
use super::repositories::RepositoriesPage;
use super::settings::SettingsPage;
use super::verify::VerifyPage;
use super::{Page, ask_folder, dialogs, notice, open_link, repositories, run};
use crate::commands::{self, OpenManual, ShowPalette};
use crate::model::{Activity, CloseAnswer, Model, ModelEvent};
use crate::{NAME, appearance};
use gosh_services::archive::ZipStep;
use goshui::controls::{
    Button, ButtonKind, ControlSize, IconButton, InlineNotification, NotificationKind, Status,
};
use goshui::desktop::{Commands, NotificationButton, NotificationCenter, ToastLayer};
use goshui::kit::component::WindowExt as _;
use goshui::kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _,
};
use goshui::menu::{DropdownMenu as _, MenuBar, PopupMenuItem};
use goshui::own_controls::readable;
use goshui::platform::{Autosave, Store, WindowPlace};
use goshui::shell::{AppShell, ShellState, SideNav, StatusBar, shell_state};
use goshui::theme::scaled;
use goshui::{ActiveCarbon as _, Carbon, CarbonIcon};
use serde::{Deserialize, Serialize};

/// What the window remembers. It is no setting: it lies beside the
/// profile, in a file of its own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    pub place: Option<WindowPlace>,
    pub navigation_collapsed: bool,
}

pub struct Main {
    pub model: Entity<Model>,
    pub page: Page,
    pub shell: Entity<ShellState>,
    pub commands: Entity<Commands>,
    menus: Option<Entity<MenuBar>>,
    pub notices: Entity<NotificationCenter>,
    pub connect: Entity<ConnectPage>,
    overview: Entity<OverviewPage>,
    pub repositories: Entity<RepositoriesPage>,
    pub backup: Entity<BackupPage>,
    history: Entity<HistoryPage>,
    verify: Entity<VerifyPage>,
    settings: Entity<SettingsPage>,
    remembered: Option<Entity<Autosave<WindowState>>>,
    /// The question whether to stop a backup is open.
    asking_to_quit: bool,
    _subscriptions: Vec<Subscription>,
}

impl Main {
    pub fn new(
        model: Entity<Model>,
        state: WindowState,
        store: Option<&Store>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Carbon::apply(appearance::display(model.read(cx).settings()), cx);
        let commands = commands::commands(&model, &cx.weak_entity(), cx);
        let shell = shell_state(window, cx);
        shell.update(cx, |shell, cx| {
            shell.set_collapsed(state.navigation_collapsed, cx)
        });
        let remembered = store.map(|store| Autosave::new(store, "window", cx));
        let subscriptions = vec![
            Carbon::follow_system(window),
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe_in(&model, window, Self::on_model),
            cx.observe_window_bounds(window, |this, window, cx| this.remember(window, cx)),
            cx.observe_in(&shell, window, |this, _, window, cx| {
                this.remember(window, cx);
                cx.notify();
            }),
        ];
        // GPUI keeps one handler for each window.
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.may_close(window, cx))
                .unwrap_or(true)
        });
        let page = if model.read(cx).profile.token().is_some() {
            Page::Overview
        } else {
            Page::Connect
        };
        let this = Self {
            page,
            shell,
            menus: Commands::menu_bar(&commands, cx),
            commands,
            notices: cx.new(|_| NotificationCenter::new()),
            connect: cx.new(|cx| ConnectPage::new(model.clone(), window, cx)),
            overview: cx.new(|cx| OverviewPage::new(model.clone(), cx)),
            repositories: cx.new(|cx| RepositoriesPage::new(model.clone(), window, cx)),
            backup: cx.new(|cx| BackupPage::new(model.clone(), window, cx)),
            history: cx.new(|cx| HistoryPage::new(model.clone(), window, cx)),
            verify: cx.new(|cx| VerifyPage::new(model.clone(), window, cx)),
            settings: cx.new(|cx| SettingsPage::new(model.clone(), window, cx)),
            model,
            remembered,
            asking_to_quit: false,
            _subscriptions: subscriptions,
        };
        this.model.update(cx, Model::resume);
        if this.page == Page::Connect {
            this.connect
                .update(cx, |connect, cx| connect.focus(window, cx));
        }
        this
    }

    fn remember(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = WindowState {
            place: Some(WindowPlace::of(window)),
            navigation_collapsed: self.shell.read(cx).is_collapsed(),
        };
        if let Some(remembered) = &self.remembered {
            remembered.update(cx, |remembered, cx| remembered.set(state, cx));
        }
    }

    fn on_model(
        &mut self,
        _: &Entity<Model>,
        event: &ModelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ModelEvent::Note(note) => {
                let notice = notice(note, &self.model);
                self.notices.update(cx, |notices, cx| {
                    notices.push(notice, cx);
                });
            }
            ModelEvent::SignedIn if self.page == Page::Connect => {
                self.go(Page::Overview, window, cx);
            }
            ModelEvent::SignedOut | ModelEvent::SignInFailed => {
                window.close_all_dialogs(cx);
                self.go(Page::Connect, window, cx);
            }
            ModelEvent::BackupStarted => {
                self.backup
                    .update(cx, |backup, cx| backup.show_progress(cx));
                // The schedule must not take people out of their work.
                if matches!(self.page, Page::Backup) {
                    cx.notify();
                }
            }
            ModelEvent::BackupFinished { text } => {
                if self.model.read(cx).settings().notifications {
                    notify_system(text, cx);
                }
            }
            ModelEvent::SignedIn | ModelEvent::QueryReplaced | ModelEvent::OptionsReplaced => {}
        }
    }

    pub fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        // Without an account, or while it is on the way, there is nothing
        // to show on most of the pages.
        let page = match (page, &model.account) {
            (page, None) if page.needs_account() && !model.is_signing_in() => Page::Connect,
            (Page::Connect, Some(_)) => Page::Overview,
            (page, _) => page,
        };
        self.page = page;
        if matches!(page, Page::Overview | Page::Repositories) {
            self.model.update(cx, |model, cx| model.scan_coverage(cx));
        }
        match page {
            Page::Connect => self
                .connect
                .update(cx, |connect, cx| connect.focus(window, cx)),
            Page::Repositories => {
                self.repositories
                    .update(cx, |page, cx| page.focus_search(window, cx));
            }
            _ => self
                .shell
                .update(cx, |shell, cx| shell.focus_content(window, cx)),
        }
        cx.notify();
    }

    /// Signing in with a code instead of a token.
    #[cfg(feature = "capture")]
    pub fn show_device_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.connect.update(cx, |connect, cx| {
            connect.choose(super::connect::Method::Device, window, cx);
        });
    }

    pub fn find_repository(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Repositories, window, cx);
    }

    pub fn toggle_navigation(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| {
            let collapsed = !shell.is_collapsed();
            shell.set_collapsed(collapsed, cx);
        });
    }

    /// Changes the size of everything, or goes back to the usual one.
    pub fn zoom(&mut self, by: Option<f32>, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| {
            let scale = by.map_or(1.0, |by| appearance::scale(model.settings()) + by);
            model.change_settings(
                |settings| settings.appearance.scale = appearance::scale_value(scale),
                cx,
            );
            Carbon::apply(appearance::display(model.settings()), cx);
        });
    }

    pub fn open_link(&self, url: &str, cx: &mut Context<Self>) {
        open_link(url, &self.model, cx);
    }

    pub fn verify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Verify, window, cx);
        self.model.update(cx, |model, cx| model.start_verify(cx));
    }

    pub fn choose_destination(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Backup, window, cx);
        self.backup
            .update(cx, |backup, cx| backup.choose_destination(window, cx));
    }

    pub fn export_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.clone();
        ask_folder(
            "Select folder for backup-history.csv",
            &self.model,
            window,
            cx,
            move |folder, _, cx| {
                model.update(cx, |model, cx| {
                    model.export_history(folder.join("backup-history.csv"), cx);
                });
            },
        );
    }

    pub fn ask_clear_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        dialogs::clear_history(&self.model, window, cx);
    }

    pub fn ask_sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        dialogs::sign_out(&self.model, window, cx);
    }

    pub fn show_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        dialogs::about(window, cx);
    }

    pub fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close(window, cx) {
            cx.quit();
        }
    }

    /// The window may only go when nothing with git below it runs.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match self.model.update(cx, |model, cx| model.close_requested(cx)) {
            CloseAnswer::Now => true,
            CloseAnswer::Later => false,
            CloseAnswer::Ask => {
                if !self.asking_to_quit {
                    self.asking_to_quit = true;
                    let this = cx.weak_entity();
                    dialogs::stop_and_quit(&self.model, window, cx, move |cx| {
                        this.update(cx, |this, _| this.asking_to_quit = false).ok();
                    });
                }
                false
            }
        }
    }

    fn navigation(&self, cx: &mut Context<Self>) -> SideNav {
        let model = self.model.read(cx);
        let mut nav = SideNav::new("places").label("Places");
        let signed_out = model.account.is_none() && !model.is_signing_in();
        for page in Page::ALL {
            let shown = match page {
                Page::Connect => signed_out || self.page == Page::Connect,
                page => !(signed_out && page.needs_account()),
            };
            if !shown {
                continue;
            }
            nav = nav.item(page.id(), page.title()).icon(page.icon());
            let badge = match page {
                Page::Repositories => {
                    let selected = model.selected.len();
                    (selected > 0).then(|| (selected.to_string(), false))
                }
                Page::Backup if model.zip().is_some() => Some(("ZIP".to_string(), false)),
                Page::Backup if model.activity == Activity::BackingUp => {
                    let (done, all) = (model.run.finished_count(), model.run.rows.len());
                    Some((format!("{done}/{all}"), false))
                }
                Page::Verify if model.activity == Activity::Verifying => Some((
                    format!("{}/{}", model.verify_rows.len(), model.verify_total),
                    false,
                )),
                _ => None,
            };
            if let Some((text, alert)) = badge {
                nav = nav.badge(text, alert);
            }
        }
        nav.selected(self.page.id()).on_select(cx.listener(
            |this, id: &SharedString, window, cx| {
                if let Some(page) = Page::ALL.into_iter().find(|page| page.id() == id.as_ref()) {
                    this.go(page, window, cx);
                }
            },
        ))
    }

    /// Who is signed in, and what belongs to the account.
    fn account_menu(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let model = self.model.read(cx);
        let login = model.login()?.to_string();
        let commands = self.commands.clone();
        let (profile, model) = (format!("https://github.com/{login}"), self.model.clone());
        Some(
            Button::new("account", format!("@{login}"))
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Medium)
                .dropdown_menu(move |menu, _, cx| {
                    let (profile, model) = (profile.clone(), model.clone());
                    let list = commands.read(cx);
                    menu.item(list.menu_item(&commands::RefreshAccount, cx))
                        .item(
                            PopupMenuItem::new("Open profile on GitHub")
                                .icon(CarbonIcon::Launch)
                                .on_click(move |_, _, cx| open_link(&profile, &model, cx)),
                        )
                        .separator()
                        .item(list.menu_item(&commands::SignOut, cx))
                }),
        )
    }

    /// One line about what is going on, wherever people are.
    fn status(&self, cx: &App) -> StatusBar {
        let model = self.model.read(cx);
        let now = if model.is_stopping() {
            "Stopping\u{2026}".to_string()
        } else if model.is_restoring() {
            "Restoring\u{2026}".to_string()
        } else {
            match model.activity {
                Activity::BackingUp if let Some(zip) = model.zip() => {
                    let word = if model.is_paused() {
                        "Paused"
                    } else {
                        "Packing"
                    };
                    match zip.step {
                        ZipStep::Packing { done, all } if all > 0 => {
                            let percent = u128::from(done) * 100 / u128::from(all);
                            format!("{word}: ZIP archive, {percent} %")
                        }
                        _ => format!("{word}: ZIP archive"),
                    }
                }
                Activity::BackingUp => {
                    let (done, all) = (model.run.finished_count(), model.run.rows.len());
                    let word = if model.is_paused() {
                        "Paused"
                    } else {
                        "Backing up"
                    };
                    format!("{word}: {done} of {all}")
                }
                Activity::Verifying => {
                    format!(
                        "Verifying: {} of {}",
                        model.verify_rows.len(),
                        model.verify_total
                    )
                }
                Activity::Idle if model.is_signing_in() => "Connecting to GitHub\u{2026}".into(),
                Activity::Idle if model.account.is_none() => "Not connected".into(),
                Activity::Idle if model.selected.is_empty() => "Ready".into(),
                Activity::Idle => {
                    format!("{} selected", repositories(model.selected.len(), cx))
                }
            }
        };
        let mut bar = StatusBar::new().child(readable("activity", now));
        if model.account.is_some() {
            let covered = format!(
                "{} of {} backed up",
                model.backed_up.len(),
                model.repos().len()
            );
            if !model.options.destination.is_empty() {
                bar = bar.end(
                    readable("folder", model.options.destination.clone())
                        .max_w(scaled(420.))
                        .truncate(),
                );
            }
            bar = bar.end(readable("covered", covered));
        }
        bar
    }

    /// Something that stays true until people do something about it.
    fn banner(&self, cx: &App) -> Option<InlineNotification> {
        let model = self.model.read(cx);
        if let Some(problem) = &model.problem {
            let place = model.folder.display();
            return Some(
                InlineNotification::new("profile-problem", Status::Error, problem.clone())
                    .kind(NotificationKind::Static)
                    .text(format!("Changes are not saved. The file is in {place}.")),
            );
        }
        let problem = model.schedule_problem.as_ref()?;
        let title = "The scheduled backup cannot start";
        Some(
            InlineNotification::new("schedule-problem", Status::Warning, title)
                .kind(NotificationKind::Static)
                .text(problem.clone())
                .action_button("Settings", |window, cx| {
                    window.dispatch_action(Box::new(commands::ShowSettings), cx);
                }),
        )
    }
}

impl Render for Main {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = self.shell.read(cx).is_narrow(window, cx);
        let content = match self.page {
            Page::Connect => self.connect.clone().into_any_element(),
            Page::Overview => self.overview.clone().into_any_element(),
            Page::Repositories => self.repositories.clone().into_any_element(),
            Page::Backup => self.backup.clone().into_any_element(),
            Page::History => self.history.clone().into_any_element(),
            Page::Verify => self.verify.clone().into_any_element(),
            Page::Settings => self.settings.clone().into_any_element(),
        };
        let mut shell = AppShell::new(&self.shell, NAME)
            .title_bar()
            .when(!narrow, |shell| {
                shell.when_some(self.menus.clone(), AppShell::start)
            })
            .end(
                IconButton::new("palette", CarbonIcon::Search, "All commands")
                    .on_click(run(ShowPalette)),
            )
            .end(NotificationButton::new("notices", &self.notices));
        if let Some(account) = self.account_menu(cx).filter(|_| !narrow) {
            shell = shell.end(account);
        } else if self.model.read(cx).account.is_none() {
            shell = shell.end(
                IconButton::new("manual", CarbonIcon::Help, "User manual")
                    .on_click(run(OpenManual)),
            );
        }
        shell = shell
            .navigation(self.navigation(cx))
            .status(self.status(cx));
        if let Some(banner) = self.banner(cx) {
            shell = shell.banner(banner);
        }
        let window = div()
            .id("window")
            .relative()
            .size_full()
            .bg(cx.carbon().background)
            .child(shell.child(div().size_full().child(content)))
            .child(ToastLayer::new(&self.notices).above(StatusBar::HEIGHT));
        Commands::scope(&self.commands, window, cx)
    }
}

/// Tells people who are in another program by now.
fn notify_system(text: &str, cx: &App) {
    if cfg!(windows) {
        cx.show_system_notification(goshui::kit::SystemNotification {
            tag: "backup".into(),
            title: NAME.into(),
            body: text.to_string().into(),
            actions: Vec::new(),
        });
    } else {
        gosh_services::notify::send(NAME, text);
    }
}
