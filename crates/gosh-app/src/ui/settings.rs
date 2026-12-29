//! The settings. Each one is stored at once.

use super::{Page, ask_folder, date_time, follow, measure, page, run};
use crate::appearance::{self, MODES};
use crate::commands::{ClearHistory, RefreshAccount, SignOut};
use crate::model::{Model, Schedule};
use gosh_core::profile::Settings;
use goshui::controls::{Button, ButtonKind, ControlSize, Field};
use goshui::date::Time;
use goshui::desktop::{Preference, PreferencePage, Preferences};
use goshui::kit::component::time_field::{TimeFieldEvent, TimeFieldState};
use goshui::kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Pixels, Render,
    Styled as _, Subscription, Window, div, prelude::FluentBuilder as _, px,
};
use goshui::own_controls::readable;
use goshui::theme::{Density, scaled, scaled_px};
use goshui::{ActiveCarbon as _, Carbon, CarbonIcon};

pub struct SettingsPage {
    model: Entity<Model>,
    time: Entity<TimeFieldState>,
    width: Pixels,
    _subscriptions: Vec<Subscription>,
}

/// "02:30" as in the profile. Anything else is 03:00, as for the schedule.
fn time_of(text: &str) -> Time {
    let parts = text.split_once(':').and_then(|(hours, minutes)| {
        let hours: i8 = hours.parse().ok().filter(|hours| (0..24).contains(hours))?;
        let minutes: i8 = minutes
            .parse()
            .ok()
            .filter(|minutes| (0..60).contains(minutes))?;
        Some((hours, minutes))
    });
    let (hours, minutes) = parts.unwrap_or((3, 0));
    Time::constant(hours, minutes, 0, 0)
}

