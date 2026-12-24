//! Every screen of the model as iced widgets, each part as the component it is and every colour a role.

use iced::widget::{
    Column, Row, TextInput, button, column, container, row, scrollable, text, text_input,
};
use iced::{Background, Border, Color, Element, Length};
use weivel_rust::host::Tree;

use super::{Message, Typing};
use crate::browser::is_web_address;
use crate::components::Component;
use crate::model::{self, ActionResult, Choosing, Field, Form, Model, Redacted, Screen};
use crate::pages::{self, Shown, form_lead, shown as shown_page, under_way};
use crate::presentation::{
    ACTION_LABEL, ADVANCED, CANCELLED, CANNOT_BE_DRAWN, DEFAULT_NOTE, FAILED, NO_PLUGIN_LISTED,
    NO_SETTINGS, NOT_RUN_YET, NOTHING_ENABLED, PINNED, PLUGIN_LABEL, RESULT, RUNNING, SECRET_MASK,
    STATE_LABEL, UNAVAILABLE, UNSAVED, action_running, current_value, editing_text,
    entry_kind_name, entry_title, field_kind_name, field_label, field_value, flipped,
    navigation_rows, nothing_enabled, shown, shows_a_running_action, starts_the_advanced,
    state_name, title_of,
};
use crate::runtime_client::{FieldKind, PluginRow, Problem};
use crate::theme::{FONT_SIZES, RADII, Rgb, Role, SPACING, Theme};

pub const BACK: &str = "Back";
pub const SAVE: &str = "Save";
pub const RUN: &str = "Run";
pub const CANCEL: &str = "Cancel";
pub const INSTALL: &str = "Install";
pub const CLEAR: &str = "Clear";
pub const SEND: &str = "Send";
pub const STOP: &str = "Stop";
pub const REFRESH: &str = "Check again";
pub const OPEN_BROWSER: &str = "Open in the browser";
/// What the field says that shows fewer of the choices an answer offers.
pub const PART_OF_A_NAME: &str = "a part of a name";

/// The type size of body text, a section's title and small print, as indexes of [`FONT_SIZES`].
#[derive(Clone, Copy)]
enum Size {
    Small,
    Body,
    Title,
}

impl Size {
    fn pixels(self) -> f32 {
        f32::from(
            FONT_SIZES[match self {
                Size::Small => 1,
                Size::Body => 2,
                Size::Title => 5,
            }],
        )
    }
}

/// The roles a component draws with, its type size, and whether it is framed by its border.
struct Look {
    foreground: Role,
    background: Role,
    border: Role,
    size: Size,
    framed: bool,
}

const fn plain(foreground: Role, background: Role) -> Look {
    Look {
        foreground,
        background,
        border: Role::Border,
        size: Size::Body,
        framed: false,
    }
}

const fn small(foreground: Role, background: Role) -> Look {
    Look {
        size: Size::Small,
        ..plain(foreground, background)
    }
}

const fn framed(foreground: Role, background: Role, border: Role) -> Look {
    Look {
        border,
        framed: true,
        ..plain(foreground, background)
    }
}

/// The look of every component C lists, matched without a wildcard so a component C appends fails this build until
/// it is given one.
fn look(component: Component) -> Look {
    match component {
        Component::Stack | Component::Grid | Component::Split | Component::Tabs => {
            plain(Role::Text, Role::Background)
        }
        Component::Section => Look {
            size: Size::Title,
            ..plain(Role::AccentText, Role::Background)
        },
        Component::Card => framed(Role::Text, Role::Surface, Role::Border),
        Component::Divider => small(Role::TextMuted, Role::Background),
        Component::Text => plain(Role::Text, Role::Background),
        Component::List | Component::Table | Component::Tree | Component::KeyValue => {
            plain(Role::Text, Role::Background)
        }
        Component::Chart => plain(Role::AccentText, Role::Background),
        Component::LogStream | Component::CodeBlock | Component::Diff => {
            framed(Role::Text, Role::Surface, Role::Border)
        }
        Component::Badge => small(Role::TextMuted, Role::Background),
        Component::Icon => plain(Role::AccentText, Role::Background),
        Component::Field | Component::Search | Component::CommandEntry => {
            framed(Role::Text, Role::Background, Role::FocusBorder)
        }
        Component::Form => plain(Role::Text, Role::Background),
        Component::Confirmation => framed(Role::WarningText, Role::Surface, Role::Border),
        Component::Toast => framed(Role::DangerText, Role::Surface, Role::Border),
        Component::Progress | Component::Spinner => plain(Role::AccentText, Role::Background),
        Component::Empty | Component::Loading => plain(Role::TextMuted, Role::Background),
        Component::Error => plain(Role::DangerText, Role::Background),
        Component::Unavailable => small(Role::WarningText, Role::Background),
    }
}

