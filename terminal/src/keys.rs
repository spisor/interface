//! What a key does on a page: what is typed goes where the user types, then come the keys of the row the cursor is on and
//! of the page, then those every page has.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::open::{Filled, Open, Stays};
use crate::paste::types_a_character;
use crate::sheet::{Kind, Sheet};
use crate::typing::Editing;
use crate::wrap::{cut, width_of};

/// How many rows Page Up and Page Down go over.
const ROWS_OF_A_PAGE: usize = 10;
pub const ENTER: &str = "enter";
const ESCAPE: &str = "esc";
const BETWEEN: &str = "   ";
pub const TAB: &str = "tab";
pub const SEARCH: char = '/';
const SPACE: &str = "space";
const NAMED: [(&str, KeyCode); 6] = [
    (ENTER, KeyCode::Enter),
    (ESCAPE, KeyCode::Esc),
    (TAB, KeyCode::Tab),
    (SPACE, KeyCode::Char(' ')),
    ("delete", KeyCode::Delete),
    ("backspace", KeyCode::Backspace),
];

/// What the program hears of a key.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    /// The user leaves the page.
    Back,
    /// The user leaves the program's pages altogether.
    Leave,
    /// `key` was pressed with the cursor on `row`, empty where none is in sight.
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

/// What `key` does on the page: what it hands over of the field the cursor leaves, and what the program hears then.
pub fn handle(key: &KeyEvent, open: &mut Open) -> (Option<Filled>, Outcome) {
    if !types_a_character(key) {
        let is_leaving = key.code == KeyCode::Char('c');
        let outcome = if is_leaving {
            Outcome::Leave
        } else {
            Outcome::Nothing
        };
        return (None, outcome);
    }
    if is_searched(key, open) || is_edited(key, open) || is_dropped(key, open) {
        return (None, Outcome::Nothing);
    }
    let is_hidden = open.cursor.id.is_some() && !open.cursor.is_in_sight;
    let mut of_the_row = open.keys_of_the_row().iter();
    let is_for_the_row =
        key.code == KeyCode::Enter || of_the_row.any(|taken| is_pressed(&taken.name, key));
    if is_hidden && is_for_the_row {
        open.cursor.view.is_scrolled = false;
        return (None, Outcome::Nothing);
    }
    if open.field().is_some() && is_next_field(key.code) {
        return (moved(key.code, open), Outcome::Nothing);
    }
    match outcome_of(key, open) {
        Some(outcome) => match open.hand_over() {
            Ok(filled) => (filled, outcome),
            Err(Stays) => (None, Outcome::Nothing),
        },
        None if key.code == KeyCode::Esc => (None, Outcome::Back),
        None => (moved(key.code, open), Outcome::Nothing),
    }
}

/// Whether `key` went into the search.
fn is_searched(key: &KeyEvent, open: &mut Open) -> bool {
    let is_typed = open.search.as_ref().is_some_and(|search| search.is_typed);
    let types = open.field().is_some_and(|field| field.kind.is_typed());
    match key.code {
        KeyCode::Char(SEARCH) if !is_typed && !types && open.sheet.search.is_some() => {
            open.search_for(|search| search.is_typed = true);
        }
        KeyCode::Char(typed) if is_typed => open.search_for(|search| search.text.push(typed)),
        KeyCode::Backspace if is_typed => open.search_for(|search| {
            search.text.pop();
        }),
        KeyCode::Enter if is_typed => open.search_for(|search| search.is_typed = false),
        KeyCode::Esc if open.search.is_some() => open.stop_searching(),
        // The rows found are gone through while the search is typed, and nothing else happens to them.
        KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => return false,
        _ => return is_typed,
    }
    true
}

/// Whether `key` changed the field the cursor is on.
fn is_edited(key: &KeyEvent, open: &mut Open) -> bool {
    let Some(kind) = open.field().map(|field| field.kind) else {
        return false;
    };
    if !kind.is_typed() {
        match key.code {
            KeyCode::Char(' ') | KeyCode::Right => open.turn(true),
            KeyCode::Left => open.turn(false),
            _ => return false,
        }
        open.cursor.view.is_scrolled = false;
        return true;
    }
    let Some(editing) = open.draft.as_mut().map(|draft| &mut draft.editing) else {
        return false;
    };
    let is_changed = change_text(key, editing, kind == Kind::Secret);
    if is_changed {
        open.cursor.view.is_scrolled = false;
    }
    is_changed
}

/// Changes a text being typed, or where its caret stands. Nobody sees the caret in a hidden one, so it stays behind the
/// last character there.
pub fn change_text(key: &KeyEvent, editing: &mut Editing, is_hidden: bool) -> bool {
    match key.code {
        KeyCode::Backspace => editing.delete_before(),
        KeyCode::Char(character) if types_a_character(key) => {
            editing.insert(character.encode_utf8(&mut [0; 4]));
        }
        KeyCode::Delete | KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End
            if is_hidden => {}
        KeyCode::Delete => editing.delete_behind(),
        KeyCode::Left => editing.move_left(),
        KeyCode::Right => editing.move_right(),
        KeyCode::Home => editing.move_to_start(),
        KeyCode::End => editing.move_to_end(),
        _ => return false,
    }
    true
}

/// Whether `key` dropped what the user changed in the field.
fn is_dropped(key: &KeyEvent, open: &mut Open) -> bool {
    let drops = key.code == KeyCode::Esc && open.has_changes();
    if drops {
        open.drop_changes();
    }
    drops
}

