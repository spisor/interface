//! A page drawn from what stands on it.

use ratatui::Frame;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use crate::keys::{Hint, all_keys, hints};
use crate::open::{Draft, Open};
use crate::paint::{Around, Content, Lines, Painter, UNSELECTED_MARKER, View, framed, value_width};
use crate::sheet::{Area, Bar, Choice, Column, Field, Kind, ON, Part, Row, Sheet, Tab};
use crate::table::Table;
use crate::theme::Role;
use crate::typing::{EDITING_CARET, SECRET_MASK};
use crate::wrap::{column, cut, width_of, wrapped};

/// What stands between a row's texts where the page has no columns.
const BETWEEN: &str = "   ";
const BAR_COLUMNS: usize = 20;
const FULL: &str = "\u{2588}";
const EMPTY: &str = "\u{2591}";
const NOTHING_FOUND: &str = "Nothing here has that in it.";

/// The lines of a page while they are put together.
struct Drawing<'a> {
    painter: &'a Painter,
    open: &'a Open,
    width: usize,
    lines: Lines,
}

impl Drawing<'_> {
    fn is_on(&self, id: Option<&str>) -> bool {
        id.is_some() && self.open.cursor.id.as_deref() == id
    }

    fn told(&mut self, text: &str, role: Role) {
        let style = self.painter.style(role, Role::Background);
        self.lines.told(text, style, self.width);
    }

    fn row(&mut self, id: Option<&str>, label: &str, values: Vec<Vec<Span<'static>>>) {
        let is_selected = self.is_on(id);
        let label = self.painter.span(label, Role::Text);
        self.lines
            .row_with(self.painter, is_selected, label, values, self.width);
        if is_selected {
            self.lines.selected_to = self.lines.lines.len().checked_sub(1);
        }
    }

    fn tabs(&mut self, tabs: &[Tab]) {
        let mut spans = vec![Span::raw(UNSELECTED_MARKER)];
        for tab in tabs {
            spans.push(if tab.is_shown {
                let shown = self
                    .painter
                    .span(format!("[ {} ]", tab.label), Role::AccentText);
                shown.style(
                    self.painter
                        .style(Role::AccentText, Role::Background)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                self.painter
                    .muted(format!("  {}  ", tab.label), Role::Background)
            });
        }
        self.lines.lines.push(Line::from(spans));
    }

    fn heading(&mut self, heading: &str) {
        self.lines.empty();
        if !heading.is_empty() {
            let style = self.painter.style(Role::AccentText, Role::Background);
            self.lines
                .told(heading, style.add_modifier(Modifier::BOLD), self.width);
        }
    }

    /// A key and what it does, which begins at the column `at` in each line.
    fn hint(&mut self, hint: &Hint, at: usize) {
        let room = self.width.saturating_sub(at + UNSELECTED_MARKER.len() + 1);
        let mut key = hint.key.as_str();
        for does in wrapped(&hint.does, room.max(1)) {
            let key = column(std::mem::take(&mut key), at);
            let spans = vec![
                self.painter.span(key, Role::Text),
                self.painter.muted(does, Role::Background),
            ];
            self.lines.row(self.painter, false, spans);
        }
    }

    fn free_row(&mut self, row: &Row) {
        let room = value_width(self.width);
        let is_one_line = row
            .cells
            .iter()
            .map(|cell| width_of(&cell.text) + BETWEEN.len())
            .sum::<usize>()
            <= room + BETWEEN.len();
        let values = if is_one_line {
            let mut line = Vec::new();
            for cell in &row.cells {
                if !line.is_empty() {
                    line.push(Span::raw(BETWEEN));
                }
                line.push(self.painter.span(cell.text.clone(), cell.role));
            }
            if line.is_empty() {
                Vec::new()
            } else {
                vec![line]
            }
        } else {
            row.cells
                .iter()
                .flat_map(|cell| {
                    wrapped(&cell.text, room)
                        .into_iter()
                        .map(|line| (line, cell.role))
                })
                .map(|(line, role)| vec![self.painter.span(line, role)])
                .collect()
        };
        self.row(row.id.as_deref(), &row.label, values);
    }

    fn table_row(&mut self, table: &Table, row: &Row) {
        let is_selected = self.is_on(row.id.as_deref());
        let spans = table
            .row(row)
            .into_iter()
            .map(|(text, role)| self.painter.span(text, role))
            .collect();
        self.lines.row(self.painter, is_selected, spans);
    }

    fn bar(&mut self, bar: &Bar) {
        // Full means full, and empty that nothing is there: what is between never looks like either.
        let of = |all: u32| {
            bar.thousandths
                .map(|share| (share * all / 1000).max(share.min(1)))
        };
        let full = of(BAR_COLUMNS as u32).unwrap_or(0) as usize;
        let share = of(100).map_or_else(|| "    -".to_owned(), |share| format!("{share:>4}%"));
        let drawn = vec![
            self.painter.span(FULL.repeat(full), bar.role),
            self.painter
                .span(EMPTY.repeat(BAR_COLUMNS - full), Role::TextMuted),
            self.painter.span(share, Role::Text),
        ];
        let room = value_width(self.width);
        let beside = BAR_COLUMNS + width_of(BETWEEN) + 5;
        let mut values = vec![drawn];
        if beside + width_of(&bar.detail) <= room {
            values[0].push(Span::raw(BETWEEN));
            values[0].push(self.painter.muted(bar.detail.clone(), Role::Background));
        } else {
            values.extend(self.muted_lines(&bar.detail, room));
        }
        self.row(None, &bar.label, values);
    }

    fn muted_lines(&self, text: &str, room: usize) -> Vec<Vec<Span<'static>>> {
        if text.is_empty() {
            return Vec::new();
        }
        wrapped(text, room)
            .into_iter()
            .map(|line| vec![self.painter.muted(line, Role::Background)])
            .collect()
    }

    fn area(&mut self, area: &Area) {
        let canvases = &self.open.canvases;
        let canvas = canvases.iter().find(|(id, _)| *id == area.id);
        let drawn = canvas.map_or_else(Vec::new, |(_, canvas)| canvas.drawn(self.painter));
        for spans in drawn {
            let mut line = vec![Span::raw(UNSELECTED_MARKER)];
            line.extend(spans);
            self.lines.lines.push(Line::from(line));
        }
    }

    fn field(&mut self, field: &Field) {
        let room = value_width(self.width);
        let draft = self.open.draft.as_ref();
        let draft = draft.filter(|draft| draft.editing.key == field.id);
        let mut values = vec![self.value(field, draft, room)];
        let typed = draft.and_then(|draft| draft.editing.problem.as_deref());
        let problem = typed.unwrap_or(&field.problem);
        if !problem.is_empty() {
            let lines = wrapped(problem, room).into_iter();
            values.extend(lines.map(|line| vec![self.painter.span(line, Role::DangerText)]));
        }
        values.extend(self.muted_lines(&field.help, room));
        self.row(Some(&field.id), &field.label, values);
    }

    fn value(&self, field: &Field, draft: Option<&Draft>, room: usize) -> Vec<Span<'static>> {
        let value = draft.map_or(&field.value, |draft| &draft.editing.buffer);
        let plain = |text: String| vec![self.painter.span(text, Role::Text)];
        match (field.kind, draft) {
            (Kind::Switch, _) => {
                let is_on = value == ON;
                choice_spans(self.painter, [("on", is_on), ("off", !is_on)].into_iter())
            }
            (Kind::Choice, _) => choice_values(self.painter, &field.choices, value, room),
            (Kind::Secret, Some(draft)) if draft.is_changed() => {
                plain(SECRET_MASK.to_owned() + EDITING_CARET)
            }
            (Kind::Secret, draft) => {
                let held = if field.is_held { SECRET_MASK } else { "" };
                let caret = draft.map_or("", |_| EDITING_CARET);
                if held.is_empty() && caret.is_empty() {
                    return vec![self.painter.muted("-", Role::Background)];
                }
                vec![
                    self.painter.muted(held, Role::Background),
                    self.painter.span(caret, Role::Text),
                ]
            }
            (_, Some(draft)) => plain(draft.editing.shown(room)),
            (_, None) if value.is_empty() => vec![self.painter.muted("-", Role::Background)],
            _ => plain(cut(value, room)),
        }
    }
}

