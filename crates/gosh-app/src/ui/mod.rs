//! The window: its frame, its pages and what they share.

mod backup;
mod connect;
mod dialogs;
mod history;
mod overview;
mod repositories;
mod settings;
mod shell;
#[cfg(test)]
mod tests;
mod verify;

use crate::model::{Level, Model, Note};
use goshui::controls::Status;
use goshui::kit::{
    Action, AnyElement, App, AppContext as _, ClickEvent, Context, Div, ElementId, Entity,
    InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions, Pixels, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
};
use goshui::own_controls::readable;
use goshui::theme::{CarbonText as _, TypeStyle, scaled, scaled_px, type_style};
use goshui::words::ActiveWords as _;
use goshui::{ActiveCarbon as _, CarbonIcon};
use std::path::{Path, PathBuf};

pub use shell::{Main, WindowState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Connect,
    Overview,
    Repositories,
    Backup,
    History,
    Verify,
    Settings,
}

impl Page {
    pub const ALL: [Self; 7] = [
        Self::Connect,
        Self::Overview,
        Self::Repositories,
        Self::Backup,
        Self::History,
        Self::Verify,
        Self::Settings,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Connect => "connect",
            Self::Overview => "overview",
            Self::Repositories => "repositories",
            Self::Backup => "backup",
            Self::History => "history",
            Self::Verify => "verify",
            Self::Settings => "settings",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Connect => "Connect to GitHub",
            Self::Overview => "Overview",
            Self::Repositories => "Repositories",
            Self::Backup => "Back up",
            Self::History => "History",
            Self::Verify => "Verify",
            Self::Settings => "Settings",
        }
    }

    pub fn icon(self) -> CarbonIcon {
        match self {
            Self::Connect => CarbonIcon::Link,
            Self::Overview => CarbonIcon::Home,
            Self::Repositories => CarbonIcon::Catalog,
            Self::Backup => CarbonIcon::Archive,
            Self::History => CarbonIcon::Time,
            Self::Verify => CarbonIcon::TaskComplete,
            Self::Settings => CarbonIcon::Settings,
        }
    }

    /// The history and the settings are on this computer.
    pub fn needs_account(self) -> bool {
        !matches!(self, Self::Connect | Self::History | Self::Settings)
    }
}

/// A title that screen readers know as one.
fn heading(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    level: usize,
    style: TypeStyle,
) -> Stateful<Div> {
    let text = text.into();
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(level)
        .aria_label(text.clone())
        .type_style(style)
        .child(text)
}

fn section_title(id: &'static str, text: impl Into<SharedString>) -> Stateful<Div> {
    heading(id, text, 2, type_style::HEADING_COMPACT_01)
}