fn spacing(step: usize) -> f32 {
    f32::from(SPACING[step])
}

fn colour(rgb: Rgb) -> Color {
    Color::from_rgb8(rgb.red, rgb.green, rgb.blue)
}

/// Iced colours from roles, in the theme's scheme.
#[derive(Clone, Copy)]
struct Painter {
    theme: Theme,
}

impl Painter {
    fn colour(self, role: Role) -> Color {
        colour(self.theme.role(role, self.theme.scheme))
    }

    fn text<'a>(
        self,
        content: impl text::IntoFragment<'a>,
        role: Role,
        size: Size,
    ) -> Element<'a, Message> {
        text(content)
            .size(size.pixels())
            .color(self.colour(role))
            .into()
    }

    fn muted<'a>(self, content: impl text::IntoFragment<'a>) -> Element<'a, Message> {
        self.text(content, Role::TextMuted, Size::Body)
    }

    fn component<'a>(
        self,
        component: Component,
        content: impl text::IntoFragment<'a>,
    ) -> Element<'a, Message> {
        let look = look(component);
        let background = self.colour(look.background);
        let border = Border {
            color: self.colour(look.border),
            width: if look.framed { 1.0 } else { 0.0 },
            radius: f32::from(RADII[0]).into(),
        };
        container(self.text(content, look.foreground, look.size))
            .padding(if look.framed { spacing(0) } else { 0.0 })
            .style(move |_| container::Style {
                background: Some(Background::Color(background)),
                border,
                ..container::Style::default()
            })
            .into()
    }

    /// A framed button on the surface, its background the selection's while the pointer is on it.
    fn button<'a>(
        self,
        content: impl Into<Element<'a, Message>>,
        message: Option<Message>,
    ) -> Element<'a, Message> {
        let surface = self.colour(Role::Surface);
        let selection = self.colour(Role::Selection);
        let border = self.colour(Role::Border);
        let foreground = self.colour(Role::Text);
        button(content)
            .padding([spacing(0), spacing(1)])
            .on_press_maybe(message)
            .style(move |_, status| button::Style {
                background: Some(Background::Color(match status {
                    button::Status::Hovered | button::Status::Pressed => selection,
                    button::Status::Active | button::Status::Disabled => surface,
                })),
                text_color: foreground,
                border: Border {
                    color: border,
                    width: 1.0,
                    radius: f32::from(RADII[0]).into(),
                },
                ..button::Style::default()
            })
            .into()
    }

    fn labelled_button<'a>(self, label: &'a str, message: Message) -> Element<'a, Message> {
        self.button(self.text(label, Role::Text, Size::Body), Some(message))
    }

    /// A whole row the user picks, the selection's background under it while the pointer is on it.
    fn row_button<'a>(self, content: Row<'a, Message>, message: Message) -> Element<'a, Message> {
        let background = self.colour(Role::Background);
        let selection = self.colour(Role::Selection);
        let foreground = self.colour(Role::Text);
        button(content.width(Length::Fill))
            .width(Length::Fill)
            .padding([spacing(0), spacing(1)])
            .on_press(message)
            .style(move |_, status| button::Style {
                background: Some(Background::Color(match status {
                    button::Status::Hovered | button::Status::Pressed => selection,
                    button::Status::Active | button::Status::Disabled => background,
                })),
                text_color: foreground,
                ..button::Style::default()
            })
            .into()
    }

    fn input<'a>(
        self,
        placeholder: &str,
        value: &str,
        on_input: impl Fn(String) -> Message + 'a,
        on_submit: Message,
    ) -> TextInput<'a, Message> {
        let background = self.colour(Role::Background);
        let border = self.colour(Role::Border);
        let focus = self.colour(Role::FocusBorder);
        let foreground = self.colour(Role::Text);
        let muted = self.colour(Role::TextMuted);
        let selection = self.colour(Role::Selection);
        text_input(placeholder, value)
            .size(Size::Body.pixels())
            .padding(spacing(0))
            .on_input(on_input)
            .on_submit(on_submit)
            .style(move |_, status| text_input::Style {
                background: Background::Color(background),
                border: Border {
                    color: match status {
                        text_input::Status::Focused { .. } => focus,
                        _ => border,
                    },
                    width: 1.0,
                    radius: f32::from(RADII[0]).into(),
                },
                icon: muted,
                placeholder: muted,
                value: foreground,
                selection,
            })
    }
}

