//! An area of a page that its program fills by hand, cell by cell, in the theme's colours by name.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::Span;

use crate::paint::Painter;
use crate::theme::Role;
use crate::wrap::width_of;

/// A text from a cell on. What lies outside the area is not drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Put {
    pub column: usize,
    pub line: usize,
    pub text: String,
    pub role: Role,
    pub background: Role,
    pub is_bold: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Canvas {
    columns: usize,
    lines: usize,
    puts: Vec<Put>,
}

impl Canvas {
    pub fn new(columns: usize, lines: usize) -> Canvas {
        Canvas {
            columns,
            lines,
            puts: Vec::new(),
        }
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn lines(&self) -> usize {
        self.lines
    }

    /// Draws over what was put there before.
    pub fn put(&mut self, put: Put) {
        if put.column < self.columns && put.line < self.lines {
            self.puts.push(put);
        }
    }

    /// Each line as it is drawn.
    pub fn drawn(&self, painter: &Painter) -> Vec<Vec<Span<'static>>> {
        let short = |length: usize| u16::try_from(length).unwrap_or(u16::MAX);
        let area = Rect::new(0, 0, short(self.columns), short(self.lines));
        if area.is_empty() {
            return Vec::new();
        }
        let mut buffer = Buffer::empty(area);
        buffer.set_style(area, painter.style(Role::Text, Role::Background));
        for put in &self.puts {
            let mut style = painter.style(put.role, put.background);
            if put.is_bold {
                style = style.add_modifier(Modifier::BOLD);
            }
            let (column, line) = (short(put.column), short(put.line));
            if let Some(before) = column
                .checked_sub(1)
                .map(|before| &mut buffer[(before, line)])
                && width_of(before.symbol()) > 1
            {
                before.set_symbol(" ");
            }
            buffer.set_stringn(column, line, &put.text, self.columns - put.column, style);
        }
        buffer
            .content
            .chunks(usize::from(area.width))
            .map(|cells| {
                let mut spans = Vec::with_capacity(cells.len());
                let mut at = 0;
                while let Some(cell) = cells.get(at) {
                    spans.push(Span::styled(cell.symbol().to_owned(), cell.style()));
                    // A wide character stands in the cells behind it too.
                    at += width_of(cell.symbol()).max(1);
                }
                spans
            })
            .collect()
    }
}
