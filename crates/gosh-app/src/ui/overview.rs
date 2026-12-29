//! How well the account is covered, and what happened last.

use super::{
    Page, date_time, duration, follow, heading, open_folder, page, repositories, result_of, run,
    section_title, state_line,
};
use crate::commands::{ChooseDestination, GoBackup, GoHistory, GoRepositories, RefreshAccount};
use crate::model::Model;
use gosh_core::profile::HistoryEntry;
use gosh_core::types::{GitHubEvent, repo_stats};
use goshui::controls::{
    Button, ButtonKind, ControlSize, EmptyState, InlineLoading, ProgressBar, Status,
};
use goshui::kit::{
    AnyElement, App, Context, Div, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    Subscription, Window, div, prelude::FluentBuilder as _, relative,
};
use goshui::own_controls::readable;
use goshui::scroll::ScrollArea;
use goshui::theme::{CarbonText as _, scaled, scaled_px, type_style};
use goshui::words::ActiveWords as _;
use goshui::{ActiveCarbon as _, CarbonIcon};
use std::collections::HashMap;

const RECENT: usize = 5;
const LANGUAGES: usize = 5;
const EVENTS: usize = 6;

pub struct OverviewPage {
    model: Entity<Model>,
    _follow: Subscription,
}

impl OverviewPage {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        Self {
            _follow: follow(&model, cx),
            model,
        }
    }

    /// The one thing that people open this page for.
    fn coverage(&self, wide: bool, cx: &Context<Self>) -> Div {
        let model = self.model.read(cx);
        let (covered, all) = (model.backed_up.len(), model.repos().len());
        let missing = all.saturating_sub(covered);
        let destination = model.options.destination.clone();
        let carbon = cx.carbon();
        let title = if destination.is_empty() {
            "Choose where your backups go".to_string()
        } else if all == 0 {
            "This account has no repositories yet".to_string()
        } else if missing == 0 {
            "Every repository is backed up".to_string()
        } else {
            format!(
                "{} of {} are backed up",
                cx.words().numbers.whole(covered),
                repositories(all, cx)
            )
        };
        let text = if destination.is_empty() {
            "A folder on this computer, an external disk or a network share.".to_string()
        } else {
            match model.profile.backup_history.first() {
                Some(last) => format!(
                    "{destination} \u{b7} last backup {} UTC",
                    date_time(&last.date())
                ),
                None => format!("{destination} \u{b7} no backup yet"),
            }
        };
        let share = if all == 0 {
            0.0
        } else {
            covered as f32 / all as f32
        };
        let bar = ProgressBar::new("coverage", "Backed up repositories")
            .value(share)
            .helper(format!("{}%", (share * 100.0).floor()));
        let bar = if missing == 0 && all > 0 {
            bar.finished(Status::Success)
        } else {
            bar
        };
        let model = self.model.clone();
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.))
            .map(|row| {
                if destination.is_empty() {
                    return row.child(
                        Button::new("choose-folder", "Choose a folder\u{2026}")
                            .icon(CarbonIcon::Folder)
                            .on_click(run(ChooseDestination)),
                    );
                }
                row.child(
                    Button::new("back-up", "Back up\u{2026}")
                        .icon(CarbonIcon::Archive)
                        .on_click(run(GoBackup)),
                )
                .when(missing > 0, |row| {
                    row.child(
                        Button::new("show-missing", format!("Show the {missing} missing"))
                            .kind(ButtonKind::Tertiary)
                            .on_click(move |_, window, cx| {
                                model.update(cx, |model, cx| model.search_for("is:missing", cx));
                                window.dispatch_action(Box::new(GoRepositories), cx);
                            }),
                    )
                })
            });
        let words = div()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .child(heading("covered", title, 2, type_style::HEADING_04))
            .child(readable("destination", text).text_color(carbon.text_secondary))
            .when(!destination.is_empty() && all > 0, |words| {
                words.child(div().w_full().max_w(scaled(560.)).mt(scaled(8.)).child(bar))
            });
        div()
            .w_full()
            .flex()
            .gap(scaled(24.))
            .map(|row| {
                if wide {
                    row.items_end()
                } else {
                    row.flex_col().items_start()
                }
            })
            .child(words)
            .child(actions.flex_none())
    }

    fn figures(&self, cx: &Context<Self>) -> Div {
        let model = self.model.read(cx);
        let stats = repo_stats(model.repos());
        let whole = |number: u64| cx.words().numbers.whole(number as usize);
        let changed = model
            .changed_since_backup()
            .map_or_else(|| "\u{2013}".to_string(), |changed| whole(changed as u64));
        let carbon = cx.carbon();
        let figures = [
            (
                "repositories",
                "Repositories",
                whole(stats.repositories as u64),
            ),
            ("changed", "Pushed since last backup", changed),
            ("stars", "Stars", whole(stats.stars)),
            ("forks", "Forks", whole(stats.forks)),
        ];
        div()
            .w_full()
            .py(scaled(16.))
            .border_y_1()
            .border_color(carbon.border_subtle_00)
            .flex()
            .flex_wrap()
            .gap_x(scaled(48.))
            .gap_y(scaled(16.))
            .children(figures.map(|(id, label, value)| {
                div()
                    .min_w(scaled(96.))
                    .flex()
                    .flex_col()
                    .gap(scaled(2.))
                    .child(
                        readable(id, label)
                            .type_style(type_style::LABEL_01)
                            .text_color(carbon.text_secondary),
                    )
                    .child(readable((id, 1usize), value).type_style(type_style::HEADING_03))
            }))
    }

    fn history(&self, cx: &Context<Self>) -> Div {
        let entries = &self.model.read(cx).profile.backup_history;
        if entries.is_empty() {
            return block("recent", "Recent backups").child(
                readable(
                    "no-backups",
                    "No backups recorded yet. Select repositories, then start the first one.",
                )
                .text_color(cx.carbon().text_secondary),
            );
        }
        let title = div()
            .w_full()
            .h(scaled(18.))
            .flex()
            .items_center()
            .justify_between()
            .child(section_title("recent", "Recent backups"))
            .child(
                Button::new("view-history", "View history")
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small)
                    .on_click(run(GoHistory)),
            );
        let rows = entries.iter().take(RECENT).enumerate();
        column().child(title).child(
            div()
                .w_full()
                .children(rows.map(|(index, entry)| self.entry(index, entry, cx))),
        )
    }

    fn entry(&self, index: usize, entry: &HistoryEntry, cx: &App) -> AnyElement {
        let carbon = cx.carbon();
        let (sign, result) = result_of(&entry.status());
        let number = usize::try_from(entry.repo_count()).unwrap_or(0);
        let folder = entry.destination();
        let text = format!(
            "{} \u{b7} {} \u{b7} {}",
            gosh_core::format::date_part(&entry.date()),
            repositories(number, cx),
            duration(entry.duration_millis())
        );
        let model = self.model.clone();
        div()
            .w_full()
            .min_h(scaled(40.))
            .py(scaled(4.))
            .flex()
            .items_center()
            .gap(scaled(16.))
            .border_b_1()
            .border_color(carbon.border_subtle_00)
            .child(
                state_line(("result", index), Some(sign), result, cx)
                    .w(scaled(96.))
                    .flex_none(),
            )
            .child(
                readable(("entry", index), text)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(carbon.text_secondary),
            )
            .child(
                Button::new(("open", index), "Open folder")
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small)
                    .on_click(move |_, _, cx| open_folder(folder.as_ref(), &model, cx)),
            )
            .into_any_element()
    }

    fn languages(&self, cx: &Context<Self>) -> Div {
        let repos = self.model.read(cx).repos();
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for repo in repos {
            *counts.entry(repo.language_bucket()).or_default() += 1;
        }
        let mut counts: Vec<(&str, usize)> = counts.into_iter().collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let most = counts.first().map_or(1, |(_, count)| *count).max(1);
        let carbon = cx.carbon();
        let rows = counts.into_iter().take(LANGUAGES).enumerate();
        block("languages", "Languages").children(rows.map(|(index, (language, number))| {
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(scaled(12.))
                .child(
                    readable(("language", index), language.to_string())
                        .w(scaled(104.))
                        .flex_none()
                        .truncate(),
                )
                .child(
                    div()
                        .flex_1()
                        .h(scaled(8.))
                        .bg(carbon.layer_accent_01)
                        .child(
                            div()
                                .h_full()
                                .w(relative(number as f32 / most as f32))
                                .bg(carbon.chart_color(0)),
                        ),
                )
                .child(
                    readable(("language-count", index), cx.words().numbers.whole(number))
                        .w(scaled(40.))
                        .flex_none()
                        .text_right()
                        .text_color(carbon.text_secondary),
                )
        }))
    }

    fn activity(&self, cx: &Context<Self>) -> Div {
        let events = self
            .model
            .read(cx)
            .account
            .as_ref()
            .map(|account| &account.events);
        let list = block("activity-on-github", "Activity on GitHub");
        let Some(events) = events.filter(|events| !events.is_empty()) else {
            return list.child(
                readable("no-activity", "No recent activity.")
                    .text_color(cx.carbon().text_secondary),
            );
        };
        list.children(
            events
                .iter()
                .take(EVENTS)
                .enumerate()
                .map(|(index, event)| {
                    div()
                        .w_full()
                        .flex()
                        .gap(scaled(12.))
                        .child(
                            readable(("event", index), what_happened(event))
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(
                            readable(
                                ("event-date", index),
                                gosh_core::format::date_part(&event.created_at).to_string(),
                            )
                            .flex_none()
                            .text_color(cx.carbon().text_secondary),
                        )
                }),
        )
    }
}

