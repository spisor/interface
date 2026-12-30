//! What a terminal sends for a key that has no character: `ESC [` or `ESC O`, numbers, and a character that ends it.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Longer than anything a terminal says of itself or of a key.
pub const LONGEST_SEQUENCE: usize = 96;

/// The key that ends in `last`: `first` tells apart those that end in `~`, and `held` says what was held with it.
pub fn key_of_sequence(first: &str, held: &str, last: char) -> Option<KeyEvent> {
    let code = match last {
        'A' => KeyCode::Up,
        'B' => KeyCode::Down,
        'C' => KeyCode::Right,
        'D' => KeyCode::Left,
        'F' => KeyCode::End,
        'H' => KeyCode::Home,
        'P'..='S' => KeyCode::F(last as u8 - b'P' + 1),
        'Z' => KeyCode::BackTab,
        '~' => match first.parse().ok()? {
            1 | 7 => KeyCode::Home,
            2 => KeyCode::Insert,
            3 => KeyCode::Delete,
            4 | 8 => KeyCode::End,
            5 => KeyCode::PageUp,
            6 => KeyCode::PageDown,
            number @ 11..=15 => KeyCode::F(number - 10),
            number @ 17..=21 => KeyCode::F(number - 11),
            number @ 23..=24 => KeyCode::F(number - 12),
            _ => return None,
        },
        _ => return None,
    };
    let mut modifiers = modifiers_of(held)?;
    if code == KeyCode::BackTab {
        modifiers |= KeyModifiers::SHIFT;
    }
    Some(KeyEvent::new(code, modifiers))
}

pub fn modifiers_of(held: &str) -> Option<KeyModifiers> {
    let bits = held.parse::<u8>().ok()?.checked_sub(1)?;
    let modifiers = [
        KeyModifiers::SHIFT,
        KeyModifiers::ALT,
        KeyModifiers::CONTROL,
    ];
    let is_held = |(place, _): &(usize, KeyModifiers)| bits & (1 << place) != 0;
    let modifiers = modifiers.into_iter().enumerate().filter(is_held);
    Some(modifiers.map(|(_, one)| one).collect())
}
