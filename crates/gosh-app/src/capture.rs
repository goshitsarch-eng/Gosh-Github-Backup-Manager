//! Takes the pictures of the documentation from the real window.
//!
//! `cargo run -p gosh-app --features capture -- <pictures> <backups> [all]`
//!
//! The account is invented, the GitHub is on this computer and git clones
//! from folders on this computer. Everything else is the application as
//! people run it: the backups in the pictures were made by it. The window
//! does not take the focus and ignores the mouse and the keyboard.

use crate::fixtures::{GitHub, TOKEN, TempFolder, demo};
use crate::model::Model;
use crate::ui::{Main, Page, WindowState};
use crate::{appearance, commands};
use gosh_core::profile::PROFILE_FILENAME;
use gosh_services::store::ProfileStore;
use goshui::Carbon;
use goshui::kit::{
    AppContext as _, AsyncApp, Entity, MouseButton, MouseDownEvent, MouseUpEvent, Result, point,
    px, size,
};
use goshui::theme::{CarbonTheme, Density};
use goshui_testing::{Stage, run_script, snapshot};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Names that the pictures show as missing, and one that cannot be cloned.
const NOT_YET: [&str; 6] = [
    "chess-clock",
    "wasm-playground",
    "advent-of-code",
    "signal-board",
    "tide-tables",
    "release-bot",
];

/// Tells the program that it runs under its own supervision.
const FOLDER: &str = "GOSH_CAPTURE_FOLDER";

const LAPTOP: (f32, f32) = (1200., 760.);

struct Studio {
    stage: Stage,
    main: Entity<Main>,
    model: Entity<Model>,
    pictures: PathBuf,
}

fn git(folder: &Path, args: &[&str]) -> Result<()> {
    let output = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(args)
        .output()?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr).into_owned();
        return Err(std::io::Error::other(text).into());
    }
    Ok(())
}

/// One small repository that git can clone, for each invented one.
fn origins(folder: &Path, names: &[String]) -> Result<()> {
    let pattern = folder.join("pattern");
    std::fs::create_dir_all(&pattern)?;
    git(&pattern, &["init", "-qb", "main"])?;
    git(&pattern, &["config", "user.name", "Mara Ellery"])?;
    git(&pattern, &["config", "user.email", "mara@example.invalid"])?;
    std::fs::write(pattern.join("README.md"), "# An invented repository\n")?;
    git(&pattern, &["add", "."])?;
    git(&pattern, &["commit", "-qm", "First"])?;
    let from = pattern.to_string_lossy().into_owned();
    for name in names {
        let to = folder.join("github.com").join(format!("{name}.git"));
        let to = to.to_string_lossy().into_owned();
        git(
            folder,
            &["clone", "-q", "--bare", "--no-hardlinks", &from, &to],
        )?;
    }
    Ok(())
}

/// Sends the addresses of GitHub to the folder with the origins, for the
/// git of this program only.
fn redirect(folder: &Path) -> Result<PathBuf> {
    let base = folder
        .join("github.com")
        .to_string_lossy()
        .replace('\\', "/");
    let file = folder.join("gitconfig");
    std::fs::write(
        &file,
        format!("[url \"{base}/\"]\n\tinsteadOf = https://github.com/\n"),
    )?;
    Ok(file)
}

impl Studio {
    /// Changes the look, without a caret that blinks.
    async fn look(&mut self, theme: CarbonTheme, scale: f32) -> Result<()> {
        let model = self.model.clone();
        self.stage.update(|_, cx| {
            model.update(cx, |model, cx| {
                model.change_settings(
                    |settings| {
                        settings.appearance.reduce_motion = true;
                        settings.appearance.scale = appearance::scale_value(scale);
                        let id = Some(theme.id().to_string());
                        if theme.is_dark() {
                            settings.theme = "dark".to_string();
                            settings.appearance.dark_theme = id;
                        } else {
                            settings.theme = "light".to_string();
                            settings.appearance.light_theme = id;
                        }
                    },
                    cx,
                );
                Carbon::apply(appearance::display(model.settings()), cx);
            });
        })?;
        self.stage.frames(3).await
    }

