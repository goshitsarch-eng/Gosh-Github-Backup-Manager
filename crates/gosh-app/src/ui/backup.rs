//! The options of a backup beside what it would do, and the backup that
//! runs.

use super::{
    Page, ask_folder, dialogs, duration, follow, page, repositories, run, section_title, state_cell,
};
use crate::commands::{
    ChooseDestination, GoRepositories, RetryFailed, StartBackup, StopWork, TogglePause,
};
use crate::model::{Activity, Model, ModelEvent};
use gosh_core::format::{eta_seconds, humanize_size};
use gosh_core::plan::{ERR_DESTINATION, ERR_EMPTY_BATCH};
use gosh_core::profile::BackupOptions;
use gosh_services::archive::ZipStep;
use gosh_services::backup::{BackupRow, RowStatus, ZipProgress};
use gosh_services::timeutil::now_unix_millis;
use goshui::controls::{
    Button, ButtonKind, Checkbox, ControlSize, Field, InlineNotification, MenuButton,
    NotificationKind, ProgressBar, RadioGroup, Status, TabKind, Tabs, Toggle,
};
use goshui::data::{Column, DataGrid, GridState, SortOrder, grid_state};
use goshui::desktop::{DescriptionList, LabelPlace};
use goshui::kit::component::input::{InputEvent, InputState};
use goshui::kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, IntoElement, ParentElement as _,
    Render, Styled as _, Subscription, Task, Window, div, prelude::FluentBuilder as _,
};
use goshui::menu::PopupMenuItem;
use goshui::own_controls::readable;
use goshui::scroll::ScrollArea;
use goshui::theme::{scaled, scaled_px};
use goshui::words::{ActiveWords as _, NumberWords};
use goshui::{ActiveCarbon as _, CarbonIcon};
use std::time::Duration;

fn sign(status: RowStatus) -> Option<Status> {
    match status {
        RowStatus::Complete => Some(Status::Success),
        RowStatus::Failed => Some(Status::Error),
        RowStatus::Cancelled => Some(Status::Info),
        RowStatus::Queued | RowStatus::Cloning | RowStatus::Updating => None,
    }
}

/// The place in the order by status: what needs people comes first.
fn urgency(status: RowStatus) -> u8 {
    match status {
        RowStatus::Failed => 0,
        RowStatus::Cancelled => 1,
        RowStatus::Cloning | RowStatus::Updating => 2,
        RowStatus::Queued => 3,
        RowStatus::Complete => 4,
    }
}

/// The column with the status.
const STATUS: usize = 1;

pub struct BackupPage {
    model: Entity<Model>,
    /// The progress instead of the options.
    pub progress: bool,
    pub destination: Entity<InputState>,
    concurrency: Entity<InputState>,
    compression: Entity<InputState>,
    excludes: Entity<InputState>,
    pub grid: Entity<GridState<BackupRow>>,
    /// Moves the clock on once a second, only while a backup runs.
    clock: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

fn list(patterns: &[String]) -> String {
    patterns.join(", ")
}

fn patterns(text: &str) -> Vec<String> {
    let parts = text
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty());
    parts.map(str::to_string).collect()
}

fn whole(input: &Entity<InputState>, cx: &App) -> Option<u8> {
    input.read(cx).value().trim().parse().ok()
}

