//! The one theme both renderers draw with, generated from `theme/tokens.json`: roles onto Radix steps, the fixed
//! scales, and each role's colour at a terminal's depth.

use std::ffi::OsString;

use ratatui::style::Color;
use weivel_rust::host::Tree;

/// An sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Rgb {
    pub const fn new(red: u8, green: u8, blue: u8) -> Rgb {
        Rgb { red, green, blue }
    }

    /// WCAG 2's relative luminance.
    pub fn luminance(self) -> f64 {
        let linear = |channel: u8| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(self.red) + 0.7152 * linear(self.green) + 0.0722 * linear(self.blue)
    }
}

/// WCAG 2's contrast ratio of two colours, 1 to 21.
pub fn contrast(first: Rgb, second: Rgb) -> f64 {
    let (lighter, darker) = {
        let (first, second) = (first.luminance(), second.luminance());
        (first.max(second), first.min(second))
    };
    (lighter + 0.05) / (darker + 0.05)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scheme {
    Light,
    Dark,
}

impl Scheme {
    pub const ALL: [Scheme; 2] = [Scheme::Light, Scheme::Dark];

    fn index(self) -> usize {
        match self {
            Scheme::Light => 0,
            Scheme::Dark => 1,
        }
    }
}

/// What a role colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoleUse {
    Background,
    Border,
    Text,
}

/// How many colours a terminal shows; `None` is no colour at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColourDepth {
    TrueColour,
    Ansi256,
    Ansi16,
    None,
}

impl ColourDepth {
    /// The depth the environment's variables tell, `variable` reading one by name. `NO_COLOR` counts only when it is
    /// not empty, as no-color.org defines it, and a terminal that says nothing of its colours is taken at 16, which
    /// every colour terminal shows.
    pub fn from_environment(variable: impl Fn(&str) -> Option<OsString>) -> ColourDepth {
        let set = |name: &str| variable(name).filter(|value| !value.is_empty());
        let lower =
            |name: &str| set(name).map(|value| value.to_string_lossy().to_ascii_lowercase());
        if set("NO_COLOR").is_some() || lower("TERM").as_deref() == Some("dumb") {
            ColourDepth::None
        } else if matches!(lower("COLORTERM").as_deref(), Some("truecolor" | "24bit"))
            || set("WT_SESSION").is_some()
        {
            ColourDepth::TrueColour
        } else if lower("TERM").is_some_and(|term| term.contains("256color")) {
            ColourDepth::Ansi256
        } else {
            ColourDepth::Ansi16
        }
    }
}

/// A scale's own terminal colours of the 16: its hue, its light form, and the one that reads on white.
struct Hues {
    hue: Color,
    light_hue: Color,
    on_light: Color,
}

struct ScaleColours {
    name: &'static str,
    steps: [[Rgb; 12]; 2],
    /// None for the neutral.
    hues: Option<Hues>,
}

enum ScaleOf {
    Neutral,
    Accent,
    Named(usize),
}

enum Ansi16Of {
    Fixed(Color),
    Hue,
    LightHue,
    OnLight,
}

struct RoleStep {
    scale: ScaleOf,
    step: usize,
    ansi16: Ansi16Of,
}

include!(concat!(env!("OUT_DIR"), "/theme.rs"));

const ROLE_COUNT: usize = Role::ALL.len();

/// The theme a renderer draws with: the scheme it shows, the scale the accent takes, and each role's index of the
/// 256 palette, chosen once since a background's choice measures every text role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub scheme: Scheme,
    accent: usize,
    ansi256: [u8; ROLE_COUNT],
}

fn role_index(role: Role) -> usize {
    Role::ALL
        .iter()
        .position(|candidate| *candidate == role)
        .expect("Role::ALL holds every role")
}

fn preference<'a>(preferences: &'a Tree, name: &str) -> Option<&'a str> {
    let Tree::Record(members) = preferences else {
        return None;
    };
    members.iter().find_map(|(key, value)| match value {
        Tree::Text(text) if key == name => Some(text.as_str()),
        _ => None,
    })
}

