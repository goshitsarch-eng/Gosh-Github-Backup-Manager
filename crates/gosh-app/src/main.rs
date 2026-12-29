//! Gosh GitHub Backup Manager: local backups of GitHub repositories.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod appearance;
#[cfg(feature = "capture")]
mod capture;
mod commands;
#[cfg(any(test, feature = "capture"))]
mod fixtures;
mod model;
mod ui;

use crate::model::Model;
use crate::ui::{Main, WindowState};
use gosh_services::http::GitHubClient;
use gosh_services::store::ProfileStore;
use goshui::kit::{
    App, AppContext as _, Bounds, TaskExt as _, WindowBounds, WindowOptions, px, size,
};
use goshui::platform::Store;
use std::sync::Arc;

pub const NAME: &str = "Gosh GitHub Backup Manager";
pub const APP_ID: &str = "com.goshitsarch-eng.gosh-github-backup-manager";
pub const PROJECT: &str = "https://github.com/goshitsarch-eng/Gosh-Github-Backup-Manager";
pub const MANUAL: &str = "https://docs.goshapps.com/7/gosh-github-backup-manager";
pub const TOKEN_PAGE: &str =
    "https://github.com/settings/tokens/new?scopes=repo,read:user,read:org";
pub const LOGO: &[u8] = include_bytes!("../../../assets/icon.png");

fn window_options() -> WindowOptions {
    WindowOptions {
        window_min_size: Some(size(px(480.), px(420.))),
        app_id: Some(APP_ID.to_string()),
        ..goshui::shell::title_bar_window(NAME)
    }
}

/// Where the window was the last time, or in the middle of the screen.
fn placed(state: &WindowState, cx: &App) -> WindowOptions {
    let usual = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1200.), px(800.)),
            cx,
        ))),
        ..window_options()
    };
    match &state.place {
        Some(place) => place.apply(usual, cx),
        None => usual,
    }
}

#[cfg_attr(feature = "capture", allow(dead_code))]
fn start(cx: &mut App) {
    goshui::init(cx);
    cx.set_app_identity(APP_ID, NAME);
    let profile = ProfileStore::default_location();
    let store = profile.path().parent().map(Store::at);
    let state: WindowState = store
        .as_ref()
        .and_then(|store| match store.load("window") {
            Ok(state) => state,
            Err(error) => {
                log::warn!("The place of the window is forgotten: {error:#}");
                None
            }
        })
        .unwrap_or_default();
    let model = cx.new(|cx| Model::new(profile, Arc::new(GitHubClient::from_env), cx));
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    let options = placed(&state, cx);
    goshui::kit::open_window(options, cx, move |window, cx| {
        if let Some(place) = &state.place {
            place.opened(window, cx);
        }
        cx.new(|cx| Main::new(model, state, store.as_ref(), window, cx))
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    #[cfg(feature = "capture")]
    capture::run();
    #[cfg(not(feature = "capture"))]
    goshui::application().run(start);
}