/// One component C lists, drawn around `content` as the window draws it.
pub fn component<'a>(
    component: Component,
    content: &'a str,
    theme: &Theme,
) -> Element<'a, Message> {
    Painter { theme: *theme }.component(component, content)
}

fn model_message(message: model::Message) -> Message {
    Message::Model(message)
}

fn navigation<'a>(painter: Painter, model: &'a Model) -> Column<'a, Message> {
    let mut rows = Column::new().spacing(spacing(0));
    if nothing_enabled(model) {
        rows = rows.push(painter.component(Component::Empty, NOTHING_ENABLED));
    }
    for entry in navigation_rows(model) {
        let mut cells = row![
            container(painter.component(Component::List, entry_title(&entry)))
                .width(Length::FillPortion(3)),
            container(painter.muted(entry.plugin.clone().unwrap_or_default()))
                .width(Length::FillPortion(2)),
            painter.component(Component::Badge, entry_kind_name(entry.kind)),
        ]
        .spacing(spacing(2));
        if entry.pinned {
            cells = cells.push(painter.component(Component::Badge, PINNED));
        }
        rows = rows.push(painter.row_button(cells, model_message(model::Message::Open(entry))));
    }
    rows.push(problems(painter, &model.session().problems))
}

fn problems<'a>(painter: Painter, problems: &'a [Problem]) -> Column<'a, Message> {
    let mut lines = Column::new().spacing(spacing(0));
    if problems.is_empty() {
        return lines;
    }
    lines = lines.push(painter.component(Component::Section, CANNOT_BE_DRAWN));
    for problem in problems {
        lines = lines.push(
            row![
                painter.component(Component::Error, problem.id.as_str()),
                painter.component(Component::Text, problem.detail.as_str()),
            ]
            .spacing(spacing(1)),
        );
        if let Some(fix) = &problem.fix {
            lines = lines.push(painter.muted(fix.as_str()));
        }
    }
    lines.padding([spacing(2), 0.0])
}

fn typed(field: &str, text: String) -> Message {
    Message::Typed {
        field: field.to_owned(),
        text: Redacted(Tree::Text(text)),
    }
}

/// A secret's input never holds its text, so neither the window nor a reader of its widgets sees it: what is typed
/// is appended to the draft, and the placeholder shows the one mask once anything is.
fn secret_input<'a>(
    painter: Painter,
    field: &'a Field,
    typing: &'a Typing,
) -> Element<'a, Message> {
    let key = field.declaration.key.as_str();
    let draft = typing.of(key);
    let placeholder = match draft {
        Some(editing) if !editing.buffer.is_empty() => SECRET_MASK.to_owned(),
        _ => field_value(field).text,
    };
    let typed_so_far = draft.map_or_else(String::new, |editing| editing.buffer.clone());
    let input = painter
        .input(
            &placeholder,
            "",
            move |more| typed(key, format!("{typed_so_far}{more}")),
            Message::Submit {
                field: key.to_owned(),
            },
        )
        .secure(true);
    let mut cells = row![input].spacing(spacing(1));
    if draft.is_some() {
        cells = cells.push(painter.labelled_button(
            CLEAR,
            Message::Clear {
                field: key.to_owned(),
            },
        ));
    }
    cells.into()
}