impl SettingsPage {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let now = time_of(&model.read(cx).settings().auto_backup.time);
        let time = cx.new(|cx| {
            let mut time = TimeFieldState::new(window, cx);
            time.set_time(now, window, cx);
            time
        });
        let changed = cx.subscribe(&time, |this, _, event: &TimeFieldEvent, cx| {
            let TimeFieldEvent::Change(time) = event;
            let text = format!("{:02}:{:02}", time.hour(), time.minute());
            this.model.update(cx, |model, cx| {
                model.change_settings(|settings| settings.auto_backup.time = text, cx);
            });
        });
        Self {
            _subscriptions: vec![follow(&model, cx), changed],
            model,
            time,
            width: px(0.),
        }
    }

    /// Stores one value. What changes the look is drawn at once.
    fn set<T: 'static>(
        &self,
        change: fn(&mut Settings, T),
    ) -> impl Fn(T, &mut Window, &mut App) + 'static + use<T> {
        let model = self.model.clone();
        move |value, _, cx| {
            model.update(cx, |model, cx| {
                model.change_settings(|settings| change(settings, value), cx);
                Carbon::apply(appearance::display(model.settings()), cx);
            });
        }
    }

    fn look(&self, settings: &Settings) -> PreferencePage {
        let names = |dark: bool| -> Vec<&'static str> {
            appearance::themes(dark)
                .into_iter()
                .map(|theme| theme.label())
                .collect()
        };
        let place = |dark: bool| {
            let now = if dark {
                appearance::dark_theme(settings)
            } else {
                appearance::light_theme(settings)
            };
            let all = appearance::themes(dark);
            all.iter().position(|theme| *theme == now).unwrap_or(0)
        };
        let densities = [Density::Compact, Density::Standard, Density::Comfortable];
        let density = appearance::density(settings);
        let scale = f64::from(appearance::scale(settings)) * 100.0;
        let usual = self.set(|settings, (): ()| settings.appearance.scale = None);
        PreferencePage::new("look", "Appearance")
            .icon(CarbonIcon::ColorPalette)
            .group("Colors")
            .item(Preference::choice(
                "mode",
                "Light or dark",
                MODES.map(|(_, label)| label),
                appearance::mode(settings),
                self.set(|settings, index: usize| {
                    settings.theme = MODES[index.min(2)].0.to_string();
                }),
            ))
            .item(Preference::choice(
                "light-theme",
                "Theme when light",
                names(false),
                place(false),
                self.set(|settings, index: usize| {
                    let theme = appearance::themes(false).get(index).copied();
                    settings.appearance.light_theme = theme.map(|theme| theme.id().into());
                }),
            ))
            .item(Preference::choice(
                "dark-theme",
                "Theme when dark",
                names(true),
                place(true),
                self.set(|settings, index: usize| {
                    let theme = appearance::themes(true).get(index).copied();
                    settings.appearance.dark_theme = theme.map(|theme| theme.id().into());
                }),
            ))
            .item(
                Preference::toggle(
                    "contrast",
                    "High contrast",
                    settings.appearance.high_contrast,
                    self.set(|settings, on| settings.appearance.high_contrast = on),
                )
                .text("Stronger lines and texts."),
            )
            .group("Size and motion")
            .item(
                Preference::number(
                    "scale",
                    "Size in percent",
                    scale.round(),
                    75.0..=300.0,
                    self.set(|settings, percent: f64| {
                        // People are still typing: "1" is on the way to 100.
                        if (75.0..=300.0).contains(&percent) {
                            let scale = (percent / 100.0) as f32;
                            settings.appearance.scale = appearance::scale_value(scale);
                        }
                    }),
                )
                .step(5.)
                .keyword("zoom")
                .keyword("scale")
                .on_reset((scale - 100.0).abs() > 0.5, move |window, cx| {
                    usual((), window, cx)
                }),
            )
            .item(Preference::choice(
                "density",
                "Density",
                ["Compact", "Standard", "Comfortable"],
                densities
                    .iter()
                    .position(|known| *known == density)
                    .unwrap_or(1),
                self.set(|settings, index: usize| {
                    let all = [Density::Compact, Density::Standard, Density::Comfortable];
                    settings.appearance.density = appearance::density_key(all[index.min(2)]);
                }),
            ))
            .item(Preference::toggle(
                "motion",
                "Reduce motion",
                settings.appearance.reduce_motion,
                self.set(|settings, on| settings.appearance.reduce_motion = on),
            ))
    }

    fn backups(&self, settings: &Settings) -> PreferencePage {
        let auto = &settings.auto_backup;
        let folder = settings.default_backup_location.clone();
        let (model, forget) = (self.model.clone(), self.model.clone());
        let time = self.time.clone();
        let enabled = auto.enabled;
        let last = match &auto.last_run {
            Some(when) => format!("Last run: {} UTC", date_time(when)),
            None => "Last run: never".to_string(),
        };
        let has_folder = !folder.is_empty();
        PreferencePage::new("backups", "Backups")
            .icon(CarbonIcon::Archive)
            .item(
                Preference::element("folder", "Default backup folder", move |_, cx| {
                    let text = if folder.is_empty() {
                        "No folder is chosen.".to_string()
                    } else {
                        folder
                    };
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(scaled(12.))
                        .child(
                            readable("default-folder", text)
                                .min_w_0()
                                .text_color(cx.carbon().text_secondary),
                        )
                        .child(
                            Button::new("choose-default", "Choose\u{2026}")
                                .kind(ButtonKind::Tertiary)
                                .size(ControlSize::Small)
                                .icon(CarbonIcon::Folder)
                                .on_click(move |_, window, cx| choose(&model, window, cx)),
                        )
                })
                .text("Used at the start and by backups on a schedule.")
                .keyword("destination")
                .on_reset(has_folder, move |_, cx| {
                    forget.update(cx, |model, cx| {
                        model.change_settings(|s| s.default_backup_location.clear(), cx);
                    });
                }),
            )
            .item(
                Preference::toggle(
                    "notifications",
                    "Notification when a backup is finished",
                    settings.notifications,
                    self.set(|settings, on| settings.notifications = on),
                )
                .text("From the system, also when this window is not in front."),
            )
            .group("On a schedule")
            .item(
                Preference::toggle(
                    "auto",
                    "Back up automatically",
                    enabled,
                    self.set(|settings, on| settings.auto_backup.enabled = on),
                )
                .text(
                    "Every repository, with the default folder and options, and only while this \
                     application is open.",
                )
                .keyword("schedule"),
            )
            .item(
                Preference::choice(
                    "schedule",
                    "How often",
                    Schedule::ALL.map(Schedule::label),
                    Schedule::ALL
                        .iter()
                        .position(|known| *known == Schedule::of(&auto.schedule))
                        .unwrap_or(1),
                    self.set(|settings, index: usize| {
                        settings.auto_backup.schedule =
                            Schedule::ALL[index.min(2)].key().to_string();
                    }),
                )
                .disabled(!enabled),
            )
            .item(
                Preference::element("time", "Time of day (UTC)", move |_, _| {
                    div().w(scaled(200.)).child(
                        Field::time("Time of day (UTC)", &time)
                            .hide_label()
                            .size(ControlSize::Medium)
                            .disabled(!enabled),
                    )
                })
                .text(last),
            )
    }

    fn account(&self, cx: &App) -> PreferencePage {
        let model = self.model.read(cx);
        let login = model.login().map(|login| format!("Signed in as @{login}"));
        let signed_in = login.is_some();
        let busy = model.is_busy() || model.is_restoring() || model.is_signing_in();
        let folder = model.folder.clone();
        let no_history = model.profile.backup_history.is_empty();
        let mut account = PreferencePage::new("account", "Account and data")
            .icon(CarbonIcon::User)
            .item(
                Preference::element(
                    "github",
                    login.unwrap_or_else(|| "Not connected to GitHub".to_string()),
                    move |_, _| {
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(scaled(8.))
                            .child(
                                Button::new("refresh-account", "Refresh account")
                                    .kind(ButtonKind::Tertiary)
                                    .size(ControlSize::Small)
                                    .disabled(!signed_in || busy)
                                    .on_click(run(RefreshAccount)),
                            )
                            .child(
                                Button::new("disconnect", "Disconnect\u{2026}")
                                    .kind(ButtonKind::DangerGhost)
                                    .size(ControlSize::Small)
                                    .disabled(!signed_in || busy)
                                    .on_click(run(SignOut)),
                            )
                    },
                )
                .text("The token is in the profile file on this computer.")
                .keyword("token")
                .keyword("sign out"),
            );
        let model = self.model.clone();
        account = account.item(
            Preference::element("profile", "Profile folder", move |_, _| {
                let text = folder.display().to_string();
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(12.))
                    .child(readable("profile-folder", text).min_w_0())
                    .child(
                        Button::new("open-profile", "Open folder")
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small)
                            .on_click(move |_, _, cx| super::open_folder(&folder, &model, cx)),
                    )
            })
            .text("Your settings, presets and history. Anyone who can read it can use the token."),
        );
        account.item(
            Preference::element("history", "Backup history", move |_, _| {
                // The row keeps the button as wide as its text.
                div().flex().child(
                    Button::new("clear-history", "Clear history\u{2026}")
                        .kind(ButtonKind::DangerTertiary)
                        .size(ControlSize::Small)
                        .disabled(no_history)
                        .on_click(run(ClearHistory)),
                )
            })
            .text("The list of earlier backups. The backups themselves stay."),
        )
    }
}

