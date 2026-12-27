// Foundation window. Replaced by the full application shell in the
// GPUI foundation stage; it exists so the workspace builds and runs
// end-to-end from the first commit.

use gpui::{
    App, AppContext, Bounds, Context, IntoElement, ParentElement, QuitMode, Render, SharedString,
    Styled, TaskExt, Window, WindowBounds, WindowOptions, div, px, rgb, size,
};
use gpui_platform::application;

struct Root {
    text: SharedString,
}

impl Render for Root {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgb(0x101b20))
            .text_xl()
            .text_color(rgb(0x8fe2cc))
            .child(self.text.clone())
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1200.0), px(800.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("Gosh GitHub Backup Manager".into()),
                        ..Default::default()
                    }),
                    window_min_size: Some(size(px(800.0), px(600.0))),
                    app_id: Some("com.goshitsarch-eng.gosh-github-backup-manager".into()),
                    ..Default::default()
                },
                |_, cx| {
                    cx.new(|_| Root {
                        text: "Gosh GitHub Backup Manager".into(),
                    })
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