/// A page: one slim bar with its name, a line about its state and what
/// can be done here, and the content below.
fn page(
    page: Page,
    state: impl Into<SharedString>,
    actions: impl IntoIterator<Item = AnyElement>,
    content: impl IntoElement,
    cx: &App,
) -> Div {
    let carbon = cx.carbon();
    let state = state.into();
    let mut bar = div()
        .flex_none()
        .w_full()
        .min_h(scaled(48.))
        .px(scaled(16.))
        .py(scaled(4.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(scaled(12.))
        .gap_y(scaled(4.))
        .border_b_1()
        .border_color(carbon.border_subtle_00)
        .child(heading("title", page.title(), 1, type_style::HEADING_02).flex_none());
    if !state.is_empty() {
        bar = bar.child(
            readable("state", state)
                .min_w_0()
                .text_color(carbon.text_secondary),
        );
    }
    let actions = div()
        .ml_auto()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(scaled(8.))
        .children(actions);
    div()
        .size_full()
        .min_h_0()
        .flex()
        .flex_col()
        .type_style(type_style::BODY_COMPACT_01)
        .child(bar.child(actions))
        .child(div().flex_1().min_h_0().w_full().child(content))
}

/// Keeps how wide the parent is, once it is laid out, and draws the view
/// again when that changed. Put it into an element with `relative()`.
fn measure<V: 'static>(
    view: &Entity<V>,
    width: impl Fn(&mut V) -> &mut Pixels + 'static,
) -> AnyElement {
    let view = view.clone();
    canvas(
        move |bounds, window, cx| {
            let now = bounds.size.width;
            let before = view.update(cx, |view, _| std::mem::replace(width(view), now));
            if before != now {
                // GPUI ignores what asks for a new frame while it draws one.
                window.defer(cx, move |_, cx| view.update(cx, |_, cx| cx.notify()));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
    .into_any_element()
}

/// Whether there is so little room that a page keeps only what people came
/// for: a small window, or a large one with very large text.
fn is_tight(window: &Window, cx: &App) -> bool {
    let room = window.viewport_size();
    room.width < scaled_px(672., cx) || room.height < scaled_px(560., cx)
}

/// A handler that runs one of the commands of the window.
fn run(action: impl Action + Clone) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| window.dispatch_action(Box::new(action.clone()), cx)
}

/// "1 repository", "1,204 repositories"
fn count(number: usize, one: &str, many: &str, cx: &App) -> String {
    let word = if number == 1 { one } else { many };
    format!("{} {word}", cx.words().numbers.whole(number))
}

fn repositories(number: usize, cx: &App) -> String {
    count(number, "repository", "repositories", cx)
}

fn status_of(level: Level) -> Status {
    match level {
        Level::Success => Status::Success,
        Level::Info => Status::Info,
        Level::Warning => Status::Warning,
        Level::Error => Status::Error,
    }
}

/// A sign and a word, in this order: never a color alone.
fn state_cell(status: Option<Status>, text: impl Into<SharedString>, cx: &App) -> Div {
    let carbon = cx.carbon();
    let sign = status.map(|status| {
        div()
            .flex_none()
            .text_color(status.color(carbon))
            .child(status.icon().glyph())
    });
    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(scaled(8.))
        .children(sign)
        .child(div().min_w_0().truncate().child(text.into()))
}

/// The same outside of a table. There the cell has the name for screen
/// readers, and here the text needs one of its own.
fn state_line(
    id: impl Into<ElementId>,
    status: Option<Status>,
    text: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let sign = status.map(|status| {
        div()
            .flex_none()
            .text_color(status.color(cx.carbon()))
            .child(status.icon().glyph())
    });
    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(scaled(8.))
        .children(sign)
        .child(readable(id, text).min_w_0().truncate())
}

/// The status of a backup in the history, for people.
fn result_of(status: &str) -> (Status, String) {
    let sign = match status {
        "complete" => Status::Success,
        "cancelled" => Status::Info,
        "failed" => Status::Error,
        _ => Status::Warning,
    };
    let mut letters = status.chars();
    let text = match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => "Unknown".to_string(),
    };
    (sign, text)
}

/// "2026-12-20 14:05", as in the profile and always UTC.
fn date_time(iso: &str) -> String {
    match iso.split_once('T') {
        Some((date, time)) => {
            let time: String = time.chars().take(5).collect();
            format!("{date} {time}")
        }
        None => iso.to_string(),
    }
}

/// "42 s", "3 min 05 s", "1 h 02 min"
fn duration(millis: i64) -> String {
    let seconds = millis.max(0) / 1000;
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, _) if millis < 10_000 => format!("{:.1} s", millis.max(0) as f64 / 1000.0),
        (0, 0, seconds) => format!("{seconds} s"),
        (0, minutes, seconds) => format!("{minutes} min {seconds:02} s"),
        (hours, minutes, _) => format!("{hours} h {minutes:02} min"),
    }
}

/// Asks for a folder. Nothing happens when people cancel.
fn ask_folder(
    prompt: &'static str,
    model: &Entity<Model>,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(PathBuf, &mut Window, &mut App) + 'static,
) {
    let answer = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(prompt.into()),
    });
    let model = model.clone();
    window
        .spawn(cx, async move |cx| match answer.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    cx.update(|window, cx| then(path, window, cx)).ok();
                }
            }
            Ok(Err(error)) => {
                cx.update(|_, cx| {
                    model.update(cx, |model, cx| model.folder_dialog_failed(&error, cx));
                })
                .ok();
            }
            // Cancelled, or the window is gone.
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
}

/// Shows a folder in the program of the system, if it is still there.
fn open_folder(path: &Path, model: &Entity<Model>, cx: &mut App) {
    let (path, model) = (path.to_path_buf(), model.downgrade());
    cx.spawn(async move |cx| {
        let looked = path.clone();
        // A folder on a network that is away can take a while to say so.
        let there = cx.background_spawn(async move { looked.is_dir() }).await;
        cx.update(|cx| {
            if there {
                cx.open_with_system(&path);
            } else {
                model
                    .update(cx, |model, cx| model.folder_missing(&path, cx))
                    .ok();
            }
        });
    })
    .detach();
}

/// Opens a link of GitHub or of this project in the browser.
fn open_link(url: &str, model: &Entity<Model>, cx: &mut App) {
    match Model::safe_link(url) {
        Some(url) => cx.open_url(url),
        None => model.update(cx, |model, cx| model.link_refused(cx)),
    }
}

/// A note of the model as one of the notification center.
fn notice(note: &Note, model: &Entity<Model>) -> goshui::desktop::Notice {
    let mut notice =
        goshui::desktop::Notice::new(status_of(note.level), note.title.clone()).key(note.key);
    if !note.text.is_empty() {
        notice = notice.text(note.text.clone());
    }
    if let Some(folder) = note.folder.clone() {
        let model = model.clone();
        notice = notice
            .action("Open folder", move |_, cx| open_folder(&folder, &model, cx))
            .keep_action();
    }
    notice
}

/// Draws a view again whenever the model has changed.
fn follow<V: 'static>(model: &Entity<Model>, cx: &mut Context<V>) -> goshui::kit::Subscription {
    cx.observe(model, |_, _, cx| cx.notify())
}
