//! Every screen of the model drawn into a ratatui frame, each part as the component it is and every colour a role.

use ratatui::Frame;
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use terminal_pages::paint::{
    Around, Content, Lines, Painter, UNSELECTED_MARKER, framed, value_width,
};
use terminal_pages::theme::{ColourDepth, Role};
use terminal_pages::typing::{EDITING_CARET, Editing, SECRET_MASK};
use terminal_pages::wrap::{column, cut, wrapped};

use super::{Cursor, keys};
use crate::components::Component;
use crate::model::{ActionResult, Field, FieldValue, Form, Model, Screen};
use crate::pages::{Row, Shown, form_lead, shown as shown_page, under_way};
use crate::presentation::{
    ACTION_LABEL, ADVANCED, CANCELLED, CANNOT_BE_DRAWN, DEFAULT_NOTE, FAILED, NO_PLUGIN_LISTED,
    NO_SETTINGS, NOT_RUN_YET, NOTHING_ENABLED, PINNED, PLUGIN_LABEL, RESULT, RUNNING, STATE_LABEL,
    UNAVAILABLE, UNSAVED, action_running, current_value, entry_kind_name, entry_title,
    field_kind_name, field_label, field_value, navigation_rows, nothing_enabled, shown,
    starts_the_advanced, state_name, title_of,
};
use crate::runtime_client::{FieldKind, PluginRow, Problem};
use crate::theme::Themed;

const KIND_COLUMN: usize = 11;
const SEND: &str = "Send";
const NAME_COLUMN: usize = 30;
const SECOND_COLUMN: usize = 22;

/// What a component stands on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ground {
    Page,
    Surface,
}

/// What a component draws with and whether its text is bold.
struct Look {
    foreground: Role,
    ground: Ground,
    bold: bool,
}

const fn plain(foreground: Role, ground: Ground) -> Look {
    Look {
        foreground,
        ground,
        bold: false,
    }
}

const fn strong(foreground: Role, ground: Ground) -> Look {
    Look {
        foreground,
        ground,
        bold: true,
    }
}

/// The look of every component C lists, matched without a wildcard so a component C appends fails this build until
/// it is given one.
fn look(component: Component) -> Look {
    match component {
        Component::Stack | Component::Grid | Component::Split | Component::Tabs => {
            plain(Role::Text, Ground::Page)
        }
        Component::Section => strong(Role::AccentText, Ground::Page),
        Component::Card => plain(Role::Text, Ground::Surface),
        Component::Divider => plain(Role::TextMuted, Ground::Page),
        Component::Text => plain(Role::Text, Ground::Page),
        Component::List | Component::Table | Component::Tree | Component::KeyValue => {
            plain(Role::Text, Ground::Page)
        }
        Component::Chart => plain(Role::AccentText, Ground::Page),
        Component::LogStream | Component::CodeBlock | Component::Diff => {
            plain(Role::Text, Ground::Surface)
        }
        Component::Badge => plain(Role::TextMuted, Ground::Page),
        Component::Icon => plain(Role::AccentText, Ground::Page),
        Component::Field | Component::Search | Component::CommandEntry => {
            plain(Role::Text, Ground::Page)
        }
        Component::Form => plain(Role::Text, Ground::Page),
        Component::Confirmation => strong(Role::WarningText, Ground::Surface),
        Component::Toast => strong(Role::DangerText, Ground::Surface),
        Component::Progress | Component::Spinner => plain(Role::AccentText, Ground::Page),
        Component::Empty | Component::Loading => plain(Role::TextMuted, Ground::Page),
        Component::Error => strong(Role::DangerText, Ground::Page),
        Component::Unavailable => plain(Role::WarningText, Ground::Page),
    }
}

/// The library's painter, which knows the look of each component too.
struct Painting {
    painter: Painter,
    surface: Option<Color>,
}

impl std::ops::Deref for Painting {
    type Target = Painter;

