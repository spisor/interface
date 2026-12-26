//! What stands on a page, as its program said it.

use crate::theme::Role;

/// A text in a role, one of those beside a row's label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub role: Role,
}

/// One line to choose or, without an `id`, one that only tells.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Row {
    /// The program's own word for it, given back when it is chosen; the cursor stays on it when the page changes.
    pub id: Option<String>,
    pub label: String,
    pub cells: Vec<Cell>,
    /// What is told beneath the page while the cursor is on the row.
    pub about: String,
    /// The keys that count while the cursor is on the row, before those of the page.
    pub keys: Vec<Key>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Start,
    End,
}

/// Which end of a text goes where it does not fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cut {
    #[default]
    End,
    Start,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Column {
    pub label: String,
    pub align: Align,
    pub cut: Cut,
    /// The column with the highest goes first where the window is narrow; one with 0 never goes.
    pub rank: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bar {
    pub label: String,
    /// How much of it is full, of a thousand; none while that is not known.
    pub thousandths: Option<u32>,
    pub role: Role,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Secret,
    Number,
    Switch,
    Choice,
}

impl Kind {
    /// Whether the user types its value.
    pub fn is_typed(self) -> bool {
        matches!(self, Kind::Text | Kind::Secret | Kind::Number)
    }
}

/// What a switch hands over.
pub const ON: &str = "on";
pub const OFF: &str = "off";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub id: String,
    pub label: String,
    pub kind: Kind,
    /// What the program keeps, empty for a secret.
    pub value: String,
    /// Whether the program keeps a secret here.
    pub is_held: bool,
    pub choices: Vec<Choice>,
    pub help: String,
    pub problem: String,
}

/// Lines of the page the program draws itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Area {
    pub id: String,
    pub lines: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// A text broken between words, its own line breaks kept.
    Text {
        text: String,
        role: Role,
    },
    /// The name of the group that follows, or only a gap when it is empty. It ends the columns before it.
    Heading(String),
    /// The columns the rows behind them stand in, the first of them the rows' label.
    Columns(Vec<Column>),
    Row(Row),
    Bar(Bar),
    Field(Field),
    Area(Area),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: String,
    pub label: String,
    pub is_shown: bool,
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
    pub tabs: Vec<Tab>,
    /// What the user can search for among the rows, none where they cannot.
    pub search: Option<String>,
    pub status: Option<Cell>,
    pub keys: Vec<Key>,
    /// Where the program wants the cursor.
    pub stand: Option<String>,
}

impl Sheet {
    /// The ids of what the cursor can stand on, first to last.
    pub fn choices(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().filter_map(|part| match part {
            Part::Row(row) => row.id.as_deref(),
            Part::Field(field) => Some(field.id.as_str()),
            _ => None,
        })
    }

    pub fn fields(&self) -> impl Iterator<Item = &Field> {
        self.parts.iter().filter_map(|part| match part {
            Part::Field(field) => Some(field),
            _ => None,
        })
    }

    pub fn row(&self, id: &str) -> Option<&Row> {
        self.parts.iter().find_map(|part| match part {
            Part::Row(row) if row.id.as_deref() == Some(id) => Some(row),
            _ => None,
        })
    }

    pub fn areas(&self) -> impl Iterator<Item = &Area> {
        self.parts.iter().filter_map(|part| match part {
            Part::Area(area) => Some(area),
            _ => None,
        })
    }

    /// Whether something of the page has the id already.
    pub fn has(&self, id: &str) -> bool {
        self.choices().any(|choice| choice == id)
            || self.areas().any(|area| area.id == id)
            || self.tabs.iter().any(|tab| tab.id == id)
    }

    /// The page with only those rows that hold `searched` somewhere, also in what is told of them beneath the page.
    pub fn narrowed(&self, searched: &str) -> Sheet {
        let searched = searched.to_lowercase();
        let holds = |text: &str| text.to_lowercase().contains(&searched);
        let mut narrowed = self.clone();
        narrowed.parts.retain(|part| match part {
            Part::Row(row) => {
                holds(&row.label)
                    || holds(&row.about)
                    || row.cells.iter().any(|cell| holds(&cell.text))
            }
            _ => true,
        });
        narrowed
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
