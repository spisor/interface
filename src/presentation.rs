//! What is shown of the model, decided apart from the drawing: each screen's title and rows, a value as text, what a
//! field holds, and the value a typed text stands for.

use std::fmt;

use terminal_pages::theme::Role;
use weivel_rust::host::Tree;

use crate::components::Component;
use crate::model::{Field, FieldValue, Model, Pending, Redacted, Screen};
use crate::pages::{form_title, shown as shown_page};
use crate::runtime_client::{EntryKind, FieldKind, ListState, NavigationEntry};

/// The one length a typed or saved secret is masked at, so the mask tells nothing of how much was typed.
pub const SECRET_MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";
pub const NOTHING_ENABLED: &str = "No plugin is enabled here yet.";
pub const CANNOT_BE_DRAWN: &str = "Cannot be drawn";
pub const NO_SETTINGS: &str = "This plugin declares no settings.";
/// What stands above the settings few users need.
pub const ADVANCED: &str = "Advanced";
pub const UNSAVED: &str = "unsaved";
pub const DEFAULT_NOTE: &str = "(default)";
pub const PINNED: &str = "pinned";
pub const NOT_RUN_YET: &str = "Not run yet.";
pub const RUNNING: &str = "Running...";
pub const RESULT: &str = "Result";
pub const FAILED: &str = "Failed";
pub const CANCELLED: &str = "Cancelled";
pub const PLUGIN_LABEL: &str = "Plugin";
pub const ACTION_LABEL: &str = "Action";
pub const STATE_LABEL: &str = "State";
pub const NO_PLUGIN_LISTED: &str = "No plugin is listed.";
pub const UNAVAILABLE: &str = "unavailable";

/// A field's text while the user types it, which only a save hands C. Its Debug output never shows the text, since
/// the field may be a secret.
#[derive(Clone, PartialEq, Eq)]
pub struct Editing {
    pub key: String,
    pub buffer: String,
    /// Why the last submit kept the field open, until the text changes.
    pub problem: Option<String>,
    /// How many characters stand behind the caret.
    behind: usize,
}

impl Editing {
    pub fn new(key: String, buffer: String) -> Editing {
        Editing {
            key,
            buffer,
            problem: None,
            behind: 0,
        }
    }

    fn caret(&self) -> usize {
        self.buffer
            .char_indices()
            .rev()
            .take(self.behind)
            .last()
            .map_or(self.buffer.len(), |(place, _)| place)
    }

    /// The text before the caret and the one behind it.
    pub fn around_the_caret(&self) -> (&str, &str) {
        self.buffer.split_at(self.caret())
    }

    pub fn insert(&mut self, text: &str) {
        self.buffer.insert_str(self.caret(), text);
        self.problem = None;
    }

    pub fn delete_before(&mut self) {
        let caret = self.caret();
        if let Some(before) = self.buffer[..caret].chars().next_back() {
            self.buffer.remove(caret - before.len_utf8());
        }
        self.problem = None;
    }

    pub fn delete_behind(&mut self) {
        if self.behind > 0 {
            self.buffer.remove(self.caret());
            self.behind -= 1;
        }
        self.problem = None;
    }

    pub fn move_left(&mut self) {
        self.behind = (self.behind + 1).min(self.buffer.chars().count());
    }

    pub fn move_right(&mut self) {
        self.behind = self.behind.saturating_sub(1);
    }

    pub fn move_to_start(&mut self) {
        self.behind = self.buffer.chars().count();
    }

    pub fn move_to_end(&mut self) {
        self.behind = 0;
    }
}

impl fmt::Debug for Editing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Editing")
            .field("key", &self.key)
            .field("buffer", &Redacted(Tree::Null))
            .field(
                "problem",
                &self.problem.as_ref().map(|_| Redacted(Tree::Null)),
            )
            .finish()
    }
}

fn number_text(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{number:.0}")
    } else {
        number.to_string()
    }
}

/// A field's value as one line of text: JSON for a structured field, whose value a list or record of commas cannot
/// spell, else as [`shown`] has it.
pub fn shown_in(kind: FieldKind, value: &Tree) -> String {
    match kind {
        FieldKind::Structured => value.to_json().unwrap_or_else(|_| shown(value)),
        _ => shown(value),
    }
}

/// A value as one line of text: a list's items and a record's members separated by commas, and a definition, which no
/// settings value holds, by what it is.
pub fn shown(value: &Tree) -> String {
    match value {
        Tree::Null => "null".to_owned(),
        Tree::Boolean(true) => "on".to_owned(),
        Tree::Boolean(false) => "off".to_owned(),
        Tree::Number(number) => number_text(*number),
        Tree::Text(text) => text.clone(),
        Tree::List(items) => items.iter().map(shown).collect::<Vec<_>>().join(", "),
        Tree::Record(members) => members
            .iter()
            .map(|(name, value)| format!("{name}={}", shown(value)))
            .collect::<Vec<_>>()
            .join(", "),
        Tree::Definition(_) => "(definition)".to_owned(),
    }
}

