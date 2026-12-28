//! Page rendering. State transitions live in `app.rs`; these
//! functions only build elements from current state and dispatch
//! `UiAction`s.

use crate::app::{
    AppView, AuthMethod, BackupTab, ButtonKind, ConfirmKind, DOCS, DropdownKind, PROJECT, Page,
    UiAction,
};
use crate::theme;
use gosh_core::filter::{SortKey, VisibilityFilter, languages, owners};
use gosh_core::format::{date_part, eta_seconds};
use gosh_core::types::repo_stats;
use gosh_services::backup::RowStatus;
use gosh_services::timeutil::now_unix_millis;
use gpui::{Context, Window, div, img, prelude::*, px, uniform_list};
use std::path::PathBuf;

fn page_column() -> gpui::Div {
    div().flex().flex_col().gap_4().w_full()
}

fn heading(view: &AppView, text: &'static str) -> gpui::Div {
    div()
        .text_size(px(36.0))
        .font_weight(theme::FONT_WEIGHT_HEADING)
        .text_color(view.palette.ink)
        .child(text)
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

impl AppView {
    pub(crate) fn render_sidebar(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = self.palette;
        let login = self
            .account
            .as_ref()
            .map(|account| account.user.login.clone())
            .unwrap_or_default();
        let mut side = div()
            .w(theme::SIDEBAR_WIDTH)
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .p(theme::CARD_PADDING)
            .bg(p.panel)
            .border_r_1()
            .border_color(p.edge)
            .child(div().text_size(px(32.0)).text_color(p.accent).child("Gosh"))
            .child(
                div()
                    .text_size(px(15.0))
                    .text_color(p.muted)
                    .child("Backup Manager"),
            )
            .child(div().h(px(1.0)).w_full().bg(p.edge));

        for (id, page) in [
            ("nav-dashboard", Page::Dashboard),
            ("nav-repositories", Page::Repositories),
            ("nav-backup", Page::Backup),
            ("nav-settings", Page::Settings),
            ("nav-about", Page::About),
        ] {
            side = side.child(
                self.button(
                    cx,
                    id,
                    page.title(),
                    if self.page == page {
                        ButtonKind::Primary
                    } else {
                        ButtonKind::Normal
                    },
                    false,
                    UiAction::Navigate(page),
                )
                .w_full(),
            );
        }
        side = side.child(
            self.button(
                cx,
                "nav-manual",
                "User manual",
                ButtonKind::Normal,
                false,
                UiAction::OpenUrl(DOCS.to_string()),
            )
            .w_full(),
        );
        side.child(div().flex_1())
            .child(
                div()
                    .text_size(px(14.0))
                    .text_color(p.muted)
                    .child(format!("@{login}")),
            )
            .child(
                self.button(
                    cx,
                    "nav-disconnect",
                    "Disconnect",
                    ButtonKind::Normal,
                    self.backup_running,
                    UiAction::AskConfirm(ConfirmKind::Disconnect),
                )
                .w_full(),
            )
    }

    pub(crate) fn render_connect(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = self.palette;
        let mut section = self.card();

        let tabs = div()
            .flex()
            .flex_row()
            .gap_2()
            .child(
                div().flex_1().child(
                    self.button(
                        cx,
                        "auth-method-token",
                        "Token",
                        if self.auth_method == AuthMethod::Token {
                            ButtonKind::Primary
                        } else {
                            ButtonKind::Normal
                        },
                        // Switching method mid-login would bump the auth
                        // generation and silently abort the sign-in.
                        self.busy,
                        UiAction::SetAuthMethod(AuthMethod::Token),
                    )
                    .w_full(),
                ),
            )
            .child(
                div().flex_1().child(
                    self.button(
                        cx,
                        "auth-method-device",
                        "Device sign-in",
                        if self.auth_method == AuthMethod::Device {
                            ButtonKind::Primary
                        } else {
                            ButtonKind::Normal
                        },
                        self.busy,
                        UiAction::SetAuthMethod(AuthMethod::Device),
                    )
                    .w_full(),
                ),
            );
        section = section.child(tabs);

        if self.auth_method == AuthMethod::Token {
            section = section
                .child(self.label("Personal access token", 19.0, p.ink))
                .child(self.token_input.clone())
                .child(self.button(
                    cx,
                    "connect-token",
                    if self.busy {
                        "Connecting…"
                    } else {
                        "Connect"
                    },
                    ButtonKind::Primary,
                    self.token_connect_disabled(cx),
                    UiAction::Connect,
                ))
                .child(self.label(
                    "Required scopes   repo · read:user · read:org",
                    14.0,
                    p.muted,
                ))
                .child(self.button(
                    cx,
                    "create-token",
                    "Create a token on GitHub",
                    ButtonKind::Normal,
                    false,
                    UiAction::OpenUrl(Self::create_token_url().to_string()),
                ));
        } else if self.device_code().is_none() {
            section = section
                .child(self.label("Authorize this device in your browser.", 18.0, p.ink))
                .child(self.button(
                    cx,
                    "connect-device",
                    if self.busy {
                        "Connecting…"
                    } else {
                        "Sign in with GitHub"
                    },
                    ButtonKind::Primary,
                    self.busy,
                    UiAction::StartOAuth,
                ));
        } else {
            let code = self
                .device_code()
                .map(|code| code.user_code.clone())
                .unwrap_or_default();
            section = section
                .child(self.label(code, 32.0, p.accent))
                .child(self.label(self.device_expiry_label(), 15.0, p.muted))
                .child(self.button(
                    cx,
                    "copy-device-code",
                    "Copy device code",
                    ButtonKind::Normal,
                    false,
                    UiAction::CopyDeviceCode,
                ))
                .child(self.button(
                    cx,
                    "open-device-verification",
                    "Open GitHub verification",
                    ButtonKind::Primary,
                    false,
                    UiAction::OpenDeviceVerification,
                ))
                .child(self.button(
                    cx,
                    "cancel-device",
                    "Cancel",
                    ButtonKind::Normal,
                    false,
                    UiAction::CancelOAuth,
                ));
        }

        page_column()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(img(self.icon.clone()).size(px(40.0)))
                    .child(
                        div()
                            .text_size(px(20.0))
                            .text_color(p.accent)
                            .child("Gosh  /  Backup Manager"),
                    ),
            )
            .child(
                div()
                    .text_size(px(40.0))
                    .font_weight(theme::FONT_WEIGHT_HEADING)
                    .text_color(p.ink)
                    .child("Connect to GitHub"),
            )
            .child(self.label(
                "Sign in to choose repositories for a local backup.",
                17.0,
                p.muted,
            ))
            .child(section)
    }

    pub(crate) fn render_dashboard(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = self.palette;
        let stats = self
            .account
            .as_ref()
            .map(|a| repo_stats(&a.repos))
            .unwrap_or_default();
        let last = self
            .profile
            .backup_history
            .first()
            .map(|entry| date_part(&entry.date()).to_string())
            .unwrap_or_else(|| "Never".to_string());

        let backed_count = self.backed_up.len();
        let mut stats_row = div().flex().flex_row().flex_wrap().gap_4().w_full();
        for (value, name) in [
            (stats.repositories.to_string(), "Repositories"),
            (stats.stars.to_string(), "Stars"),
            (stats.forks.to_string(), "Forks"),
            (
                format!("{backed_count}/{}", stats.repositories),
                "Backed up",
            ),
        ] {
            stats_row = stats_row.child(
                div().flex_1().min_w(px(150.0)).child(
                    self.card()
                        .child(div().text_size(px(28.0)).text_color(p.accent).child(value))
                        .child(div().text_size(px(15.0)).text_color(p.muted).child(name)),
                ),
            );
        }

        let mut activity = page_column();
        if let Some(account) = self.account.as_ref() {
            if account.events.is_empty() {
                activity = activity.child(self.label("No recent activity.", 15.0, p.muted));
            } else {
                for event in &account.events {
                    activity = activity.child(self.label(
                        format!("{}   ·   {}", event.event_type, event.repo.name),
                        15.0,
                        p.muted,
                    ));
                }
            }
        }

        // Insights: language mix + repos changed since the last backup.
        let mut insights = self.card().child(self.label("Insights", 19.0, p.ink));
        if let Some(account) = self.account.as_ref() {
            let mut counts: std::collections::HashMap<&str, usize> =
                std::collections::HashMap::new();
            for repo in &account.repos {
                *counts.entry(repo.language_bucket()).or_insert(0) += 1;
            }
            let mut top: Vec<(&str, usize)> = counts.into_iter().collect();
            top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
            let max = top.first().map(|(_, n)| *n).unwrap_or(1).max(1);
            insights = insights.child(self.label("Top languages", 14.0, p.muted));
            for (language, count) in top.into_iter().take(5) {
                insights = insights.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .child(
                            div()
                                .w(px(110.0))
                                .truncate()
                                .text_size(px(13.0))
                                .text_color(p.ink)
                                .child(language.to_string()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h(px(10.0))
                                .rounded(px(3.0))
                                .overflow_hidden()
                                .bg(p.edge)
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(count as f32 / max as f32))
                                        .bg(p.accent),
                                ),
                        )
                        .child(
                            div()
                                .w(px(40.0))
                                .text_size(px(13.0))
                                .text_color(p.muted)
                                .child(count.to_string()),
                        ),
                );
            }
            if let Some(entry) = self.profile.backup_history.first()
                && let Some(last_unix) = gosh_core::format::parse_iso_unix(&entry.date())
            {
                let changed = account
                    .repos
                    .iter()
                    .filter(|repo| {
                        repo.pushed_at
                            .as_deref()
                            .and_then(gosh_core::format::parse_iso_unix)
                            .is_some_and(|pushed| pushed > last_unix)
                    })
                    .count();
                insights = insights.child(self.label(
                    format!("Changed since last backup: {changed} repositories"),
                    14.0,
                    p.muted,
                ));
            }
        }

        page_column()
            .child(heading(self, "Dashboard"))
            .child(self.label(format!("Last backup   {last}"), 16.0, p.muted))
            .child(stats_row)
            .child(insights)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(self.button(
                        cx,
                        "dash-choose-repos",
                        "Choose repositories",
                        ButtonKind::Primary,
                        false,
                        UiAction::Navigate(Page::Repositories),
                    ))
                    .child(self.button(
                        cx,
                        "dash-refresh",
                        "Refresh account",
                        ButtonKind::Normal,
                        self.busy,
                        UiAction::RefreshAccount,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(23.0))
                            .font_weight(theme::FONT_WEIGHT_HEADING)
                            .text_color(p.ink)
                            .child("Recent backups"),
                    )
                    .child(self.button(
                        cx,
                        "dash-history",
                        "View history",
                        ButtonKind::Normal,
                        false,
                        UiAction::SetBackupTab(BackupTab::History),
                    )),
            )
            .child(self.render_history(cx, 5))
            .child(
                div()
                    .text_size(px(23.0))
                    .font_weight(theme::FONT_WEIGHT_HEADING)
                    .text_color(p.ink)
                    .child("GitHub activity"),
            )
            .child(activity)
    }

    pub(crate) fn render_history(&self, cx: &mut Context<Self>, limit: usize) -> gpui::Div {
        let p = self.palette;
        if self.profile.backup_history.is_empty() {
            return page_column().child(self.label("No backups recorded yet.", 16.0, p.muted));
        }
        let mut list = page_column();
        for (index, entry) in self.profile.backup_history.iter().take(limit).enumerate() {
            let destination = entry.destination();
            let item =
                self.card()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .child(div().flex_1().text_size(px(18.0)).text_color(p.ink).child(
                                format!("{}  ·  {}", capitalize(&entry.status()), entry.date()),
                            ))
                            .child(self.button(
                                cx,
                                ("history-open", index),
                                "Open folder",
                                ButtonKind::Normal,
                                false,
                                UiAction::OpenFolder(PathBuf::from(destination.clone())),
                            )),
                    )
                    .child(self.label(
                        format!(
                            "{} repositories   ·   {:.1} s   ·   Run {}",
                            entry.repo_count(),
                            entry.duration_millis() as f64 / 1000.0,
                            entry.id()
                        ),
                        15.0,
                        p.muted,
                    ))
                    .child(self.label(destination, 14.0, p.muted));
            list = list.child(item);
        }
        list
    }

    pub(crate) fn render_repositories(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = self.palette;
        let (owner_options, language_options) = match self.account.as_ref() {
            Some(account) => {
                let mut o = vec!["All".to_string()];
                o.extend(owners(&account.repos));
                let mut l = vec!["All".to_string()];
                l.extend(languages(&account.repos));
                (o, l)
            }
            None => (vec!["All".to_string()], vec!["All".to_string()]),
        };
        let visibility_options: Vec<String> = VisibilityFilter::ALL
            .iter()
            .map(|v| v.label().to_string())
            .collect();
        let sort_options: Vec<String> =
            SortKey::ALL.iter().map(|v| v.label().to_string()).collect();

        let filter_group =
            |view: &Self, label: &'static str, dropdown: gpui::Stateful<gpui::Div>| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(view.label(label, 13.0, view.palette.muted))
                    .child(dropdown)
                    .into_any_element()
            };

        let filters = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_end()
            .gap_3()
            .child(filter_group(
                self,
                "Owner",
                self.dropdown(
                    cx,
                    "filter-owner",
                    DropdownKind::Owner,
                    self.query.owner.clone(),
                    owner_options,
                ),
            ))
            .child(filter_group(
                self,
                "Language",
                self.dropdown(
                    cx,
                    "filter-language",
                    DropdownKind::Language,
                    self.query.language.clone(),
                    language_options,
                ),
            ))
            .child(filter_group(
                self,
                "Visibility",
                self.dropdown(
                    cx,
                    "filter-visibility",
                    DropdownKind::Visibility,
                    self.query.visibility.label().to_string(),
                    visibility_options,
                ),
            ))
            .child(filter_group(
                self,
                "Sort",
                self.dropdown(
                    cx,
                    "filter-sort",
                    DropdownKind::Sort,
                    self.query.sort.label().to_string(),
                    sort_options,
                ),
            ))
            .child(self.button(
                cx,
                "toggle-sort-direction",
                if self.query.descending {
                    "Descending"
                } else {
                    "Ascending"
                },
                ButtonKind::Normal,
                false,
                UiAction::ToggleDescending,
            ));

        let grid_mode = self.profile.settings.repo_view_mode == "grid";
        let columns = &self.profile.settings.repo_columns;
        let show = |name: &str| columns.iter().any(|c| c == name);
        let header = div()
            .h(theme::ROW_HEIGHT)
            .flex()
            .flex_row()
            .items_center()
            .px_3()
            .gap_2()
            .border_b_1()
            .border_color(p.edge)
            .text_size(px(13.0))
            .text_color(p.muted)
            .child(div().w(px(28.0)).child(""))
            .child(div().flex_1().child("Repository"))
            .when(show("Visibility"), |d| {
                d.child(div().w(px(90.0)).child("Visibility"))
            })
            .when(show("Language"), |d| {
                d.child(div().w(px(120.0)).child("Language"))
            })
            .when(show("Stars"), |d| d.child(div().w(px(70.0)).child("Stars")))
            .when(show("Size"), |d| d.child(div().w(px(90.0)).child("Size")))
            .when(show("Backup"), |d| {
                d.child(div().w(px(80.0)).child("Backup"))
            });
        let mut table = div()
            .h(px(400.0))
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(theme::CONTROL_RADIUS)
            .border_1()
            .border_color(p.edge)
            .bg(p.panel);
        if !grid_mode {
            table = table.child(header);
        }

        if grid_mode && !self.filtered.is_empty() {
            table = table.child(self.render_repo_grid(cx));
        } else if self.filtered.is_empty() {
            table = table.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(p.muted)
                    .child(
                        if self.account.as_ref().is_some_and(|a| a.repos.is_empty()) {
                            "No repositories found."
                        } else {
                            "No repositories match your filters."
                        },
                    ),
            );
        } else {
            table = table.child(
                uniform_list(
                    "repositories",
                    self.filtered.len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                        let p = this.palette;
                        let columns = this.profile.settings.repo_columns.clone();
                        let show = |name: &str| columns.iter().any(|c| c == name);
                        let (show_vis, show_lang, show_stars, show_size, show_backup) = (
                            show("Visibility"),
                            show("Language"),
                            show("Stars"),
                            show("Size"),
                            show("Backup"),
                        );
                        let mut rows = Vec::with_capacity(range.len());
                        for index in range {
                            let Some(repo) = this.repo_at_filtered(index) else { continue };
                            let repo = repo.clone();
                            let checked = this.selected.contains(&repo.id);
                            let click_id = repo.id;
                            let key_id = repo.id;
                            rows.push(
                                div()
                                    .id(index)
                                    .w_full()
                                    .h(theme::ROW_HEIGHT)
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .px_3()
                                    .gap_2()
                                    .border_b_1()
                                    .border_color(p.edge)
                                    .child(
                                        div()
                                            .id(("repo-check", index))
                                            .debug_selector(move || format!("repo-check-{index}"))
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
                                            .cursor_pointer()
                                            .tab_stop(true)
                                            .focus_visible(move |style| style.border_2().border_color(p.accent))
                                            .on_click(cx.listener(move |this, _event, window, cx| {
                                                this.dispatch(UiAction::ToggleRepo(click_id), window, cx);
                                            }))
                                            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                                                if event.keystroke.key == "enter" || event.keystroke.key == "space" {
                                                    this.dispatch(UiAction::ToggleRepo(key_id), window, cx);
                                                    cx.stop_propagation();
                                                }
                                            }))
                                            .child(if checked { "✓" } else { "" }),
                                    )
                                    .child(div().w(px(8.0)))
                                    .child({
                                        let detail_id = repo.id;
                                        let key_detail_id = repo.id;
                                        let mut name_cell = div()
                                            .id(("repo-name", index))
                                            .debug_selector(move || format!("repo-name-{index}"))
                                            .flex_1()
                                            .truncate()
                                            .text_color(p.ink)
                                            .cursor_pointer()
                                            .tab_stop(true)
                                            .focus_visible(move |style| {
                                                style.border_2().border_color(p.accent)
                                            })
                                            .on_click(cx.listener(move |this, _event, window, cx| {
                                                this.dispatch(
                                                    UiAction::ShowRepoDetail(detail_id),
                                                    window,
                                                    cx,
                                                );
                                            }))
                                            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                                                if event.keystroke.key == "enter" || event.keystroke.key == "space" {
                                                    this.dispatch(
                                                        UiAction::ShowRepoDetail(key_detail_id),
                                                        window,
                                                        cx,
                                                    );
                                                    cx.stop_propagation();
                                                }
                                            }))
                                            .child(repo.full_name.clone());
                                        if let Some(description) = repo
                                            .description
                                            .clone()
                                            .filter(|d| !d.is_empty())
                                        {
                                            name_cell = name_cell.tooltip(move |_window, cx| {
                                                let description = description.clone();
                                                cx.new(|_| {
                                                    crate::components::TooltipText::new(description, p)
                                                })
                                                .into()
                                            });
                                        }
                                        name_cell
                                    })
                                    .when(show_vis, |d| {
                                        d.child(
                                            div().w(px(90.0)).text_color(p.muted).child(
                                                if repo.private { "Private" } else { "Public" },
                                            ),
                                        )
                                    })
                                    .when(show_lang, |d| {
                                        d.child(
                                            div()
                                                .w(px(120.0))
                                                .truncate()
                                                .text_color(p.muted)
                                                .child(
                                                    repo.language
                                                        .clone()
                                                        .filter(|l| !l.is_empty())
                                                        .unwrap_or_else(|| "—".to_string()),
                                                ),
                                        )
                                    })
                                    .when(show_stars, |d| {
                                        d.child(
                                            div()
                                                .w(px(70.0))
                                                .text_color(p.muted)
                                                .child(repo.stargazers_count.to_string()),
                                        )
                                    })
                                    .when(show_size, |d| {
                                        d.child(
                                            div()
                                                .w(px(90.0))
                                                .text_color(p.muted)
                                                .child(repo.display_size()),
                                        )
                                    })
                                    .when(show_backup, |d| {
                                        let backed = this.backed_up.contains(&repo.id);
                                        d.child(
                                            div()
                                                .w(px(80.0))
                                                .text_color(if backed { p.accent } else { p.muted })
                                                .child(if backed { "✓" } else { "—" }),
                                        )
                                    }),
                            );
                        }
                        rows
                    }),
                )
                .flex_1(),
            );
        }

        // Filter presets: built-ins first, then the user's saved ones.
        let mut preset_options: Vec<String> = gosh_core::filter::BUILTIN_PRESETS
            .iter()
            .map(|b| b.name.to_string())
            .collect();
        preset_options.extend(
            self.profile
                .settings
                .filter_presets
                .iter()
                .map(|preset| preset.name.clone()),
        );
        let applied_is_user_preset = self.applied_preset.as_ref().is_some_and(|name| {
            self.profile
                .settings
                .filter_presets
                .iter()
                .any(|preset| &preset.name == name)
        });
        let mut presets_row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_end()
            .gap_3()
            .child(filter_group(
                self,
                "Preset",
                self.dropdown(
                    cx,
                    "filter-preset",
                    DropdownKind::Preset,
                    self.applied_preset
                        .clone()
                        .unwrap_or_else(|| "Presets".to_string()),
                    preset_options,
                ),
            ))
            .child(self.button(
                cx,
                "save-preset-toggle",
                "Save preset",
                ButtonKind::Normal,
                false,
                UiAction::ToggleSavePreset,
            ));
        if applied_is_user_preset {
            presets_row = presets_row.child(self.button(
                cx,
                "delete-preset",
                "Delete preset",
                ButtonKind::Normal,
                false,
                UiAction::DeletePreset,
            ));
        }

        let columns_now = self.profile.settings.repo_columns.clone();
        let mut view_row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(self.label("View", 14.0, p.muted))
            .child(self.button(
                cx,
                "view-table",
                "Table",
                if grid_mode {
                    ButtonKind::Normal
                } else {
                    ButtonKind::Primary
                },
                false,
                UiAction::SetViewMode("table".to_string()),
            ))
            .child(self.button(
                cx,
                "view-grid",
                "Grid",
                if grid_mode {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Normal
                },
                false,
                UiAction::SetViewMode("grid".to_string()),
            ))
            .child(div().w(px(10.0)))
            .child(self.label("Columns", 14.0, p.muted));
        for column in gosh_core::profile::REPO_COLUMNS {
            let active = columns_now.iter().any(|c| c == column);
            view_row = view_row.child(self.button(
                cx,
                format!("column-{}", column.to_lowercase()),
                column,
                if active {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Normal
                },
                false,
                UiAction::ToggleColumn(column.to_string()),
            ));
        }

        let mut page = page_column()
            .child(heading(self, "Repositories"))
            .child(self.search_input.clone())
            .child(filters)
            .child(presets_row)
            .child(view_row);
        if self.show_save_preset {
            page = page.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(260.0)).child(self.preset_name_input.clone()))
                    .child(self.button(
                        cx,
                        "save-preset",
                        "Save",
                        ButtonKind::Primary,
                        false,
                        UiAction::SavePreset,
                    ))
                    .child(self.button(
                        cx,
                        "cancel-save-preset",
                        "Cancel",
                        ButtonKind::Normal,
                        false,
                        UiAction::ToggleSavePreset,
                    )),
            );
        }
        page.child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(self.button(
                    cx,
                    "select-filtered",
                    "Select filtered",
                    ButtonKind::Normal,
                    false,
                    UiAction::SelectFiltered,
                ))
                .child(self.button(
                    cx,
                    "select-recent",
                    "Pushed in 30 days",
                    ButtonKind::Normal,
                    false,
                    UiAction::SelectRecent,
                ))
                .child(self.button(
                    cx,
                    "clear-selection",
                    "Clear selection",
                    ButtonKind::Normal,
                    false,
                    UiAction::ClearSelection,
                ))
                .child(self.button(
                    cx,
                    "configure-backup",
                    "Configure backup",
                    ButtonKind::Primary,
                    false,
                    UiAction::Navigate(Page::Backup),
                )),
        )
        .child(self.label(format!("{} selected", self.selected.len()), 15.0, p.muted))
        .child(table)
    }

    fn render_repo_grid(&mut self, cx: &mut Context<Self>) -> gpui::UniformList {
        let chunks = self.filtered.len().div_ceil(3);
        uniform_list(
            "repo-grid",
            chunks,
            cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                let p = this.palette;
                let mut out = Vec::with_capacity(range.len());
                for chunk in range {
                    let mut row = div()
                        .id(chunk)
                        .w_full()
                        .h(theme::GRID_ROW_HEIGHT)
                        .flex()
                        .flex_row()
                        .gap_3()
                        .px_3()
                        .py_2();
                    for slot in 0..3 {
                        let index = chunk * 3 + slot;
                        let Some(repo) = this.repo_at_filtered(index).cloned() else {
                            row = row.child(div().flex_1());
                            continue;
                        };
                        let checked = this.selected.contains(&repo.id);
                        let backed = this.backed_up.contains(&repo.id);
                        let toggle_id = repo.id;
                        let key_toggle_id = repo.id;
                        let detail_id = repo.id;
                        let key_detail_id = repo.id;
                        let meta = format!(
                            "{} · ★ {} · {} · {}",
                            repo.language
                                .clone()
                                .filter(|l| !l.is_empty())
                                .unwrap_or_else(|| "—".to_string()),
                            repo.stargazers_count,
                            repo.display_size(),
                            if repo.private { "Private" } else { "Public" }
                        );
                        row = row.child(
                            div()
                                .flex_1()
                                .h_full()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .p_3()
                                .rounded(theme::CONTROL_RADIUS)
                                .border_1()
                                .border_color(if checked { p.accent } else { p.edge })
                                .bg(p.ground)
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .id(("repo-grid-check", index))
                                                .debug_selector(move || {
                                                    format!("repo-grid-check-{index}")
                                                })
                                                .size(px(20.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .rounded(px(5.0))
                                                .border_1()
                                                .border_color(if checked {
                                                    p.accent
                                                } else {
                                                    p.edge
                                                })
                                                .bg(if checked { p.accent } else { p.ground })
                                                .text_color(p.ground)
                                                .text_size(px(14.0))
                                                .cursor_pointer()
                                                .tab_stop(true)
                                                .focus_visible(move |style| {
                                                    style.border_2().border_color(p.accent)
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _event, window, cx| {
                                                        this.dispatch(
                                                            UiAction::ToggleRepo(toggle_id),
                                                            window,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .on_key_down(cx.listener(
                                                    move |this,
                                                          event: &gpui::KeyDownEvent,
                                                          window,
                                                          cx| {
                                                        if event.keystroke.key == "enter"
                                                            || event.keystroke.key == "space"
                                                        {
                                                            this.dispatch(
                                                                UiAction::ToggleRepo(
                                                                    key_toggle_id,
                                                                ),
                                                                window,
                                                                cx,
                                                            );
                                                            cx.stop_propagation();
                                                        }
                                                    },
                                                ))
                                                .child(if checked { "✓" } else { "" }),
                                        )
                                        .child(
                                            div()
                                                .id(("repo-grid-name", index))
                                                .flex_1()
                                                .truncate()
                                                .text_color(p.accent)
                                                .cursor_pointer()
                                                .tab_stop(true)
                                                .focus_visible(move |style| {
                                                    style.border_2().border_color(p.accent)
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _event, window, cx| {
                                                        this.dispatch(
                                                            UiAction::ShowRepoDetail(detail_id),
                                                            window,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .on_key_down(cx.listener(
                                                    move |this,
                                                          event: &gpui::KeyDownEvent,
                                                          window,
                                                          cx| {
                                                        if event.keystroke.key == "enter"
                                                            || event.keystroke.key == "space"
                                                        {
                                                            this.dispatch(
                                                                UiAction::ShowRepoDetail(
                                                                    key_detail_id,
                                                                ),
                                                                window,
                                                                cx,
                                                            );
                                                            cx.stop_propagation();
                                                        }
                                                    },
                                                ))
                                                .child(repo.full_name.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .truncate()
                                        .text_size(px(13.0))
                                        .text_color(p.muted)
                                        .child(meta),
                                )
                                .when(
                                    repo.description.as_deref().is_some_and(|d| !d.is_empty()),
                                    |d| {
                                        d.child(
                                            div()
                                                .flex_none()
                                                .truncate()
                                                .text_size(px(13.0))
                                                .text_color(p.muted)
                                                .child(
                                                    repo.description.clone().unwrap_or_default(),
                                                ),
                                        )
                                    },
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(13.0))
                                        .text_color(if backed { p.accent } else { p.muted })
                                        .child(if backed {
                                            "✓ Backed up"
                                        } else {
                                            "Not backed up"
                                        }),
                                ),
                        );
                    }
                    out.push(row);
                }
                out
            }),
        )
        .flex_1()
    }

    pub(crate) fn render_backup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let tabs = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap_2()
            .child(self.button(
                cx,
                "tab-options",
                "Options",
                if self.backup_tab == BackupTab::Options {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Normal
                },
                false,
                UiAction::SetBackupTab(BackupTab::Options),
            ))
            .child(self.button(
                cx,
                "tab-progress",
                "Progress",
                if self.backup_tab == BackupTab::Progress {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Normal
                },
                false,
                UiAction::SetBackupTab(BackupTab::Progress),
            ))
            .child(self.button(
                cx,
                "tab-history",
                "History",
                if self.backup_tab == BackupTab::History {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Normal
                },
                false,
                UiAction::SetBackupTab(BackupTab::History),
            ))
            .child(self.button(
                cx,
                "tab-verify",
                "Verify",
                if self.backup_tab == BackupTab::Verify {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Normal
                },
                false,
                UiAction::SetBackupTab(BackupTab::Verify),
            ));

        let body = match self.backup_tab {
            BackupTab::History => page_column()
                .child(self.button(
                    cx,
                    "export-history",
                    "Export history (CSV)",
                    ButtonKind::Normal,
                    self.profile.backup_history.is_empty(),
                    UiAction::ExportHistory,
                ))
                .child(self.render_history(cx, 50)),
            BackupTab::Progress => self.render_progress(window, cx),
            BackupTab::Verify => self.render_verify(cx),
            BackupTab::Options => self.render_backup_options(window, cx),
        };
        page_column()
            .child(heading(self, "Backup"))
            .child(tabs)
            .child(body)
    }

    fn render_backup_options(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let p = self.palette;
        let mut group = self.card();
        group = group
            .child(self.label("Destination", 20.0, p.ink))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .w_full()
                    .child(div().flex_1().child(self.destination_input.clone()))
                    .child(self.button(
                        cx,
                        "browse-destination",
                        "Browse",
                        ButtonKind::Normal,
                        false,
                        UiAction::BrowseDestination,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(self.label("Clone type", 16.0, p.ink))
                    .child(self.dropdown(
                        cx,
                        "option-clone-type",
                        DropdownKind::CloneType,
                        self.options.clone_type.clone(),
                        vec!["full".to_string(), "mirror".to_string()],
                    ))
                    .child(self.label("Group by", 16.0, p.ink))
                    .child(self.dropdown(
                        cx,
                        "option-split-by",
                        DropdownKind::SplitBy,
                        self.options.split_by.clone(),
                        vec!["owner".to_string(), "none".to_string()],
                    )),
            )
            .child(self.stepper(
                cx,
                "Concurrent repositories",
                self.options.max_concurrent,
                "concurrent-minus",
                "concurrent-plus",
                UiAction::StepConcurrent(-1),
                UiAction::StepConcurrent(1),
                self.options.max_concurrent <= 1,
                self.options.max_concurrent >= 8,
            ))
            .child(self.checkbox(
                cx,
                "include-forks",
                "Include forks",
                self.options.include_forks,
                UiAction::ToggleIncludeForks,
            ))
            .child(self.checkbox(
                cx,
                "include-archived",
                "Include archived repositories",
                self.options.include_archived,
                UiAction::ToggleIncludeArchived,
            ));

        let mut archive = self.card();
        archive = archive.child(self.checkbox(
            cx,
            "create-zip",
            "Create ZIP archive",
            self.options.create_zip,
            UiAction::ToggleCreateZip,
        ));
        if self.options.create_zip {
            archive = archive
                .child(self.stepper(
                    cx,
                    "Compression level",
                    self.options.zip_compression,
                    "compression-minus",
                    "compression-plus",
                    UiAction::StepCompression(-1),
                    UiAction::StepCompression(1),
                    self.options.zip_compression == 0,
                    self.options.zip_compression >= 9,
                ))
                .child(self.label("Exclude names or patterns (comma separated)", 14.0, p.muted))
                .child(self.excludes_input.clone());
        }

        let preset_names: Vec<String> = self
            .profile
            .settings
            .backup_presets
            .iter()
            .map(|preset| preset.name.clone())
            .collect();
        let mut presets_card = self.card();
        let mut preset_row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                self.dropdown(
                    cx,
                    "backup-preset",
                    DropdownKind::BackupPreset,
                    self.applied_backup_preset
                        .clone()
                        .unwrap_or_else(|| "Choose preset".to_string()),
                    preset_names,
                ),
            )
            .child(self.button(
                cx,
                "save-backup-preset-toggle",
                "Save preset",
                ButtonKind::Normal,
                false,
                UiAction::ToggleSaveBackupPreset,
            ));
        // Delete sits in the same row: the open dropdown's options
        // overlay whatever is directly below the dropdown, so a
        // button underneath would swallow the option click.
        if self.applied_backup_preset.is_some() {
            preset_row = preset_row.child(self.button(
                cx,
                "delete-backup-preset",
                "Delete preset",
                ButtonKind::Normal,
                false,
                UiAction::DeleteBackupPreset,
            ));
        }
        presets_card = presets_card
            .child(self.label("Backup preset", 16.0, p.ink))
            .child(preset_row);
        if self.show_save_backup_preset {
            presets_card = presets_card.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(260.0))
                            .child(self.backup_preset_name_input.clone()),
                    )
                    .child(self.button(
                        cx,
                        "save-backup-preset",
                        "Save",
                        ButtonKind::Primary,
                        false,
                        UiAction::SaveBackupPreset,
                    ))
                    .child(self.button(
                        cx,
                        "cancel-save-backup-preset",
                        "Cancel",
                        ButtonKind::Normal,
                        false,
                        UiAction::ToggleSaveBackupPreset,
                    )),
            );
        }

        let mut page = page_column()
            .child(presets_card)
            .child(group)
            .child(archive);
        if let Some(preview) = &self.plan_preview {
            page = page.child(
                self.card()
                    .child(self.label("Plan preview", 16.0, p.ink))
                    .child(self.label(preview.clone(), 14.0, p.muted)),
            );
        }
        page = page.child(self.button(
            cx,
            "preview-plan",
            if self.plan_preview.is_some() {
                "Hide plan preview"
            } else {
                "Preview plan"
            },
            ButtonKind::Normal,
            self.backup_running,
            UiAction::PreviewPlan,
        ));
        page.child(self.button(
            cx,
            "start-backup",
            format!("Start backup · {} selected", self.selected.len()),
            ButtonKind::Primary,
            self.backup_running || self.selected.is_empty(),
            UiAction::StartBackup,
        ))
    }

    fn render_progress(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let p = self.palette;
        let total = self.snapshot.rows.len();
        let count = self.snapshot.finished_count();
        let progress_text = if total == 0 {
            "No backup in progress.".to_string()
        } else {
            let mut detail = self.snapshot.message.clone();
            if self.snapshot.paused {
                detail = "Paused (active clones finish first)".to_string();
            }
            if self.snapshot.running {
                if self.backup_cancel_requested() {
                    detail = "Stopping after active clones finish…".to_string();
                }
                let elapsed = if self.snapshot.started_millis > 0 {
                    ((now_unix_millis() - self.snapshot.started_millis) / 1000).max(0)
                } else {
                    0
                };
                detail += &format!("   {elapsed}s elapsed");
                if let Some(eta) = eta_seconds(elapsed, count as i64, total as i64) {
                    detail += &format!(" · ~{eta}s remaining");
                }
            }
            format!("{count} / {total}    {}", detail.trim())
        };
        let fraction = if total == 0 {
            0.0
        } else {
            (count as f32 / total as f32).clamp(0.0, 1.0)
        };

        let mut table = div()
            .h(px(300.0))
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(theme::CONTROL_RADIUS)
            .border_1()
            .border_color(p.edge)
            .bg(p.panel)
            .child(
                div()
                    .h(theme::ROW_HEIGHT)
                    .flex()
                    .flex_row()
                    .items_center()
                    .px_3()
                    .gap_2()
                    .border_b_1()
                    .border_color(p.edge)
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child(div().w(px(280.0)).child("Repository"))
                    .child(div().w(px(120.0)).child("Status"))
                    .child(div().flex_1().child("Details")),
            );
        if total > 0 {
            table = table.child(
                uniform_list(
                    "backup-progress",
                    total,
                    cx.processor(|this, range: std::ops::Range<usize>, _window, _cx| {
                        let p = this.palette;
                        let mut rows = Vec::with_capacity(range.len());
                        for index in range {
                            let Some(row) = this.snapshot.rows.get(index).cloned() else {
                                continue;
                            };
                            let status_color = match row.status {
                                RowStatus::Complete => p.accent,
                                RowStatus::Failed => p.danger,
                                _ => p.muted,
                            };
                            let detail_color = if row.status == RowStatus::Failed {
                                p.danger
                            } else {
                                p.muted
                            };
                            rows.push(
                                div()
                                    .id(index)
                                    .w_full()
                                    .h(theme::ROW_HEIGHT)
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .px_3()
                                    .gap_2()
                                    .border_b_1()
                                    .border_color(p.edge)
                                    .child(
                                        div()
                                            .w(px(280.0))
                                            .truncate()
                                            .text_color(p.ink)
                                            .child(row.full_name),
                                    )
                                    .child(
                                        div()
                                            .w(px(120.0))
                                            .text_color(status_color)
                                            .child(row.status.label()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .truncate()
                                            .text_color(detail_color)
                                            .child(row.error),
                                    ),
                            );
                        }
                        rows
                    }),
                )
                .flex_1(),
            );
        }

        let mut page = page_column()
            .child(self.label(progress_text, 17.0, p.muted))
            .child(
                div()
                    .h(px(12.0))
                    .w_full()
                    .rounded(px(4.0))
                    .overflow_hidden()
                    .bg(p.edge)
                    .child(div().h_full().w(gpui::relative(fraction)).bg(p.accent)),
            )
            .child(table);
        if self.backup_running {
            page = page.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(self.button(
                        cx,
                        "pause-backup",
                        if self.snapshot.paused {
                            "Resume"
                        } else {
                            "Pause"
                        },
                        ButtonKind::Normal,
                        false,
                        UiAction::TogglePauseBackup,
                    ))
                    .child(self.button(
                        cx,
                        "stop-backup",
                        "Stop operation",
                        ButtonKind::Normal,
                        false,
                        UiAction::StopBackup,
                    )),
            );
        }
        let failed = self
            .snapshot
            .rows
            .iter()
            .filter(|row| row.status == RowStatus::Failed)
            .count();
        if !self.backup_running && failed > 0 {
            page = page.child(self.button(
                cx,
                "retry-failed",
                format!("Retry {failed} failed"),
                ButtonKind::Primary,
                false,
                UiAction::RetryFailed,
            ));
        }
        page
    }

    fn render_verify(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        use gosh_services::backup::VerifyStatus;
        let p = self.palette;
        let checked = self.verify_rows.len();
        let ok = self
            .verify_rows
            .iter()
            .filter(|row| row.status == VerifyStatus::Ok)
            .count();
        let summary = if self.verify_running {
            format!("Verifying… {checked} checked")
        } else if checked == 0 {
            "Check every backup at the current destination: presence, origin and git fsck."
                .to_string()
        } else {
            format!("{ok} of {checked} backups are healthy.")
        };

        let mut table = div()
            .h(px(320.0))
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(theme::CONTROL_RADIUS)
            .border_1()
            .border_color(p.edge)
            .bg(p.panel)
            .child(
                div()
                    .h(theme::ROW_HEIGHT)
                    .flex()
                    .flex_row()
                    .items_center()
                    .px_3()
                    .gap_2()
                    .border_b_1()
                    .border_color(p.edge)
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child(div().w(px(280.0)).child("Repository"))
                    .child(div().w(px(150.0)).child("Status"))
                    .child(div().flex_1().child("Details")),
            );
        if checked > 0 {
            table = table.child(
                uniform_list(
                    "verify-rows",
                    checked,
                    cx.processor(|this, range: std::ops::Range<usize>, _window, _cx| {
                        let p = this.palette;
                        let mut rows = Vec::with_capacity(range.len());
                        for index in range {
                            let Some(row) = this.verify_rows.get(index).cloned() else {
                                continue;
                            };
                            let ok = row.status == VerifyStatus::Ok;
                            rows.push(
                                div()
                                    .id(index)
                                    .w_full()
                                    .h(theme::ROW_HEIGHT)
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .px_3()
                                    .gap_2()
                                    .border_b_1()
                                    .border_color(p.edge)
                                    .child(
                                        div()
                                            .w(px(280.0))
                                            .truncate()
                                            .text_color(p.ink)
                                            .child(row.full_name),
                                    )
                                    .child(
                                        div()
                                            .w(px(150.0))
                                            .text_color(if ok { p.accent } else { p.danger })
                                            .child(row.status.label()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .truncate()
                                            .text_color(if ok { p.muted } else { p.danger })
                                            .child(row.detail),
                                    ),
                            );
                        }
                        rows
                    }),
                )
                .flex_1(),
            );
        }

        page_column()
            .child(self.label(summary, 16.0, p.muted))
            .child(table)
            .child(if self.verify_running {
                self.button(
                    cx,
                    "stop-verify",
                    "Stop verification",
                    ButtonKind::Normal,
                    false,
                    UiAction::StopVerify,
                )
            } else {
                self.button(
                    cx,
                    "start-verify",
                    "Verify backups",
                    ButtonKind::Primary,
                    self.backup_running,
                    UiAction::StartVerify,
                )
            })
    }

    pub(crate) fn render_settings(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = self.palette;
        let login = self
            .account
            .as_ref()
            .map(|account| account.user.login.clone())
            .unwrap_or_default();
        let location_text = if self.profile.settings.default_backup_location.is_empty() {
            "Choose a default folder".to_string()
        } else {
            self.profile.settings.default_backup_location.clone()
        };

        let appearance = self
            .card()
            .child(self.label("Appearance", 19.0, p.ink))
            .child(div().flex().flex_row().child(self.dropdown(
                cx,
                "settings-theme",
                DropdownKind::Theme,
                self.profile.settings.theme.clone(),
                vec![
                    "system".to_string(),
                    "light".to_string(),
                    "dark".to_string(),
                ],
            )))
            .child(self.checkbox(
                cx,
                "settings-notifications",
                "Notifications",
                self.profile.settings.notifications,
                UiAction::ToggleNotifications,
            ));

        let location = self
            .card()
            .child(self.label("Default backup folder", 19.0, p.ink))
            .child(self.label(location_text, 16.0, p.muted))
            .child(self.button(
                cx,
                "settings-browse",
                "Browse",
                ButtonKind::Normal,
                false,
                UiAction::BrowseDefaultFolder,
            ));

        let profile = self
            .card()
            .child(self.label(format!("Signed in as @{login}"), 18.0, p.ink))
            .child(self.button(
                cx,
                "settings-clear-history",
                "Clear backup history",
                ButtonKind::Normal,
                false,
                UiAction::AskConfirm(ConfirmKind::ClearHistory),
            ))
            .child(self.button(
                cx,
                "settings-disconnect",
                "Disconnect account",
                ButtonKind::Normal,
                self.backup_running,
                UiAction::AskConfirm(ConfirmKind::Disconnect),
            ));

        let auto = &self.profile.settings.auto_backup;
        let schedule_label = match auto.schedule.as_str() {
            "daily" => "Daily",
            "monthly" => "Monthly",
            _ => "Weekly",
        };
        let last_run_text = match &auto.last_run {
            Some(when) => format!("Last run: {}", date_part(when)),
            None => "Last run: never".to_string(),
        };
        let auto_card = self
            .card()
            .child(self.label("Auto-backup", 19.0, p.ink))
            .child(self.checkbox(
                cx,
                "settings-auto-backup",
                "Back up automatically on schedule (while the app is open)",
                auto.enabled,
                UiAction::ToggleAutoBackup,
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(self.label("Schedule", 15.0, p.ink))
                    .child(self.dropdown(
                        cx,
                        "settings-auto-schedule",
                        DropdownKind::AutoSchedule,
                        schedule_label.to_string(),
                        vec![
                            "Daily".to_string(),
                            "Weekly".to_string(),
                            "Monthly".to_string(),
                        ],
                    ))
                    .child(self.label("Time (UTC, Enter to save)", 15.0, p.ink))
                    .child(div().w(px(120.0)).child(self.auto_time_input.clone())),
            )
            .child(self.label(last_run_text, 14.0, p.muted))
            .child(self.label(
                "Uses your default folder and the Backup page options; runs for every repository.",
                13.5,
                p.muted,
            ));

        page_column()
            .child(heading(self, "Settings"))
            .child(appearance)
            .child(location)
            .child(auto_card)
            .child(profile)
    }

    pub(crate) fn render_about(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = self.palette;
        let section = self
            .card()
            .child(self.label("Gosh GitHub Backup Manager", 26.0, p.accent))
            .child(self.label(
                format!(
                    "Version {}   ·   Rust + GPUI   ·   AGPL-3.0",
                    env!("CARGO_PKG_VERSION")
                ),
                16.0,
                p.muted,
            ))
            .child(self.button(
                cx,
                "about-github",
                "View on GitHub",
                ButtonKind::Normal,
                false,
                UiAction::OpenUrl(PROJECT.to_string()),
            ))
            .child(self.button(
                cx,
                "about-issues",
                "Report an issue",
                ButtonKind::Normal,
                false,
                UiAction::OpenUrl(format!("{PROJECT}/issues")),
            ));

        page_column().child(heading(self, "About")).child(section)
    }
}
