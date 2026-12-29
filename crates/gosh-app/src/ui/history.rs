//! The earlier backups, newest first.

use super::{
    Page, count, date_time, duration, follow, open_folder, page, result_of, run, state_cell,
};
use crate::commands::{ClearHistory, ExportHistory};
use crate::model::Model;
use gosh_core::profile::HistoryEntry;
use goshui::controls::{Button, ButtonKind, ControlSize};
use goshui::data::{Column, DataGrid, GridState, SortOrder, grid_state};
use goshui::kit::{
    ClipboardItem, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    Subscription, Window, div,
};
use goshui::menu::PopupMenuItem;
use goshui::own_controls::readable;
use goshui::theme::scaled;
use goshui::{ActiveCarbon as _, CarbonIcon};

pub struct Row {
    /// Two entries of an old profile can have the same id, or none.
    key: String,
    entry: HistoryEntry,
}

fn rows(history: &[HistoryEntry]) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::with_capacity(history.len());
    for entry in history {
        let id = entry.id();
        let same = rows.iter().filter(|row| row.entry.id() == id).count();
        rows.push(Row {
            key: format!("{id}#{same}"),
            entry: entry.clone(),
        });
    }
    rows
}

pub struct HistoryPage {
    model: Entity<Model>,
    grid: Entity<GridState<Row>>,
    _subscriptions: Vec<Subscription>,
}

impl HistoryPage {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let columns = vec![
            Column::text("Date (UTC)", 152., |row: &Row| date_time(&row.entry.date()))
                .compare(|a, b| a.entry.date().cmp(&b.entry.date()))
                .primary(),
            Column::text("Result", 128., |row: &Row| result_of(&row.entry.status()).1).draw(
                |row, cx| {
                    let (sign, text) = result_of(&row.entry.status());
                    state_cell(Some(sign), text, cx)
                },
            ),
            Column::number("Repositories", 120., |row: &Row| {
                row.entry.repo_count() as f64
            })
            .format(|row| row.entry.repo_count().to_string()),
            Column::number("Failed", 88., |row: &Row| {
                row.entry.failed_repos().len() as f64
            })
            .format(|row| row.entry.failed_repos().len().to_string()),
            Column::number("Duration", 112., |row: &Row| {
                row.entry.duration_millis() as f64
            })
            .format(|row| duration(row.entry.duration_millis())),
            Column::text("Folder", 240., |row: &Row| row.entry.destination()).grow(),
        ];
        let first = rows(&model.read(cx).profile.backup_history);
        let grid = grid_state(columns, |row: &Row| row.key.clone(), first, window, cx);
        grid.update(cx, |grid, cx| {
            grid.set_multiple(false, cx);
            grid.sort_by(Some((0, SortOrder::Descending)), cx);
        });
        Self {
            _subscriptions: vec![
                follow(&model, cx),
                cx.observe(&model, |this, _, cx| this.sync(cx)),
            ],
            model,
            grid,
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let history = &self.model.read(cx).profile.backup_history;
        let old = self.grid.read(cx).rows();
        let same = old.len() == history.len()
            && old
                .iter()
                .zip(history)
                .all(|(row, entry)| row.entry == *entry);
        if !same {
            let rows = rows(history);
            self.grid
                .update(cx, |grid, cx| grid.update_rows(|old| *old = rows, cx));
        }
    }
}

impl Render for HistoryPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let number = self.grid.read(cx).rows().len();
        let state = match number {
            0 => String::new(),
            number => count(number, "backup", "backups", cx),
        };
        let actions = [
            Button::new("export", "Export\u{2026}")
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Medium)
                .icon(CarbonIcon::Export)
                .disabled(number == 0)
                .on_click(run(ExportHistory))
                .into_any_element(),
            Button::new("clear", "Clear\u{2026}")
                .kind(ButtonKind::DangerGhost)
                .size(ControlSize::Medium)
                .icon(CarbonIcon::TrashCan)
                .disabled(number == 0)
                .on_click(run(ClearHistory))
                .into_any_element(),
        ];
        let (grid, model) = (self.grid.clone(), self.model.clone());
        let table = DataGrid::new("Earlier backups", &self.grid)
            .on_background()
            .empty(
                CarbonIcon::Time,
                "No backups recorded yet",
                "Every backup is listed here with its result and its folder.",
            )
            .details(|row: &Row, _, cx| details(row, cx))
            .context_menu(move |row, menu, _, cx| {
                let Some(row) = grid.read(cx).rows().get(row) else {
                    return menu;
                };
                let (folder, id, model) = (row.entry.destination(), row.entry.id(), model.clone());
                menu.item(
                    PopupMenuItem::new("Open folder")
                        .icon(CarbonIcon::FolderOpen)
                        .on_click(move |_, _, cx| open_folder(folder.as_ref(), &model, cx)),
                )
                .item(
                    PopupMenuItem::new("Copy the run ID")
                        .icon(CarbonIcon::Copy)
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(id.clone()));
                        }),
                )
            });
        page(Page::History, state, actions, table, cx)
    }
}

fn details(row: &Row, cx: &goshui::kit::App) -> impl IntoElement + use<> {
    let failed = row.entry.failed_repos();
    let options = row.entry.options();
    let kind = match options.clone_type.as_deref() {
        Some("mirror") => "Mirrors",
        _ => "Working copies",
    };
    div()
        .w_full()
        .py(scaled(8.))
        .flex()
        .flex_col()
        .gap(scaled(4.))
        .child(readable(
            "run",
            format!("Run {} \u{b7} {kind}", row.entry.id()),
        ))
        .child(match failed.is_empty() {
            true => readable("failed", "Nothing failed."),
            false => readable("failed", format!("Failed: {}", failed.join(", ")))
                .text_color(cx.carbon().text_error),
        })
}
