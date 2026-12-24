//! Every screen of the model drawn into a ratatui frame, each part as the component it is and every colour a role.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use super::wrap::{column, cut, cut_start, width_of, wrapped};
use super::{Cursor, keys};
use crate::components::Component;
use crate::model::{ActionResult, Field, FieldValue, Form, Model, Screen};
use crate::pages::{Row, Shown, form_lead, shown as shown_page, under_way};
use crate::presentation::{
    ACTION_LABEL, ADVANCED, CANCELLED, CANNOT_BE_DRAWN, DEFAULT_NOTE, Editing, FAILED,
    NO_PLUGIN_LISTED, NO_SETTINGS, NOT_RUN_YET, NOTHING_ENABLED, PINNED, PLUGIN_LABEL, RESULT,
    RUNNING, SECRET_MASK, STATE_LABEL, UNAVAILABLE, UNSAVED, action_running, current_value,
    entry_kind_name, entry_title, field_kind_name, field_label, field_value, navigation_rows,
    nothing_enabled, shown, starts_the_advanced, state_name, title_of,
};
use crate::runtime_client::{FieldKind, PluginRow, Problem};
use crate::theme::{ColourDepth, Role, Theme};

const SELECTED_MARKER: &str = "\u{203a} ";
const UNSELECTED_MARKER: &str = "  ";
const EDITING_CARET: &str = "_";
const CARET_WITHIN: &str = "\u{2502}";
/// The columns below which a row's second part stands under its first instead of beside it.
const NARROW: usize = 56;
const LABEL_COLUMN: usize = 28;
const KIND_COLUMN: usize = 11;
const INDENT: &str = "    ";
const SEND: &str = "Send";
const NAME_COLUMN: usize = 30;
const SECOND_COLUMN: usize = 22;

/// The roles a component draws with and whether its text is bold.
struct Look {
    foreground: Role,
    background: Role,
    border: Role,
    bold: bool,
}

const fn plain(foreground: Role, background: Role) -> Look {
    Look {
        foreground,
        background,
        border: Role::Border,
        bold: false,
    }
}

const fn strong(foreground: Role, background: Role) -> Look {
    Look {
        foreground,
        background,
        border: Role::Border,
        bold: true,
    }
}

/// The look of every component C lists, matched without a wildcard so a component C appends fails this build until
/// it is given one.
fn look(component: Component) -> Look {
    match component {
        Component::Stack | Component::Grid | Component::Split | Component::Tabs => {
            plain(Role::Text, Role::Background)
        }
        Component::Section => strong(Role::AccentText, Role::Background),
        Component::Card => plain(Role::Text, Role::Surface),
        Component::Divider => plain(Role::TextMuted, Role::Background),
        Component::Text => plain(Role::Text, Role::Background),
        Component::List | Component::Table | Component::Tree | Component::KeyValue => {
            plain(Role::Text, Role::Background)
        }
        Component::Chart => plain(Role::AccentText, Role::Background),
        Component::LogStream | Component::CodeBlock | Component::Diff => {
            plain(Role::Text, Role::Surface)
        }
        Component::Badge => plain(Role::TextMuted, Role::Background),
        Component::Icon => plain(Role::AccentText, Role::Background),
        Component::Field | Component::Search | Component::CommandEntry => Look {
            foreground: Role::Text,
            background: Role::Background,
            border: Role::FocusBorder,
            bold: false,
        },
        Component::Form => plain(Role::Text, Role::Background),
        Component::Confirmation => strong(Role::WarningText, Role::Surface),
        Component::Toast => strong(Role::DangerText, Role::Surface),
        Component::Progress | Component::Spinner => plain(Role::AccentText, Role::Background),
        Component::Empty | Component::Loading => plain(Role::TextMuted, Role::Background),
        Component::Error => strong(Role::DangerText, Role::Background),
        Component::Unavailable => plain(Role::WarningText, Role::Background),
    }
}

/// Styles from roles at the terminal's depth, setting no colour at all where the terminal shows none.
struct Painter {
    theme: Theme,
    depth: ColourDepth,
}

impl Painter {
    fn style(&self, foreground: Role, background: Role) -> Style {
        let mut style = Style::new();
        if let Some(colour) = self.theme.terminal_colour(foreground, self.depth) {
            style = style.fg(colour);
        }
        if let Some(colour) = self.theme.terminal_colour(background, self.depth) {
            style = style.bg(colour);
        }
        style
    }

