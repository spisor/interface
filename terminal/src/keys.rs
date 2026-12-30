//! What a key does on a page: what is typed goes where the user types, then come the keys of the row the cursor is on and
//! of the page, then those every page has.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::open::{Filled, Open, Stays};
use crate::paint::{Seen, View};
use crate::paste::types_a_character;
use crate::sheet::{Key, Kind, Sheet};
use crate::typing::Editing;
use crate::wrap::width_of;

/// How many rows Page Up and Page Down go over.
const ROWS_OF_A_PAGE: usize = 10;
pub const ENTER: &str = "enter";
pub const ESCAPE: &str = "esc";
const BETWEEN: &str = "   ";
pub const TAB: &str = "tab";
const BACK_TAB: &str = "shift+tab";
pub const SEARCH: char = '/';
pub const ALL_KEYS: char = '?';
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
    if is_in_all_keys(key, open) {
        return (None, Outcome::Nothing);
    }
    if is_searched(key, open) || is_edited(key, open) || is_dropped(key, open) {
        return (None, Outcome::Nothing);
    }
    if key.code == KeyCode::Char(ALL_KEYS) {
        open.all_keys = Some(View::default());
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

/// Whether the list of all keys is shown, where a key moves the list or closes it and does nothing else.
fn is_in_all_keys(key: &KeyEvent, open: &mut Open) -> bool {
    let Some(view) = &mut open.all_keys else {
        return false;
    };
    if matches!(key.code, KeyCode::Esc | KeyCode::Char(ALL_KEYS)) {
        open.all_keys = None;
    } else if let Some(top) = stepped(key.code, view.top).filter(|_| !is_next_field(key.code)) {
        view.top = top;
    }
    true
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

fn place_of_the_next_tab(sheet: &Sheet, is_next: bool) -> Option<usize> {
    let count = sheet.tabs.len();
    let shown = sheet.tabs.iter().position(|tab| tab.is_shown)?;
    let steps = if is_next { 1 } else { count - 1 };
    Some((shown + steps) % count)
}

fn next_tab(sheet: &Sheet, is_next: bool) -> Option<Outcome> {
    let place = place_of_the_next_tab(sheet, is_next)?;
    Some(Outcome::Chosen {
        row: sheet.tabs[place].id.clone(),
        key: TAB.to_owned(),
    })
}

/// Where `code` leads from `place`, none for a key that does not move.
fn stepped(code: KeyCode, place: usize) -> Option<usize> {
    let (is_down, steps) = match code {
        KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => (false, 1),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Enter | KeyCode::Tab => (true, 1),
        KeyCode::PageUp => (false, ROWS_OF_A_PAGE),
        KeyCode::PageDown => (true, ROWS_OF_A_PAGE),
        KeyCode::Home => (false, usize::MAX),
        KeyCode::End => (true, usize::MAX),
        _ => return None,
    };
    Some(if is_down {
        place.saturating_add(steps)
    } else {
        place.saturating_sub(steps)
    })
}

/// Moves the cursor, or the page where no row is left that way or the cursor's own is out of sight. A field that is left
/// hands over what the user gave it.
fn moved(code: KeyCode, open: &mut Open) -> Option<Filled> {
    let last = open.sheet.choices().count().saturating_sub(1);
    let place = stepped(code, open.cursor.place)?.min(last);
    if !open.cursor.is_in_sight || place == open.cursor.place {
        open.cursor.scroll_to(stepped(code, open.cursor.view.top)?);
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

/// A key as the user is told of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    pub key: String,
    pub does: String,
}

fn hint(key: impl ToString, does: &str) -> Hint {
    Hint {
        key: key.to_string(),
        does: does.to_owned(),
    }
}

/// The keys that count now, whole ones as many as `width` columns have room for, and how to see the others. The way out
/// is never left out for them.
pub fn hints(open: &Open, is_first: bool, seen: Seen, width: usize) -> String {
    if open.all_keys.is_some() {
        return hints_of_the_list(seen.is_longer, width);
    }
    let is_in_sight = seen.is_selected_in_sight;
    let escape = shown(&hint(ESCAPE, way_out(open, is_first)));
    let is_typed = open.search.as_ref().is_some_and(|search| search.is_typed);
    let keys = if is_typed {
        vec![hint(ENTER, "done")]
    } else {
        [
            keys_on_the_row(open, is_in_sight),
            keys_on_the_page(open, is_in_sight),
        ]
        .concat()
    };
    let keys: Vec<String> = keys.iter().map(shown).collect();
    let everything = joined(&keys, &[&escape]);
    if width_of(&everything) <= width {
        return everything;
    }
    let types = is_typed || open.field().is_some_and(|field| field.kind.is_typed());
    let all = shown(&hint(ALL_KEYS, "all keys"));
    let end = if types {
        vec![escape.as_str()]
    } else {
        vec![all.as_str(), escape.as_str()]
    };
    (0..keys.len())
        .rev()
        .map(|count| joined(&keys[..count], &end))
        .find(|line| width_of(line) <= width)
        .unwrap_or(escape)
}

fn hints_of_the_list(is_longer: bool, width: usize) -> String {
    let back = shown(&hint(ESCAPE, "back"));
    let moves = joined(&[shown(&hint("up, down", "move"))], &[&back]);
    if is_longer && width_of(&moves) <= width {
        moves
    } else {
        back
    }
}

fn shown(hint: &Hint) -> String {
    format!("{} {}", hint.key, hint.does)
}

fn joined(keys: &[String], end: &[&str]) -> String {
    let keys = keys.iter().map(String::as_str);
    keys.chain(end.iter().copied())
        .collect::<Vec<_>>()
        .join(BETWEEN)
}

/// Every key that counts now, under what it counts on.
pub fn all_keys(open: &Open, is_first: bool) -> [(&'static str, Vec<Hint>); 3] {
    let is_in_sight = open.cursor.is_in_sight;
    let on_the_row = [
        keys_on_the_row(open, is_in_sight),
        unnamed_on_the_row(open, is_in_sight),
    ];
    let mut on_the_page = keys_on_the_page(open, is_in_sight);
    on_the_page.extend(tab_hint(open, false));
    [
        ("On this row", on_the_row.concat()),
        ("On this page", on_the_page),
        ("On every page", keys_of_every_page(open, is_first)),
    ]
}

/// The keys of `named` that are heard and do what they say.
fn counting<'a>(named: impl Iterator<Item = &'a Key>, open: &Open, is_in_sight: bool) -> Vec<Hint> {
    let kind = open.field().map(|field| field.kind);
    let is_hidden = open.cursor.id.is_some() && !is_in_sight;
    named
        .filter(|key| key.name != ESCAPE && is_heard(&key.name, kind))
        .filter(|key| !(is_hidden && is_for_the_row(&key.name, open)))
        .map(|key| hint(&key.name, &key.label))
        .collect()
}

fn keys_on_the_row(open: &Open, is_in_sight: bool) -> Vec<Hint> {
    let change = open
        .field()
        .filter(|field| !field.kind.is_typed())
        .map(|_| hint(SPACE, "change"));
    let own = counting(open.keys_of_the_row().iter(), open, is_in_sight);
    change.into_iter().chain(own).collect()
}

fn keys_on_the_page(open: &Open, is_in_sight: bool) -> Vec<Hint> {
    let sheet = &open.sheet;
    let own = counting(open.keys_of_the_page(), open, is_in_sight);
    let tab = tab_hint(open, true);
    let types = open.field().is_some_and(|field| field.kind.is_typed());
    let search = sheet.search.as_ref().filter(|_| !types);
    let search = search.map(|what| hint(SEARCH, what));
    own.into_iter().chain(tab).chain(search).collect()
}

/// What Tab, or Shift+Tab, shows next, none where it goes through the fields.
fn tab_hint(open: &Open, is_next: bool) -> Option<Hint> {
    if open.field().is_some() {
        return None;
    }
    let place = place_of_the_next_tab(&open.sheet, is_next)?;
    let key = if is_next { TAB } else { BACK_TAB };
    Some(hint(key, &open.sheet.tabs[place].label))
}

/// What the row takes though nobody named it, which the last line has no room for.
fn unnamed_on_the_row(open: &Open, is_in_sight: bool) -> Vec<Hint> {
    let is_named = open.keys().any(|key| key.name == ENTER);
    let choose = open.row().filter(|_| is_in_sight && !is_named);
    let choose = choose.map(|_| hint(ENTER, "choose"));
    let turn = open.field().filter(|field| !field.kind.is_typed());
    let turn = turn.map(|_| hint("left, right", "the one before or after"));
    choose.into_iter().chain(turn).collect()
}

fn keys_of_every_page(open: &Open, is_first: bool) -> Vec<Hint> {
    let is_free = |name: &&str| open.keys().all(|key| key.name != *name);
    let moving: Vec<&str> = ["up", "down", "k", "j"]
        .into_iter()
        .filter(is_free)
        .collect();
    let mut hints = vec![hint(moving.join(", "), "move")];
    if open.field().is_some() {
        hints.push(hint("enter, tab", "next field"));
        hints.push(hint(BACK_TAB, "field before"));
    }
    hints.push(hint("page up, page down", "move further"));
    hints.push(hint("home, end", "first and last"));
    hints.push(hint(ESCAPE, way_out(open, is_first)));
    hints.push(hint("ctrl+c", "leave all pages"));
    hints
}

/// Whether the key does something with the row the cursor is on, and so only brings that row back when it is out of sight.
fn is_for_the_row(name: &str, open: &Open) -> bool {
    name == ENTER || open.keys_of_the_row().iter().any(|key| key.name == name)
}

/// What Esc does.
fn way_out(open: &Open, is_first: bool) -> &str {
    if open.search.is_some() {
        "show all"
    } else if open.has_changes() {
        "drop what you changed"
    } else if let Some(own) = open.sheet.keys.iter().find(|key| key.name == ESCAPE) {
        &own.label
    } else if is_first {
        "leave"
    } else {
        "back"
    }
}
