use ratatui::style::Color;
use spisor_interface::theme::{ColourDepth, Role, RoleUse, Scheme, Theme, contrast};

const WCAG_TEXT_CONTRAST: f64 = 4.5;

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
    for accent in Theme::accents() {
        for scheme in Scheme::ALL {
            let theme = Theme::new(scheme, Some(accent));
            for text in &texts {
                for background in &backgrounds {
                    let ratio =
                        contrast(theme.role(*text, scheme), theme.role(*background, scheme));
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
    let accents: Vec<&str> = Theme::accents().collect();
    assert_eq!(accents, vec!["amber", "blue", "green", "red"]);
    let unknown = Theme::new(Scheme::Dark, Some("magenta"));
    let neutral = Theme::new(Scheme::Dark, Some("slate"));
    let default = Theme::new(Scheme::Dark, None);
    assert_eq!(unknown, default);
    assert_eq!(neutral, default);
    assert_eq!(default, Theme::new(Scheme::Dark, Some("blue")));
    assert_ne!(default, Theme::new(Scheme::Dark, Some("green")));
}

#[test]
fn at_16_colours_every_role_maps_to_one_of_the_16() {
    for accent in Theme::accents() {
        for scheme in Scheme::ALL {
            let theme = Theme::new(scheme, Some(accent));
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

#[test]
fn at_256_colours_every_role_maps_to_a_palette_index_every_terminal_agrees_on() {
    for scheme in Scheme::ALL {
        let theme = Theme::new(scheme, None);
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
        let theme = Theme::new(scheme, None);
        for role in Role::ALL {
            let rgb = theme.role(role, scheme);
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
        Theme::of_preferences(&preferences("light", "green"), Scheme::Dark),
        Theme::new(Scheme::Light, Some("green"))
    );
    assert_eq!(
        Theme::of_preferences(&preferences("system", "blue"), Scheme::Light),
        Theme::new(Scheme::Light, None)
    );
    assert_eq!(
        Theme::of_preferences(&Tree::Record(Vec::new()), Scheme::Dark),
        Theme::new(Scheme::Dark, None)
    );
}
