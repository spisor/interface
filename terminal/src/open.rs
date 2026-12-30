//! A page that is open: what its program said of it, and what only the user's side knows, as where the cursor stands
//! and what is being typed.

use crate::canvas::Canvas;
use crate::paint::View;
use crate::sheet::{Choice, Field, Key, Kind, OFF, ON, Row, Sheet};
use crate::typing::{Editing, wipe};

/// Where the cursor stands: its place among what can be chosen, the id there, and what is seen of the page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cursor {
    pub place: usize,
    pub id: Option<String>,
    pub view: View,
    pub is_in_sight: bool,
}

impl Cursor {
    /// Stands on `place` of the sheet, or on the last choice before it.
    fn stand(&mut self, sheet: &Sheet, place: usize) {
        self.place = place.min(sheet.choices().count().saturating_sub(1));
        self.id = sheet.choices().nth(self.place).map(str::to_owned);
    }

    fn move_to(&mut self, sheet: &Sheet, place: usize) {
        self.stand(sheet, place);
        self.view.is_scrolled = false;
    }

    /// Follows its row to where the sheet has it now, and stays at its place when the row is gone.
    fn follow(&mut self, sheet: &Sheet) {
        let now = self
            .id
            .as_deref()
            .and_then(|id| sheet.choices().position(|choice| choice == id));
        self.stand(sheet, now.unwrap_or(self.place));
    }

    /// Shows the page from the line `top` on, wherever the cursor stands; drawing keeps it within the page.
    pub fn scroll_to(&mut self, top: usize) {
        self.view = View {
            top,
            is_scrolled: true,
        };
    }
}

/// A field's value while the cursor is on it, and what it was before the user changed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    kind: Kind,
    pub editing: Editing,
    before: String,
}

impl Draft {
    fn of(field: &Field) -> Draft {
        let value = match field.kind {
            Kind::Secret => String::new(),
            Kind::Switch if field.value == ON => ON.to_owned(),
            Kind::Switch => OFF.to_owned(),
            _ => field.value.clone(),
        };
        Draft {
            kind: field.kind,
            before: value.clone(),
            editing: Editing::new(field.id.clone(), value),
        }
    }

    pub fn is_changed(&self) -> bool {
        self.editing.buffer != self.before
    }

    fn set(&mut self, value: &str) {
        self.editing = Editing::new(self.editing.key.clone(), value.to_owned());
    }
}

/// What the user gave a field, wiped when it goes.
pub struct Filled {
    pub field: String,
    pub value: String,
}

impl Drop for Filled {
    fn drop(&mut self) {
        wipe(&mut self.value);
    }
}

/// What the rows are searched for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Search {
    pub text: String,
    /// Whether what is typed goes into it.
    pub is_typed: bool,
}

/// The value typed stands for none, which its field says, and the cursor stays there.
#[derive(Debug, PartialEq, Eq)]
pub struct Stays;

const NOT_A_NUMBER: &str = "This is not a number.";
const SEVERAL_LINES: &str = "What you pasted has several lines, and this takes one.";

#[derive(Debug, Default)]
pub struct Open {
    /// The program's own word for the page.
    pub name: String,
    told: Sheet,
    /// What of it is shown: all, or what the search leaves.
    pub sheet: Sheet,
    pub cursor: Cursor,
    pub draft: Option<Draft>,
    pub search: Option<Search>,
    /// What is seen of the list of all keys while it stands in place of the page.
    pub all_keys: Option<View>,
    /// Whether the program says where the cursor stands: once the page was opened or come back to by the program, and
    /// after something was handed over, until the user presses a key.
    may_stand: bool,
    /// Whether the cursor goes to a field with a problem, which it does after a choice, until then too.
    was_chosen: bool,
    pub was_drawn: bool,
    /// What the program drew into its areas, by their ids, and how wide they were then.
    pub canvases: Vec<(String, Canvas)>,
    pub drawn_for: Option<usize>,
}

impl Open {
    /// A page nobody was asked about yet. It is shown from its beginning, wherever its first row stands.
    pub fn new(name: String) -> Open {
        let mut open = Open {
            name,
            may_stand: true,
            ..Open::default()
        };
        open.cursor.scroll_to(0);
        open
    }

    /// Takes what the program says of the page now. What is being typed stays.
    pub fn tell(&mut self, told: Sheet) {
        self.told = told;
        self.drawn_for = None;
        self.narrow();
        let was_chosen = self.was_chosen;
        let wanted = self.told.stand.clone().filter(|_| self.may_stand);
        let with_a_problem = || {
            let mut fields = self.told.fields();
            let wrong = fields.find(|field| was_chosen && !field.problem.is_empty());
            wrong.map(|field| field.id.clone())
        };
        if let Some(id) = wanted.or_else(with_a_problem) {
            self.stand_on(&id);
        }
        self.settle();
    }

    fn narrow(&mut self) {
        let searched = self.search.as_ref().map_or("", |search| &search.text);
        self.sheet = if searched.is_empty() {
            self.told.clone()
        } else {
            self.told.narrowed(searched)
        };
        self.cursor.follow(&self.sheet);
    }

    fn stand_on(&mut self, id: &str) {
        let place = self.sheet.choices().position(|choice| choice == id);
        if let Some(place) = place {
            self.cursor.move_to(&self.sheet, place);
        }
    }