    fn deref(&self) -> &Painter {
        &self.painter
    }
}

impl Painting {
    fn component(&self, component: Component) -> Style {
        let look = look(component);
        let mut style = self.style(look.foreground, Role::Background);
        if let Some(surface) = self.surface.filter(|_| look.ground == Ground::Surface) {
            style = style.bg(surface);
        }
        if look.bold {
            style.add_modifier(Modifier::BOLD)
        } else {
            style
        }
    }

    fn part(&self, text: impl Into<String>, component: Component) -> Span<'static> {
        Span::styled(text.into(), self.component(component))
    }
}

/// The navigation's lines, and how many lines come before its first row.
fn navigation_lines(
    painter: &Painting,
    model: &Model,
    cursor: &Cursor,
) -> (Vec<Line<'static>>, usize) {
    let mut lines: Vec<Line<'static>> = navigation_rows(model)
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let mut spans = vec![
                painter.part(column(&entry_title(entry), NAME_COLUMN), Component::List),
                painter.muted(
                    column(entry.plugin.as_deref().unwrap_or(""), SECOND_COLUMN),
                    Role::Background,
                ),
                painter.part(entry_kind_name(entry.kind), Component::Badge),
            ];
            if entry.pinned {
                spans.push(painter.part(format!("  {PINNED}"), Component::Badge));
            }
            painter.row(index == cursor.selected, spans)
        })
        .collect();
    let notices = if nothing_enabled(model) {
        lines.insert(
            0,
            Line::from(painter.part(format!("  {NOTHING_ENABLED}"), Component::Empty)),
        );
        1
    } else {
        0
    };
    lines.extend(problem_lines(painter, &model.session().problems));
    (lines, notices)
}

