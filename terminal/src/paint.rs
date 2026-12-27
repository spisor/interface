//! What every page is drawn with: styles from roles, rows with what stands beside them, and the frame around it all.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use crate::theme::{ColourDepth, Role, Theme};
use crate::wrap::{column, cut, width_of, wrapped};

const SELECTED_MARKER: &str = "\u{203a} ";
pub const UNSELECTED_MARKER: &str = "  ";
const INDENT: &str = "    ";
/// The columns below which a row's second part stands under its first instead of beside it.
const NARROW: usize = 56;
const LABEL_COLUMN: usize = 28;
/// The columns a frame and the gaps within it take of a window.
pub const AROUND_THE_LINES: usize = 6;
/// The columns between a page's title and what stands beside it, below which only the title is shown.
const TITLE_GAP: usize = 2;

/// Styles from roles at the terminal's depth, setting no colour at all where the terminal shows none.
pub struct Painter {
    pub theme: Theme,
    pub depth: ColourDepth,
}

impl Painter {
    pub fn style(&self, foreground: Role, background: Role) -> Style {
        let mut style = self.background(background);
        if let Some(colour) = self.theme.terminal_colour(foreground, self.depth) {
            style = style.fg(colour);
        }
        style
    }

    pub fn background(&self, background: Role) -> Style {
        self.theme
            .terminal_colour(background, self.depth)
            .map_or_else(Style::new, |colour| Style::new().bg(colour))
    }

    pub fn span(&self, text: impl Into<String>, role: Role) -> Span<'static> {
        Span::styled(text.into(), self.style(role, Role::Background))
    }

    pub fn muted(&self, text: impl Into<String>, background: Role) -> Span<'static> {
        Span::styled(text.into(), self.style(Role::TextMuted, background))
    }

    fn paints_selection(&self) -> bool {
        self.theme.paints_selection(self.depth)
    }

    /// A row of a list, table or form, bold when the cursor is on it and reversed where the selection is not
    /// painted, so the row still reads; [`framed`] lays the selection's background under the whole row where it is.
    pub fn row(&self, selected: bool, spans: Vec<Span<'static>>) -> Line<'static> {
        let marker = if selected {
            SELECTED_MARKER
        } else {
            UNSELECTED_MARKER
        };
        let mut parts = vec![Span::raw(marker)];
        parts.extend(spans);
        if !selected {
            return Line::from(parts);
        }
        let mut selection = Style::new().add_modifier(Modifier::BOLD);
        if !self.paints_selection() {
            selection = selection.add_modifier(Modifier::REVERSED);
        }
        for part in &mut parts {
            part.style = part.style.patch(selection);
        }
        Line::from(parts)
    }
}

/// Which part of the lines is in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct View {
    pub top: usize,
    /// The user moved the lines themselves, so the row the cursor is on may be out of sight.
    pub is_scrolled: bool,
}

impl View {
    /// The first line shown of `count` in `height`, with the selected ones from `line` to `last` in sight unless the user
    /// scrolled, the first of them where not all have room.
    fn first(self, selected: Option<(usize, usize)>, count: usize, height: usize) -> usize {
        let top = match selected {
            Some((line, last)) if !self.is_scrolled => self
                .top
                .clamp((last + 1).saturating_sub(height.max(1)).min(line), line),
            _ => self.top,
        };
        top.min(count.saturating_sub(height))
    }
}

/// What came to be seen of the lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Seen {
    pub top: usize,
    pub is_selected_in_sight: bool,
    /// Not all lines have room.
    pub is_longer: bool,
}

/// Lines with the first one of the row the cursor is on, none where there is no row to choose.
#[derive(Default)]
pub struct Lines {
    pub lines: Vec<Line<'static>>,
    pub selected: Option<usize>,
    /// The last line of that row, where all of it is kept in sight; else its first alone is.
    pub selected_to: Option<usize>,
    pub view: View,
}

impl Lines {
    pub fn empty(&mut self) {
        self.lines.push(Line::default());
    }

    pub fn told(&mut self, text: &str, style: Style, width: usize) {
        for line in wrapped(text, width.saturating_sub(4)) {
            self.lines.push(Line::from(vec![
                Span::raw(UNSELECTED_MARKER),
                Span::styled(line, style),
            ]));
        }
    }

    fn beneath(&mut self, spans: Vec<Span<'static>>) {
        let mut line = vec![Span::raw(INDENT)];
        line.extend(spans);
        self.lines.push(Line::from(line));
    }

    pub fn row(&mut self, painter: &Painter, selected: bool, spans: Vec<Span<'static>>) {
        if selected {
            self.selected = Some(self.lines.len());
        }
        self.lines.push(painter.row(selected, spans));
    }