/// The navigation screen's rows: every entry C lists, then the host's own Plugins screen.
pub fn navigation_rows(model: &Model) -> Vec<NavigationEntry> {
    let mut rows = model.navigation.clone();
    rows.push(NavigationEntry::plugins_screen());
    rows
}

/// Whether the navigation holds no entry of C's, only the host's own Plugins screen.
pub fn nothing_enabled(model: &Model) -> bool {
    model.navigation.is_empty()
}

pub fn entry_title(entry: &NavigationEntry) -> String {
    entry.title.clone().unwrap_or_else(|| match entry.kind {
        EntryKind::Host => "Plugins".to_owned(),
        EntryKind::Settings => "Settings".to_owned(),
        _ => entry.id.clone(),
    })
}

pub fn entry_kind_name(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::View => "view",
        EntryKind::Settings => "settings",
        EntryKind::Action => "action",
        EntryKind::Host => "host",
    }
}

pub fn field_kind_name(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Text => "text",
        FieldKind::Secret => "secret",
        FieldKind::Number => "number",
        FieldKind::Toggle => "toggle",
        FieldKind::Choice => "choice",
        FieldKind::MultiChoice => "choices",
        FieldKind::Path => "path",
        FieldKind::List => "list",
        FieldKind::KeyValue => "key=value",
        FieldKind::Structured => "json",
    }
}

pub fn field_label(field: &Field) -> &str {
    field
        .declaration
        .label
        .as_deref()
        .unwrap_or(&field.declaration.key)
}

/// Whether the field at `index` is the first few users need, below others.
pub fn starts_the_advanced(fields: &[Field], index: usize) -> bool {
    index > 0 && fields[index].advanced && !fields[index - 1].advanced
}

/// What a field shows while nobody types in it: its text, the component it is drawn as, and whether the text is
/// the declared default rather than a value set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownValue {
    pub text: String,
    pub component: Component,
    pub default: bool,
}

pub fn field_value(field: &Field) -> ShownValue {
    let value = |text: String| ShownValue {
        text,
        component: Component::Field,
        default: false,
    };
    let empty = |text: &str| ShownValue {
        text: text.to_owned(),
        component: Component::Empty,
        default: false,
    };
    let kind = field.declaration.kind;
    match &field.value {
        FieldValue::Plain(Some(set)) => value(shown_in(kind, set)),
        FieldValue::Plain(None) => match &field.declaration.default {
            Some(default) => ShownValue {
                default: true,
                ..value(shown_in(kind, default))
            },
            None => empty("(not set)"),
        },
        FieldValue::SecretUnread => empty("(hidden)"),
        FieldValue::SecretEdited(Redacted(Tree::Null)) => value("(removed once saved)".to_owned()),
        FieldValue::SecretEdited(Redacted(_)) => value(SECRET_MASK.to_owned()),
        FieldValue::SecretSaved => empty("(saved)"),
        FieldValue::SecretRemoved => empty("(removed)"),
    }
}

/// The value a field holds or defaults to, none for a secret, whose value is never read.
pub fn current_value(field: &Field) -> Option<&Tree> {
    match &field.value {
        FieldValue::Plain(value) => value.as_ref().or(field.declaration.default.as_ref()),
        _ => None,
    }
}

/// The text a field's typing starts from: empty for a secret or a field with no value, else its value.
pub fn editing_text(field: &Field) -> String {
    match (field.declaration.kind, current_value(field)) {
        (FieldKind::Secret, _) | (_, None) => String::new(),
        (kind, Some(value)) => shown_in(kind, value),
    }
}

/// A toggle's value once flipped.
pub fn flipped(field: &Field) -> Tree {
    Tree::Boolean(current_value(field) != Some(&Tree::Boolean(true)))
}

fn split_items(buffer: &str) -> Vec<&str> {
    buffer
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect()
}

/// The value typing `buffer` gives `field`, none where it changes nothing: a secret is never shown, so its blank buffer
/// leaves what is stored as it is, and only `Message::Edit` with null takes a secret out.
pub fn typed_change(
    field: &Field,
    buffer: &str,
    read_json: impl Fn(&str) -> Result<Tree, String>,
) -> Result<Option<Tree>, String> {
    let kind = field.declaration.kind;
    if kind == FieldKind::Secret && buffer.trim().is_empty() {
        return Ok(None);
    }
    typed_value(kind, buffer, read_json).map(Some)
}

