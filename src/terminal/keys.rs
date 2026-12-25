//! What a key asks of the model on each screen, and the line of keys each screen shows.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use weivel_rust::host::Tree;

use super::Cursor;
use crate::model::{Choosing, Field, Form, Message, Model, Page, Redacted, Screen};
use crate::pages::{Shown, shown as shown_page};
use crate::presentation::{
    Editing, current_value, editing_text, flipped, navigation_rows, shows_a_running_action,
    typed_change,
};
use crate::runtime_client::FieldKind;

/// What the loop does with a key.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Nothing,
    Quit,
    Send(Message),
    /// Opens an address in the user's browser.
    Browse(String),
}

/// The keys the screen takes, as its footer lists them.
pub fn hints(model: &Model, cursor: &Cursor) -> &'static str {
    let busy = model.pending.is_some();
    match &model.screen {
        Screen::Form(_) if busy => return "ctrl+s stop  esc back",
        Screen::Form(_) if cursor.warned => return "NOT SENT YET:  esc drop what you typed",
        Screen::Form(form) => return form_hints(form, cursor),
        _ => {}
    }
    if cursor.editing.is_some() {
        return "type to change  enter keep  esc cancel";
    }
    match &model.screen {
        Screen::Choosing(_) if busy => "ctrl+s stop  up/down move",
        Screen::Choosing(_) => "enter take or leave  type to see fewer  up/down move  esc back",
        Screen::Page(_) if busy => "c stop  up/down move  enter choose  esc back",
        Screen::Page(Page::Home) => "up/down move  enter choose  q leave",
        Screen::Page(Page::Providers | Page::Provider { .. } | Page::Accounts) => {
            "up/down move  enter choose  r check again  esc back"
        }
        Screen::Page(_) => "up/down move  enter choose  esc back",
        Screen::Confirm(_) => "up/down move  enter choose  esc no",
        Screen::Form(_) => "",
        Screen::Settings { .. } if cursor.warned => {
            "NOT SAVED YET:  s save  esc leave without saving"
        }
        Screen::Navigation => "up/down move  enter open  q quit",
        Screen::Settings { .. } if selected_secret(model, cursor).is_some() => {
            "up/down move  enter change  s save  esc back  x remove"
        }
        Screen::Settings { .. } => "up/down move  enter change  s save  esc back",
        Screen::Action { .. } if shows_a_running_action(model) => "c cancel  esc back",
        Screen::Action { .. } => "r run  esc back",
        Screen::Plugins { .. } => "up/down move  i install  esc back",
    }
}

/// The secret the cursor stands on among a plugin's settings.
fn selected_secret<'a>(model: &'a Model, cursor: &Cursor) -> Option<&'a Field> {
    let Screen::Settings { fields, .. } = &model.screen else {
        return None;
    };
    fields
        .get(cursor.selected)
        .filter(|field| field.declaration.kind == FieldKind::Secret)
}

fn form_hints(form: &Form, cursor: &Cursor) -> &'static str {
    let has_address = form.address().is_some();
    match form.fields.get(cursor.selected) {
        _ if has_address => "ctrl+o open the browser  enter next  esc back",
        None => "enter send  up/down move  esc back",
        Some(field) if field.declaration.kind == FieldKind::Choice => {
            "space change  enter next  up/down move  esc back"
        }
        Some(_) => "type  enter next  up/down move  esc back",
    }
}

fn row_count(model: &Model) -> usize {
    match &model.screen {
        Screen::Page(_) | Screen::Confirm(_) | Screen::Form(_) | Screen::Choosing(_) => 0,
        Screen::Navigation => navigation_rows(model).len(),
        Screen::Settings { fields, .. } => fields.len(),
        Screen::Action { .. } => 0,
        Screen::Plugins { rows, .. } => rows.len(),
    }
}

/// How many rows Page Up and Page Down go over.
const ROWS_OF_A_PAGE: usize = 10;

fn moved(cursor: &mut Cursor, model: &Model, key: KeyCode) -> bool {
    let last = row_count(model).saturating_sub(1);
    match key {
        KeyCode::Up | KeyCode::Char('k') => cursor.selected = cursor.selected.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => cursor.selected = (cursor.selected + 1).min(last),
        KeyCode::PageUp => cursor.selected = cursor.selected.saturating_sub(ROWS_OF_A_PAGE),
        KeyCode::PageDown => cursor.selected = (cursor.selected + ROWS_OF_A_PAGE).min(last),
        KeyCode::Home => cursor.selected = 0,
        KeyCode::End => cursor.selected = last,
        _ => return false,
    }
    true
}