fn choice_buttons<'a>(painter: Painter, field: &'a Field) -> Element<'a, Message> {
    let current = current_value(field);
    let mut choices = Row::new().spacing(spacing(0));
    for choice in &field.declaration.choices {
        let value = Tree::Text(choice.clone());
        let role = if current == Some(&value) {
            Role::AccentText
        } else {
            Role::Text
        };
        choices = choices.push(painter.button(
            painter.text(choice.as_str(), role, Size::Body),
            Some(model_message(model::Message::Edit {
                field: field.declaration.key.clone(),
                value: Redacted(value),
            })),
        ));
    }
    choices.into()
}

fn field_input<'a>(painter: Painter, field: &'a Field, typing: &'a Typing) -> Element<'a, Message> {
    let key = field.declaration.key.as_str();
    match field.declaration.kind {
        FieldKind::Secret => secret_input(painter, field, typing),
        FieldKind::Toggle => painter.button(
            painter.component(Component::Field, field_value(field).text),
            Some(model_message(model::Message::Edit {
                field: key.to_owned(),
                value: Redacted(flipped(field)),
            })),
        ),
        FieldKind::Choice if !field.declaration.choices.is_empty() => {
            choice_buttons(painter, field)
        }
        FieldKind::Text
        | FieldKind::Number
        | FieldKind::Choice
        | FieldKind::MultiChoice
        | FieldKind::Path
        | FieldKind::List
        | FieldKind::KeyValue
        | FieldKind::Structured => {
            let value = typing
                .of(key)
                .map_or_else(|| editing_text(field), |editing| editing.buffer.clone());
            painter
                .input(
                    &field_value(field).text,
                    &value,
                    move |text| typed(key, text),
                    Message::Submit {
                        field: key.to_owned(),
                    },
                )
                .into()
        }
    }
}

fn settings<'a>(painter: Painter, fields: &'a [Field], typing: &'a Typing) -> Column<'a, Message> {
    let mut rows = Column::new().spacing(spacing(1));
    if fields.is_empty() {
        return rows.push(painter.component(Component::Empty, NO_SETTINGS));
    }
    for (index, field) in fields.iter().enumerate() {
        if starts_the_advanced(fields, index) {
            rows = rows.push(painter.component(Component::Section, ADVANCED));
        }
        let editing = typing.of(&field.declaration.key);
        let mut cells = row![
            container(painter.component(Component::Form, field_label(field)))
                .width(Length::FillPortion(2)),
            container(painter.component(Component::Badge, field_kind_name(field.declaration.kind)))
                .width(Length::FillPortion(1)),
            container(field_input(painter, field, typing)).width(Length::FillPortion(4)),
        ]
        .spacing(spacing(2));
        if field_value(field).default && editing.is_none() {
            cells = cells.push(painter.muted(DEFAULT_NOTE));
        }
        if field.edited {
            cells = cells.push(painter.component(Component::Unavailable, UNSAVED));
        }
        rows = rows.push(cells);
        if let Some(problem) = editing.and_then(|editing| editing.problem.as_deref()) {
            rows = rows.push(painter.component(Component::Error, problem));
        }
    }
    rows
}

fn pair<'a>(painter: Painter, name: &'a str, value: Element<'a, Message>) -> Row<'a, Message> {
    row![
        container(painter.muted(name)).width(Length::Fixed(spacing(7) * 2.0)),
        value
    ]
    .spacing(spacing(2))
}

fn action<'a>(
    painter: Painter,
    model: &'a Model,
    plugin: &'a str,
    action: &'a str,
    result: Option<&'a ActionResult>,
) -> Column<'a, Message> {
    let outcome: Element<'a, Message> = match (result, action_running(model, plugin, action)) {
        (_, true) => painter.component(Component::Spinner, RUNNING),
        (None, false) => painter.component(Component::Empty, NOT_RUN_YET),
        (Some(ActionResult::Answered(answer)), false) => pair(
            painter,
            RESULT,
            painter.component(Component::CodeBlock, shown(answer)),
        )
        .into(),
        (Some(ActionResult::Failed(failure)), false) => row![
            painter.component(Component::Error, FAILED),
            painter.component(Component::Text, failure.as_str()),
        ]
        .spacing(spacing(2))
        .into(),
        (Some(ActionResult::Cancelled(said)), false) => row![
            painter.component(Component::Unavailable, CANCELLED),
            painter.component(Component::Text, said.as_str()),
        ]
        .spacing(spacing(2))
        .into(),
    };
    column![
        pair(
            painter,
            PLUGIN_LABEL,
            painter.component(Component::KeyValue, plugin)
        ),
        pair(
            painter,
            ACTION_LABEL,
            painter.component(Component::KeyValue, action)
        ),
        outcome,
    ]
    .spacing(spacing(1))
}