    fn component(&self, component: Component) -> Style {
        let look = look(component);
        let style = self.style(look.foreground, look.background);
        if look.bold {
            style.add_modifier(Modifier::BOLD)
        } else {
            style
        }
    }

    fn border(&self, component: Component) -> Style {
        let look = look(component);
        self.style(look.border, look.background)
    }

    fn span(&self, text: impl Into<String>, component: Component) -> Span<'static> {
        Span::styled(text.into(), self.component(component))
    }

    fn muted(&self, text: impl Into<String>, background: Role) -> Span<'static> {
        Span::styled(text.into(), self.style(Role::TextMuted, background))
    }

    /// Whether the selection is shown by its own background; at 16 colours or none it is shown reversed instead,
    /// since no one of the 16 keeps every text role readable on it.
    fn paints_selection(&self) -> bool {
        matches!(self.depth, ColourDepth::TrueColour | ColourDepth::Ansi256)
    }

    /// A row of a list, table or form, bold when the cursor is on it and reversed where the selection is not
    /// painted, so the row still reads; `draw` lays the selection's background under the whole row where it is.
    fn row(&self, selected: bool, spans: Vec<Span<'static>>) -> Line<'static> {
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

    fn style_background_only(&self, background: Role) -> Style {
        self.theme
            .terminal_colour(background, self.depth)
            .map_or_else(Style::new, |colour| Style::new().bg(colour))
    }
}

/// The navigation's lines, and how many lines come before its first row.
fn navigation_lines(
    painter: &Painter,
    model: &Model,
    cursor: &Cursor,
) -> (Vec<Line<'static>>, usize) {
    let mut lines: Vec<Line<'static>> = navigation_rows(model)
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let mut spans = vec![
                painter.span(column(&entry_title(entry), NAME_COLUMN), Component::List),
                painter.muted(
                    column(entry.plugin.as_deref().unwrap_or(""), SECOND_COLUMN),
                    Role::Background,
                ),
                painter.span(entry_kind_name(entry.kind), Component::Badge),
            ];
            if entry.pinned {
                spans.push(painter.span(format!("  {PINNED}"), Component::Badge));
            }
            painter.row(index == cursor.selected, spans)
        })
        .collect();
    let notices = if nothing_enabled(model) {
        lines.insert(
            0,
            Line::from(painter.span(format!("  {NOTHING_ENABLED}"), Component::Empty)),
        );
        1
    } else {
        0
    };
    lines.extend(problem_lines(painter, &model.session().problems));
    (lines, notices)
}

fn problem_lines(painter: &Painter, problems: &[Problem]) -> Vec<Line<'static>> {
    if problems.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![
        Line::default(),
        Line::from(vec![
            Span::raw(UNSELECTED_MARKER),
            painter.span(CANNOT_BE_DRAWN, Component::Section),
        ]),
    ];
    for problem in problems {
        lines.push(Line::from(vec![
            Span::raw(UNSELECTED_MARKER),
            painter.span(format!("{}: ", problem.id), Component::Error),
            painter.span(problem.detail.clone(), Component::Text),
        ]));
        if let Some(fix) = &problem.fix {
            lines.push(Line::from(vec![
                Span::raw("    "),
                painter.muted(fix.clone(), Role::Background),
            ]));
        }
    }
    lines
}

/// What is typed with the caret in its place, as much of it on both sides as `width` holds.
fn typed_text(editing: &Editing, width: usize) -> String {
    let (before, behind) = editing.around_the_caret();
    let room = width.saturating_sub(1);
    if behind.is_empty() {
        return cut_start(before, room) + EDITING_CARET;
    }
    let behind = cut(behind, room.saturating_sub(width_of(before)).max(room / 2));
    let before = cut_start(before, room.saturating_sub(width_of(&behind)));
    before + CARET_WITHIN + &behind
}

fn field_value_spans(
    painter: &Painter,
    field: &Field,
    editing: Option<&Editing>,
    width: usize,
) -> Vec<Span<'static>> {
    let secret = field.declaration.kind == FieldKind::Secret;
    if let Some(editing) = editing {
        let typed = if secret {
            SECRET_MASK.to_owned() + EDITING_CARET
        } else {
            typed_text(editing, width)
        };
        let mut spans = vec![painter.span(typed, Component::Field)];
        if let Some(problem) = &editing.problem {
            spans.push(painter.span(format!("  {problem}"), Component::Error));
        }
        return spans;
    }
    let value = field_value(field);
    let mut spans = vec![painter.span(cut(&value.text, width), value.component)];
    if value.default {
        spans.push(painter.muted(format!("  {DEFAULT_NOTE}"), Role::Background));
    }
    if field.edited {
        spans.push(painter.span(format!("  {UNSAVED}"), Component::Unavailable));
    }
    spans
}

