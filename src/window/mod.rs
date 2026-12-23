//! The window renderer: the model drawn with iced, its update the model's own, long work as iced tasks.

mod view;

use std::cell::Cell;

use iced::{Task, theme};
use weivel_rust::host::Tree;

pub use view::{component, view};

use crate::browser::browse;
use crate::command_line::UiRequest;
use crate::model::{self, Command, Form, Model, Redacted, Screen, Session};
use crate::presentation::{Editing, typed_value};
use crate::runtime_client::{RuntimeClient, WeivelLibraries};
use crate::signals::{end_after, stop_actions_on_signal};
use crate::theme::{Role, Scheme, Theme};
use crate::work::{Actions, Worker, environment};

#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Model(model::Message),
    /// A field's whole text as typed so far, redacted in Debug output since the field may be a secret.
    Typed {
        field: String,
        text: Redacted,
    },
    /// A secret's Clear: its draft forgotten, so a save leaves the stored secret as it was.
    Clear {
        field: String,
    },
    /// Enter in a typed field: its text handed to the model as the value it stands for.
    Submit {
        field: String,
    },
    /// The settings screen's save: every typed field submitted first, and the save only once each stands for a value.
    Save,
    /// The form's send, after the same submits.
    Send,
    /// Opens an address in the user's browser.
    Browse(String),
    System(Scheme),
}

/// The fields being typed on the settings screen, which only a submit hands the model.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Typing {
    drafts: Vec<Editing>,
}

impl Typing {
    pub fn of(&self, key: &str) -> Option<&Editing> {
        self.drafts.iter().find(|editing| editing.key == key)
    }

    /// `buffer` as the text typed so far in the field `key`, forgetting why its last submit kept it open.
    pub fn draft(&mut self, key: &str, buffer: &str) {
        match self.drafts.iter_mut().find(|editing| editing.key == key) {
            Some(editing) => {
                editing.buffer = buffer.to_owned();
                editing.problem = None;
            }
            None => self
                .drafts
                .push(Editing::new(key.to_owned(), buffer.to_owned())),
        }
    }

    pub fn forget(&mut self, key: &str) {
        self.drafts.retain(|editing| editing.key != key);
    }

    pub fn clear(&mut self) {
        self.drafts.clear();
    }

    /// The edit the field `key`'s text stands for, its draft then gone; none, the draft kept with why, where the text
    /// stands for no value of the field's type.
    pub fn submit(&mut self, model: &Model, key: &str) -> Option<model::Message> {
        let position = self.drafts.iter().position(|editing| editing.key == key)?;
        let (Screen::Settings { fields, .. } | Screen::Form(Form { fields, .. })) = &model.screen
        else {
            self.drafts.remove(position);
            return None;
        };
        let Some(field) = fields.iter().find(|field| field.declaration.key == key) else {
            self.drafts.remove(position);
            return None;
        };
        match typed_value(
            field.declaration.kind,
            &self.drafts[position].buffer,
            |text| model.read_json(text),
        ) {
            Ok(value) => {
                self.drafts.remove(position);
                Some(model::Message::Edit {
                    field: key.to_owned(),
                    value: Redacted(value),
                })
            }
            Err(why) => {
                self.drafts[position].problem = Some(why);
                None
            }
        }
    }

    /// Every draft's edit, or none once any draft stands for no value, each such draft kept with why.
    pub fn submit_all(&mut self, model: &Model) -> Option<Vec<model::Message>> {
        let keys: Vec<String> = self
            .drafts
            .iter()
            .map(|editing| editing.key.clone())
            .collect();
        let mut edits = Vec::new();
        for key in keys {
            edits.extend(self.submit(model, &key));
        }
        self.drafts
            .iter()
            .all(|editing| editing.problem.is_none())
            .then_some(edits)
    }
}

/// The scheme the window shows when the preferences name none: the system's, else dark as in the terminal.
fn window_scheme(mode: theme::Mode) -> Scheme {
    match mode {
        theme::Mode::Light => Scheme::Light,
        theme::Mode::Dark | theme::Mode::None => Scheme::Dark,
    }
}

/// The window's state: the model, the fields being typed, and the theme the system's scheme chose.
pub struct Window {
    model: Model,
    client: RuntimeClient,
    worker: Worker,
    actions: Actions,
    typing: Typing,
    system: Scheme,
    theme: Theme,
}