impl Theme {
    /// The theme in `scheme` with the accent `accent` names, the token file's own accent when it names no scale of
    /// the file or names the neutral.
    pub fn new(scheme: Scheme, accent: Option<&str>) -> Theme {
        let accent = accent
            .and_then(|name| Theme::accents().position(|candidate| candidate == name))
            .map_or(DEFAULT_ACCENT_SCALE, |position| {
                (0..SCALES.len())
                    .filter(|index| *index != NEUTRAL_SCALE)
                    .nth(position)
                    .unwrap()
            });
        let mut theme = Theme {
            scheme,
            accent,
            ansi256: [0; ROLE_COUNT],
        };
        theme.ansi256 = Role::ALL.map(|role| theme.ansi256_of(role));
        theme
    }

    /// The theme the user's ui `preferences` ask for: `theme` light or dark, else `system`; `accent` a scale.
    pub fn of_preferences(preferences: &Tree, system: Scheme) -> Theme {
        let scheme = match preference(preferences, "theme") {
            Some("light") => Scheme::Light,
            Some("dark") => Scheme::Dark,
            _ => system,
        };
        Theme::new(scheme, preference(preferences, "accent"))
    }

    /// Every scale an accent may take: each of the file's but the neutral.
    pub fn accents() -> impl Iterator<Item = &'static str> {
        SCALES
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != NEUTRAL_SCALE)
            .map(|(_, scale)| scale.name)
    }

    fn scale(&self, scale: &ScaleOf) -> &'static ScaleColours {
        &SCALES[match scale {
            ScaleOf::Neutral => NEUTRAL_SCALE,
            ScaleOf::Accent => self.accent,
            ScaleOf::Named(index) => *index,
        }]
    }

    /// The colour `role` takes in `scheme`.
    pub fn role(&self, role: Role, scheme: Scheme) -> Rgb {
        let step = &role.steps()[scheme.index()];
        self.scale(&step.scale).steps[scheme.index()][step.step - 1]
    }

    /// The colour `role` takes in this theme's scheme on a terminal of `depth`, none when it shows no colour.
    pub fn terminal_colour(&self, role: Role, depth: ColourDepth) -> Option<Color> {
        let rgb = self.role(role, self.scheme);
        match depth {
            ColourDepth::TrueColour => Some(Color::Rgb(rgb.red, rgb.green, rgb.blue)),
            ColourDepth::Ansi256 => Some(Color::Indexed(self.ansi256[role_index(role)])),
            ColourDepth::Ansi16 => Some(self.ansi16(role)),
            ColourDepth::None => None,
        }
    }

    /// A text or border role's nearest index of the 256; a background's nearest that keeps every text role's index
    /// at 4.5:1 on it, since the nearest alone measured under it for text on the dark selection.
    fn ansi256_of(&self, role: Role) -> u8 {
        let rgb = self.role(role, self.scheme);
        if role.role_use() != RoleUse::Background {
            return nearest_ansi256(rgb);
        }
        let texts: Vec<Rgb> = Role::ALL
            .into_iter()
            .filter(|text| text.role_use() == RoleUse::Text)
            .map(|text| ansi256_colour(nearest_ansi256(self.role(text, self.scheme))))
            .collect();
        ansi256_by_distance(rgb)
            .into_iter()
            .find(|index| {
                let background = ansi256_colour(*index);
                texts
                    .iter()
                    .all(|text| contrast(*text, background) >= TEXT_CONTRAST)
            })
            .unwrap_or_else(|| nearest_ansi256(rgb))
    }

    fn ansi16(&self, role: Role) -> Color {
        let step = &role.steps()[self.scheme.index()];
        let hues = || {
            self.scale(&step.scale)
                .hues
                .as_ref()
                .expect("the token reader refuses a hue fallback on the neutral")
        };
        match step.ansi16 {
            Ansi16Of::Fixed(colour) => colour,
            Ansi16Of::Hue => hues().hue,
            Ansi16Of::LightHue => hues().light_hue,
            Ansi16Of::OnLight => hues().on_light,
        }
    }
}

const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
const TEXT_CONTRAST: f64 = 4.5;

/// The xterm 256 colour palette's colour at `index`, for the indexes 16 to 255 that every terminal agrees on.
pub fn ansi256_colour(index: u8) -> Rgb {
    if index >= 232 {
        let grey = 8 + 10 * (index - 232);
        Rgb::new(grey, grey, grey)
    } else {
        let cube = index - 16;
        Rgb::new(
            CUBE_LEVELS[usize::from(cube / 36)],
            CUBE_LEVELS[usize::from(cube / 6 % 6)],
            CUBE_LEVELS[usize::from(cube % 6)],
        )
    }
}

