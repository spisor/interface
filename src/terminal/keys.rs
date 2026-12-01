//! What a key asks of the model on each screen, and the line of keys each screen shows.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use weivel_rust::host::Tree;

use super::Cursor;
use crate::model::{Field, Message, Model, Redacted, Screen};
use crate::presentation::{
    Editing, current_value, editing_text, flipped, navigation_rows, shows_a_running_action,
    typed_value,
};
use crate::runtime_client::FieldKind;

/// What the loop does with a key.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Nothing,
    Quit,
    Send(Message),
}

/// The keys the screen takes, as its footer lists them.
pub fn hints(model: &Model, cursor: &Cursor) -> &'static str {
    if cursor.editing.is_some() {
        return "type to change  enter keep  esc cancel";
    }
    match model.screen {
        Screen::Navigation => "up/down move  enter open  q quit",
        Screen::Settings { .. } => "up/down move  enter change  s save  esc back",
        Screen::Action { .. } if shows_a_running_action(model) => "c cancel  esc back",
        Screen::Action { .. } => "r run  esc back",
        Screen::Plugins { .. } => "up/down move  i install  esc back",
    }
}

fn row_count(model: &Model) -> usize {
    match &model.screen {
        Screen::Navigation => navigation_rows(model).len(),
        Screen::Settings { fields, .. } => fields.len(),
        Screen::Action { .. } => 0,
        Screen::Plugins { rows, .. } => rows.len(),
    }
}

fn moved(cursor: &mut Cursor, model: &Model, key: KeyCode) -> bool {
    let last = row_count(model).saturating_sub(1);
    match key {
        KeyCode::Up | KeyCode::Char('k') => cursor.selected = cursor.selected.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => cursor.selected = (cursor.selected + 1).min(last),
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
        KeyCode::Backspace => {
            editing.buffer.pop();
            editing.problem = None;
        }
        KeyCode::Char(character) => {
            editing.buffer.push(character);
            editing.problem = None;
        }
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
            match typed_value(field.declaration.kind, &editing.buffer, |text| {
                model.read_json(text)
            }) {
                Ok(value) => {
                    cursor.editing = None;
                    return edit(field, value);
                }
                Err(why) => editing.problem = Some(why),
            }
        }
        _ => {}
    }
    Outcome::Nothing
}

/// What `key` asks of `model` on its screen, moving `cursor` itself where the key only moves it.
pub fn handle(key: KeyEvent, model: &Model, cursor: &mut Cursor) -> Outcome {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return Outcome::Quit;
    }
    if cursor.editing.is_some() {
        return while_editing(key, model, cursor);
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
        (_, KeyCode::Esc) => Outcome::Send(Message::Back),
        (Screen::Settings { fields, .. }, KeyCode::Enter) => fields
            .get(cursor.selected)
            .map_or(Outcome::Nothing, |field| change(field, cursor)),
        (Screen::Settings { .. }, KeyCode::Char('s')) => Outcome::Send(Message::Save),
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
