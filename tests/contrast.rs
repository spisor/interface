use ratatui::style::Color;
use spisor_interface::theme::{accents, of_preferences, themed};
use terminal_pages::theme::{ColourDepth, Rgb, Role, RoleUse, Scheme, ansi256_colour, contrast};

const WCAG_TEXT_CONTRAST: f64 = 4.5;
const SIXTEEN_COLOUR_CONTRAST: f64 = 3.0;

/// xterm's default colour for each of the 16, the palette a terminal that sets none of its own shows.
fn xterm_default(colour: Color) -> Rgb {
    let (red, green, blue) = match colour {
        Color::Black => (0x00, 0x00, 0x00),
        Color::Red => (0xcd, 0x00, 0x00),
        Color::Green => (0x00, 0xcd, 0x00),
        Color::Yellow => (0xcd, 0xcd, 0x00),
        Color::Blue => (0x00, 0x00, 0xee),
        Color::Magenta => (0xcd, 0x00, 0xcd),
        Color::Cyan => (0x00, 0xcd, 0xcd),
        Color::Gray => (0xe5, 0xe5, 0xe5),
        Color::DarkGray => (0x7f, 0x7f, 0x7f),
        Color::LightRed => (0xff, 0x00, 0x00),
        Color::LightGreen => (0x00, 0xff, 0x00),
        Color::LightYellow => (0xff, 0xff, 0x00),
        Color::LightBlue => (0x5c, 0x5c, 0xff),
        Color::LightMagenta => (0xff, 0x00, 0xff),
        Color::LightCyan => (0x00, 0xff, 0xff),
        Color::White => (0xff, 0xff, 0xff),
        other => panic!("{other:?} is none of the 16"),
    };
    Rgb::new(red, green, blue)
}

#[test]
fn at_256_colours_every_text_role_on_every_background_role_still_meets_4_5_to_1() {
    let texts = roles_of(RoleUse::Text);
    let backgrounds = roles_of(RoleUse::Background);
    let mut failing = Vec::new();
    for accent in accents() {
        for scheme in Scheme::ALL {
            let theme = themed(scheme, Some(accent));
            let colour = |role: Role| match theme.terminal_colour(role, ColourDepth::Ansi256) {
                Some(Color::Indexed(index)) => ansi256_colour(index),
                other => panic!("{} is {other:?} at 256 colours", role.name()),
            };
            for text in &texts {
                for background in &backgrounds {
                    let ratio = contrast(colour(*text), colour(*background));
                    if ratio < WCAG_TEXT_CONTRAST {
                        failing.push(format!(
                            "{} on {} ({scheme:?}, accent {accent}): {ratio:.2}",
                            text.name(),
                            background.name()
                        ));
                    }
                }
            }
        }
    }
    assert!(failing.is_empty(), "under 4.5:1:\n{}", failing.join("\n"));
}

/// At 16 colours the selection is drawn reversed rather than painted, and a reversed pair has the contrast of the
/// pair itself, so every background role but the selection is one text is drawn on.
#[test]
fn at_16_colours_every_text_role_on_every_painted_background_reads_at_3_to_1_in_xterm_s_palette() {
    let texts = roles_of(RoleUse::Text);
    let backgrounds: Vec<Role> = roles_of(RoleUse::Background)
        .into_iter()
        .filter(|role| *role != Role::Selection)
        .collect();
    let mut failing = Vec::new();
    for accent in accents() {
        for scheme in Scheme::ALL {
            let theme = themed(scheme, Some(accent));
            let colour = |role: Role| {
                xterm_default(theme.terminal_colour(role, ColourDepth::Ansi16).unwrap())
            };
            for text in &texts {
                for background in &backgrounds {
                    let ratio = contrast(colour(*text), colour(*background));
                    if ratio < SIXTEEN_COLOUR_CONTRAST {
                        failing.push(format!(
                            "{} on {} ({scheme:?}, accent {accent}): {ratio:.2}",
                            text.name(),
                            background.name()
                        ));
                    }
                }
            }
        }
    }
    assert!(failing.is_empty(), "under 3:1:\n{}", failing.join("\n"));
}

fn roles_of(role_use: RoleUse) -> Vec<Role> {
    Role::ALL
        .into_iter()
        .filter(|role| role.role_use() == role_use)
        .collect()
}

#[test]
fn every_text_role_on_every_background_role_meets_wcag_4_5_to_1_in_both_schemes_and_every_accent() {
    let texts = roles_of(RoleUse::Text);
    let backgrounds = roles_of(RoleUse::Background);
    assert!(!texts.is_empty() && !backgrounds.is_empty());
    let mut failing = Vec::new();
    for accent in accents() {
        for scheme in Scheme::ALL {
            let theme = themed(scheme, Some(accent));
            for text in &texts {
                for background in &backgrounds {
                    let ratio = contrast(
                        theme.role(*text, scheme).unwrap(),
                        theme.role(*background, scheme).unwrap(),
                    );
                    if ratio < WCAG_TEXT_CONTRAST {
                        failing.push(format!(
                            "{} on {} ({scheme:?}, accent {accent}): {ratio:.2}",
                            text.name(),
                            background.name()
                        ));
                    }
                }
            }
        }
    }
    assert!(failing.is_empty(), "under 4.5:1:\n{}", failing.join("\n"));
}