fn plugins<'a>(painter: Painter, rows: &'a [PluginRow]) -> Column<'a, Message> {
    let name_width = Length::FillPortion(3);
    let state_width = Length::FillPortion(2);
    let mut lines = column![
        row![
            container(painter.muted(PLUGIN_LABEL)).width(name_width),
            container(painter.muted(STATE_LABEL)).width(state_width),
        ]
        .spacing(spacing(2))
    ]
    .spacing(spacing(1));
    if rows.is_empty() {
        lines = lines.push(painter.component(Component::Empty, NO_PLUGIN_LISTED));
    }
    for plugin in rows {
        let (state, role) = state_name(plugin.state);
        let mut cells = row![
            container(painter.component(Component::Table, plugin.id.as_str())).width(name_width),
            container(painter.text(state, role, Size::Body)).width(state_width),
        ]
        .spacing(spacing(2));
        if plugin.unavailable {
            cells = cells.push(painter.component(Component::Unavailable, UNAVAILABLE));
        }
        if plugin.install {
            cells = cells.push(painter.labelled_button(
                INSTALL,
                model_message(model::Message::Install {
                    plugin: plugin.id.clone(),
                }),
            ));
        }
        lines = lines.push(cells);
    }
    lines
}

/// One row of a page: a button where choosing it does something, and what to do about it beneath.
fn page_row<'a>(painter: Painter, line: &pages::Row) -> Element<'a, Message> {
    if line.heading {
        return row![
            painter.component(Component::Section, line.label.clone()),
            painter.muted(line.detail.clone()),
        ]
        .spacing(spacing(2))
        .into();
    }
    let label = if line.detail.is_empty() && line.role == Role::DangerText {
        painter.text(line.label.clone(), Role::DangerText, Size::Body)
    } else {
        painter.component(Component::List, line.label.clone())
    };
    let cells = row![
        container(label).width(Length::FillPortion(2)),
        container(painter.text(line.detail.clone(), line.role, Size::Body))
            .width(Length::FillPortion(3)),
    ]
    .spacing(spacing(2));
    let shown: Element<'a, Message> = match &line.message {
        Some(message) => painter.row_button(cells, model_message(message.clone())),
        None => container(cells).padding([spacing(0), spacing(1)]).into(),
    };
    match &line.more {
        Some(more) => column![shown, painter.muted(more.clone())].into(),
        None => shown,
    }
}

fn page<'a>(painter: Painter, shown: &Shown) -> Column<'a, Message> {
    let mut lines = Column::new().spacing(spacing(0));
    for text in &shown.lead {
        lines = lines.push(painter.component(Component::Text, text.clone()));
    }
    for line in &shown.rows {
        lines = lines.push(page_row(painter, line));
    }
    lines
}

/// The field that shows fewer of the choices.
fn narrowing<'a>(painter: Painter, choosing: &'a Choosing) -> Element<'a, Message> {
    painter
        .input(
            PART_OF_A_NAME,
            &choosing.narrowed,
            |narrowed| model_message(model::Message::Narrow(narrowed)),
            model_message(model::Message::GoOn),
        )
        .into()
}