/// Lines with the first one of the row the cursor is on, none where there is no row to choose.
struct Lines {
    lines: Vec<Line<'static>>,
    selected: Option<usize>,
}

impl Lines {
    fn new() -> Lines {
        Lines {
            lines: Vec::new(),
            selected: None,
        }
    }

    fn told(&mut self, painter: &Painter, text: &str, component: Component, width: usize) {
        for line in wrapped(text, width.saturating_sub(4)) {
            self.lines.push(Line::from(vec![
                Span::raw(UNSELECTED_MARKER),
                painter.span(line, component),
            ]));
        }
    }

    fn beneath(&mut self, spans: Vec<Span<'static>>) {
        let mut line = vec![Span::raw(INDENT)];
        line.extend(spans);
        self.lines.push(Line::from(line));
    }

    fn row(&mut self, painter: &Painter, selected: bool, spans: Vec<Span<'static>>) {
        if selected {
            self.selected = Some(self.lines.len());
        }
        self.lines.push(painter.row(selected, spans));
    }
}

/// A row's label and what stands beside it, or beneath it in a narrow window: every line of `values` shown whole.
fn row_lines(
    painter: &Painter,
    lines: &mut Lines,
    selected: bool,
    label: Span<'static>,
    values: Vec<Vec<Span<'static>>>,
    width: usize,
) {
    if width < NARROW {
        let label = Span::styled(cut(&label.content, width.saturating_sub(3)), label.style);
        lines.row(painter, selected, vec![label]);
        for value in values {
            lines.beneath(value);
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
    lines.row(painter, selected, first);
    for value in values {
        let mut line = vec![Span::raw(" ".repeat(LABEL_COLUMN + 2))];
        line.extend(value);
        lines.lines.push(Line::from(line));
    }
}

/// The columns a row's second part has in a window of `width`.
fn value_width(width: usize) -> usize {
    if width < NARROW {
        width.saturating_sub(INDENT.len() + 1)
    } else {
        width - LABEL_COLUMN - 3
    }
}

fn settings_lines(painter: &Painter, fields: &[Field], cursor: &Cursor, width: usize) -> Lines {
    let mut lines = Lines::new();
    if fields.is_empty() {
        lines.told(painter, NO_SETTINGS, Component::Empty, width);
        return lines;
    }
    for (index, field) in fields.iter().enumerate() {
        if starts_the_advanced(fields, index) {
            lines.lines.push(Line::default());
            lines.told(painter, ADVANCED, Component::Section, width);
        }
        let editing = cursor
            .editing
            .as_ref()
            .filter(|editing| editing.key == field.declaration.key);
        let label = painter.span(field_label(field), Component::Form);
        let kind = painter.span(
            column(field_kind_name(field.declaration.kind), KIND_COLUMN),
            Component::Badge,
        );
        let room = value_width(width).saturating_sub(KIND_COLUMN + UNSAVED.len() + 4);
        let mut value = vec![kind];
        value.extend(field_value_spans(painter, field, editing, room));
        row_lines(
            painter,
            &mut lines,
            index == cursor.selected,
            label,
            vec![value],
            width,
        );
    }
    lines
}

fn page_row(painter: &Painter, lines: &mut Lines, selected: bool, row: &Row, width: usize) {
    if row.heading {
        lines.lines.push(Line::default());
        lines.lines.push(Line::from(vec![
            Span::raw(UNSELECTED_MARKER),
            painter.span(row.label.clone(), Component::Section),
            painter.muted(format!("  {}", row.detail), Role::Background),
        ]));
        return;
    }
    let label = painter.span(
        row.label.clone(),
        if row.message.is_some() {
            Component::List
        } else {
            Component::Text
        },
    );
    let detail = painter.style(row.role, Role::Background);
    let is_danger = row.detail.is_empty() && row.role == Role::DangerText;
    let label = if is_danger {
        Span::styled(label.content, detail)
    } else {
        label
    };
    let room = value_width(width);
    let mut values: Vec<Vec<Span<'static>>> = Vec::new();
    if !row.detail.is_empty() {
        values.extend(
            wrapped(&row.detail, room)
                .into_iter()
                .map(|line| vec![Span::styled(line, detail)]),
        );
    }
    if let Some(more) = &row.more {
        values.extend(
            wrapped(more, room)
                .into_iter()
                .map(|line| vec![painter.muted(line, Role::Background)]),
        );
    }
    row_lines(painter, lines, selected, label, values, width);
}

fn page_lines(painter: &Painter, page: &Shown, cursor: &Cursor, width: usize) -> Lines {
    let mut lines = Lines::new();
    lines.lines.push(Line::default());
    for text in &page.lead {
        lines.told(painter, text, Component::Text, width);
    }
    if !page.lead.is_empty() {
        lines.lines.push(Line::default());
    }
    let settled = page.settled(cursor.selected);
    for (index, row) in page.rows.iter().enumerate() {
        let selected = index == settled && row.message.is_some();
        page_row(painter, &mut lines, selected, row, width);
    }
    lines
}

fn form_lines(painter: &Painter, form: &Form, cursor: &Cursor, width: usize) -> Lines {
    let mut lines = Lines::new();
    lines.lines.push(Line::default());
    let lead = form_lead(form);
    for text in &lead {
        lines.told(painter, text, Component::Text, width);
    }
    if !lead.is_empty() {
        lines.lines.push(Line::default());
    }
    let room = value_width(width);
    for (index, field) in form.fields.iter().enumerate() {
        let editing = cursor
            .editing
            .as_ref()
            .filter(|editing| editing.key == field.declaration.key);
        let label = painter.span(form.label(field), Component::Form);
        let mut values = vec![form_value_spans(painter, field, editing, room)];
        if let Some(problem) = editing.and_then(|editing| editing.problem.as_ref()) {
            values.extend(
                wrapped(problem, room)
                    .into_iter()
                    .map(|line| vec![painter.span(line, Component::Error)]),
            );
        }
        if let Some(help) = form.help(&field.declaration.key) {
            values.extend(
                wrapped(help, room)
                    .into_iter()
                    .map(|line| vec![painter.muted(line, Role::Background)]),
            );
        }
        row_lines(
            painter,
            &mut lines,
            index == cursor.selected,
            label,
            values,
            width,
        );
    }
    lines.lines.push(Line::default());
    let send = painter.span(SEND, Component::List);
    lines.row(painter, cursor.selected >= form.fields.len(), vec![send]);
    lines
}

/// A form's field as its user fills it in: what was typed, a choice's every option with the one taken marked.
fn form_value_spans(
    painter: &Painter,
    field: &Field,
    editing: Option<&Editing>,
    room: usize,
) -> Vec<Span<'static>> {
    if field.declaration.kind == FieldKind::Choice {
        let current = current_value(field).map(shown);
        return field
            .declaration
            .choices
            .iter()
            .map(|choice| {
                if current.as_ref() == Some(choice) {
                    painter.span(format!("[{choice}] "), Component::Field)
                } else {
                    painter.muted(format!(" {choice}  "), Role::Background)
                }
            })
            .collect();
    }
    if let Some(editing) = editing {
        let typed = match (field.declaration.kind, editing.buffer.is_empty()) {
            (_, true) => EDITING_CARET.to_owned(),
            (FieldKind::Secret, false) => SECRET_MASK.to_owned() + EDITING_CARET,
            _ => typed_text(editing, room),
        };
        return vec![painter.span(typed, Component::Field)];
    }
    match &field.value {
        FieldValue::SecretEdited(_) => vec![painter.span(SECRET_MASK, Component::Field)],
        FieldValue::Plain(Some(value)) => {
            vec![painter.span(cut(&shown(value), room), Component::Field)]
        }
        _ => vec![painter.span("-", Component::Empty)],
    }
}

fn action_lines(
    painter: &Painter,
    model: &Model,
    plugin: &str,
    action: &str,
    result: Option<&ActionResult>,
) -> Vec<Line<'static>> {
    let pair = |name: &str, value: &str| {
        Line::from(vec![
            Span::raw(UNSELECTED_MARKER),
            painter.muted(column(name, 12), Role::Background),
            painter.span(value.to_owned(), Component::KeyValue),
        ])
    };
    let mut lines = vec![
        pair(PLUGIN_LABEL, plugin),
        pair(ACTION_LABEL, action),
        Line::default(),
    ];
    match (result, action_running(model, plugin, action)) {
        (_, true) => lines.push(Line::from(
            painter.span(format!("  {RUNNING}"), Component::Spinner),
        )),
        (None, false) => lines.push(Line::from(
            painter.span(format!("  {NOT_RUN_YET}"), Component::Empty),
        )),
        (Some(ActionResult::Answered(answer)), false) => lines.extend(labelled_lines(
            painter.muted(column(RESULT, 12), Role::Background),
            &shown(answer),
            |line| painter.span(line.to_owned(), Component::CodeBlock),
        )),
        (Some(ActionResult::Failed(failure)), false) => lines.extend(labelled_lines(
            painter.span(column(FAILED, 12), Component::Error),
            failure,
            |line| painter.span(line.to_owned(), Component::Text),
        )),
        (Some(ActionResult::Cancelled(said)), false) => lines.extend(labelled_lines(
            painter.span(column(CANCELLED, 12), Component::Unavailable),
            said,
            |line| painter.span(line.to_owned(), Component::Text),
        )),
    }
    lines
}