fn edit(field: &Field, value: Tree) -> Outcome {
    Outcome::Send(Message::Edit {
        field: field.declaration.key.clone(),
        value: Redacted(value),
    })
}

fn change(field: &Field, cursor: &mut Cursor) -> Outcome {
    let current = current_value(field);
    match field.declaration.kind {
        FieldKind::Toggle => edit(field, flipped(field)),
        FieldKind::Choice if !field.declaration.choices.is_empty() => {
            let choices = &field.declaration.choices;
            let position = current.and_then(|current| {
                choices
                    .iter()
                    .position(|choice| Tree::Text(choice.clone()) == *current)
            });
            let next = position.map_or(0, |position| (position + 1) % choices.len());
            edit(field, Tree::Text(choices[next].clone()))
        }
        _ => {
            cursor.editing = Some(Editing::new(
                field.declaration.key.clone(),
                editing_text(field),
            ));
            Outcome::Nothing
        }
    }
}

fn while_editing(key: KeyEvent, model: &Model, cursor: &mut Cursor) -> Outcome {
    let Some(editing) = cursor.editing.as_mut() else {
        return Outcome::Nothing;
    };
    match key.code {
        KeyCode::Esc => cursor.editing = None,
        KeyCode::Enter => {
            let Screen::Settings { fields, .. } = &model.screen else {
                cursor.editing = None;
                return Outcome::Nothing;
            };
            let Some(field) = fields
                .iter()
                .find(|field| field.declaration.key == editing.key)
            else {
                cursor.editing = None;
                return Outcome::Nothing;
            };
            match typed_change(field, &editing.buffer, |text| model.read_json(text)) {
                Ok(change) => {
                    cursor.editing = None;
                    return change.map_or(Outcome::Nothing, |value| edit(field, value));
                }
                Err(why) => editing.problem = Some(why),
            }
        }
        _ => change_text(key, editing),
    }
    Outcome::Nothing
}

/// Changes the text being typed, or where its caret stands, as every text field does.
fn change_text(key: KeyEvent, editing: &mut Editing) {
    match key.code {
        KeyCode::Backspace => editing.delete_before(),
        KeyCode::Delete => editing.delete_behind(),
        KeyCode::Left => editing.move_left(),
        KeyCode::Right => editing.move_right(),
        KeyCode::Home => editing.move_to_start(),
        KeyCode::End => editing.move_to_end(),
        KeyCode::Char(character) if types_a_character(&key) => {
            editing.insert(character.encode_utf8(&mut [0; 4]));
        }
        _ => {}
    }
}

/// Whether `key` types its character: Control with Alt is how a Windows console tells of AltGr, which types @ or \ on
/// many keyboards.
pub fn types_a_character(key: &KeyEvent) -> bool {
    !key.modifiers.contains(KeyModifiers::CONTROL) || key.modifiers.contains(KeyModifiers::ALT)
}

const SEVERAL_LINES: &str =
    "What you pasted has several lines, and this takes one. Nothing of it was put in.";
const NO_FIELD: &str = "What you pasted was left out: only a field takes it.";

/// Puts what was pasted into the field being typed, as one line, and says so where it cannot.
pub fn paste(text: &str, model: &mut Model, cursor: &mut Cursor) {
    let line = text.trim_matches(['\r', '\n']);
    if line.trim().is_empty() {
        return;
    }
    let Some(editing) = cursor.editing.as_mut().filter(|_| model.pending.is_none()) else {
        model.notice = Some(NO_FIELD.to_owned());
        return;
    };
    if line.contains(['\r', '\n']) {
        editing.problem = Some(SEVERAL_LINES.to_owned());
        return;
    }
    let is_whole_value = editing.buffer.is_empty();
    let line = if is_whole_value { line.trim() } else { line };
    let text: String = line
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    editing.insert(&text);
}