/// Each of a few values with the one taken marked.
fn choice_spans<'a>(
    painter: &Painter,
    choices: impl Iterator<Item = (&'a str, bool)>,
) -> Vec<Span<'static>> {
    choices
        .map(|(label, is_taken)| {
            if is_taken {
                painter.span(format!("[{label}] "), Role::Text)
            } else {
                painter.muted(format!(" {label}  "), Role::Background)
            }
        })
        .collect()
}

/// Every choice where there is room for all, else the one taken and which of how many it is.
fn choice_values(
    painter: &Painter,
    choices: &[Choice],
    value: &str,
    room: usize,
) -> Vec<Span<'static>> {
    let needed: usize = choices.iter().map(|one| width_of(&one.label) + 3).sum();
    if needed <= room {
        let all = choices.iter();
        return choice_spans(
            painter,
            all.map(|one| (one.label.as_str(), one.value == value)),
        );
    }
    let place = choices.iter().position(|one| one.value == value);
    let label = place.map_or("-", |place| &choices[place].label);
    let count = format!(" {}/{}", place.map_or(0, |place| place + 1), choices.len());
    let label = cut(label, room.saturating_sub(count.len() + 2));
    vec![
        painter.span(format!("[{label}]"), Role::Text),
        painter.muted(count, Role::Background),
    ]
}

/// The rows that stand in the columns beginning at `at`: those up to the next heading or columns.
fn rows_of(parts: &[Part], at: usize) -> impl Iterator<Item = &Row> {
    parts[at + 1..]
        .iter()
        .take_while(|part| !matches!(part, Part::Heading(_) | Part::Columns(_)))
        .filter_map(|part| match part {
            Part::Row(row) => Some(row),
            _ => None,
        })
}