/// Each line of `text` as a line of its own, since a ratatui line drops a newline: the first after `label`, the rest
/// beneath it in the same column.
fn labelled_lines(
    label: Span<'static>,
    text: &str,
    span: impl Fn(&str) -> Span<'static>,
) -> Vec<Line<'static>> {
    let indent = " ".repeat(label.width());
    let mut label = Some(label);
    text_lines(text)
        .into_iter()
        .map(|line| {
            let lead = label.take().unwrap_or_else(|| Span::raw(indent.clone()));
            Line::from(vec![Span::raw(UNSELECTED_MARKER), lead, span(line)])
        })
        .collect()
}

/// `text`'s lines, one empty line for an empty text, so a text always takes at least the one line it was given.
fn text_lines(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() { vec![""] } else { lines }
}

/// The failure's lines a toast of at most `limit` rows shows: every line when they fit, else the first `limit - 1` and
/// a last counting the lines cut, so the screen the failure reports on keeps the rest of the section.
fn toast_lines(failure: &str, limit: usize) -> Vec<String> {
    let lines = text_lines(failure);
    if lines.len() <= limit {
        return lines.into_iter().map(str::to_owned).collect();
    }
    let shown = limit - 1;
    let mut kept: Vec<String> = lines[..shown]
        .iter()
        .map(|line| (*line).to_owned())
        .collect();
    kept.push(format!("{} more lines", lines.len() - shown));
    kept
}