    async fn go(&mut self, page: Page) -> Result<()> {
        let main = self.main.clone();
        self.stage.update(|window, cx| {
            main.update(cx, |main, cx| {
                main.go(page, window, cx);
                // Notices of the work before are not part of a page.
                main.notices.update(cx, |notices, cx| {
                    notices.read_all(cx);
                    let toasts: Vec<_> = notices.toasts().collect();
                    for toast in toasts {
                        notices.close_toast(toast, cx);
                    }
                });
            });
        })?;
        self.settle().await
    }

    /// The options of a backup, and not its progress.
    async fn options(&mut self) -> Result<()> {
        self.go(Page::Backup).await?;
        let main = self.main.clone();
        self.stage.update(|_, cx| {
            let page = main.read(cx).backup.clone();
            page.update(cx, |page, cx| {
                page.progress = false;
                cx.notify();
            });
        })?;
        self.settle().await
    }

    /// A click that only this window gets. The pointer of the person at the
    /// computer stays where it is.
    async fn click(&mut self, x: f32, y: f32) -> Result<()> {
        let position = point(px(x), px(y));
        self.stage.dispatch(MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..MouseDownEvent::default()
        })?;
        self.stage.dispatch(MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..MouseUpEvent::default()
        })?;
        self.settle().await
    }

    async fn settle(&mut self) -> Result<()> {
        self.stage.wait(Duration::from_millis(450)).await;
        self.stage.frames(4).await
    }

    async fn idle(&mut self) -> Result<()> {
        let model = self.model.clone();
        // A stage gives up after 30 seconds, and a first run can take more.
        for _ in 0..6 {
            let model = model.clone();
            let done = self.stage.finished(move |_, cx| {
                let model = model.read(cx);
                let waits = model.is_busy() || model.is_signing_in() || model.plan.is_none();
                waits.then_some("the work")
            });
            if done.await.is_ok() {
                return self.settle().await;
            }
        }
        Err(std::io::Error::other("the work does not end").into())
    }

    async fn shoot(&mut self, name: &str) -> Result<()> {
        self.stage.frames(2).await?;
        let picture = self.stage.capture()?;
        let file = self.pictures.join(format!("{name}.png"));
        snapshot::save(&file, &picture)?;
        println!(
            "{} {}x{}",
            file.display(),
            picture.width(),
            picture.height()
        );
        Ok(())
    }

    fn change(
        &mut self,
        change: impl FnOnce(&mut Model, &mut goshui::kit::Context<Model>),
    ) -> Result<()> {
        let model = self.model.clone();
        self.stage.update(|_, cx| model.update(cx, change))
    }
}

pub fn run() -> ! {
    let mut arguments = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(pictures), Some(backups)) = (arguments.next(), arguments.next()) else {
        eprintln!("Name a folder for the pictures and a new one for the backups.");
        std::process::exit(2);
    };
    let everything = arguments.next().is_some();
    if backups.exists() {
        eprintln!("{} exists already. Nothing was changed.", backups.display());
        std::process::exit(2);
    }
    let Some(work) = std::env::var_os(FOLDER).map(PathBuf::from) else {
        std::process::exit(supervise(&backups));
    };
    run_script(async move |cx| script(&cx, &work, pictures, &backups, everything).await)
}

/// Runs this program again with a git that finds the origins on this
/// computer, and cleans up after it, however it ended.
fn supervise(backups: &Path) -> i32 {
    let work = TempFolder::new("capture");
    let run = || -> Result<i32> {
        let config = redirect(work.path())?;
        let status = Command::new(std::env::current_exe()?)
            .args(std::env::args_os().skip(1))
            .env(FOLDER, work.path())
            .env("GIT_CONFIG_GLOBAL", config)
            .status()?;
        Ok(status.code().unwrap_or(1))
    };
    let code = run().unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    });
    // Only what this program made: the folder was not there before.
    std::fs::remove_dir_all(backups).ok();
    code
}

