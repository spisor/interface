//! Rows in columns: how wide each is, which go where the window is narrow, and each text in its place.

use crate::sheet::{Align, Column, Cut, Row};
use crate::theme::Role;
use crate::wrap::{cut, cut_start, width_of};

const GAP: usize = 2;
/// What a wide column is narrowed to before one goes.
const STILL_READ: usize = 16;
/// What a column keeps when none may go any more.
const NARROWEST: usize = 4;
/// The columns the marker before a row takes, and one at the end.
const AROUND: usize = 3;

pub struct Table<'a> {
    /// The columns shown, each with its place among all and its width.
    columns: Vec<(usize, &'a Column, usize)>,
}

fn cell(row: &Row, place: usize) -> (&str, Role) {
    if place == 0 {
        return (&row.label, Role::Text);
    }
    row.cells
        .get(place - 1)
        .map_or(("", Role::Text), |cell| (&cell.text, cell.role))
}

fn placed(text: &str, column: &Column, width: usize) -> String {
    let text = match column.cut {
        Cut::End => cut(text, width),
        Cut::Start => cut_start(text, width),
    };
    let gap = " ".repeat(width.saturating_sub(width_of(&text)));
    match column.align {
        Align::Start => text + &gap,
        Align::End => gap + &text,
    }
}

impl<'a> Table<'a> {
    pub fn new<'r>(
        columns: &'a [Column],
        rows: impl Iterator<Item = &'r Row>,
        width: usize,
    ) -> Table<'a> {
        let mut widths: Vec<usize> = columns.iter().map(|one| width_of(&one.label)).collect();
        for row in rows {
            for (place, width) in widths.iter_mut().enumerate() {
                *width = (*width).max(width_of(cell(row, place).0));
            }
        }
        let mut table = Table {
            columns: columns
                .iter()
                .enumerate()
                .map(|(place, column)| (place, column, widths[place]))
                .collect(),
        };
        table.fit(width.saturating_sub(AROUND));
        table
    }

    /// What the columns need when each is at most `most` wide.
    fn needed(&self, most: usize) -> usize {
        let widths = self.columns.iter().map(|(_, _, width)| *width.min(&most));
        widths.sum::<usize>() + GAP * self.columns.len().saturating_sub(1)
    }

    /// Lets the columns go that may, highest rank first, while narrowing the wide ones is not enough, and then narrows
    /// the widest until all have room.
    fn fit(&mut self, room: usize) {
        while self.needed(STILL_READ) > room {
            let may_go = (1..self.columns.len()).filter(|at| self.columns[*at].1.rank > 0);
            let Some(goes) = may_go.max_by_key(|at| self.columns[*at].1.rank) else {
                break;
            };
            self.columns.remove(goes);
        }
        while self.needed(usize::MAX) > room {
            let widest = self.columns.iter_mut().max_by_key(|(_, _, width)| *width);
            match widest {
                Some((_, _, width)) if *width > NARROWEST => *width -= 1,
                _ => return,
            }
        }
    }

    fn line(&self, text_of: impl Fn(usize, &'a Column) -> (String, Role)) -> Vec<(String, Role)> {
        let mut line = Vec::new();
        for (at, (place, column, width)) in self.columns.iter().enumerate() {
            let (text, role) = text_of(*place, column);
            let gap = if at == 0 { "" } else { "  " };
            line.push((format!("{gap}{}", placed(&text, column, *width)), role));
        }
        line
    }

    pub fn row(&self, row: &Row) -> Vec<(String, Role)> {
        self.line(|place, _| {
            let (text, role) = cell(row, place);
            (text.to_owned(), role)
        })
    }

    pub fn head(&self) -> String {
        self.line(|_, column| (column.label.clone(), Role::TextMuted))
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    }
}