fn plugin_lines(painter: &Painter, rows: &[PluginRow], cursor: &Cursor) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(vec![
        Span::raw(UNSELECTED_MARKER),
        painter
            .muted(column(PLUGIN_LABEL, NAME_COLUMN), Role::Background)
            .bold(),
        painter.muted(STATE_LABEL, Role::Background).bold(),
    ])];
    if rows.is_empty() {
        lines.push(Line::from(
            painter.span(format!("  {NO_PLUGIN_LISTED}"), Component::Empty),
        ));
    }
    lines.extend(rows.iter().enumerate().map(|(index, row)| {
        let (state, role) = state_name(row.state);
        let mut spans = vec![
            painter.span(column(&row.id, NAME_COLUMN), Component::Table),
            Span::styled(column(state, 12), painter.style(role, Role::Background)),
        ];
        if row.unavailable {
            spans.push(painter.span(format!("{UNAVAILABLE}  "), Component::Unavailable));
        }
        if row.install {
            spans.push(painter.span("i installs", Component::Badge));
        }
        painter.row(index == cursor.selected, spans)
    }));
    lines
}

/// The first line shown, so that the line the cursor is on stays inside `height`.
fn first_shown(selected_line: Option<usize>, height: usize) -> usize {
    selected_line.map_or(0, |line| (line + 1).saturating_sub(height))
}

/// The lines of the screen and the one the cursor is on, none where the screen has no rows to choose.
fn content(
    painter: &Painter,
    model: &Model,
    cursor: &Cursor,
    width: usize,
) -> (Vec<Line<'static>>, Option<usize>) {
    if let Some(page) = shown_page(model) {
        let page = page_lines(painter, &page, cursor, width);
        return (page.lines, page.selected);
    }
    match &model.screen {
        Screen::Page(_) | Screen::Confirm(_) | Screen::Choosing(_) => (Vec::new(), None),
        Screen::Form(form) => {
            let form = form_lines(painter, form, cursor, width);
            (form.lines, form.selected)
        }
        Screen::Navigation => {
            let (lines, first_row) = navigation_lines(painter, model, cursor);
            (lines, Some(first_row + cursor.selected))
        }
        Screen::Settings { fields, .. } => {
            let settings = settings_lines(painter, fields, cursor, width);
            (settings.lines, settings.selected)
        }
        Screen::Action {
            plugin,
            action,
            result,
            ..
        } => (
            action_lines(painter, model, plugin, action, result.as_ref()),
            None,
        ),
        Screen::Plugins { rows, .. } => (
            plugin_lines(painter, rows, cursor),
            Some(cursor.selected + 1),
        ),
    }
}

