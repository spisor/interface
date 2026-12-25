//! A page drawn from what stands on it.

use ratatui::Frame;
use ratatui::text::Span;

use crate::keys::hints;
use crate::paint::{Around, Content, Lines, Painter, framed, value_width};
use crate::sheet::{Cursor, Part, Row, Sheet};
use crate::theme::Role;
use crate::wrap::wrapped;

fn row_lines(painter: &Painter, lines: &mut Lines, row: &Row, cursor: &Cursor, width: usize) {
    let is_selected = row.id.is_some() && row.id == cursor.id;
    let detail = if row.detail.is_empty() {
        Vec::new()
    } else {
        wrapped(&row.detail, value_width(width))
    };
    let values = detail
        .into_iter()
        .map(|line| vec![painter.span(line, row.role)])
        .collect();
    let label: Span<'static> = painter.span(row.label.clone(), Role::Text);
    lines.row_with(painter, is_selected, label, values, width);
}

fn lines_of(painter: &Painter, sheet: &Sheet, cursor: &Cursor, width: usize) -> Lines {
    let mut lines = Lines {
        view: cursor.view,
        ..Lines::default()
    };
    let mut was_text = None;
    for part in &sheet.parts {
        let is_text = matches!(part, Part::Text { .. });
        if was_text != Some(is_text) {
            lines.empty();
        }
        was_text = Some(is_text);
        match part {
            Part::Text { text, role } => {
                lines.told(text, painter.style(*role, Role::Background), width);
            }
            Part::Row(row) => row_lines(painter, &mut lines, row, cursor, width),
        }
    }
    lines
}

/// Draws `sheet` into the whole frame, titled `name` with the page's own title behind it, and tells `cursor` what is
/// seen of it.
pub fn draw(frame: &mut Frame, painter: &Painter, name: &str, sheet: &Sheet, cursor: &mut Cursor) {
    let title = [name, &sheet.title]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let around = Around {
        title: &title,
        beside: &sheet.beside,
        keys: &hints(sheet),
    };
    let seen = framed(frame, painter, &around, |width, _| Content {
        lines: lines_of(painter, sheet, cursor, width),
        beneath: Vec::new(),
    });
    cursor.view.top = seen.top;
    cursor.is_in_sight = seen.is_selected_in_sight;
}
