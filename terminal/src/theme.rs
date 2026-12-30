//! The colours a program hands in, each by the role it plays, and what each becomes at a terminal's depth.

use std::ffi::OsString;

use ratatui::style::Color;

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
    /// The depth the terminal's variables tell, `variable` reading one by name, and none at all when
    /// `no_color` says the user wants none. A terminal that says nothing of its colours is taken at 16, which every colour terminal shows.
    pub fn of_terminal(no_color: bool, variable: impl Fn(&str) -> Option<OsString>) -> ColourDepth {
        let set = |name: &str| variable(name).filter(|value| !value.is_empty());
        let lower =
            |name: &str| set(name).map(|value| value.to_string_lossy().to_ascii_lowercase());
        if no_color || lower("TERM").as_deref() == Some("dumb") {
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

/// What a colour is for, the only way anything here is coloured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Text,
    TextMuted,
    AccentText,
    SuccessText,
    WarningText,
    DangerText,
    Background,
    Selection,
    Border,
}

const ROLE_COUNT: usize = Role::ALL.len();

impl Role {
    /// Every role, each at the number the contract gives it.
    pub const ALL: [Role; 9] = [
        Role::Text,
        Role::TextMuted,
        Role::AccentText,
        Role::SuccessText,
        Role::WarningText,
        Role::DangerText,
        Role::Background,
        Role::Selection,
        Role::Border,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Role::Text => "text",
            Role::TextMuted => "text-muted",
            Role::AccentText => "accent-text",
            Role::SuccessText => "success-text",
            Role::WarningText => "warning-text",
            Role::DangerText => "danger-text",
            Role::Background => "background",
            Role::Selection => "selection",
            Role::Border => "border",
        }
    }

    pub const fn role_use(self) -> RoleUse {
        match self {
            Role::Text
            | Role::TextMuted
            | Role::AccentText
            | Role::SuccessText
            | Role::WarningText
            | Role::DangerText => RoleUse::Text,
            Role::Background | Role::Selection => RoleUse::Background,
            Role::Border => RoleUse::Border,
        }
    }
}

/// A role's colour, and the one of the terminal's own 16 that stands for it where the terminal shows no more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleColour {
    pub rgb: Rgb,
    pub sixteen: Color,
}

/// Every role's colour in each scheme, both in the order of their `ALL`.
pub type Palette = [[RoleColour; ROLE_COUNT]; 2];

/// What everything is drawn with: a program's own colours in the scheme shown, or the terminal's own where the program
/// gave none. Each role's index of the 256 palette is chosen once, since a background's choice measures every text
/// role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub scheme: Scheme,
    palette: Option<Palette>,
    ansi256: [u8; ROLE_COUNT],
}

impl Theme {
    pub fn new(scheme: Scheme, palette: Palette) -> Theme {
        let mut theme = Theme {
            palette: Some(palette),
            ..Theme::of_the_terminal(scheme)
        };
        theme.ansi256 = Role::ALL.map(|role| theme.ansi256_of(role));
        theme
    }

    /// The colours the user gave their terminal, whatever its depth.
    pub fn of_the_terminal(scheme: Scheme) -> Theme {
        Theme {
            scheme,
            palette: None,
            ansi256: [0; ROLE_COUNT],
        }
    }

    /// Whether a background of the theme's own can lie under text: none of the terminal's 16 keeps every text role
    /// readable on it.
    pub fn paints_selection(&self, depth: ColourDepth) -> bool {
        self.palette.is_some() && matches!(depth, ColourDepth::TrueColour | ColourDepth::Ansi256)
    }

    /// The colour `role` takes in `scheme`, none where the program gave none.
    pub fn role(&self, role: Role, scheme: Scheme) -> Option<Rgb> {
        self.palette
            .map(|palette| palette[scheme.index()][role as usize].rgb)
    }

