pub mod text_input;

use crate::theme::{CONTROL_RADIUS, Palette};
use gpui::{Context, IntoElement, Render, SharedString, Window, div, prelude::*, px};

/// Minimal text tooltip view (Godot shows the repository
/// description as the row tooltip; GPUI needs a view for that).
pub(crate) struct TooltipText {
    text: SharedString,
    palette: Palette,
}

impl TooltipText {
    pub(crate) fn new(text: impl Into<SharedString>, palette: Palette) -> Self {
        Self {
            text: text.into(),
            palette,
        }
    }
}

impl Render for TooltipText {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(420.0))
            .px_2()
            .py_1()
            .rounded(CONTROL_RADIUS)
            .border_1()
            .border_color(self.palette.edge)
            .bg(self.palette.panel)
            .text_size(px(13.0))
            .text_color(self.palette.ink)
            .child(self.text.clone())
    }
}
