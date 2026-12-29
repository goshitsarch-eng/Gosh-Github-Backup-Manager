//! Checking the backups that are there.

use super::{Page, follow, is_tight, page, repositories, run, state_cell};
use crate::commands::{StopWork, VerifyBackups};
use crate::model::{Activity, Model};
use gosh_services::backup::{VerifyRow, VerifyStatus};
use goshui::controls::{Button, ButtonKind, ControlSize, ProgressBar, Status};
use goshui::data::{Column, DataGrid, GridState, SortOrder, grid_state};
use goshui::kit::{
    Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Subscription, Window,
    div, prelude::FluentBuilder as _,
};
use goshui::own_controls::readable;
use goshui::theme::scaled;
use goshui::{ActiveCarbon as _, CarbonIcon};

fn sign(status: VerifyStatus) -> Status {
    match status {
        VerifyStatus::Ok => Status::Success,
        VerifyStatus::Cancelled => Status::Info,
        VerifyStatus::Missing => Status::Warning,
        VerifyStatus::NotARepo | VerifyStatus::WrongRemote | VerifyStatus::Corrupt => Status::Error,
    }
}

/// The place in the order by result: what needs people comes first.
fn urgency(status: VerifyStatus) -> u8 {
    match status {
        VerifyStatus::Corrupt | VerifyStatus::NotARepo | VerifyStatus::WrongRemote => 0,
        VerifyStatus::Missing => 1,
        VerifyStatus::Cancelled => 2,
        VerifyStatus::Ok => 3,
    }
}

/// The column with the result.
const RESULT: usize = 1;

pub struct VerifyPage {
    model: Entity<Model>,
    /// Whether the last look saw a check run.
    verifying: bool,
    pub grid: Entity<GridState<VerifyRow>>,
    _subscriptions: Vec<Subscription>,
}

impl VerifyPage {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let columns = vec![
            Column::text("Repository", 280., |row: &VerifyRow| row.full_name.clone()).primary(),
            Column::text("Result", 168., |row: &VerifyRow| row.status.label())
                .compare(|a, b| urgency(a.status).cmp(&urgency(b.status)))
                .draw(|row, cx| state_cell(Some(sign(row.status)), row.status.label(), cx)),
            Column::text("Details", 320., |row: &VerifyRow| row.detail.clone()).grow(),
        ];
        let grid = grid_state(
            columns,
            |row: &VerifyRow| row.repo_id as u64,
            Vec::new(),
            window,
            cx,
        );
        Self {
            _subscriptions: vec![
                follow(&model, cx),
                cx.observe(&model, |this, _, cx| this.sync(cx)),
            ],
            model,
            verifying: false,
            grid,
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let verifying = model.activity == Activity::Verifying;
        let bad = model.healthy_count() < model.verify_rows.len();
        let rows = &model.verify_rows;
        if self.grid.read(cx).rows() != rows.as_slice() {
            let rows = rows.clone();
            self.grid
                .update(cx, |grid, cx| grid.update_rows(|old| *old = rows, cx));
        }
        if self.verifying != verifying {
            self.verifying = verifying;
            // Nobody should have to look for the copy that is damaged.
            let order = (!verifying && bad).then_some((RESULT, SortOrder::Ascending));
            self.grid.update(cx, |grid, cx| grid.sort_by(order, cx));
        }
    }
}

impl Render for VerifyPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let verifying = model.activity == Activity::Verifying;
        let (checked, all) = (model.verify_rows.len(), model.verify_total);
        let bad = checked - model.healthy_count().min(checked);
        let action = if verifying {
            Button::new(
                "stop",
                if model.is_stopping() {
                    "Stopping"
                } else {
                    model.cancel_label()
                },
            )
            .kind(ButtonKind::Secondary)
            .size(ControlSize::Medium)
            .icon(CarbonIcon::StopFilledAlt)
            .disabled(model.is_stopping())
            .on_click(run(StopWork))
        } else {
            Button::new("verify", "Verify all backups")
                .size(ControlSize::Medium)
                .icon(CarbonIcon::TaskComplete)
                .disabled(model.is_busy() || model.account.is_none())
                .on_click(run(VerifyBackups))
        };
        let state = if verifying {
            format!("{checked} of {all} checked")
        } else if checked == 0 {
            String::new()
        } else if bad == 0 {
            format!("{} checked, all are fine", repositories(checked, cx))
        } else {
            let need = if bad == 1 { "needs" } else { "need" };
            format!(
                "{} checked, {bad} {need} attention",
                repositories(checked, cx)
            )
        };
        let share = if all == 0 {
            0.0
        } else {
            checked as f32 / all as f32
        };
        let about = "Checks at the current backup folder that every copy is there, that it comes \
                     from the right repository, and that git finds no damage (git fsck).";
        let tight = is_tight(window, cx);
        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .when(!tight || verifying, |content| {
                content.child(
                    div()
                        .flex_none()
                        .px(scaled(16.))
                        .py(scaled(12.))
                        .flex()
                        .flex_col()
                        .gap(scaled(12.))
                        .when(!tight, |top| {
                            top.child(
                                readable("about", about)
                                    .max_w(scaled(640.))
                                    .text_color(cx.carbon().text_secondary),
                            )
                        })
                        .children(verifying.then(|| {
                            ProgressBar::new("progress", "Checked repositories")
                                .value(share)
                                .small()
                        })),
                )
            })
            .child(div().flex_1().min_h_0().w_full().child(
                DataGrid::new("Results", &self.grid).on_background().empty(
                    CarbonIcon::TaskComplete,
                    "Nothing checked yet",
                    "Start the check to see the state of every copy.",
                ),
            ));
        page(
            Page::Verify,
            state,
            [action.into_any_element()],
            content,
            cx,
        )
    }
}