/// What stands beneath the rows: the work under way or what the last message did, then why it failed, each wrapped and
/// together at most `limit` rows.
fn bottom_lines(
    painter: &Painter,
    model: &Model,
    width: usize,
    limit: usize,
) -> Vec<Line<'static>> {
    let on_a_page = matches!(
        model.screen,
        Screen::Page(_) | Screen::Form(_) | Screen::Confirm(_) | Screen::Choosing(_)
    );
    let line = |text: String, component| Line::from(painter.span(format!(" {text}"), component));
    let status = under_way(model)
        .filter(|_| on_a_page)
        .map(|text| (text, Component::Spinner))
        .or_else(|| model.notice.clone().map(|text| (text, Component::Progress)));
    let mut lines: Vec<Line<'static>> = status
        .into_iter()
        .map(|(text, component)| line(cut(&text, width.saturating_sub(2)), component))
        .collect();
    if let Some(failure) = &model.failure {
        let failure = wrapped(failure, width.saturating_sub(2)).join("\n");
        let room = limit.saturating_sub(lines.len()).max(1);
        lines.extend(
            toast_lines(&failure, room)
                .into_iter()
                .map(|text| line(text, Component::Toast)),
        );
    }
    lines
}

/// Draws the model's screen into the whole frame: a framed section titled by C's answer, the screen's rows, a toast
/// for the last failure, and the keys the screen takes.
pub fn draw(frame: &mut Frame, model: &Model, cursor: &Cursor, theme: &Theme, depth: ColourDepth) {
    let painter = Painter {
        theme: *theme,
        depth,
    };
    let area = frame.area();
    frame.render_widget(
        Block::new().style(painter.component(Component::Stack)),
        area,
    );
    if area.height < 3 {
        return;
    }
    let section_area = Rect {
        height: area.height - 1,
        ..area
    };
    let footer_area = Rect {
        y: area.y + area.height - 1,
        height: 1,
        ..area
    };
    let section = Block::bordered()
        .border_style(painter.border(Component::Section))
        .title(Line::from(painter.span(
            format!(
                " {} ",
                cut(&title_of(model), usize::from(area.width.saturating_sub(4)))
            ),
            Component::Section,
        )));
    let inner = section.inner(section_area);
    frame.render_widget(section, section_area);
    let width = usize::from(inner.width);
    let toast_lines = bottom_lines(&painter, model, width, usize::from(inner.height / 2).max(1));
    let toast_height = u16::try_from(toast_lines.len())
        .unwrap_or(u16::MAX)
        .min(inner.height);
    let rows_area = Rect {
        height: inner.height.saturating_sub(toast_height),
        ..inner
    };
    let (lines, selected_line) = content(&painter, model, cursor, width);
    let first = first_shown(selected_line, usize::from(rows_area.height));
    let shown_lines: Vec<Line<'static>> = lines.into_iter().skip(first).collect();
    frame.render_widget(Paragraph::new(shown_lines), rows_area);
    if let Some(line) = selected_line
        .filter(|_| painter.paints_selection())
        .filter(|line| *line >= first && *line - first < usize::from(rows_area.height))
    {
        let row = Rect {
            y: rows_area.y + u16::try_from(line - first).unwrap_or(0),
            height: 1,
            ..rows_area
        };
        frame
            .buffer_mut()
            .set_style(row, painter.style_background_only(Role::Selection));
    }
    if toast_height > 0 {
        let toast_area = Rect {
            y: inner.y + inner.height - toast_height,
            height: toast_height,
            ..inner
        };
        frame.render_widget(Paragraph::new(toast_lines), toast_area);
    }
    frame.render_widget(
        Paragraph::new(Line::from(painter.span(
            format!(
                " {}",
                cut(
                    keys::hints(model, cursor),
                    usize::from(area.width).saturating_sub(1)
                )
            ),
            Component::Badge,
        ))),
        footer_area,
    );
}
