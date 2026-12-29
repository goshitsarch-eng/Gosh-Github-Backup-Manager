//! Every command once: its menu, its keys, when it is possible and what
//! it does. The menu bar, the command palette, the shortcuts and the
//! buttons of the pages all go through this list.

use crate::model::{Activity, Model};
use crate::ui::{Main, Page};
use goshui::CarbonIcon;
use goshui::desktop::{Command, Commands};
use goshui::kit::{App, AppContext as _, Context, Entity, WeakEntity, Window, actions};

actions!(
    gosh,
    [
        /// Shows the overview.
        GoOverview,
        /// Shows the repositories.
        GoRepositories,
        /// Shows the options of a backup, or the one that runs.
        GoBackup,
        /// Shows the earlier backups.
        GoHistory,
        /// Shows the check of the backups.
        GoVerify,
        /// Shows the settings.
        ShowSettings,
        /// Loads the account from GitHub again.
        RefreshAccount,
        /// Removes the token from this computer.
        SignOut,
        /// Goes to the search field of the repositories.
        FindRepository,
        /// Adds all repositories that the filter shows to the selection.
        SelectShown,
        /// Adds the shown repositories with a push in 30 days.
        SelectRecent,
        /// Selects nothing.
        ClearSelection,
        /// Shows the repositories as a table.
        ShowTable,
        /// Shows the repositories as tiles.
        ShowTiles,
        /// Asks for the folder that backups go to.
        ChooseDestination,
        /// Starts a backup of the selected repositories.
        StartBackup,
        /// Holds the backup, or lets it go on.
        TogglePause,
        /// Ends the backup or the check that runs.
        StopWork,
        /// Backs up again what failed.
        RetryFailed,
        /// Checks every backup at the destination.
        VerifyBackups,
        /// Writes the history into a file.
        ExportHistory,
        /// Forgets the earlier backups. The files stay.
        ClearHistory,
        /// Shows or hides the names beside the icons of the navigation.
        ToggleNavigation,
        /// Makes everything larger.
        ZoomIn,
        /// Makes everything smaller.
        ZoomOut,
        /// Gives everything its usual size.
        ResetZoom,
        /// Opens the command palette.
        ShowPalette,
        /// Opens the manual in the browser.
        OpenManual,
        /// Opens the page for reporting a problem.
        ReportIssue,
        /// Opens the source code in the browser.
        ViewSource,
        /// Tells about the application.
        ShowAbout,
        /// Closes the window and ends the application.
        Quit,
    ]
);

const FILE: &str = "File";
const VIEW: &str = "View";
const REPOSITORIES: &str = "Repositories";
const BACKUP: &str = "Backup";
const HELP: &str = "Help";

/// Runs a method of the window's view.
fn on(
    main: &WeakEntity<Main>,
    run: fn(&mut Main, &mut Window, &mut Context<Main>),
) -> impl Fn(&mut Window, &mut App) + 'static {
    let main = main.clone();
    move |window, cx| {
        main.update(cx, |main, cx| run(main, window, cx)).ok();
    }
}

/// Runs a method of the model.
fn with(
    model: &Entity<Model>,
    run: fn(&mut Model, &mut Context<Model>),
) -> impl Fn(&mut Window, &mut App) + 'static {
    let model = model.downgrade();
    move |_, cx| {
        model.update(cx, run).ok();
    }
}

/// Asks the model, never the view: the view may be drawing right now.
fn when(model: &Entity<Model>, test: fn(&Model) -> bool) -> impl Fn(&App) -> bool + 'static {
    let model = model.downgrade();
    move |cx| model.upgrade().is_some_and(|model| test(model.read(cx)))
}