impl Window {
    pub fn new(model: Model, client: RuntimeClient, worker: Worker) -> Window {
        let mut window = Window {
            model,
            client,
            worker,
            actions: Actions::default(),
            typing: Typing::default(),
            system: Scheme::Dark,
            theme: Theme::new(Scheme::Dark, None),
        };
        window.rethemed();
        window
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    /// The actions the window's workers run, which a quit stops.
    pub fn actions(&self) -> &Actions {
        &self.actions
    }

    fn rethemed(&mut self) {
        self.theme = Theme::of_preferences(&self.model.preferences.0, self.system);
    }

    fn task_of(&self, command: Command) -> Task<Message> {
        match command {
            Command::None => Task::none(),
            Command::RunAction(request) => {
                let worker = self.worker.clone();
                let started = self.actions.start();
                Task::perform(
                    async move { worker.action_finished(&request, started) },
                    Message::Model,
                )
            }
            Command::List(requests) => Task::batch(requests.into_iter().map(|request| {
                let worker = self.worker.clone();
                let started = self.actions.start();
                Task::perform(
                    async move { worker.listed(&request, started) },
                    Message::Model,
                )
            })),
            Command::CancelAction => {
                self.actions.cancel_all();
                Task::none()
            }
            Command::Install(request) => {
                let worker = self.worker.clone();
                let before = self.model.session().clone();
                Task::perform(
                    async move { worker.installed(&request, before) },
                    Message::Model,
                )
            }
        }
    }

    fn apply(&mut self, message: model::Message) -> Task<Message> {
        let depth = self.model.depth();
        let command = self.model.update(message, &self.client);
        if self.model.depth() != depth {
            self.typing.clear();
        }
        if self.model.left.is_some() {
            return iced::exit();
        }
        self.rethemed();
        self.task_of(command)
    }

    /// Hands the model every typed field and then `last`, or nothing while a typed text stands for no value.
    fn submit_then(&mut self, last: model::Message) -> Task<Message> {
        match self.typing.submit_all(&self.model) {
            Some(edits) => Task::batch(
                edits
                    .into_iter()
                    .chain([last])
                    .map(|message| self.apply(message))
                    .collect::<Vec<_>>(),
            ),
            None => Task::none(),
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Model(message) => self.apply(message),
            Message::Typed {
                field,
                text: Redacted(text),
            } => {
                if let Tree::Text(text) = text {
                    self.typing.draft(&field, &text);
                }
                Task::none()
            }
            Message::Clear { field } => {
                self.typing.forget(&field);
                Task::none()
            }
            Message::Submit { field } => match self.typing.submit(&self.model, &field) {
                Some(edit) => self.apply(edit),
                None => Task::none(),
            },
            Message::Save => self.submit_then(model::Message::Save),
            Message::Send => self.submit_then(model::Message::Submit),
            Message::Browse(address) => {
                browse(&address);
                Task::none()
            }
            Message::System(scheme) => {
                self.system = scheme;
                self.rethemed();
                Task::none()
            }
        }
    }

    pub fn view(&self) -> iced::Element<'_, Message> {
        view(&self.model, &self.typing, &self.theme)
    }

    fn iced_theme(&self) -> iced::Theme {
        let role = |role: Role| {
            let rgb = self.theme.role(role, self.theme.scheme);
            iced::Color::from_rgb8(rgb.red, rgb.green, rgb.blue)
        };
        iced::Theme::custom(
            "spisor",
            theme::Palette {
                background: role(Role::Background),
                text: role(Role::Text),
                primary: role(Role::AccentText),
                success: role(Role::SuccessText),
                warning: role(Role::WarningText),
                danger: role(Role::DangerText),
            },
        )
    }
}

/// Draws the session of the request's loader, or spisor-host's own, in a window until the user closes it.
pub fn run(request: &UiRequest) -> Result<(), String> {
    let environment = environment();
    let weivel = WeivelLibraries::beside_the_program()?;
    let client = RuntimeClient::open_with(&request.runtime_library, &weivel)?;
    let session = Session::read(&client, &environment.0, request.loader.as_deref())?;
    let mut model = Model::open(&client, session)?;
    if let Some(why) = request
        .screen
        .as_ref()
        .and_then(|page| model.refusal_of(page))
    {
        return Err(why);
    }
    if let Some(page) = request.screen.clone() {
        model.open_on(page, &client);
    }
    let window = Window::new(
        model,
        client,
        Worker {
            runtime_library: request.runtime_library.clone(),
            weivel,
            loader: request.loader.clone(),
            environment,
        },
    );
    stop_actions_on_signal(window.actions().clone(), end_after)?;
    run_until_closed(window, show)
}

/// `show`'s answer for `window`, once every action the window started was stopped.
pub fn run_until_closed(
    window: Window,
    show: impl FnOnce(Window) -> Result<(), String>,
) -> Result<(), String> {
    let actions = window.actions().clone();
    let ran = show(window);
    actions.stop_all();
    ran
}

fn show(window: Window) -> Result<(), String> {
    let prepared = Cell::new(Some(window));
    iced::application(
        move || {
            let mut window = prepared.take().expect("the window boots once");
            let listings = window.model.list_all();
            let started = Task::batch([
                window.task_of(listings),
                iced::system::theme().map(|mode| Message::System(window_scheme(mode))),
            ]);
            (window, started)
        },
        Window::update,
        Window::view,
    )
    .title(|window: &Window| crate::presentation::title_of(&window.model))
    .theme(|window: &Window| Some(window.iced_theme()))
    .subscription(|_| {
        iced::system::theme_changes().map(|mode| Message::System(window_scheme(mode)))
    })
    .run()
    .map_err(|error| format!("the window could not be run: {error}"))
}