fn form<'a>(painter: Painter, form: &'a Form, typing: &'a Typing) -> Column<'a, Message> {
    let mut rows = Column::new().spacing(spacing(1));
    for text in form_lead(form) {
        rows = rows.push(painter.component(Component::Text, text));
    }
    if let Some(address) = form.address().filter(|address| is_web_address(address)) {
        rows =
            rows.push(painter.labelled_button(OPEN_BROWSER, Message::Browse(address.to_owned())));
    }
    for field in &form.fields {
        let key = field.declaration.key.as_str();
        rows = rows.push(
            row![
                container(painter.component(Component::Form, form.label(field)))
                    .width(Length::FillPortion(2)),
                container(field_input(painter, field, typing)).width(Length::FillPortion(4)),
            ]
            .spacing(spacing(2)),
        );
        if let Some(help) = form.help(key) {
            rows = rows.push(painter.muted(help));
        }
        if let Some(problem) = typing
            .of(key)
            .and_then(|editing| editing.problem.as_deref())
        {
            rows = rows.push(painter.component(Component::Error, problem));
        }
    }
    rows
}

/// The buttons the screen takes, as the terminal's footer lists its keys.
fn controls<'a>(painter: Painter, model: &Model) -> Row<'a, Message> {
    let back = || painter.labelled_button(BACK, model_message(model::Message::Back));
    let stop = || painter.labelled_button(STOP, model_message(model::Message::Cancel));
    let is_running = matches!(model.pending, Some(model::Pending::Action { .. }));
    let buttons = match &model.screen {
        Screen::Page(model::Page::Home) => Row::new(),
        Screen::Page(_) | Screen::Form(_) | Screen::Choosing(_) if is_running => {
            row![stop(), back()]
        }
        Screen::Page(
            model::Page::Providers | model::Page::Provider { .. } | model::Page::Accounts,
        ) => row![
            painter.labelled_button(REFRESH, model_message(model::Message::Refresh)),
            back()
        ],
        Screen::Page(_) | Screen::Confirm(_) | Screen::Choosing(_) => row![back()],
        Screen::Form(_) => row![painter.labelled_button(SEND, Message::Send), back()],
        Screen::Navigation => Row::new(),
        Screen::Settings { .. } => row![painter.labelled_button(SAVE, Message::Save), back()],
        Screen::Action { .. } if shows_a_running_action(model) => row![
            painter.labelled_button(CANCEL, model_message(model::Message::Cancel)),
            back()
        ],
        Screen::Action { .. } => row![
            painter.labelled_button(RUN, model_message(model::Message::Run)),
            back()
        ],
        Screen::Plugins { .. } => row![back()],
    };
    buttons.spacing(spacing(1))
}

/// The model's screen as the window draws it: a section titled by C's answer, the screen's rows, a toast for the
/// last failure, and the buttons the screen takes; the fields being typed come from `typing`.
pub fn view<'a>(model: &'a Model, typing: &'a Typing, theme: &Theme) -> Element<'a, Message> {
    let painter = Painter { theme: *theme };
    let content = match &model.screen {
        Screen::Page(_) | Screen::Confirm(_) => {
            page(painter, &shown_page(model).unwrap_or_default())
        }
        Screen::Choosing(choosing) => column![
            narrowing(painter, choosing),
            page(painter, &shown_page(model).unwrap_or_default()),
        ]
        .spacing(spacing(1)),
        Screen::Form(shown) => form(painter, shown, typing),
        Screen::Navigation => navigation(painter, model),
        Screen::Settings { fields, .. } => settings(painter, fields, typing),
        Screen::Action {
            plugin,
            action: name,
            result,
            ..
        } => action(painter, model, plugin, name, result.as_ref()),
        Screen::Plugins { rows, .. } => plugins(painter, rows),
    };
    let mut page = column![
        painter.component(Component::Section, title_of(model)),
        content,
    ]
    .spacing(spacing(3))
    .padding(spacing(4));
    let on_a_page = matches!(
        model.screen,
        Screen::Page(_) | Screen::Form(_) | Screen::Confirm(_) | Screen::Choosing(_)
    );
    if let Some(working) = under_way(model).filter(|_| on_a_page) {
        page = page.push(painter.component(Component::Spinner, working));
    } else if let Some(notice) = &model.notice {
        page = page.push(painter.component(Component::Progress, notice.as_str()));
    }
    if let Some(failure) = &model.failure {
        page = page.push(painter.component(Component::Toast, failure.as_str()));
    }
    page = page.push(controls(painter, model));
    let background = painter.colour(Role::Background);
    container(scrollable(page))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(background)),
            ..container::Style::default()
        })
        .into()
}