/// The indexes 16 to 255 of the 256 palette, nearest `rgb` first; never one of the first 16, whose colours each
/// terminal sets itself.
fn ansi256_by_distance(rgb: Rgb) -> Vec<u8> {
    let distance = |candidate: Rgb| {
        let channel = |first: u8, second: u8| (i32::from(first) - i32::from(second)).pow(2);
        channel(rgb.red, candidate.red)
            + channel(rgb.green, candidate.green)
            + channel(rgb.blue, candidate.blue)
    };
    let mut indexes: Vec<u8> = (16..=255u8).collect();
    indexes.sort_by_key(|index| distance(ansi256_colour(*index)));
    indexes
}

/// The index of the 256 palette nearest `rgb`.
pub fn nearest_ansi256(rgb: Rgb) -> u8 {
    ansi256_by_distance(rgb)[0]
}

/// The scheme a terminal shows, from `COLORFGBG`'s background where the terminal sets it, else dark.
pub fn terminal_scheme(variable: impl Fn(&str) -> Option<OsString>) -> Scheme {
    let background = variable("COLORFGBG")
        .and_then(|value| {
            value
                .to_str()
                .and_then(|value| value.rsplit(';').next().map(str::to_owned))
        })
        .and_then(|background| background.parse::<u8>().ok());
    match background {
        Some(7 | 15) => Scheme::Light,
        _ => Scheme::Dark,
    }
}

#[cfg(test)]
mod tests {
    use super::{ColourDepth, Rgb, Scheme, contrast, nearest_ansi256, terminal_scheme};
    use std::ffi::OsString;

    fn environment(
        pairs: &'static [(&'static str, &'static str)],
    ) -> impl Fn(&str) -> Option<OsString> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn no_color_set_and_not_empty_means_no_colour_whatever_the_terminal_claims() {
        assert_eq!(
            ColourDepth::from_environment(environment(&[
                ("NO_COLOR", "1"),
                ("COLORTERM", "truecolor")
            ])),
            ColourDepth::None
        );
        assert_eq!(
            ColourDepth::from_environment(environment(&[
                ("NO_COLOR", ""),
                ("COLORTERM", "truecolor")
            ])),
            ColourDepth::TrueColour
        );
        assert_eq!(
            ColourDepth::from_environment(environment(&[("TERM", "dumb")])),
            ColourDepth::None
        );
    }

    #[test]
    fn the_depth_follows_what_the_terminal_says_and_16_when_it_says_nothing() {
        assert_eq!(
            ColourDepth::from_environment(environment(&[("COLORTERM", "24bit")])),
            ColourDepth::TrueColour
        );
        assert_eq!(
            ColourDepth::from_environment(environment(&[("WT_SESSION", "x")])),
            ColourDepth::TrueColour
        );
        assert_eq!(
            ColourDepth::from_environment(environment(&[("TERM", "xterm-256color")])),
            ColourDepth::Ansi256
        );
        assert_eq!(
            ColourDepth::from_environment(environment(&[("TERM", "xterm")])),
            ColourDepth::Ansi16
        );
        assert_eq!(
            ColourDepth::from_environment(environment(&[])),
            ColourDepth::Ansi16
        );
    }

    #[test]
    fn contrast_is_wcag_s_ratio() {
        let ratio = contrast(Rgb::new(0, 0, 0), Rgb::new(255, 255, 255));
        assert!((ratio - 21.0).abs() < 1e-9, "{ratio}");
        assert!((contrast(Rgb::new(9, 9, 9), Rgb::new(9, 9, 9)) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn the_nearest_256_colour_is_found_in_the_cube_and_the_greys() {
        assert_eq!(nearest_ansi256(Rgb::new(255, 0, 0)), 196);
        assert_eq!(nearest_ansi256(Rgb::new(0, 0, 0)), 16);
        assert_eq!(nearest_ansi256(Rgb::new(128, 128, 128)), 244);
    }

    #[test]
    fn the_terminal_scheme_is_light_only_on_a_light_colorfgbg_background() {
        assert_eq!(
            terminal_scheme(environment(&[("COLORFGBG", "0;15")])),
            Scheme::Light
        );
        assert_eq!(
            terminal_scheme(environment(&[("COLORFGBG", "15;0")])),
            Scheme::Dark
        );
        assert_eq!(terminal_scheme(environment(&[])), Scheme::Dark);
    }
}