pub fn commands(
    model: &Entity<Model>,
    main: &WeakEntity<Main>,
    cx: &mut Context<Main>,
) -> Entity<Commands> {
    let commands = cx.new(|_| Commands::new());
    let palette = commands.downgrade();
    let signed_in = |model: &Model| model.account.is_some();
    let ready = |model: &Model| model.account.is_some() && !model.is_signing_in();
    let has_history = |model: &Model| !model.profile.backup_history.is_empty();

    let mut list = vec![
        Command::new(FILE, "Refresh account", RefreshAccount)
            .icon(CarbonIcon::Renew)
            .keys("secondary-r")
            .enabled(when(model, ready))
            .run(with(model, Model::refresh_account)),
        Command::new(FILE, "Export history\u{2026}", ExportHistory)
            .icon(CarbonIcon::Export)
            .enabled(when(model, has_history))
            .run(on(main, Main::export_history)),
        Command::new(FILE, "Clear history\u{2026}", ClearHistory)
            .icon(CarbonIcon::TrashCan)
            .enabled(when(model, has_history))
            .run(on(main, Main::ask_clear_history)),
        Command::new(FILE, "Settings", ShowSettings)
            .icon(CarbonIcon::Settings)
            .keys("secondary-,")
            .run(on(main, |main, window, cx| {
                main.go(Page::Settings, window, cx)
            })),
        Command::new(FILE, "Disconnect account\u{2026}", SignOut)
            .icon(CarbonIcon::Unlocked)
            .enabled(when(model, |model| {
                model.account.is_some() && !model.is_busy() && !model.is_restoring()
            }))
            .run(on(main, Main::ask_sign_out)),
        Command::new(FILE, "Quit", Quit)
            .icon(CarbonIcon::Power)
            .keys("secondary-q")
            .run(on(main, Main::quit)),
    ];

    let places: [(&str, CarbonIcon, &str, Page); 5] = [
        ("Overview", CarbonIcon::Home, "secondary-1", Page::Overview),
        (
            "Repositories",
            CarbonIcon::Catalog,
            "secondary-2",
            Page::Repositories,
        ),
        ("Back up", CarbonIcon::Archive, "secondary-3", Page::Backup),
        ("History", CarbonIcon::Time, "secondary-4", Page::History),
        (
            "Verify",
            CarbonIcon::TaskComplete,
            "secondary-5",
            Page::Verify,
        ),
    ];
    for (label, icon, keys, page) in places {
        let command = match page {
            Page::Overview => Command::new(VIEW, label, GoOverview),
            Page::Repositories => Command::new(VIEW, label, GoRepositories),
            Page::Backup => Command::new(VIEW, label, GoBackup),
            Page::History => Command::new(VIEW, label, GoHistory),
            _ => Command::new(VIEW, label, GoVerify),
        };
        let main = main.clone();
        let command = command.icon(icon).keys(keys).run(move |window, cx| {
            main.update(cx, |main, cx| main.go(page, window, cx)).ok();
        });
        // The history is on this computer and needs no account.
        list.push(if page == Page::History {
            command
        } else {
            command.enabled(when(model, signed_in))
        });
    }
    list.extend([
        Command::new(VIEW, "Navigation names", ToggleNavigation)
            .icon(CarbonIcon::SidePanelOpen)
            .keys("secondary-b")
            .section("window")
            .run(on(main, Main::toggle_navigation)),
        Command::new(VIEW, "Larger", ZoomIn)
            .icon(CarbonIcon::ZoomIn)
            .keys("secondary-=")
            .section("size")
            .run(on(main, |main, _, cx| main.zoom(Some(0.1), cx))),
        Command::new(VIEW, "Smaller", ZoomOut)
            .icon(CarbonIcon::ZoomOut)
            .keys("secondary--")
            .section("size")
            .run(on(main, |main, _, cx| main.zoom(Some(-0.1), cx))),
        Command::new(VIEW, "Usual size", ResetZoom)
            .icon(CarbonIcon::Reset)
            .keys("secondary-0")
            .section("size")
            .run(on(main, |main, _, cx| main.zoom(None, cx))),
        Command::new(VIEW, "All commands\u{2026}", ShowPalette)
            .icon(CarbonIcon::Search)
            .keys("secondary-shift-p")
            .section("palette")
            .run(move |window, cx| {
                if let Some(commands) = palette.upgrade() {
                    Commands::open_palette(&commands, window, cx);
                }
            }),
        Command::new(REPOSITORIES, "Find a repository", FindRepository)
            .icon(CarbonIcon::Search)
            .keys("secondary-f")
            .enabled(when(model, signed_in))
            .run(on(main, Main::find_repository)),
        Command::new(REPOSITORIES, "Select all shown", SelectShown)
            .icon(CarbonIcon::CheckboxChecked)
            .section("selection")
            .enabled(when(model, |model| !model.shown.is_empty()))
            .run(with(model, Model::select_shown)),
        Command::new(REPOSITORIES, "Select pushed in 30 days", SelectRecent)
            .icon(CarbonIcon::Event)
            .section("selection")
            .enabled(when(model, |model| !model.shown.is_empty()))
            .run(with(model, Model::select_recent)),
        Command::new(REPOSITORIES, "Clear selection", ClearSelection)
            .icon(CarbonIcon::Close)
            .section("selection")
            .enabled(when(model, |model| !model.selected.is_empty()))
            .run(with(model, Model::clear_selection)),
        Command::new(REPOSITORIES, "Table", ShowTable)
            .icon(CarbonIcon::DataTable)
            .section("layout")
            .enabled(when(model, signed_in))
            .checked(when(model, |model| {
                model.settings().repo_view_mode != "grid"
            }))
            .run(with(model, |model, cx| set_view(model, "table", cx))),
        Command::new(REPOSITORIES, "Tiles", ShowTiles)
            .icon(CarbonIcon::Grid)
            .section("layout")
            .enabled(when(model, signed_in))
            .checked(when(model, |model| {
                model.settings().repo_view_mode == "grid"
            }))
            .run(with(model, |model, cx| set_view(model, "grid", cx))),
        Command::new(
            BACKUP,
            "Choose the backup folder\u{2026}",
            ChooseDestination,
        )
        .icon(CarbonIcon::Folder)
        .enabled(when(model, signed_in))
        .run(on(main, Main::choose_destination)),
        Command::new(BACKUP, "Start backup", StartBackup)
            .icon(CarbonIcon::PlayFilledAlt)
            .keys("secondary-enter")
            .section("run")
            .enabled(when(model, |model| {
                model.account.is_some() && !model.is_busy() && !model.selected.is_empty()
            }))
            .run(with(model, Model::start_backup)),
        Command::new(BACKUP, "Pause", TogglePause)
            .icon(CarbonIcon::PauseFilled)
            .section("run")
            .label_with({
                let paused = when(model, Model::is_paused);
                move |cx| if paused(cx) { "Resume" } else { "Pause" }.into()
            })
            .enabled(when(model, |model| model.activity == Activity::BackingUp))
            .run(with(model, Model::toggle_pause)),
        Command::new(BACKUP, "Cancel backup", StopWork)
            .icon(CarbonIcon::StopFilledAlt)
            .section("run")
            .label_with({
                let model = model.downgrade();
                move |cx| {
                    let label = model.read_with(cx, |model, _| model.cancel_label());
                    label.unwrap_or("Cancel backup").into()
                }
            })
            .enabled(when(model, |model| model.is_busy() && !model.is_stopping()))
            .run(with(model, Model::stop)),
        Command::new(BACKUP, "Retry failed", RetryFailed)
            .icon(CarbonIcon::Restart)
            .section("run")
            .enabled(when(model, |model| {
                !model.is_busy() && model.failed_count() > 0
            }))
            .run(with(model, Model::retry_failed)),
        Command::new(BACKUP, "Verify all backups", VerifyBackups)
            .icon(CarbonIcon::TaskComplete)
            .section("check")
            .enabled(when(model, |model| {
                model.account.is_some() && !model.is_busy()
            }))
            .run(on(main, Main::verify)),
        Command::new(HELP, "User manual", OpenManual)
            .icon(CarbonIcon::Book)
            .keys("f1")
            .run(on(main, |main, _, cx| main.open_link(crate::MANUAL, cx))),
        Command::new(HELP, "Report an issue", ReportIssue)
            .icon(CarbonIcon::Debug)
            .run(on(main, |main, _, cx| {
                main.open_link(&format!("{}/issues", crate::PROJECT), cx);
            })),
        Command::new(HELP, "View on GitHub", ViewSource)
            .icon(CarbonIcon::Launch)
            .run(on(main, |main, _, cx| main.open_link(crate::PROJECT, cx))),
        Command::new(HELP, "About", ShowAbout)
            .icon(CarbonIcon::Information)
            .section("about")
            .run(on(main, Main::show_about)),
    ]);
    commands.update(cx, |commands, cx| {
        for command in list {
            commands.add(command, cx);
        }
    });
    commands
}

pub fn set_view(model: &mut Model, view: &str, cx: &mut Context<Model>) {
    model.change_settings(|settings| settings.repo_view_mode = view.to_string(), cx);
}