async fn script(
    cx: &AsyncApp,
    work: &Path,
    pictures: PathBuf,
    backups: &Path,
    everything: bool,
) -> Result<()> {
    let repos = demo::repos();
    let names: Vec<String> = repos
        .iter()
        .filter_map(|repo| repo["full_name"].as_str())
        .filter(|name| !name.ends_with("/tide-tables"))
        .map(str::to_string)
        .collect();
    origins(work, &names)?;
    let github = GitHub::start(repos, demo::events())?;
    let destination = backups.to_string_lossy().into_owned();
    let store = ProfileStore::at(work.join("profile").join(PROFILE_FILENAME));
    let connect = github.connect();
    let model = cx.update(|cx| cx.new(|cx| Model::new(store, connect, cx)));
    let view = model.clone();
    let (stage, main) = Stage::open(cx, size(px(LAPTOP.0), px(LAPTOP.1)), move |window, cx| {
        cx.set_app_identity(crate::APP_ID, crate::NAME);
        cx.new(|cx| Main::new(view, WindowState::default(), None, window, cx))
    })
    .await?;
    let mut studio = Studio {
        stage,
        main,
        model,
        pictures,
    };
    studio.stage.draw_as_active().await?;
    let (light, dark) = (CarbonTheme::G10, CarbonTheme::G100);

    // The first start.
    studio.look(light, 1.0).await?;
    studio.settle().await?;
    studio.shoot("connect-light").await?;
    studio.look(dark, 1.0).await?;
    studio.shoot("connect-dark").await?;
    if everything {
        let main = studio.main.clone();
        studio
            .stage
            .update(|window, cx| main.update(cx, |main, cx| main.show_device_code(window, cx)))?;
        studio.change(|model, cx| model.start_device_sign_in(cx))?;
        studio.settle().await?;
        studio.shoot("x-connect-device").await?;
        studio.change(|model, cx| model.cancel_sign_in(cx))?;
    }

    studio.change(|model, cx| {
        model.profile.settings.notifications = false;
        model.sign_in_with(TOKEN, cx);
    })?;
    studio.idle().await?;
    if everything {
        studio.go(Page::Overview).await?;
        studio.shoot("x-overview-new-dark").await?;
    }

    // A backup of the most of it, by the application.
    let history = demo::history(&destination);
    studio.change(|model, cx| {
        model.choose_destination(destination.clone(), cx);
        model.profile.backup_history = history;
        let chosen = model
            .repos()
            .iter()
            .filter(|repo| !NOT_YET.contains(&repo.name.as_str()));
        let chosen: HashSet<i64> = chosen.map(|repo| repo.id).collect();
        model.select(chosen, cx);
        model.start_backup(cx);
    })?;
    studio.idle().await?;
    studio.change(|model, cx| model.clear_selection(cx))?;

    for (theme, tone) in [(light, "light"), (dark, "dark")] {
        studio.look(theme, 1.0).await?;
        studio.go(Page::Overview).await?;
        studio.shoot(&format!("main-{tone}")).await?;

        studio.go(Page::Repositories).await?;
        let wanted = ["tidemark", "paperlane", "lantern", "harbor-api"];
        studio.change(|model, cx| {
            let chosen = model
                .repos()
                .iter()
                .filter(|repo| wanted.contains(&repo.name.as_str()));
            let chosen = chosen.map(|repo| repo.id).collect();
            model.select(chosen, cx);
        })?;
        studio.settle().await?;
        studio.shoot(&format!("repositories-{tone}")).await?;

        let main = studio.main.clone();
        studio.stage.update(|_, cx| {
            let page = main.read(cx).repositories.clone();
            page.update(cx, |page, cx| page.show_detail(1, cx));
        })?;
        studio.settle().await?;
        studio.shoot(&format!("repository-details-{tone}")).await?;
        let main = studio.main.clone();
        studio.stage.update(|_, cx| {
            let page = main.read(cx).repositories.clone();
            page.update(cx, |page, cx| {
                page.detail_open = false;
                cx.notify();
            });
        })?;
        studio.change(|model, cx| commands::set_view(model, "grid", cx))?;
        studio.settle().await?;
        studio.shoot(&format!("repositories-tiles-{tone}")).await?;
        studio.change(|model, cx| commands::set_view(model, "table", cx))?;

        studio.options().await?;
        studio.shoot(&format!("backup-{tone}")).await?;
        studio.go(Page::History).await?;
        studio.shoot(&format!("history-{tone}")).await?;
        studio.go(Page::Settings).await?;
        studio.shoot(&format!("settings-{tone}")).await?;
    }

    // Every backup again, held in the middle.
    studio.change(|model, cx| {
        model.change_options(|options| options.max_concurrent = 2, cx);
        let all = model.repos().iter().map(|repo| repo.id).collect();
        model.select(all, cx);
        model.start_backup(cx);
    })?;
    let model = studio.model.clone();
    studio
        .stage
        .finished(move |_, cx| {
            let done = model.read(cx).run.finished_count();
            (done < 12).then_some("the first half")
        })
        .await?;
    studio.go(Page::Backup).await?;
    studio.shoot("backup-progress-dark").await?;
    studio.change(|model, cx| {
        if !model.is_paused() {
            model.toggle_pause(cx);
        }
    })?;
    studio.look(light, 1.0).await?;
    studio.shoot("backup-progress-light").await?;
    studio.change(|model, cx| {
        if model.is_paused() {
            model.toggle_pause(cx);
        }
    })?;
    studio.idle().await?;
    studio.go(Page::Backup).await?;
    if everything {
        studio.shoot("x-backup-failed-light").await?;
    }
    let main = studio.main.clone();
    studio
        .stage
        .update(|window, cx| main.update(cx, |main, cx| main.verify(window, cx)))?;
    studio.idle().await?;
    studio.go(Page::Verify).await?;
    studio.shoot("verify-light").await?;
    studio.look(dark, 1.0).await?;
    studio.shoot("verify-dark").await?;

    if everything {
        rehearse(&mut studio).await?;
    }
    studio.stage.close().await
}