    /// The colour `role` takes in this theme's scheme on a terminal of `depth`, none when it shows no colour.
    pub fn terminal_colour(&self, role: Role, depth: ColourDepth) -> Option<Color> {
        if depth == ColourDepth::None {
            return None;
        }
        let Some(palette) = self.palette else {
            return Some(terminals_own(role));
        };
        let RoleColour { rgb, sixteen } = palette[self.scheme.index()][role as usize];
        Some(match depth {
            ColourDepth::TrueColour => Color::Rgb(rgb.red, rgb.green, rgb.blue),
            ColourDepth::Ansi256 => Color::Indexed(self.ansi256[role as usize]),
            _ => sixteen,
        })
    }

    fn rgb(&self, role: Role) -> Rgb {
        self.role(role, self.scheme)
            .expect("only a theme with colours of its own is measured")
    }

    /// What another background of the program's own becomes on a terminal of `depth`, beside those that have a role.
    pub fn background(&self, colour: RoleColour, depth: ColourDepth) -> Option<Color> {
        match depth {
            _ if self.palette.is_none() => None,
            ColourDepth::TrueColour => {
                let Rgb { red, green, blue } = colour.rgb;
                Some(Color::Rgb(red, green, blue))
            }
            ColourDepth::Ansi256 => Some(Color::Indexed(self.background_ansi256(colour.rgb))),
            ColourDepth::Ansi16 => Some(colour.sixteen),
            ColourDepth::None => None,
        }
    }

    fn ansi256_of(&self, role: Role) -> u8 {
        let rgb = self.rgb(role);
        if role.role_use() == RoleUse::Background {
            self.background_ansi256(rgb)
        } else {
            nearest_ansi256(rgb)
        }
    }

    /// The nearest index that keeps every text role's index at 4.5:1 on it, since the nearest alone measured under it
    /// for text on the dark selection.
    fn background_ansi256(&self, rgb: Rgb) -> u8 {
        let texts: Vec<Rgb> = Role::ALL
            .into_iter()
            .filter(|text| text.role_use() == RoleUse::Text)
            .map(|text| ansi256_colour(nearest_ansi256(self.rgb(text))))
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
}

fn terminals_own(role: Role) -> Color {
    match role {
        Role::Text | Role::Background | Role::Selection => Color::Reset,
        Role::TextMuted | Role::Border => Color::DarkGray,
        Role::AccentText => Color::Cyan,
        Role::SuccessText => Color::Green,
        Role::WarningText => Color::Yellow,
        Role::DangerText => Color::Red,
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
    fn no_color_means_no_colour_whatever_the_terminal_claims() {
        assert_eq!(
            ColourDepth::of_terminal(true, environment(&[("COLORTERM", "truecolor")])),
            ColourDepth::None
        );
        assert_eq!(
            ColourDepth::of_terminal(
                false,
                environment(&[("NO_COLOR", "1"), ("COLORTERM", "truecolor")])
            ),
            ColourDepth::TrueColour,
            "NO_COLOR is the caller's to read"
        );
        assert_eq!(
            ColourDepth::of_terminal(false, environment(&[("TERM", "dumb")])),
            ColourDepth::None
        );
    }

    #[test]
    fn the_depth_follows_what_the_terminal_says_and_16_when_it_says_nothing() {
        assert_eq!(
            ColourDepth::of_terminal(false, environment(&[("COLORTERM", "24bit")])),
            ColourDepth::TrueColour
        );
        assert_eq!(
            ColourDepth::of_terminal(false, environment(&[("WT_SESSION", "x")])),
            ColourDepth::TrueColour
        );
        assert_eq!(
            ColourDepth::of_terminal(false, environment(&[("TERM", "xterm-256color")])),
            ColourDepth::Ansi256
        );
        assert_eq!(
            ColourDepth::of_terminal(false, environment(&[("TERM", "xterm")])),
            ColourDepth::Ansi16
        );
        assert_eq!(
            ColourDepth::of_terminal(false, environment(&[])),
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