fn is_next_field(code: KeyCode) -> bool {
    matches!(code, KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab)
}

/// What the program hears of `key`, none when it is one that every page has.
fn outcome_of(key: &KeyEvent, open: &Open) -> Option<Outcome> {
    let row = open
        .cursor
        .id
        .clone()
        .filter(|_| open.cursor.is_in_sight)
        .unwrap_or_default();
    if let Some(taken) = open.keys().find(|taken| is_pressed(&taken.name, key)) {
        let key = taken.name.clone();
        return Some(Outcome::Chosen { row, key });
    }
    match key.code {
        KeyCode::Enter if !row.is_empty() => Some(Outcome::Chosen {
            row,
            key: ENTER.to_owned(),
        }),
        KeyCode::Tab => next_tab(&open.sheet, true),
        KeyCode::BackTab => next_tab(&open.sheet, false),
        _ => None,
    }
}

fn next_tab(sheet: &Sheet, is_next: bool) -> Option<Outcome> {
    let count = sheet.tabs.len();
    let shown = sheet.tabs.iter().position(|tab| tab.is_shown)?;
    let place = if is_next {
        shown + 1
    } else {
        shown + count - 1
    } % count;
    Some(Outcome::Chosen {
        row: sheet.tabs[place].id.clone(),
        key: TAB.to_owned(),
    })
}

/// Moves the cursor, or the page where no row is left that way or the cursor's own is out of sight. A field that is left
/// hands over what the user gave it.
fn moved(code: KeyCode, open: &mut Open) -> Option<Filled> {
    let (is_down, steps) = match code {
        KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => (false, 1),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Enter | KeyCode::Tab => (true, 1),
        KeyCode::PageUp => (false, ROWS_OF_A_PAGE),
        KeyCode::PageDown => (true, ROWS_OF_A_PAGE),
        KeyCode::Home => (false, usize::MAX),
        KeyCode::End => (true, usize::MAX),
        _ => return None,
    };
    let from = |place: usize| {
        if is_down {
            place.saturating_add(steps)
        } else {
            place.saturating_sub(steps)
        }
    };
    let last = open.sheet.choices().count().saturating_sub(1);
    let place = from(open.cursor.place).min(last);
    if !open.cursor.is_in_sight || place == open.cursor.place {
        open.cursor.scroll_to(from(open.cursor.view.top));
        return None;
    }
    let filled = open.hand_over().ok()?;
    open.move_to(place);
    filled
}

/// Whether the page hears the key while the cursor is on a field of `kind`, which keeps some for itself.
fn is_heard(name: &str, kind: Option<Kind>) -> bool {
    let is_a_character = name.chars().count() == 1;
    match kind {
        None => true,
        Some(_) if [ENTER, TAB, SPACE].contains(&name) => false,
        Some(kind) if kind.is_typed() => {
            !is_a_character && !["delete", "backspace"].contains(&name)
        }
        Some(_) => true,
    }
}

/// The keys that count now, as the last line shows them in `width` columns. The way out is never cut off.
pub fn hints(open: &Open, is_first: bool, is_in_sight: bool, width: usize) -> String {
    let is_typed = open.search.as_ref().is_some_and(|search| search.is_typed);
    let keys = if is_typed {
        format!("{ENTER} done")
    } else {
        keys_that_count(open, is_in_sight).join(BETWEEN)
    };
    let Some(escape) = way_out(open, is_first) else {
        return keys;
    };
    if keys.is_empty() {
        return escape.to_owned();
    }
    let room = width.saturating_sub(width_of(escape) + BETWEEN.len());
    cut(&keys, room) + BETWEEN + escape
}

fn keys_that_count(open: &Open, is_in_sight: bool) -> Vec<String> {
    let sheet = &open.sheet;
    let kind = open.field().map(|field| field.kind);
    let is_hidden = open.cursor.id.is_some() && !is_in_sight;
    let change = kind
        .filter(|kind| !kind.is_typed())
        .map(|_| format!("{SPACE} change"));
    let own = open
        .keys()
        .filter(|key| is_heard(&key.name, kind))
        .filter(|key| !(is_hidden && is_for_the_row(&key.name, open)))
        .map(|key| format!("{} {}", key.name, key.label));
    let tab = next_tab(sheet, true).and_then(|_| {
        let shown = sheet.tabs.iter().position(|tab| tab.is_shown)?;
        let next = &sheet.tabs[(shown + 1) % sheet.tabs.len()];
        Some(format!("{TAB} {}", next.label))
    });
    let search = sheet
        .search
        .as_ref()
        .filter(|_| !kind.is_some_and(Kind::is_typed))
        .map(|what| format!("{SEARCH} {what}"));
    change
        .into_iter()
        .chain(own)
        .chain(tab)
        .chain(search)
        .collect()
}

/// Whether the key does something with the row the cursor is on, and so only brings that row back when it is out of sight.
fn is_for_the_row(name: &str, open: &Open) -> bool {
    name == ENTER || open.keys_of_the_row().iter().any(|key| key.name == name)
}

/// What Esc does, none where the row or the page takes it and says so itself.
fn way_out(open: &Open, is_first: bool) -> Option<&'static str> {
    if open.search.is_some() {
        Some("esc show all")
    } else if open.has_changes() {
        Some("esc drop what you changed")
    } else if open.keys().any(|key| key.name == ESCAPE) {
        None
    } else if is_first {
        Some("esc leave")
    } else {
        Some("esc back")
    }
}
