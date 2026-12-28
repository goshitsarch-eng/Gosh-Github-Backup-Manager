use gpui::{App, Bounds, Context, Element, IntoElement, Render, Window, WindowBounds, WindowOptions, div, prelude::*, px, size};
use gpui_platform::application;
use mimalloc::MiMalloc;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

struct EmptyView;

impl Render for EmptyView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}

fn main() {
    application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1200.0), px(800.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("diag-empty-miovr".into()),
                        ..Default::default()
                    }),
                    focus: true,
                    ..Default::default()
                },
                |_window, cx| cx.new(|_| EmptyView),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