fn problem_lines(painter: &Painting, problems: &[Problem]) -> Vec<Line<'static>> {
    if problems.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![
        Line::default(),
        Line::from(vec![
            Span::raw(UNSELECTED_MARKER),
            painter.part(CANNOT_BE_DRAWN, Component::Section),
        ]),
    ];
    for problem in problems {
        lines.push(Line::from(vec![
            Span::raw(UNSELECTED_MARKER),
            painter.part(format!("{}: ", problem.id), Component::Error),
            painter.part(problem.detail.clone(), Component::Text),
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

fn field_value_spans(
    painter: &Painting,
    field: &Field,
    editing: Option<&Editing>,
    width: usize,
) -> Vec<Span<'static>> {
    let secret = field.declaration.kind == FieldKind::Secret;
    if let Some(editing) = editing {
        let typed = if secret {
            SECRET_MASK.to_owned() + EDITING_CARET
        } else {
            editing.shown(width)
        };
        let mut spans = vec![painter.part(typed, Component::Field)];
        if let Some(problem) = &editing.problem {
            spans.push(painter.part(format!("  {problem}"), Component::Error));
        }
        return spans;
    }
    let value = field_value(field);
    let mut spans = vec![painter.part(cut(&value.text, width), value.component)];
    if value.default {
        spans.push(painter.muted(format!("  {DEFAULT_NOTE}"), Role::Background));
    }
    if field.edited {
        spans.push(painter.part(format!("  {UNSAVED}"), Component::Unavailable));
    }
    spans
}

fn settings_lines(painter: &Painting, fields: &[Field], cursor: &Cursor, width: usize) -> Lines {
    let mut lines = Lines::default();
    if fields.is_empty() {
        lines.told(NO_SETTINGS, painter.component(Component::Empty), width);
        return lines;
    }
    for (index, field) in fields.iter().enumerate() {
        if starts_the_advanced(fields, index) {
            lines.lines.push(Line::default());
            lines.told(ADVANCED, painter.component(Component::Section), width);
        }
        let editing = cursor
            .editing
            .as_ref()
            .filter(|editing| editing.key == field.declaration.key);
        let label = painter.part(field_label(field), Component::Form);
        let kind = painter.part(
            column(field_kind_name(field.declaration.kind), KIND_COLUMN),
            Component::Badge,
        );
        let room = value_width(width).saturating_sub(KIND_COLUMN + UNSAVED.len() + 4);
        let mut value = vec![kind];
        value.extend(field_value_spans(painter, field, editing, room));
        lines.row_with(painter, index == cursor.selected, label, vec![value], width);
    }
    lines
}

fn page_row(painter: &Painting, lines: &mut Lines, selected: bool, row: &Row, width: usize) {
    if row.heading {
        lines.lines.push(Line::default());
        lines.lines.push(Line::from(vec![
            Span::raw(UNSELECTED_MARKER),
            painter.part(row.label.clone(), Component::Section),
            painter.muted(format!("  {}", row.detail), Role::Background),
        ]));
        return;
    }
    let label = painter.part(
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
    lines.row_with(painter, selected, label, values, width);
}

fn page_lines(painter: &Painting, page: &Shown, cursor: &Cursor, width: usize) -> Lines {
    let mut lines = Lines::default();
    lines.lines.push(Line::default());
    for text in &page.lead {
        lines.told(text, painter.component(Component::Text), width);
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

fn form_lines(painter: &Painting, form: &Form, cursor: &Cursor, width: usize) -> Lines {
    let mut lines = Lines::default();
    lines.lines.push(Line::default());
    let lead = form_lead(form);
    for text in &lead {
        lines.told(text, painter.component(Component::Text), width);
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
        let label = painter.part(form.label(field), Component::Form);
        let mut values = vec![form_value_spans(painter, field, editing, room)];
        if let Some(problem) = editing.and_then(|editing| editing.problem.as_ref()) {
            values.extend(
                wrapped(problem, room)
                    .into_iter()
                    .map(|line| vec![painter.part(line, Component::Error)]),
            );
        }
        if let Some(help) = form.help(&field.declaration.key) {
            values.extend(
                wrapped(help, room)
                    .into_iter()
                    .map(|line| vec![painter.muted(line, Role::Background)]),
            );
        }
        lines.row_with(painter, index == cursor.selected, label, values, width);
    }
    lines.lines.push(Line::default());
    let send = painter.part(SEND, Component::List);
    lines.row(painter, cursor.selected >= form.fields.len(), vec![send]);
    lines
}

/// A form's field as its user fills it in: what was typed, a choice's every option with the one taken marked.
fn form_value_spans(
    painter: &Painting,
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
                    painter.part(format!("[{choice}] "), Component::Field)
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
            _ => editing.shown(room),
        };
        return vec![painter.part(typed, Component::Field)];
    }
    match &field.value {
        FieldValue::SecretEdited(_) => vec![painter.part(SECRET_MASK, Component::Field)],
        FieldValue::Plain(Some(value)) => {
            vec![painter.part(cut(&shown(value), room), Component::Field)]
        }
        _ => vec![painter.part("-", Component::Empty)],
    }
}

fn action_lines(
    painter: &Painting,
    model: &Model,
    plugin: &str,
    action: &str,
    result: Option<&ActionResult>,
) -> Vec<Line<'static>> {
    let pair = |name: &str, value: &str| {
        Line::from(vec![
            Span::raw(UNSELECTED_MARKER),
            painter.muted(column(name, 12), Role::Background),
            painter.part(value.to_owned(), Component::KeyValue),
        ])
    };
    let mut lines = vec![
        pair(PLUGIN_LABEL, plugin),
        pair(ACTION_LABEL, action),
        Line::default(),
    ];
    match (result, action_running(model, plugin, action)) {
        (_, true) => lines.push(Line::from(
            painter.part(format!("  {RUNNING}"), Component::Spinner),
        )),
        (None, false) => lines.push(Line::from(
            painter.part(format!("  {NOT_RUN_YET}"), Component::Empty),
        )),
        (Some(ActionResult::Answered(answer)), false) => lines.extend(labelled_lines(
            painter.muted(column(RESULT, 12), Role::Background),
            &shown(answer),
            |line| painter.part(line.to_owned(), Component::CodeBlock),
        )),
        (Some(ActionResult::Failed(failure)), false) => lines.extend(labelled_lines(
            painter.part(column(FAILED, 12), Component::Error),
            failure,
            |line| painter.part(line.to_owned(), Component::Text),
        )),
        (Some(ActionResult::Cancelled(said)), false) => lines.extend(labelled_lines(
            painter.part(column(CANCELLED, 12), Component::Unavailable),
            said,
            |line| painter.part(line.to_owned(), Component::Text),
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

fn plugin_lines(painter: &Painting, rows: &[PluginRow], cursor: &Cursor) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(vec![
        Span::raw(UNSELECTED_MARKER),
        painter
            .muted(column(PLUGIN_LABEL, NAME_COLUMN), Role::Background)
            .bold(),
        painter.muted(STATE_LABEL, Role::Background).bold(),
    ])];
    if rows.is_empty() {
        lines.push(Line::from(
            painter.part(format!("  {NO_PLUGIN_LISTED}"), Component::Empty),
        ));
    }
    lines.extend(rows.iter().enumerate().map(|(index, row)| {
        let (state, role) = state_name(row.state);
        let mut spans = vec![
            painter.part(column(&row.id, NAME_COLUMN), Component::Table),
            Span::styled(column(state, 12), painter.style(role, Role::Background)),
        ];
        if row.unavailable {
            spans.push(painter.part(format!("{UNAVAILABLE}  "), Component::Unavailable));
        }
        if row.install {
            spans.push(painter.part("i installs", Component::Badge));
        }
        painter.row(index == cursor.selected, spans)
    }));
    lines
}

/// The lines of the screen and the one the cursor is on, none where the screen has no rows to choose.
fn content(painter: &Painting, model: &Model, cursor: &Cursor, width: usize) -> Lines {
    if let Some(page) = shown_page(model) {
        return page_lines(painter, &page, cursor, width);
    }
    let (lines, selected) = match &model.screen {
        Screen::Page(_) | Screen::Confirm(_) | Screen::Choosing(_) => (Vec::new(), None),
        Screen::Form(form) => return form_lines(painter, form, cursor, width),
        Screen::Navigation => {
            let (lines, first_row) = navigation_lines(painter, model, cursor);
            (lines, Some(first_row + cursor.selected))
        }
        Screen::Settings { fields, .. } => return settings_lines(painter, fields, cursor, width),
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
    };
    Lines {
        lines,
        selected,
        ..Lines::default()
    }
}

/// What stands beneath the rows: the work under way or what the last message did, then why it failed, each wrapped and
/// together at most `limit` rows.
fn bottom_lines(
    painter: &Painting,
    model: &Model,
    width: usize,
    limit: usize,
) -> Vec<Line<'static>> {
    let on_a_page = matches!(
        model.screen,
        Screen::Page(_) | Screen::Form(_) | Screen::Confirm(_) | Screen::Choosing(_)
    );
    let line = |text: String, component| Line::from(painter.part(format!(" {text}"), component));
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
pub fn draw(frame: &mut Frame, model: &Model, cursor: &Cursor, theme: &Themed, depth: ColourDepth) {
    let painter = Painting {
        painter: Painter {
            theme: theme.theme,
            depth,
        },
        surface: theme.surface(depth),
    };
    let around = Around {
        title: &title_of(model),
        beside: "",
        keys: &|_| keys::hints(model, cursor).to_owned(),
    };
    let _ = framed(frame, &painter, &around, |width, limit| Content {
        beneath: bottom_lines(&painter, model, width, limit),
        lines: content(&painter, model, cursor, width),
    });
}
