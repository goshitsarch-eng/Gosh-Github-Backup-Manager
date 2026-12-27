//! Gosh GitHub Backup Manager — Rust + GPUI desktop application.
//!
//! The original Godot application in `desktop/` is the behavioral
//! specification; see `docs/migration/` for the parity matrix.

mod app;
mod components;
mod pages;
mod theme;

use app::AppView;
use components::text_input::{
    Backspace, Copy, Cut, Delete, End, Home, Left, Paste, Right, SelectAll, SelectLeft,
    SelectRight, ShowCharacterPalette, Submit,
};
use gpui::{
    App, AppContext, Bounds, KeyBinding, QuitMode, TaskExt, TitlebarOptions, WindowBounds,
    WindowOptions, px, size,
};
use gpui_platform::application;

fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", app::Tab, None),
        KeyBinding::new("shift-tab", app::TabPrev, None),
    ]);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("GoshTextInput")),
        KeyBinding::new("delete", Delete, Some("GoshTextInput")),
        KeyBinding::new("left", Left, Some("GoshTextInput")),
        KeyBinding::new("right", Right, Some("GoshTextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("GoshTextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("GoshTextInput")),
        KeyBinding::new("ctrl-a", SelectAll, Some("GoshTextInput")),
        KeyBinding::new("cmd-a", SelectAll, Some("GoshTextInput")),
        KeyBinding::new("ctrl-v", Paste, Some("GoshTextInput")),
        KeyBinding::new("cmd-v", Paste, Some("GoshTextInput")),
        KeyBinding::new("ctrl-c", Copy, Some("GoshTextInput")),
        KeyBinding::new("cmd-c", Copy, Some("GoshTextInput")),
        KeyBinding::new("ctrl-x", Cut, Some("GoshTextInput")),
        KeyBinding::new("cmd-x", Cut, Some("GoshTextInput")),
        KeyBinding::new("home", Home, Some("GoshTextInput")),
        KeyBinding::new("end", End, Some("GoshTextInput")),
        KeyBinding::new("enter", Submit, Some("GoshTextInput")),
        KeyBinding::new(
            "ctrl-cmd-space",
            ShowCharacterPalette,
            Some("GoshTextInput"),
        ),
    ]);
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            // Bundle Inter (already shipped in assets/) so typography
            // is identical on systems without it installed. The
            // original requested Inter first, then platform fonts.
            if let Err(error) = cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(
                include_bytes!("../../../assets/fonts/Inter.ttf").as_slice(),
            )]) {
                log::warn!("Failed to load bundled Inter font: {error}");
            }
            bind_keys(cx);
            let bounds = Bounds::centered(None, size(px(1200.0), px(800.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Gosh GitHub Backup Manager".into()),
                        ..Default::default()
                    }),
                    window_min_size: Some(size(px(800.0), px(600.0))),
                    app_id: Some("com.goshitsarch-eng.gosh-github-backup-manager".into()),
                    focus: true,
                    ..Default::default()
                },
                |window, cx| {
                    let view = cx.new(|cx| AppView::new(window, cx));
                    let weak = view.downgrade();
                    window.on_window_should_close(cx, move |_window, cx| {
                        weak.update(cx, |view, cx| view.should_close(cx))
                            .unwrap_or(true)
                    });
                    let handle = view.read(cx).token_input.read(cx).focus_handle_ref();
                    window.focus(&handle, cx);
                    view
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
