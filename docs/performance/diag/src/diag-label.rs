use gpui::{App, AppContext, Bounds, Context, FontWeight, IntoElement, Render, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size};
use gpui_platform::application;

struct LabelView;

impl Render for LabelView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .font_family("Inter")
                    .font_weight(FontWeight::NORMAL)
                    .text_color(rgb(0xffffff))
                    .child("Hello, GPUI diag label — 0123456789"),
            )
    }
}

fn main() {
    application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            if let Err(error) = cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(
                include_bytes!("../../../../assets/fonts/Inter.ttf").as_slice(),
            )]) {
                eprintln!("Failed to load bundled Inter font: {error}");
            }
            let bounds = Bounds::centered(None, size(px(1200.0), px(800.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("diag-label".into()),
                        ..Default::default()
                    }),
                    focus: true,
                    ..Default::default()
                },
                |_window, cx| cx.new(|_| LabelView),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