impl BackupPage {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let options = model.read(cx).options.clone();
        let destination = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(if cfg!(windows) {
                    r"D:\Backups\GitHub"
                } else {
                    "/backups/github"
                })
                .default_value(options.destination.clone())
        });
        let mut number = |value: u8, most: f64| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(value.to_string())
                    .min(if most < 9. { 1. } else { 0. })
                    .max(most)
                    .step(1.)
            })
        };
        let concurrency = number(options.max_concurrent, 8.);
        let compression = number(options.zip_compression, 9.);
        let excludes = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("node_modules, *.log")
                .default_value(list(&options.exclude_patterns))
        });
        let columns = vec![
            Column::text("Repository", 280., |row: &BackupRow| row.full_name.clone()).primary(),
            Column::text("Status", 144., |row: &BackupRow| row.status.label())
                .compare(|a, b| urgency(a.status).cmp(&urgency(b.status)))
                .draw(|row, cx| state_cell(sign(row.status), row.status.label(), cx)),
            Column::text("Details", 320., |row: &BackupRow| row.error.clone()).grow(),
        ];
        let grid = grid_state(
            columns,
            |row: &BackupRow| row.repo_id as u64,
            Vec::new(),
            window,
            cx,
        );
        let changed = |event: &InputEvent| matches!(event, InputEvent::Change);
        let subscriptions = vec![
            follow(&model, cx),
            cx.observe(&model, |this, _, cx| this.sync(cx)),
            cx.subscribe_in(&model, window, |this, _, event, window, cx| {
                if matches!(event, ModelEvent::OptionsReplaced) {
                    this.show_options(window, cx);
                }
            }),
            cx.subscribe(&destination, move |this, input, event, cx| {
                if changed(event) {
                    let text = input.read(cx).value().to_string();
                    this.change(cx, |options| options.destination = text);
                }
            }),
            cx.subscribe(&concurrency, move |this, input, event, cx| {
                if changed(event)
                    && let Some(number) = whole(&input, cx).filter(|n| (1..=8).contains(n))
                {
                    this.change(cx, |options| options.max_concurrent = number);
                }
            }),
            cx.subscribe(&compression, move |this, input, event, cx| {
                if changed(event)
                    && let Some(number) = whole(&input, cx).filter(|n| *n <= 9)
                {
                    this.change(cx, |options| options.zip_compression = number);
                }
            }),
            cx.subscribe(&excludes, move |this, input, event, cx| {
                if changed(event) {
                    let list = patterns(&input.read(cx).value());
                    this.change(cx, |options| options.exclude_patterns = list);
                }
            }),
        ];
        Self {
            model,
            progress: false,
            destination,
            concurrency,
            compression,
            excludes,
            grid,
            clock: None,
            _subscriptions: subscriptions,
        }
    }

    fn change(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut BackupOptions)) {
        self.model
            .update(cx, |model, cx| model.change_options(change, cx));
    }

    pub fn show_progress(&mut self, cx: &mut Context<Self>) {
        self.progress = true;
        cx.notify();
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let running = model.activity == Activity::BackingUp;
        let failed = model.failed_count() > 0;
        if self.grid.read(cx).rows() != model.run.rows.as_slice() {
            let rows = model.run.rows.clone();
            self.grid
                .update(cx, |grid, cx| grid.update_rows(|old| *old = rows, cx));
        }
        // The clock tells whether the last look saw a backup run.
        if running != self.clock.is_some() {
            // While it runs, the rows keep the order in which they are done.
            // Afterwards, nobody should have to look for the one that failed.
            let order = (!running && failed).then_some((STATUS, SortOrder::Ascending));
            self.grid.update(cx, |grid, cx| grid.sort_by(order, cx));
        }
        if !running {
            self.clock = None;
        } else if self.clock.is_none() {
            self.clock = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    /// Something else than these fields changed the options.
    fn show_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = self.model.read(cx).options.clone();
        for (input, text) in [
            (&self.destination, options.destination.clone()),
            (&self.concurrency, options.max_concurrent.to_string()),
            (&self.compression, options.zip_compression.to_string()),
            (&self.excludes, list(&options.exclude_patterns)),
        ] {
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    pub fn choose_destination(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.progress = false;
        let page = cx.weak_entity();
        ask_folder(
            "Select backup destination",
            &self.model,
            window,
            cx,
            move |folder, _, cx| {
                page.update(cx, |page, cx| {
                    let folder = folder.to_string_lossy().into_owned();
                    page.model
                        .update(cx, |model, cx| model.choose_destination(folder, cx));
                })
                .ok();
            },
        );
    }

    fn presets(&self, cx: &App) -> MenuButton {
        let model = self.model.clone();
        let label = model.read(cx).backup_preset.clone();
        MenuButton::new(
            "backup-presets",
            label.unwrap_or_else(|| "Presets".to_string()),
        )
        .kind(ButtonKind::Ghost)
        .size(ControlSize::Medium)
        .menu(move |mut menu, _, cx| {
            let now = model.read(cx);
            let current = now.backup_preset.clone();
            let presets = &now.settings().backup_presets;
            for name in presets.iter().map(|preset| preset.name.clone()) {
                let (model, chosen) = (model.clone(), name.clone());
                menu = menu.item(
                    PopupMenuItem::new(name.clone())
                        .checked(current.as_ref() == Some(&name))
                        .on_click(move |_, _, cx| {
                            model.update(cx, |model, cx| {
                                model.apply_backup_preset(&chosen, cx);
                            });
                        }),
                );
            }
            if !presets.is_empty() {
                menu = menu.separator();
            }
            let save = model.clone();
            menu = menu.item(
                PopupMenuItem::new("Save as preset\u{2026}")
                    .icon(CarbonIcon::Save)
                    .on_click(move |_, window, cx| save_preset(&save, window, cx)),
            );
            if let Some(name) = current {
                let model = model.clone();
                menu = menu.item(
                    PopupMenuItem::new(format!("Delete \u{201c}{name}\u{201d}"))
                        .icon(CarbonIcon::TrashCan)
                        .danger(true)
                        .on_click(move |_, _, cx| {
                            model.update(cx, |model, cx| model.delete_backup_preset(cx));
                        }),
                );
            }
            menu
        })
    }

    // -----------------------------------------------------------------
    // Options
    // -----------------------------------------------------------------

    fn form(&self, cx: &mut Context<Self>) -> Div {
        let options = self.model.read(cx).options.clone();
        let group = |id: &'static str, title: &'static str| {
            div()
                .w_full()
                .flex()
                .flex_col()
                .items_start()
                .gap(scaled(16.))
                .child(section_title(id, title))
        };
        let destination = group("where", "Where").child(
            div()
                .w_full()
                .flex()
                .items_end()
                .gap(scaled(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Field::text("Backup folder", &self.destination)),
                )
                .child(
                    Button::new("browse", "Browse\u{2026}")
                        .kind(ButtonKind::Tertiary)
                        .size(ControlSize::Medium)
                        .icon(CarbonIcon::Folder)
                        .on_click(run(ChooseDestination)),
                ),
        );
        let destination = destination.child(
            Checkbox::new("by-owner", "One folder for each owner")
                .checked(options.split_by_owner())
                .on_change(cx.processor(|this: &mut Self, on, _, cx| {
                    let split = if on { "owner" } else { "none" };
                    this.change(cx, |options| options.split_by = split.to_string());
                })),
        );
        let copies = group("what", "What")
            .child(
                RadioGroup::new("clone-type", "Kind of copy")
                    .option("Working copy: files that you can open and build")
                    .option("Mirror: every branch and tag, without files to open")
                    .selected(Some(usize::from(options.is_mirror())))
                    .on_change(cx.processor(|this: &mut Self, index: usize, _, cx| {
                        let kind = if index == 1 { "mirror" } else { "full" };
                        this.change(cx, |options| options.clone_type = kind.to_string());
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(scaled(8.))
                    .child(
                        Checkbox::new("forks", "Include forks")
                            .checked(options.include_forks)
                            .on_change(cx.processor(|this: &mut Self, on, _, cx| {
                                this.change(cx, |options| options.include_forks = on);
                            })),
                    )
                    .child(
                        Checkbox::new("archived", "Include archived repositories")
                            .checked(options.include_archived)
                            .on_change(cx.processor(|this: &mut Self, on, _, cx| {
                                this.change(cx, |options| options.include_archived = on);
                            })),
                    ),
            );
        let zip = options.create_zip;
        let how = group("how", "How")
            .child(
                div().w(scaled(240.)).child(
                    Field::number("Repositories at the same time", &self.concurrency)
                        .helper("From 1 to 8"),
                ),
            )
            .child(
                Toggle::new("zip", "ZIP archive of the repositories in this backup")
                    .small()
                    .on(zip)
                    .on_change(cx.processor(|this: &mut Self, on, _, cx| {
                        this.change(cx, |options| options.create_zip = on);
                    })),
            )
            .when(zip, |how| {
                how.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_start()
                        .gap(scaled(16.))
                        .child(
                            div().w(scaled(160.)).child(
                                Field::number("Compression", &self.compression)
                                    .helper("0 is fast, 9 is small"),
                            ),
                        )
                        .child(
                            div().flex_1().min_w(scaled(240.)).child(
                                Field::text("Leave out", &self.excludes)
                                    .helper("Names or patterns, separated by commas"),
                            ),
                        ),
                )
            });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(scaled(40.))
            .child(destination)
            .child(copies)
            .child(how)
    }

    /// What the backup would do, always up to date beside the options.
    fn summary(&self, cx: &Context<Self>) -> Div {
        let model = self.model.read(cx);
        let plan = model.plan.clone().unwrap_or_default();
        let numbers = &cx.words().numbers;
        let free = plan
            .free
            .map_or_else(|| "Unknown".to_string(), humanize_size);
        let mut facts = DescriptionList::new("plan", "Plan")
            .labels(LabelPlace::Beside)
            .item("New", numbers.whole(plan.new))
            .item("Updated", numbers.whole(plan.updates));
        if plan.left_out > 0 {
            facts = facts.item("Left out", numbers.whole(plan.left_out));
        }
        if plan.blocked > 0 {
            facts = facts.item("Cannot be backed up", numbers.whole(plan.blocked));
        }
        let download = match (plan.bytes, plan.updates) {
            (0, 1..) => "Only what is new".to_string(),
            (bytes, _) => format!("about {}", humanize_size(bytes)),
        };
        facts = facts.item("To download", download).item("Free space", free);
        let notice = |status, title: String| {
            InlineNotification::new("plan-notice", status, title).kind(NotificationKind::Static)
        };
        let hint =
            match plan.problem {
                _ if model.is_busy() => None,
                Some(ERR_DESTINATION) => Some(notice(Status::Info, ERR_DESTINATION.to_string())),
                Some(ERR_EMPTY_BATCH) if plan.selected == 0 => Some(
                    notice(Status::Info, "No repositories are selected.".to_string())
                        .action_button("Select", |window, cx| {
                            window.dispatch_action(Box::new(GoRepositories), cx);
                        }),
                ),
                Some(problem) => Some(notice(Status::Warning, problem.to_string())),
                None if plan.is_tight() => Some(
                    notice(Status::Warning, "The disk may be too small".to_string())
                        .text("The sizes from GitHub are rough, so this is only a warning."),
                ),
                None if plan.blocked > 0 => Some(
                    notice(
                        Status::Warning,
                        "Some repositories cannot be backed up".to_string(),
                    )
                    .text("Two have the same folder, or a name is not allowed."),
                ),
                None => None,
            };
        let ready = model.account.is_some()
            && !model.is_busy()
            && plan.problem.is_none()
            && model.plan.is_some();
        let label = match plan.total() {
            0 => "Start backup".to_string(),
            total => format!("Back up {}", repositories(total, cx)),
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(16.))
            .child(section_title("plan-title", "This backup"))
            .child(
                readable(
                    "selected",
                    format!("{} selected", repositories(plan.selected, cx)),
                )
                .text_color(cx.carbon().text_secondary),
            )
            .child(div().w_full().child(facts))
            .children(hint.map(|hint| div().w_full().child(hint)))
            .child(
                Button::new("start", label)
                    .icon(CarbonIcon::PlayFilledAlt)
                    .disabled(!ready)
                    .on_click(run(StartBackup)),
            )
    }

    fn options(&self, window: &Window, cx: &mut Context<Self>) -> ScrollArea {
        let wide = window.viewport_size().width >= scaled_px(1040., cx);
        let summary = self.summary(cx);
        let form = self.form(cx);
        ScrollArea::vertical("backup-options").child(
            div()
                .w_full()
                .max_w(scaled(1120.))
                .px(scaled(24.))
                .py(scaled(24.))
                .flex()
                .map(|row| {
                    if wide {
                        row.items_start()
                            .gap(scaled(64.))
                            .child(div().flex_1().min_w_0().child(form))
                            .child(div().w(scaled(320.)).flex_none().child(summary))
                    } else {
                        row.flex_col().gap(scaled(40.)).child(form).child(summary)
                    }
                }),
        )
    }

    // -----------------------------------------------------------------
    // Progress
    // -----------------------------------------------------------------

    fn progress(&self, cx: &Context<Self>) -> Div {
        let model = self.model.read(cx);
        let running = model.activity == Activity::BackingUp;
        let (done, all) = (model.run.finished_count(), model.run.rows.len());
        let zip = model.zip();
        // Nobody knows the end before the files are counted.
        let share = match zip.map(|zip| zip.step) {
            Some(ZipStep::Counting { .. }) => None,
            Some(ZipStep::Packing { done, all }) => Some(part(done as f64, all as f64)),
            None => Some(part(done as f64, all as f64)),
        };
        let failed = model.failed_count();
        let elapsed = (now_unix_millis() - model.run.started_millis).max(0);
        let text = if model.is_stopping() {
            match zip {
                Some(_) => "Stopping\u{2026}".to_string(),
                None => "Stopping active clones\u{2026}".to_string(),
            }
        } else if model.is_paused() {
            match zip {
                Some(_) => "Paused".to_string(),
                None => "Paused (active clones finish first)".to_string(),
            }
        } else if let Some(zip) = zip {
            zip_text(zip, now_unix_millis(), &cx.words().numbers)
        } else if running {
            match eta_seconds(elapsed / 1000, done as i64, all as i64) {
                Some(left) => format!(
                    "{} so far, about {} left",
                    duration(elapsed),
                    duration(left * 1000)
                ),
                None => format!("{} so far", duration(elapsed)),
            }
        } else if model.run.zip_failed {
            let saved = match failed {
                0 => "The repositories are backed up.".to_string(),
                failed => format!("{failed} failed, the others are backed up."),
            };
            format!("{saved} {}", model.run.message)
        } else {
            match model.run.message.as_str() {
                "Backup partial" if failed == 1 => "1 failed, the others are backed up".into(),
                "Backup partial" => format!("{failed} failed, the others are backed up"),
                message => message.to_string(),
            }
        };
        let label = match zip {
            Some(_) => format!("Packing {} into a ZIP archive", repositories(all, cx)),
            None => format!("{done} of {}", repositories(all, cx)),
        };
        let bar = ProgressBar::new("run", label).helper(text);
        let bar = match share {
            Some(share) => bar.value(share),
            None => bar,
        };
        let bar = match (running, failed) {
            (true, _) => bar,
            (false, 0) if model.run.zip_failed => bar.finished(Status::Warning),
            (false, 0) if done == all => bar.finished(Status::Success),
            (false, 0) => bar.finished(Status::Info),
            (false, failed) if failed < done => bar.finished(Status::Warning),
            (false, _) => bar.finished(Status::Error),
        };
        let control =
            |id: &'static str, label: String| Button::new(id, label).size(ControlSize::Medium);
        let buttons = div().flex_none().flex().gap(scaled(8.)).map(|row| {
            if running {
                let stopping = model.is_stopping();
                let paused = model.is_paused();
                row.child(
                    control("pause", if paused { "Resume" } else { "Pause" }.to_string())
                        .kind(ButtonKind::Tertiary)
                        .icon(if paused {
                            CarbonIcon::PlayFilledAlt
                        } else {
                            CarbonIcon::PauseFilled
                        })
                        .disabled(stopping)
                        .on_click(run(TogglePause)),
                )
                .child(
                    control("stop", model.cancel_label().to_string())
                        .kind(ButtonKind::DangerTertiary)
                        .icon(CarbonIcon::StopFilledAlt)
                        .disabled(stopping)
                        .on_click(run(StopWork)),
                )
            } else {
                row.when(failed > 0, |row| {
                    row.child(
                        control("retry", format!("Retry {failed} failed"))
                            .icon(CarbonIcon::Restart)
                            .disabled(model.is_busy())
                            .on_click(run(RetryFailed)),
                    )
                })
            }
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .px(scaled(16.))
                    .py(scaled(16.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(24.))
                    .child(div().flex_1().min_w(scaled(240.)).child(bar))
                    .child(buttons),
            )
            .child(
                div().flex_1().min_h_0().w_full().child(
                    DataGrid::new("Repositories of this backup", &self.grid)
                        .on_background()
                        .empty(
                            CarbonIcon::Archive,
                            "No backup in progress",
                            "Start one on the page with the options.",
                        ),
                ),
            )
    }
}

fn part(done: f64, all: f64) -> f32 {
    if all > 0. { (done / all) as f32 } else { 0. }
}

/// How far the ZIP is, and how long it still takes.
fn zip_text(zip: ZipProgress, now_millis: i64, numbers: &NumberWords) -> String {
    match zip.step {
        ZipStep::Counting { files } => {
            format!("Looking for the files, {} so far", numbers.whole(files))
        }
        ZipStep::Packing { done, all } if done >= all => "Finishing the file\u{2026}".to_string(),
        ZipStep::Packing { done, all } => {
            let text = format!("{} of {}", humanize_size(done), humanize_size(all));
            let seconds = (now_millis - zip.since_millis).max(0) / 1000;
            // The first seconds say little about the rest.
            let left = eta_seconds(seconds, done as i64, all as i64).filter(|_| seconds >= 3);
            match left {
                Some(left) => format!("{text}, about {} left", duration(left * 1000)),
                None => text,
            }
        }
    }
}

fn save_preset(model: &Entity<Model>, window: &mut Window, cx: &mut App) {
    let now = model.read(cx);
    let name = now.backup_preset.clone().unwrap_or_default();
    let helper = format!(
        "Keeps these options and the {} you have selected.",
        repositories(now.selected.len(), cx)
    );
    let model = model.clone();
    dialogs::ask_name(
        dialogs::NameDialog {
            title: "Save the backup as a preset",
            label: "Name",
            helper: helper.into(),
            name: name.into(),
        },
        window,
        cx,
        move |name, _, cx| {
            let saved = model.update(cx, |model, cx| model.save_backup_preset(name, cx));
            saved
                .then_some(())
                .ok_or("Enter a name for the preset.".into())
        },
    );
}

impl Render for BackupPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let running = model.activity == Activity::BackingUp;
        let actions: Vec<AnyElement> = if self.progress {
            Vec::new()
        } else {
            vec![self.presets(cx).into_any_element()]
        };
        let tabs = Tabs::new("backup-tabs")
            .label("Backup")
            .kind(TabKind::Line)
            .tab("Options")
            .tab(if running { "Running now" } else { "Last run" })
            .selected(usize::from(self.progress))
            .on_select(cx.processor(|this: &mut Self, index: usize, _, cx| {
                this.progress = index == 1;
                cx.notify();
            }));
        let content = if self.progress {
            self.progress(cx).into_any_element()
        } else {
            self.options(window, cx).into_any_element()
        };
        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_none().w_full().child(tabs))
            .child(div().flex_1().min_h_0().w_full().child(content));
        page(Page::Backup, "", actions, content, cx)
    }
}
