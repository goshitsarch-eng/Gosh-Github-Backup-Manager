//! Between the appearance in the profile, which is made of plain words,
//! and the display settings of the interface library.

use gosh_core::profile::Settings;
use goshui::theme::{Appearance, CarbonTheme, Density, DisplaySettings};

/// "Follow the system", light and dark, with their words in the profile.
/// Older versions know the same three.
pub const MODES: [(&str, &str); 3] = [
    ("system", "Follow the system"),
    ("light", "Light"),
    ("dark", "Dark"),
];

const DENSITIES: [(&str, Density); 3] = [
    ("compact", Density::Compact),
    ("standard", Density::Standard),
    ("comfortable", Density::Comfortable),
];

pub const SCALE: std::ops::RangeInclusive<f32> = 0.75..=3.0;

/// The themes for a light or a dark window, in Carbon's order.
pub fn themes(dark: bool) -> Vec<CarbonTheme> {
    let all = CarbonTheme::ALL.iter().copied();
    all.filter(|theme| theme.is_dark() == dark).collect()
}

fn theme(id: Option<&str>, dark: bool) -> CarbonTheme {
    let known = id.and_then(CarbonTheme::from_id);
    known
        .filter(|theme| theme.is_dark() == dark)
        .unwrap_or(if dark {
            CarbonTheme::G100
        } else {
            CarbonTheme::G10
        })
}

pub fn light_theme(settings: &Settings) -> CarbonTheme {
    theme(settings.appearance.light_theme.as_deref(), false)
}

pub fn dark_theme(settings: &Settings) -> CarbonTheme {
    theme(settings.appearance.dark_theme.as_deref(), true)
}

/// The place in [`MODES`]. Unknown words are dark, as in every version
/// before.
pub fn mode(settings: &Settings) -> usize {
    MODES
        .iter()
        .position(|(key, _)| *key == settings.theme)
        .unwrap_or(2)
}

pub fn density(settings: &Settings) -> Density {
    let key = settings.appearance.density.as_deref();
    let known = DENSITIES.iter().find(|(name, _)| Some(*name) == key);
    known.map_or(Density::Standard, |(_, density)| *density)
}

/// `None` for the usual density, so that the profile stays as it was.
pub fn density_key(density: Density) -> Option<String> {
    let known = DENSITIES.iter().find(|(_, known)| *known == density);
    known
        .filter(|_| density != Density::Standard)
        .map(|(name, _)| (*name).to_string())
}

/// Steps of 5%: each size of letters stays in the memory of the window.
pub fn scale(settings: &Settings) -> f32 {
    let wanted = settings.appearance.scale.unwrap_or(1.0) as f32;
    step(wanted)
}

fn step(scale: f32) -> f32 {
    ((scale * 20.0).round() / 20.0).clamp(*SCALE.start(), *SCALE.end())
}

pub fn scale_value(scale: f32) -> Option<f64> {
    let percent = (step(scale) * 100.0).round();
    (percent != 100.0).then(|| f64::from(percent) / 100.0)
}

pub fn display(settings: &Settings) -> DisplaySettings {
    let (light, dark) = (light_theme(settings), dark_theme(settings));
    let mut display = DisplaySettings::default();
    display.appearance = match mode(settings) {
        0 => Appearance::System { light, dark },
        1 => Appearance::Fixed { theme: light },
        _ => Appearance::Fixed { theme: dark },
    };
    display.density = density(settings);
    display.scale = scale(settings);
    display.high_contrast = settings.appearance.high_contrast;
    display.reduce_motion = settings.appearance.reduce_motion;
    display
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use gosh_core::profile::Profile;

    fn settings(json: &str) -> Settings {
        Profile::parse(&format!(r#"{{"settings":{json}}}"#))
            .unwrap()
            .settings
    }

    #[test]
    fn a_profile_of_an_older_version_looks_as_its_word_says() {
        let of = |theme: &str| display(&settings(&format!(r#"{{"theme":"{theme}"}}"#))).appearance;
        let (light, dark) = (CarbonTheme::G10, CarbonTheme::G100);
        assert_eq!(of("system"), Appearance::System { light, dark });
        assert_eq!(of("light"), Appearance::Fixed { theme: light });
        assert_eq!(of("dark"), Appearance::Fixed { theme: dark });
        assert_eq!(of("sepia"), Appearance::Fixed { theme: dark });
        assert_eq!(display(&Settings::default()), DisplaySettings::default());
    }

    #[test]
    fn a_dark_theme_is_never_the_light_one() {
        let mixed = settings(r#"{"appearance":{"lightTheme":"g90","darkTheme":"nothing"}}"#);
        assert_eq!(light_theme(&mixed), CarbonTheme::G10);
        assert_eq!(dark_theme(&mixed), CarbonTheme::G100);
        assert_eq!(
            themes(false).len() + themes(true).len(),
            CarbonTheme::ALL.len()
        );
    }

    #[test]
    fn the_scale_has_steps_and_ends() {
        let of = |scale: f64| {
            let mut settings = Settings::default();
            settings.appearance.scale = Some(scale);
            super::scale(&settings)
        };
        assert_eq!(of(1.24), 1.25);
        assert_eq!(of(0.1), 0.75);
        assert_eq!(of(99.0), 3.0);
        assert_eq!(scale_value(1.0), None);
        assert_eq!(scale_value(1.5), Some(1.5));
    }

    #[test]
    fn the_usual_density_is_not_written_down() {
        assert_eq!(density_key(Density::Standard), None);
        for density in [Density::Compact, Density::Comfortable] {
            let mut settings = Settings::default();
            settings.appearance.density = density_key(density);
            assert_eq!(super::density(&settings), density);
        }
    }
}