    /// A row's label and what stands beside it, or beneath it in a narrow window: every line of `values` shown whole.
    pub fn row_with(
        &mut self,
        painter: &Painter,
        selected: bool,
        label: Span<'static>,
        values: Vec<Vec<Span<'static>>>,
        width: usize,
    ) {
        if width < NARROW {
            let label = Span::styled(cut(&label.content, width.saturating_sub(3)), label.style);
            self.row(painter, selected, vec![label]);
            for value in values {
                self.beneath(value);
            }
            return;
        }
        let is_long = width_of(&label.content) >= LABEL_COLUMN;
        let mut values = values.into_iter();
        let label = if is_long {
            Span::styled(cut(&label.content, width - 3), label.style)
        } else {
            Span::styled(column(&label.content, LABEL_COLUMN), label.style)
        };
        let mut first = vec![label];
        if !is_long {
            first.extend(values.next().unwrap_or_default());
        }
        self.row(painter, selected, first);
        for value in values {
            let mut line = vec![Span::raw(" ".repeat(LABEL_COLUMN + 2))];
            line.extend(value);
            self.lines.push(Line::from(line));
        }
    }
}

/// The columns a row's second part has in a window of `width`.
pub fn value_width(width: usize) -> usize {
    if width < NARROW {
        width.saturating_sub(INDENT.len() + 1)
    } else {
        width - LABEL_COLUMN - 3
    }
}

/// What stands in the frame: the lines, and those kept in sight beneath them.
pub struct Content {
    pub lines: Lines,
    pub beneath: Vec<Line<'static>>,
}

/// The words around a page: its title, what stands beside it, and the keys that count with what is seen of it.
pub struct Around<'a> {
    pub title: &'a str,
    pub beside: &'a str,
    pub keys: &'a dyn Fn(Seen) -> String,
}

fn frame_of(painter: &Painter, around: &Around, width: usize) -> Block<'static> {
    let bold = painter
        .style(Role::AccentText, Role::Background)
        .add_modifier(Modifier::BOLD);
    let title = format!(" {} ", cut(around.title, width.saturating_sub(4)));
    let block = Block::bordered().border_style(painter.style(Role::Border, Role::Background));
    let room = width.saturating_sub(width_of(&title) + TITLE_GAP + 4);
    let block = block.title(Line::from(Span::styled(title, bold)));
    if around.beside.is_empty() || width_of(around.beside) > room {
        return block;
    }
    let beside = painter.muted(format!(" {} ", around.beside), Role::Background);
    block.title(Line::from(beside).right_aligned())
}

/// Draws a page into the whole frame. `content` is asked with the columns it has and how many lines may stand beneath.
pub fn framed(
    frame: &mut Frame,
    painter: &Painter,
    around: &Around,
    content: impl FnOnce(usize, usize) -> Content,
) -> Seen {
    let area = frame.area();
    frame.render_widget(
        Block::new().style(painter.style(Role::Text, Role::Background)),
        area,
    );
    if area.height < 3 {
        return Seen::default();
    }
    let outer = Rect {
        height: area.height - 1,
        ..area
    };
    let footer = Rect {
        y: area.y + area.height - 1,
        height: 1,
        ..area
    };
    let block = frame_of(painter, around, usize::from(area.width));
    let inner = block.inner(outer);
    frame.render_widget(block, outer);
    let Content { lines, beneath } = content(
        usize::from(inner.width),
        usize::from(inner.height / 2).max(1),
    );
    let beneath_height = u16::try_from(beneath.len())
        .unwrap_or(u16::MAX)
        .min(inner.height);
    let rows = Rect {
        height: inner.height - beneath_height,
        ..inner
    };
    let seen = draw_lines(frame, painter, lines, rows);
    if beneath_height > 0 {
        let area = Rect {
            y: rows.y + rows.height,
            height: beneath_height,
            ..inner
        };
        frame.render_widget(Paragraph::new(beneath), area);
    }
    let keys = cut(
        &(around.keys)(seen),
        usize::from(area.width).saturating_sub(1),
    );
    let keys = painter.muted(format!(" {keys}"), Role::Background);
    frame.render_widget(Paragraph::new(Line::from(keys)), footer);
    seen
}

fn draw_lines(frame: &mut Frame, painter: &Painter, content: Lines, area: Rect) -> Seen {
    let height = usize::from(area.height);
    let selected = content
        .selected
        .map(|line| (line, content.selected_to.unwrap_or(line)));
    let is_longer = content.lines.len() > height;
    let first = content.view.first(selected, content.lines.len(), height);
    let shown: Vec<Line<'static>> = content.lines.into_iter().skip(first).collect();
    frame.render_widget(Paragraph::new(shown), area);
    let selected = content
        .selected
        .filter(|line| (first..first + height).contains(line));
    if let Some(line) = selected.filter(|_| painter.paints_selection()) {
        let row = Rect {
            y: area.y + u16::try_from(line - first).unwrap_or(0),
            height: 1,
            ..area
        };
        frame
            .buffer_mut()
            .set_style(row, painter.background(Role::Selection));
    }
    Seen {
        top: first,
        is_selected_in_sight: selected.is_some(),
        is_longer,
    }
}
