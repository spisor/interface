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
    let row = cursor
        .id
        .clone()
        .filter(|_| cursor.is_in_sight)
        .unwrap_or_default();
    let is_hidden = cursor.id.is_some() && !cursor.is_in_sight;
    if key.code == KeyCode::Enter && is_hidden {
        cursor.view.is_scrolled = false;
        return Outcome::Nothing;
    }
    if let Some(taken) = sheet.keys.iter().find(|taken| is_pressed(&taken.name, key)) {
        return Outcome::Chosen {
            row,
            key: taken.name.clone(),
        };
    }
    match key.code {
        KeyCode::Enter if !row.is_empty() => Outcome::Chosen {
            row,
            key: ENTER.to_owned(),
        },
        KeyCode::Esc => Outcome::Back,
        code => {
            move_by(code, sheet, cursor);
            Outcome::Nothing
        }
    }
}

/// Moves the cursor, or the page where no row is left that way or the cursor's own is out of sight.
fn move_by(code: KeyCode, sheet: &Sheet, cursor: &mut Cursor) {
    let (is_down, steps) = match code {
        KeyCode::Up | KeyCode::Char('k') => (false, 1),
        KeyCode::Down | KeyCode::Char('j') => (true, 1),
        KeyCode::PageUp => (false, ROWS_OF_A_PAGE),
        KeyCode::PageDown => (true, ROWS_OF_A_PAGE),
        KeyCode::Home => (false, usize::MAX),
        KeyCode::End => (true, usize::MAX),
        _ => return,
    };
    let moved = |from: usize| {
        if is_down {
            from.saturating_add(steps)
        } else {
            from.saturating_sub(steps)
        }
    };
    let last = sheet.choices().count().saturating_sub(1);
    let place = moved(cursor.place).min(last);
    if cursor.is_in_sight && place != cursor.place {
        cursor.move_to(sheet, place);
    } else {
        cursor.scroll_to(moved(cursor.view.top));
    }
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