fn choose(model: &Entity<Model>, window: &mut Window, cx: &mut App) {
    let target = model.clone();
    ask_folder(
        "Select default backup folder",
        model,
        window,
        cx,
        move |folder, _, cx| {
            target.update(cx, |model, cx| {
                let folder = folder.to_string_lossy().into_owned();
                model.set_default_folder(folder, cx);
            });
        },
    );
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.model.read(cx).settings().clone();
        let preferences = Preferences::new("preferences")
            .page(self.look(&settings))
            .page(self.backups(&settings))
            .page(self.account(cx));
        // From 640 px on, the list of the pages stands beside the page. Until
        // about 800 px that leaves too little for the names of the settings,
        // so there it stays one below the other.
        let crowded = self.width >= scaled_px(640., cx) && self.width < scaled_px(800., cx);
        let content = div()
            .relative()
            .size_full()
            .child(measure(&cx.entity(), |this| &mut this.width))
            .child(
                div()
                    .size_full()
                    .when(crowded, |list| list.mx_auto().max_w(scaled(639.)))
                    .child(preferences),
            );
        page(Page::Settings, "", [], content, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_that_is_none_is_the_usual_one() {
        let of = |text: &str| {
            let time = time_of(text);
            (time.hour(), time.minute())
        };
        assert_eq!(of("23:59"), (23, 59));
        assert_eq!(of("00:00"), (0, 0));
        for wrong in ["", "24:00", "12", "12:60", "-1:00", "noon"] {
            assert_eq!(of(wrong), (3, 0), "{wrong}");
        }
    }
}