fn column() -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .items_start()
        .gap(scaled(12.))
}

fn block(id: &'static str, title: &'static str) -> Div {
    column().child(section_title(id, title))
}

/// The kinds of events that GitHub sends, in the words of people.
fn what_happened(event: &GitHubEvent) -> String {
    let verb = match event.event_type.as_str() {
        "PushEvent" => "Pushed to",
        "CreateEvent" => "Created something in",
        "DeleteEvent" => "Deleted something in",
        "ForkEvent" => "Forked",
        "WatchEvent" => "Starred",
        "IssuesEvent" => "Changed an issue in",
        "IssueCommentEvent" => "Commented on an issue in",
        "PullRequestEvent" => "Changed a pull request in",
        "PullRequestReviewEvent" | "PullRequestReviewCommentEvent" => "Reviewed a pull request in",
        "CommitCommentEvent" => "Commented on a commit in",
        "ReleaseEvent" => "Published a release of",
        "MemberEvent" => "Added someone to",
        "PublicEvent" => "Made public:",
        "GollumEvent" => "Edited the wiki of",
        other => return format!("{other} \u{b7} {}", event.repo.name),
    };
    format!("{verb} {}", event.repo.name)
}

impl Render for OverviewPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let refresh = Button::new("refresh", "Refresh")
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Medium)
            .icon(CarbonIcon::Renew)
            .loading(model.account.is_some() && model.is_signing_in())
            .on_click(run(RefreshAccount))
            .into_any_element();
        if model.account.is_none() {
            let waiting = div().size_full().p(scaled(24.)).map(|page| {
                if model.is_signing_in() {
                    page.child(InlineLoading::new("loading", "Loading your repositories"))
                } else {
                    page.child(EmptyState::new(
                        CarbonIcon::Link,
                        "Not connected",
                        "Connect to GitHub to see your repositories.",
                    ))
                }
            });
            return page(Page::Overview, "", [], waiting, cx);
        }
        let account = model
            .login()
            .map(|login| format!("@{login}"))
            .unwrap_or_default();
        let wide = window.viewport_size().width >= scaled_px(1040., cx);
        let columns = div().w_full().flex().map(|row| {
            let history = self.history(cx);
            let side = div()
                .flex()
                .flex_col()
                .gap(scaled(40.))
                .child(self.languages(cx))
                .child(self.activity(cx));
            if wide {
                row.gap(scaled(56.))
                    .child(div().flex_1().min_w_0().child(history))
                    .child(side.w(scaled(320.)).flex_none())
            } else {
                row.flex_col()
                    .gap(scaled(40.))
                    .child(history)
                    .child(side.w_full())
            }
        });
        let content = ScrollArea::vertical("overview-page").child(
            div()
                .w_full()
                .max_w(scaled(1240.))
                .px(scaled(24.))
                .py(scaled(32.))
                .flex()
                .flex_col()
                .gap(scaled(32.))
                .child(self.coverage(wide, cx))
                .child(self.figures(cx))
                .child(columns),
        );
        page(Page::Overview, account, [refresh], content, cx)
    }
}