/// What a key does to the part of a name the choices are narrowed by, none for a key that does something else there.
fn narrowed_by(key: KeyEvent, choosing: &Choosing) -> Option<Message> {
    let mut narrowed = choosing.narrowed.clone();
    match key.code {
        KeyCode::Char(' ') if narrowed.is_empty() => return None,
        KeyCode::Char(character) if types_a_character(&key) => narrowed.push(character),
        KeyCode::Backspace if !narrowed.is_empty() => {
            narrowed.pop();
        }
        KeyCode::Esc if !narrowed.is_empty() => narrowed.clear(),
        _ => return None,
    }
    Some(Message::Narrow(narrowed))
}

fn on_choices(
    key: KeyEvent,
    page: &Shown,
    choosing: &Choosing,
    model: &Model,
    cursor: &mut Cursor,
) -> Outcome {
    if model.pending.is_some() {
        let stops = !types_a_character(&key) && key.code == KeyCode::Char('s');
        return if stops {
            Outcome::Send(Message::Cancel)
        } else {
            on_a_page(key.code, page, model, cursor)
        };
    }
    if let Some(message) = narrowed_by(key, choosing) {
        cursor.selected = 0;
        return Outcome::Send(message);
    }
    let code = match key.code {
        KeyCode::Char(' ') => KeyCode::Enter,
        KeyCode::Char(_) => return Outcome::Nothing,
        code => code,
    };
    on_a_page(code, page, model, cursor)
}

fn on_a_page(key: KeyCode, page: &Shown, model: &Model, cursor: &mut Cursor) -> Outcome {
    let at_home = matches!(model.screen, Screen::Page(Page::Home));
    let refreshes = matches!(
        model.screen,
        Screen::Page(Page::Providers | Page::Provider { .. } | Page::Accounts)
    );
    match key {
        KeyCode::Up | KeyCode::Char('k') => cursor.selected = page.moved(cursor.selected, false),
        KeyCode::Down | KeyCode::Char('j') => cursor.selected = page.moved(cursor.selected, true),
        KeyCode::PageUp | KeyCode::PageDown => {
            let down = key == KeyCode::PageDown;
            for _ in 0..ROWS_OF_A_PAGE {
                cursor.selected = page.moved(cursor.selected, down);
            }
        }
        KeyCode::Home => cursor.selected = page.settled(0),
        KeyCode::End => cursor.selected = page.settled(page.rows.len()),
        KeyCode::Char('q') | KeyCode::Esc if at_home => return Outcome::Quit,
        KeyCode::Esc => return Outcome::Send(Message::Back),
        KeyCode::Char('r') if refreshes => return Outcome::Send(Message::Refresh),
        KeyCode::Char('c') if model.pending.is_some() => return Outcome::Send(Message::Cancel),
        KeyCode::Enter => {
            return page
                .rows
                .get(page.settled(cursor.selected))
                .and_then(|row| row.message.clone())
                .map_or(Outcome::Nothing, Outcome::Send);
        }
        _ => {}
    }
    Outcome::Nothing
}

/// What typing in a form's field gives it, nothing when the text is as it was; or why the text stands for no value.
fn typed_in(field: &Field, editing: &Editing, model: &Model) -> Result<Option<Tree>, String> {
    if editing.buffer == editing_text(field) {
        return Ok(None);
    }
    typed_change(field, &editing.buffer, |text| model.read_json(text))
}

/// Moves on from the field the cursor stands on, handing over what was typed in it; staying there when that stands for
/// no value.
fn leave_field(form: &Form, to: usize, model: &Model, cursor: &mut Cursor) -> Outcome {
    let field = form.fields.get(cursor.selected);
    let mut kept = Outcome::Nothing;
    if let (Some(field), Some(editing)) = (field, cursor.editing.as_mut()) {
        match typed_in(field, editing, model) {
            Ok(Some(value)) => kept = edit(field, value),
            Ok(None) => {}
            Err(why) => {
                editing.problem = Some(why);
                return Outcome::Nothing;
            }
        }
    }
    cursor.editing = None;
    cursor.selected = to.min(form.fields.len());
    kept
}

/// Whether the user gave the form anything that leaving it drops.
fn holds_something(form: &Form, cursor: &Cursor) -> bool {
    let is_typed = cursor
        .editing
        .as_ref()
        .is_some_and(|editing| !editing.buffer.is_empty());
    is_typed || form.fields.iter().any(|field| field.edited)
}

