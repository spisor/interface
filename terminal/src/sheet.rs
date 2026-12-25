//! What stands on a page, as its program said it.

use crate::paint::View;
use crate::theme::Role;

/// One line to choose or, without an `id`, one that only tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The program's own word for it, given back when it is chosen; the cursor stays on it when the page changes.
    pub id: Option<String>,
    pub label: String,
    /// What stands beside the label.
    pub detail: String,
    /// The role `detail` is drawn in.
    pub role: Role,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// A text broken between words, its own line breaks kept.
    Text {
        text: String,
        role: Role,
    },
    Row(Row),
}

/// A key the page takes, by its name, and what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub name: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sheet {
    pub title: String,
    pub beside: String,
    pub parts: Vec<Part>,
    pub keys: Vec<Key>,
}

/// Where the cursor stands: the row's place among those that can be chosen, its id, and what is seen of the page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cursor {
    pub place: usize,
    pub id: Option<String>,
    pub view: View,
    pub is_in_sight: bool,
}

impl Sheet {
    /// The ids of the rows that can be chosen, first to last.
    pub fn choices(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().filter_map(|part| match part {
            Part::Row(row) => row.id.as_deref(),
            Part::Text { .. } => None,
        })
    }
}

impl Cursor {
    /// Stands on `place` of the sheet, or on the last choice before it.
    pub fn stand(&mut self, sheet: &Sheet, place: usize) {
        self.place = place.min(sheet.choices().count().saturating_sub(1));
        self.id = sheet.choices().nth(self.place).map(str::to_owned);
    }

    /// Stands on `place` with its row in sight.
    pub fn move_to(&mut self, sheet: &Sheet, place: usize) {
        self.stand(sheet, place);
        self.view.is_scrolled = false;
    }

    /// Shows the page from the line `top` on, wherever the cursor stands; drawing keeps it within the page.
    pub fn scroll_to(&mut self, top: usize) {
        self.view = View {
            top,
            is_scrolled: true,
        };
    }

    /// Follows its row to where the sheet has it now, and stays at its place when the row is gone.
    pub fn follow(&mut self, sheet: &Sheet) {
        let now = self
            .id
            .as_deref()
            .and_then(|id| sheet.choices().position(|choice| choice == id));
        self.stand(sheet, now.unwrap_or(self.place));
    }
}

/// `text` as one line that a terminal cannot take for a command.
pub fn one_line(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}

/// `text` with its line breaks, and nothing else a terminal could take for a command.
pub fn many_lines(text: &str) -> String {
    text.lines().map(one_line).collect::<Vec<_>>().join("\n")
}