    /// Something was handed to the program, which may move the cursor now.
    pub fn was_told(&mut self, is_chosen: bool) {
        self.may_stand = true;
        self.was_chosen |= is_chosen;
    }

    /// The cursor is the user's again.
    pub fn is_the_users(&mut self) {
        self.may_stand = false;
        self.was_chosen = false;
    }

    /// The field the cursor is on.
    pub fn field(&self) -> Option<&Field> {
        let id = self.cursor.id.as_deref()?;
        self.sheet.fields().find(|field| field.id == id)
    }

    pub fn row(&self) -> Option<&Row> {
        self.sheet.row(self.cursor.id.as_deref()?)
    }

    /// The keys of the row the cursor is on.
    pub fn keys_of_the_row(&self) -> &[Key] {
        self.row().map_or(&[], |row| &row.keys)
    }

    /// The keys of the page the row the cursor is on does not name itself.
    pub fn keys_of_the_page(&self) -> impl Iterator<Item = &Key> {
        let of_the_row = self.keys_of_the_row();
        let is_free = |key: &&Key| of_the_row.iter().all(|own| own.name != key.name);
        self.sheet.keys.iter().filter(is_free)
    }

    /// The keys the program named that count now, those of the row first.
    pub fn keys(&self) -> impl Iterator<Item = &Key> {
        self.keys_of_the_row().iter().chain(self.keys_of_the_page())
    }

    /// Begins the draft of the field the cursor is on, and keeps one the user changed.
    fn settle(&mut self) {
        let Some(field) = self.field().cloned() else {
            self.draft = None;
            return;
        };
        let is_kept = self.draft.as_ref().is_some_and(|draft| {
            draft.editing.key == field.id && draft.kind == field.kind && draft.is_changed()
        });
        if !is_kept {
            self.draft = Some(Draft::of(&field));
        }
    }

    pub fn has_changes(&self) -> bool {
        self.draft.as_ref().is_some_and(Draft::is_changed)
    }

    pub fn drop_changes(&mut self) {
        self.draft = None;
        self.settle();
    }

    /// Changes a switch, or a choice to the next one or the one before.
    pub fn turn(&mut self, is_next: bool) {
        let Some(field) = self.field().cloned() else {
            return;
        };
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        if field.kind == Kind::Switch {
            let value = if draft.editing.buffer == ON { OFF } else { ON };
            draft.set(value);
        } else if !field.choices.is_empty() {
            let count = field.choices.len();
            let is_now = |choice: &Choice| choice.value == draft.editing.buffer;
            let place = match field.choices.iter().position(is_now) {
                None => 0,
                Some(place) if is_next => (place + 1) % count,
                Some(place) => (place + count - 1) % count,
            };
            draft.set(&field.choices[place].value);
        }
    }

    /// What the user gave the field the cursor is on, none when it is as it was.
    pub fn hand_over(&mut self) -> Result<Option<Filled>, Stays> {
        let is_number = self.field().is_some_and(|field| field.kind == Kind::Number);
        let Some(draft) = self.draft.as_mut().filter(|draft| draft.is_changed()) else {
            return Ok(None);
        };
        let mut value = draft.editing.buffer.clone();
        if is_number {
            value = value.trim().to_owned();
            if !value.is_empty() && !value.parse::<f64>().is_ok_and(f64::is_finite) {
                draft.editing.problem = Some(NOT_A_NUMBER.to_owned());
                return Err(Stays);
            }
        }
        let field = draft.editing.key.clone();
        self.draft = None;
        self.settle();
        Ok(Some(Filled { field, value }))
    }

    /// Moves to `place`, once the field left was handed over.
    pub fn move_to(&mut self, place: usize) {
        self.cursor.move_to(&self.sheet, place);
        self.settle();
    }

    pub fn search_for(&mut self, change: impl FnOnce(&mut Search)) {
        change(self.search.get_or_insert_default());
        self.narrow();
        self.cursor.view.is_scrolled = false;
        self.settle();
    }

    pub fn stop_searching(&mut self) {
        self.search = None;
        self.narrow();
        self.settle();
    }

    /// Puts what was pasted where the user types, as one line; nothing where nobody types.
    pub fn paste(&mut self, text: &str) {
        if self.all_keys.is_some() {
            return;
        }
        let line = text.trim_matches(['\r', '\n']);
        let has_several = line.contains(['\r', '\n']);
        let mut typed = String::with_capacity(line.len());
        typed.extend(line.chars().filter(|one| !one.is_control()));
        if self.search.as_ref().is_some_and(|search| search.is_typed) {
            if !has_several {
                self.search_for(|search| search.text.push_str(&typed));
            }
            return;
        }
        let is_typed = self.field().is_some_and(|field| field.kind.is_typed());
        if let Some(draft) = self.draft.as_mut().filter(|_| is_typed) {
            self.cursor.view.is_scrolled = false;
            if has_several {
                draft.editing.problem = Some(SEVERAL_LINES.to_owned());
            } else if draft.editing.buffer.is_empty() {
                draft.editing.insert(typed.trim());
            } else {
                draft.editing.insert(&typed);
            }
        }
        wipe(&mut typed);
    }
}
