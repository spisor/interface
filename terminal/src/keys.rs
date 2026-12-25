//! What a key does on a page: the page's own keys first, then what every page has.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::paste::types_a_character;
use crate::sheet::{Cursor, Sheet};

/// How many rows Page Up and Page Down go over.
const ROWS_OF_A_PAGE: usize = 10;
pub const ENTER: &str = "enter";
const ESCAPE: &str = "esc";
const NAMED: [(&str, KeyCode); 6] = [
    (ENTER, KeyCode::Enter),
    (ESCAPE, KeyCode::Esc),
    ("tab", KeyCode::Tab),
    ("space", KeyCode::Char(' ')),
    ("delete", KeyCode::Delete),
    ("backspace", KeyCode::Backspace),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    /// The user leaves the page.
    Back,
    /// The user leaves the program's pages altogether.
    Leave,
    /// `key` was pressed with the cursor on `row`, empty where no row can be chosen.
    Chosen {
        row: String,
        key: String,
    },
}

/// Whether `name` is a key a page may take: one character that can be seen, or one of the names.
pub fn is_a_key(name: &str) -> bool {
    let mut characters = name.chars();
    let is_one = matches!(
        (characters.next(), characters.next()),
        (Some(one), None) if !one.is_control() && !one.is_whitespace()
    );
    is_one || NAMED.iter().any(|(known, _)| *known == name)
}

fn is_pressed(name: &str, key: &KeyEvent) -> bool {
    match NAMED.iter().find(|(known, _)| *known == name) {
        Some((_, code)) => *code == key.code,
        None => {
            types_a_character(key)
                && matches!(key.code, KeyCode::Char(typed) if name.chars().eq([typed]))
        }
    }
}

pub fn handle(key: &KeyEvent, sheet: &Sheet, cursor: &mut Cursor) -> Outcome {
    if !types_a_character(key) {
        return if key.code == KeyCode::Char('c') {
            Outcome::Leave
        } else {
            Outcome::Nothing
        };
    }
    let row = || cursor.id.clone().unwrap_or_default();
    if let Some(taken) = sheet.keys.iter().find(|taken| is_pressed(&taken.name, key)) {
        return Outcome::Chosen {
            row: row(),
            key: taken.name.clone(),
        };
    }
    match key.code {
        KeyCode::Enter if cursor.id.is_some() => Outcome::Chosen {
            row: row(),
            key: ENTER.to_owned(),
        },
        KeyCode::Esc => Outcome::Back,
        code => {
            move_by(code, sheet, cursor);
            Outcome::Nothing
        }
    }
}

fn move_by(code: KeyCode, sheet: &Sheet, cursor: &mut Cursor) {
    let place = cursor.place;
    let to = match code {
        KeyCode::Up | KeyCode::Char('k') => place.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => place + 1,
        KeyCode::PageUp => place.saturating_sub(ROWS_OF_A_PAGE),
        KeyCode::PageDown => place + ROWS_OF_A_PAGE,
        KeyCode::Home => 0,
        KeyCode::End => usize::MAX,
        _ => return,
    };
    cursor.stand(sheet, to);
}

/// The keys the page takes, as its last line shows them, with the way out it has not named itself.
pub fn hints(sheet: &Sheet) -> String {
    let own = sheet
        .keys
        .iter()
        .map(|key| format!("{} {}", key.name, key.label));
    let leaves = (!sheet.keys.iter().any(|key| key.name == ESCAPE)).then(|| "esc leave".to_owned());
    own.chain(leaves).collect::<Vec<_>>().join("   ")
}