fn on_a_form(key: KeyEvent, form: &Form, model: &Model, cursor: &mut Cursor) -> Outcome {
    let is_command = !types_a_character(&key);
    let was_warned = std::mem::take(&mut cursor.warned);
    match key.code {
        KeyCode::Esc if !was_warned && holds_something(form, cursor) => {
            cursor.warned = true;
            return Outcome::Nothing;
        }
        KeyCode::Esc => return Outcome::Send(Message::Back),
        KeyCode::Char('s') if is_command && model.pending.is_some() => {
            return Outcome::Send(Message::Cancel);
        }
        KeyCode::Char('o') if is_command => {
            return form.address().map_or(Outcome::Nothing, |address| {
                Outcome::Browse(address.to_owned())
            });
        }
        _ if model.pending.is_some() => return Outcome::Nothing,
        KeyCode::Enter if cursor.selected >= form.fields.len() => {
            return Outcome::Send(Message::Submit);
        }
        KeyCode::Enter | KeyCode::Down | KeyCode::Tab => {
            return leave_field(form, cursor.selected + 1, model, cursor);
        }
        KeyCode::Up | KeyCode::BackTab => {
            return leave_field(form, cursor.selected.saturating_sub(1), model, cursor);
        }
        KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right if cursor.editing.is_none() => {
            return form
                .fields
                .get(cursor.selected)
                .map_or(Outcome::Nothing, |field| change(field, cursor));
        }
        _ => {}
    }
    if let Some(field) = form.fields.get(cursor.selected)
        && let Some(editing) = cursor.editing.as_mut()
    {
        let is_hidden = field.declaration.kind == FieldKind::Secret;
        let is_changed = matches!(key.code, KeyCode::Backspace | KeyCode::Char(_));
        if !is_hidden || is_changed {
            change_text(key, editing);
        }
    }
    Outcome::Nothing
}

fn leaves_edits(fields: &[Field], cursor: &mut Cursor) -> bool {
    !std::mem::replace(&mut cursor.warned, true) && fields.iter().any(|field| field.edited)
}

/// What `key` asks of `model` on its screen, moving `cursor` itself where the key only moves it.
pub fn handle(key: KeyEvent, model: &Model, cursor: &mut Cursor) -> Outcome {
    if !types_a_character(&key) && key.code == KeyCode::Char('c') {
        return Outcome::Quit;
    }
    if let Screen::Form(form) = &model.screen {
        return on_a_form(key, form, model, cursor);
    }
    if cursor.editing.is_some() {
        return while_editing(key, model, cursor);
    }
    if let (Some(page), Screen::Choosing(choosing)) = (shown_page(model), &model.screen) {
        return on_choices(key, &page, choosing, model, cursor);
    }
    if let Some(page) = shown_page(model) {
        return on_a_page(key.code, &page, model, cursor);
    }
    if key.code != KeyCode::Esc {
        cursor.warned = false;
    }
    if moved(cursor, model, key.code) {
        return Outcome::Nothing;
    }
    match (&model.screen, key.code) {
        (Screen::Navigation, KeyCode::Char('q') | KeyCode::Esc) => Outcome::Quit,
        (Screen::Navigation, KeyCode::Enter) => navigation_rows(model)
            .get(cursor.selected)
            .map_or(Outcome::Nothing, |entry| {
                Outcome::Send(Message::Open(entry.clone()))
            }),
        (Screen::Settings { fields, .. }, KeyCode::Esc) if leaves_edits(fields, cursor) => {
            Outcome::Nothing
        }
        (_, KeyCode::Esc) => Outcome::Send(Message::Back),
        (Screen::Settings { fields, .. }, KeyCode::Enter) => fields
            .get(cursor.selected)
            .map_or(Outcome::Nothing, |field| change(field, cursor)),
        (Screen::Settings { .. }, KeyCode::Char('s')) => Outcome::Send(Message::Save),
        (Screen::Settings { .. }, KeyCode::Char('x')) => {
            selected_secret(model, cursor).map_or(Outcome::Nothing, |field| edit(field, Tree::Null))
        }
        (Screen::Action { .. }, KeyCode::Char('r')) => Outcome::Send(Message::Run),
        (Screen::Action { .. }, KeyCode::Char('c')) if shows_a_running_action(model) => {
            Outcome::Send(Message::Cancel)
        }
        (Screen::Plugins { rows, .. }, KeyCode::Char('i')) => {
            rows.get(cursor.selected).map_or(Outcome::Nothing, |row| {
                Outcome::Send(Message::Install {
                    plugin: row.id.clone(),
                })
            })
        }
        _ => Outcome::Nothing,
    }
}
