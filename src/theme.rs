//! The interface's own colours, generated from `theme/tokens.json`: roles onto Radix steps and the fixed scales, made
//! into the theme the terminal library draws with.

use ratatui::style::Color;
use terminal_pages::theme::{ColourDepth, Palette, Rgb, Role, RoleColour, RoleUse, Scheme, Theme};
use weivel_rust::host::Tree;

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

/// The library's theme with the surface that only the interface draws on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Themed {
    pub theme: Theme,
    surface: RoleColour,
}

impl Themed {
    /// The background of a framed unit above the page, none where the terminal shows no colour.
    pub fn surface(&self, depth: ColourDepth) -> Option<Color> {
        self.theme.background(self.surface, depth)
    }
}

impl std::ops::Deref for Themed {
    type Target = Theme;

    fn deref(&self) -> &Theme {
        &self.theme
    }
}

fn colour_of(steps: &[RoleStep; 2], scheme: Scheme, accent: usize) -> RoleColour {
    let step = &steps[scheme as usize];
    let scale = &SCALES[match step.scale {
        ScaleOf::Neutral => NEUTRAL_SCALE,
        ScaleOf::Accent => accent,
        ScaleOf::Named(index) => index,
    }];
    let hues = || {
        scale
            .hues
            .as_ref()
            .expect("the token reader refuses a hue fallback on the neutral")
    };
    RoleColour {
        rgb: scale.steps[scheme as usize][step.step - 1],
        sixteen: match step.ansi16 {
            Ansi16Of::Fixed(colour) => colour,
            Ansi16Of::Hue => hues().hue,
            Ansi16Of::LightHue => hues().light_hue,
            Ansi16Of::OnLight => hues().on_light,
        },
    }
}

/// The theme in `scheme` with the accent `accent` names, the token file's own accent when it names no scale of the
/// file or names the neutral.
pub fn themed(scheme: Scheme, accent: Option<&str>) -> Themed {
    let accent = accent
        .and_then(|name| {
            SCALES
                .iter()
                .enumerate()
                .position(|(index, scale)| index != NEUTRAL_SCALE && scale.name == name)
        })
        .unwrap_or(DEFAULT_ACCENT_SCALE);
    let palette: Palette = Scheme::ALL
        .map(|scheme| Role::ALL.map(|role| colour_of(&role_steps(role), scheme, accent)));
    Themed {
        theme: Theme::new(scheme, palette),
        surface: colour_of(&SURFACE_STEPS, scheme, accent),
    }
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

/// The theme the user's ui `preferences` ask for: `theme` light or dark, else `system`; `accent` a scale.
pub fn of_preferences(preferences: &Tree, system: Scheme) -> Themed {
    let scheme = match preference(preferences, "theme") {
        Some("light") => Scheme::Light,
        Some("dark") => Scheme::Dark,
        _ => system,
    };
    themed(scheme, preference(preferences, "accent"))
}

/// Every scale an accent may take: each of the file's but the neutral.
pub fn accents() -> impl Iterator<Item = &'static str> {
    SCALES
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != NEUTRAL_SCALE)
        .map(|(_, scale)| scale.name)
}