/// The value a typed buffer stands for in a field of `kind`, or why it stands for none; a structured field's buffer
/// is JSON, which `read_json` reads.
fn typed_value(
    kind: FieldKind,
    buffer: &str,
    read_json: impl Fn(&str) -> Result<Tree, String>,
) -> Result<Tree, String> {
    match kind {
        FieldKind::Text | FieldKind::Secret | FieldKind::Path | FieldKind::Choice => {
            Ok(Tree::Text(buffer.to_owned()))
        }
        FieldKind::Number => buffer
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map(Tree::Number)
            .ok_or_else(|| format!("{} is not a number", buffer.trim())),
        FieldKind::Toggle => Err("a toggle is changed by Enter, not typed".to_owned()),
        FieldKind::List | FieldKind::MultiChoice => Ok(Tree::List(
            split_items(buffer)
                .into_iter()
                .map(|item| Tree::Text(item.to_owned()))
                .collect(),
        )),
        FieldKind::KeyValue => split_items(buffer)
            .into_iter()
            .map(|pair| {
                pair.split_once('=')
                    .map(|(name, value)| {
                        (name.trim().to_owned(), Tree::Text(value.trim().to_owned()))
                    })
                    .ok_or_else(|| format!("{pair} is not name=value"))
            })
            .collect::<Result<Vec<_>, String>>()
            .map(Tree::Record),
        FieldKind::Structured => {
            read_json(buffer.trim()).map_err(|refused| format!("this is no JSON: {refused}"))
        }
    }
}

/// Whether the screen shows the action running, so it offers the action's cancel rather than its run.
pub fn shows_a_running_action(model: &Model) -> bool {
    match &model.screen {
        Screen::Action { plugin, action, .. } => action_running(model, plugin, action),
        _ => false,
    }
}

/// Whether the action shown is the one running, never an install or another action.
pub fn action_running(model: &Model, plugin: &str, action: &str) -> bool {
    matches!(
        &model.pending,
        Some(Pending::Action { plugin: running_plugin, action: running_action })
            if running_plugin == plugin && running_action == action
    )
}

pub fn state_name(state: ListState) -> (&'static str, Role) {
    match state {
        ListState::Installed => ("installed", Role::SuccessText),
        ListState::Detected => ("detected", Role::AccentText),
        ListState::Available => ("available", Role::TextMuted),
    }
}

pub fn title_of(model: &Model) -> String {
    match &model.screen {
        Screen::Navigation => model.session().host.clone(),
        Screen::Settings { title, .. } | Screen::Plugins { title, .. } => title.clone(),
        Screen::Action { title, action, .. } => title.clone().unwrap_or_else(|| action.clone()),
        Screen::Page(_) | Screen::Confirm(_) | Screen::Choosing(_) => {
            shown_page(model).map_or_else(String::new, |page| page.title())
        }
        Screen::Form(form) => form_title(model, form),
    }
}

#[cfg(test)]
mod tests {
    use super::{Editing, typed_value};
    use crate::runtime_client::FieldKind;
    use weivel_rust::host::Tree;

    fn no_json(_text: &str) -> Result<Tree, String> {
        Err("no JSON is read here".to_owned())
    }

    #[test]
    fn a_text_is_changed_where_the_caret_stands() {
        let mut editing = Editing::new("address".to_owned(), "htps://\u{e4}.test".to_owned());
        editing.move_to_start();
        editing.delete_before();
        editing.move_right();
        editing.move_right();
        editing.insert("t");
        assert_eq!(editing.around_the_caret(), ("htt", "ps://\u{e4}.test"));
        editing.move_to_end();
        for _ in 0..5 {
            editing.move_left();
        }
        editing.delete_before();
        assert_eq!(editing.buffer, "https://.test");
        editing.delete_behind();
        editing.move_to_end();
        editing.delete_behind();
        assert_eq!(editing.buffer, "https://test");
    }

    #[test]
    fn a_typed_buffer_becomes_the_value_its_field_type_takes() {
        assert_eq!(
            typed_value(FieldKind::Number, " 42 ", no_json),
            Ok(Tree::Number(42.0))
        );
        assert_eq!(
            typed_value(FieldKind::Number, "forty", no_json),
            Err("forty is not a number".to_owned())
        );
        assert_eq!(
            typed_value(FieldKind::List, "a, b,,c", no_json),
            Ok(Tree::List(vec![
                Tree::Text("a".to_owned()),
                Tree::Text("b".to_owned()),
                Tree::Text("c".to_owned())
            ]))
        );
        assert_eq!(
            typed_value(FieldKind::KeyValue, "a=1, b = 2", no_json),
            Ok(Tree::Record(vec![
                ("a".to_owned(), Tree::Text("1".to_owned())),
                ("b".to_owned(), Tree::Text("2".to_owned()))
            ]))
        );
        assert_eq!(
            typed_value(FieldKind::KeyValue, "a=1, b", no_json),
            Err("b is not name=value".to_owned())
        );
        assert_eq!(
            typed_value(FieldKind::Secret, "s", no_json),
            Ok(Tree::Text("s".to_owned()))
        );
        assert_eq!(
            typed_value(FieldKind::Structured, " {\"a\": [1]} ", |text| {
                assert_eq!(text, "{\"a\": [1]}");
                Ok(Tree::Null)
            }),
            Ok(Tree::Null)
        );
        assert_eq!(
            typed_value(FieldKind::Structured, "{", no_json),
            Err("this is no JSON: no JSON is read here".to_owned())
        );
    }
}