/// The list of all keys, which stands in place of the page while the user looks at it.
fn lines_of_all_keys(
    painter: &Painter,
    open: &Open,
    view: View,
    is_first: bool,
    width: usize,
) -> Lines {
    let mut drawing = Drawing {
        painter,
        open,
        width,
        lines: Lines {
            view,
            ..Lines::default()
        },
    };
    let groups = all_keys(open, is_first);
    let hints = groups.iter().flat_map(|(_, hints)| hints);
    let widest = hints.map(|hint| width_of(&hint.key)).max().unwrap_or(0);
    for (heading, hints) in groups {
        if hints.is_empty() {
            continue;
        }
        drawing.heading(heading);
        for hint in hints {
            drawing.hint(&hint, widest + BETWEEN.len());
        }
    }
    drawing.lines
}

fn lines_of(painter: &Painter, open: &Open, width: usize) -> Lines {
    let sheet = &open.sheet;
    let mut drawing = Drawing {
        painter,
        open,
        width,
        lines: Lines {
            view: open.cursor.view,
            ..Lines::default()
        },
    };
    if !sheet.tabs.is_empty() {
        drawing.tabs(&sheet.tabs);
    }
    if let Some(search) = &open.search {
        let caret = if search.is_typed { EDITING_CARET } else { "" };
        drawing.told(&format!("/ {}{caret}", search.text), Role::AccentText);
        if sheet.choices().next().is_none() {
            drawing.told(NOTHING_FOUND, Role::TextMuted);
        }
    }
    parts(&mut drawing, sheet);
    drawing.lines
}

fn parts(drawing: &mut Drawing, sheet: &Sheet) {
    let mut table: Option<Table> = None;
    let mut was_text = None;
    for (at, part) in sheet.parts.iter().enumerate() {
        let is_text = matches!(part, Part::Text { .. });
        let brings_its_gap = matches!(part, Part::Heading(_));
        let is_below_a_heading = at > 0 && matches!(sheet.parts[at - 1], Part::Heading(_));
        if was_text != Some(is_text) && !brings_its_gap && !is_below_a_heading {
            drawing.lines.empty();
        }
        was_text = Some(is_text);
        match part {
            Part::Text { text, role } => drawing.told(text, *role),
            Part::Heading(heading) => {
                table = None;
                drawing.heading(heading);
            }
            Part::Columns(columns) => {
                let columns: &[Column] = columns;
                let new = Table::new(columns, rows_of(&sheet.parts, at), drawing.width);
                let head = drawing.painter.muted(
                    format!("{UNSELECTED_MARKER}{}", new.head()),
                    Role::Background,
                );
                drawing.lines.lines.push(Line::from(head));
                table = Some(new);
            }
            Part::Row(row) => match &table {
                Some(table) => drawing.table_row(table, row),
                None => drawing.free_row(row),
            },
            Part::Bar(bar) => drawing.bar(bar),
            Part::Field(field) => drawing.field(field),
            Part::Area(area) => drawing.area(area),
        }
    }
}

fn told_lines(painter: &Painter, text: &str, role: Role, width: usize) -> Vec<Line<'static>> {
    if text.is_empty() {
        return Vec::new();
    }
    let line = |text| Line::from(vec![Span::raw(UNSELECTED_MARKER), painter.span(text, role)]);
    wrapped(text, width.saturating_sub(4))
        .into_iter()
        .map(line)
        .collect()
}

/// What is told of the row the cursor is on and, last and never left out for it, the page's status.
fn beneath(painter: &Painter, open: &Open, width: usize, limit: usize) -> Vec<Line<'static>> {
    let about = open.row().map_or("", |row| &row.about);
    let mut about = told_lines(painter, about, Role::TextMuted, width);
    let mut status = open.sheet.status.as_ref().map_or_else(Vec::new, |status| {
        told_lines(painter, &status.text, status.role, width)
    });
    if about.is_empty() && status.is_empty() {
        return Vec::new();
    }
    status.truncate(limit);
    about.truncate((limit - status.len()).saturating_sub(1));
    let rule = painter.style(Role::Border, Role::Background);
    let mut lines = vec![Line::styled("\u{2500}".repeat(width), rule)];
    lines.append(&mut about);
    lines.append(&mut status);
    lines
}

/// Draws the page that is open into the whole frame, titled `path`, and tells its cursor what is seen of it.
pub fn draw(frame: &mut Frame, painter: &Painter, path: &str, is_first: bool, open: &mut Open) {
    let room = usize::from(frame.area().width).saturating_sub(1);
    let around = Around {
        title: path,
        beside: &open.sheet.beside,
        keys: &|seen| hints(open, is_first, seen.is_selected_in_sight, room),
    };
    if let Some(view) = open.all_keys {
        let seen = framed(frame, painter, &around, |width, _| Content {
            lines: lines_of_all_keys(painter, open, view, is_first, width),
            beneath: Vec::new(),
        });
        open.all_keys = Some(View {
            top: seen.top,
            ..view
        });
        return;
    }
    let seen = framed(frame, painter, &around, |width, limit| Content {
        lines: lines_of(painter, open, width),
        beneath: beneath(painter, open, width, limit),
    });
    open.cursor.view.top = seen.top;
    open.cursor.is_in_sight = seen.is_selected_in_sight;
}
