//! Centralized visual tokens for the GPUI presentation layer.
//!
//! Colors and metrics are taken from the Godot implementation's
//! `colors()` function in `desktop/main.gd`. The future GoshUI
//! migration (Phase 2, explicitly not part of this work) should be
//! able to replace this module plus the small components without
//! touching application state or services.

use gpui::{FontWeight, Hsla, Pixels, WindowAppearance, px, rgb};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub ground: Hsla,
    pub panel: Hsla,
    pub ink: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub edge: Hsla,
    /// Errors and failed rows. Not in the Godot palette (which had
    /// no error colour); chosen for contrast on both grounds.
    pub danger: Hsla,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            ground: rgb(0x101b20).into(),
            panel: rgb(0x19282e).into(),
            ink: rgb(0xe8f1ee).into(),
            muted: rgb(0xb1c4c2).into(),
            accent: rgb(0x8fe2cc).into(),
            edge: rgb(0x31454a).into(),
            danger: rgb(0xff9d8a).into(),
        }
    }

    pub fn light() -> Self {
        Self {
            ground: rgb(0xeef2f2).into(),
            panel: rgb(0xffffff).into(),
            ink: rgb(0x15282b).into(),
            muted: rgb(0x50696a).into(),
            accent: rgb(0x076a5c).into(),
            edge: rgb(0xd8e6e2).into(),
            danger: rgb(0xb3261e).into(),
        }
    }
}

/// Whether an OS appearance should be treated as dark. Unknown or
/// non-WindowAppearance platforms fall back to dark, just like the
/// Godot `DisplayServer.is_dark_mode_supported()` check.
pub fn appearance_is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

pub const FONT_FAMILY: &str = "Inter";
pub const FONT_WEIGHT_NORMAL: FontWeight = FontWeight::NORMAL;
pub const FONT_WEIGHT_HEADING: FontWeight = FontWeight::MEDIUM;

pub const PAGE_MARGIN: Pixels = px(28.0);
pub const SIDEBAR_WIDTH: Pixels = px(175.0);
pub const CARD_RADIUS: Pixels = px(14.0);
pub const CARD_PADDING: Pixels = px(20.0);
pub const CONTROL_RADIUS: Pixels = px(9.0);
pub const CONTROL_PADDING: Pixels = px(12.0);
pub const CONTROL_HEIGHT: Pixels = px(38.0);
pub const ROW_HEIGHT: Pixels = px(36.0);
pub const GRID_ROW_HEIGHT: Pixels = px(138.0);