/// Pictures for the eyes of developers: each page in small and large
/// windows, large letters, other themes and with strong contrast.
async fn rehearse(studio: &mut Studio) -> Result<()> {
    let main = studio.main.clone();
    studio.stage.update(|window, cx| {
        let commands = main.read(cx).commands.clone();
        goshui::desktop::Commands::open_palette(&commands, window, cx);
    })?;
    studio.settle().await?;
    studio.shoot("x-palette-dark").await?;
    studio.stage.update(|window, cx| {
        use goshui::kit::component::WindowExt as _;
        window.close_all_dialogs(cx);
    })?;
    for (question, name) in [(0, "sign-out"), (1, "history"), (2, "about")] {
        let main = studio.main.clone();
        studio.stage.update(|window, cx| {
            main.update(cx, |main, cx| match question {
                0 => main.ask_sign_out(window, cx),
                1 => main.ask_clear_history(window, cx),
                _ => main.show_about(window, cx),
            });
        })?;
        studio.settle().await?;
        studio.shoot(&format!("x-dialog-{name}")).await?;
        studio.stage.update(|window, cx| {
            use goshui::kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        })?;
        studio.settle().await?;
    }
    studio.go(Page::Settings).await?;
    for (name, y) in [("backups", 200.), ("account", 232.)] {
        studio.click(330., y).await?;
        studio.shoot(&format!("x-settings-{name}")).await?;
    }
    let sizes: [(&str, (f32, f32), f32, CarbonTheme); 6] = [
        ("small", (480., 420.), 1.0, CarbonTheme::G10),
        ("narrow", (640., 800.), 1.0, CarbonTheme::G90),
        ("large", (1920., 1080.), 1.0, CarbonTheme::White),
        ("scale150", (1200., 760.), 1.5, CarbonTheme::G10),
        ("scale200", (1200., 760.), 2.0, CarbonTheme::G100),
        ("g50", (1000., 700.), 1.0, CarbonTheme::G50),
    ];
    for (name, (width, height), scale, theme) in sizes {
        studio.look(theme, scale).await?;
        studio.stage.resize(size(px(width), px(height))).await?;
        for page in Page::ALL.into_iter().skip(1) {
            studio.go(page).await?;
            studio.shoot(&format!("x-{name}-{}", page.id())).await?;
        }
        if width < 660. {
            // One page of the settings instead of their list.
            studio.click(80., 200.).await?;
            studio.shoot(&format!("x-{name}-settings-page")).await?;
        }
        studio.options().await?;
        studio.shoot(&format!("x-{name}-options")).await?;
    }
    studio
        .stage
        .resize(size(px(LAPTOP.0), px(LAPTOP.1)))
        .await?;
    for (density, name) in [
        (Density::Compact, "compact"),
        (Density::Comfortable, "comfortable"),
    ] {
        studio.change(|model, cx| {
            model.change_settings(
                |settings| {
                    settings.appearance.density = appearance::density_key(density);
                    settings.appearance.high_contrast = density == Density::Compact;
                },
                cx,
            );
        })?;
        studio.look(CarbonTheme::White, 1.0).await?;
        studio.go(Page::Repositories).await?;
        studio.shoot(&format!("x-{name}-repositories")).await?;
    }
    Ok(())
}