#[test]
fn every_accent_but_the_neutral_is_offered_and_an_unknown_one_keeps_the_file_s_own() {
    let accents: Vec<&str> = accents().collect();
    assert_eq!(accents, vec!["amber", "blue", "green", "red"]);
    let unknown = themed(Scheme::Dark, Some("magenta"));
    let neutral = themed(Scheme::Dark, Some("slate"));
    let default = themed(Scheme::Dark, None);
    assert_eq!(unknown, default);
    assert_eq!(neutral, default);
    assert_eq!(default, themed(Scheme::Dark, Some("blue")));
    assert_ne!(default, themed(Scheme::Dark, Some("green")));
}

#[test]
fn at_16_colours_every_role_maps_to_one_of_the_16() {
    for accent in accents() {
        for scheme in Scheme::ALL {
            let theme = themed(scheme, Some(accent));
            for role in Role::ALL {
                let colour = theme.terminal_colour(role, ColourDepth::Ansi16);
                assert!(
                    matches!(
                        colour,
                        Some(
                            Color::Black
                                | Color::Red
                                | Color::Green
                                | Color::Yellow
                                | Color::Blue
                                | Color::Magenta
                                | Color::Cyan
                                | Color::Gray
                                | Color::DarkGray
                                | Color::LightRed
                                | Color::LightGreen
                                | Color::LightYellow
                                | Color::LightBlue
                                | Color::LightMagenta
                                | Color::LightCyan
                                | Color::White
                        )
                    ),
                    "{} ({scheme:?}, accent {accent}) is {colour:?}",
                    role.name()
                );
            }
        }
    }
}

/// A status or accent text in muted text's colour reads as de-emphasised, the opposite of what it says.
#[test]
fn at_16_colours_no_status_or_accent_text_takes_muted_text_s_colour() {
    for accent in accents() {
        for scheme in Scheme::ALL {
            let theme = themed(scheme, Some(accent));
            let muted = theme.terminal_colour(Role::TextMuted, ColourDepth::Ansi16);
            for role in [
                Role::AccentText,
                Role::SuccessText,
                Role::WarningText,
                Role::DangerText,
            ] {
                assert_ne!(
                    theme.terminal_colour(role, ColourDepth::Ansi16),
                    muted,
                    "{} ({scheme:?}, accent {accent})",
                    role.name()
                );
            }
        }
    }
}

#[test]
fn at_256_colours_every_role_maps_to_a_palette_index_every_terminal_agrees_on() {
    for scheme in Scheme::ALL {
        let theme = themed(scheme, None);
        for role in Role::ALL {
            let colour = theme.terminal_colour(role, ColourDepth::Ansi256);
            assert!(
                matches!(colour, Some(Color::Indexed(16..=255))),
                "{} ({scheme:?}) is {colour:?}",
                role.name()
            );
        }
    }
}

#[test]
fn in_truecolour_a_role_is_its_token_value_and_with_no_colour_it_is_none() {
    for scheme in Scheme::ALL {
        let theme = themed(scheme, None);
        for role in Role::ALL {
            let rgb = theme.role(role, scheme).unwrap();
            assert_eq!(
                theme.terminal_colour(role, ColourDepth::TrueColour),
                Some(Color::Rgb(rgb.red, rgb.green, rgb.blue))
            );
            assert_eq!(theme.terminal_colour(role, ColourDepth::None), None);
        }
    }
}

#[test]
fn the_preferences_choose_the_scheme_and_the_accent_and_system_follows_the_terminal() {
    use weivel_rust::host::Tree;
    let preferences = |theme: &str, accent: &str| {
        Tree::Record(vec![
            ("theme".to_owned(), Tree::Text(theme.to_owned())),
            ("accent".to_owned(), Tree::Text(accent.to_owned())),
        ])
    };
    assert_eq!(
        of_preferences(&preferences("light", "green"), Scheme::Dark),
        themed(Scheme::Light, Some("green"))
    );
    assert_eq!(
        of_preferences(&preferences("system", "blue"), Scheme::Light),
        themed(Scheme::Light, None)
    );
    assert_eq!(
        of_preferences(&Tree::Record(Vec::new()), Scheme::Dark),
        themed(Scheme::Dark, None)
    );
}

/// The one background only the interface draws on, which the library knows nothing of.
#[test]
fn every_text_role_reads_on_the_interface_s_own_surface_at_every_depth() {
    for accent in accents() {
        for scheme in Scheme::ALL {
            let theme = themed(scheme, Some(accent));
            let colour = |found: Option<Color>| match found {
                Some(Color::Rgb(red, green, blue)) => Rgb::new(red, green, blue),
                Some(Color::Indexed(index)) => ansi256_colour(index),
                other => xterm_default(other.expect("a colour")),
            };
            for (depth, least) in [
                (ColourDepth::TrueColour, WCAG_TEXT_CONTRAST),
                (ColourDepth::Ansi256, WCAG_TEXT_CONTRAST),
                (ColourDepth::Ansi16, SIXTEEN_COLOUR_CONTRAST),
            ] {
                let surface = colour(theme.surface(depth));
                for text in roles_of(RoleUse::Text) {
                    let ratio = contrast(colour(theme.terminal_colour(text, depth)), surface);
                    assert!(
                        ratio >= least,
                        "{} {scheme:?} {depth:?}: {ratio:.2}",
                        text.name()
                    );
                }
            }
            assert_eq!(theme.surface(ColourDepth::None), None);
        }
    }
}
