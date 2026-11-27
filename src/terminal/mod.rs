//! The terminal renderer: the model drawn with ratatui on crossterm, driven by key events, long work on a thread of
//! its own.

mod draw;
pub mod keys;

use std::fmt;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use weivel_rust::host::Tree;

pub use draw::{draw, shown};
use keys::Outcome;

use crate::command_line::UiRequest;
use crate::model::{Command, Message, Model, Redacted, Session};
use crate::runtime_client::{InstallRequest, NavigationEntry, RuntimeClient};
use crate::theme::{ColourDepth, Theme, terminal_scheme};

pub const NO_TERMINAL: &str =
    "the terminal interface needs a terminal, and standard output is not one";
pub const NO_CHILD_START: &str = "running an action needs runtime's child start, which this build of the interface does not have yet";
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// A field's text while the user types it, which only a save hands C. Its Debug output never shows the text, since
/// the field may be a secret.
#[derive(Clone, PartialEq, Eq)]
pub struct Editing {
    pub key: String,
    pub buffer: String,
    /// Why the last Enter kept the field open, until the text changes.
    pub problem: Option<String>,
}

impl Editing {
    pub fn new(key: String, buffer: String) -> Editing {
        Editing {
            key,
            buffer,
            problem: None,
        }
    }
}

impl fmt::Debug for Editing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Editing")
            .field("key", &self.key)
            .field("buffer", &Redacted(Tree::Null))
            .field(
                "problem",
                &self.problem.as_ref().map(|_| Redacted(Tree::Null)),
            )
            .finish()
    }
}

/// What the terminal shows beyond the model: the row the cursor is on, and a field being typed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cursor {
    pub selected: usize,
    pub editing: Option<Editing>,
}

/// The navigation screen's rows: every entry C lists, then the host's own Plugins screen.
pub fn navigation_rows(model: &Model) -> Vec<NavigationEntry> {
    let mut rows = model.navigation.clone();
    rows.push(NavigationEntry::plugins_screen());
    rows
}

/// The process's environment, each variable whose name and value are text.
fn environment() -> Vec<(String, String)> {
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}

struct Context {
    runtime_library: PathBuf,
    loader: Option<String>,
    environment: Vec<(String, String)>,
    sender: Sender<Message>,
}

/// The install and the session read again after it, on a client of the worker's own, answered as the model takes it.
fn installed(context: &Context, request: &InstallRequest, before: Session) -> Message {
    let client = match RuntimeClient::open(&context.runtime_library) {
        Ok(client) => client,
        Err(failure) => {
            return Message::Installed {
                result: Err(failure),
                session: before,
            };
        }
    };
    let result = client.install(request);
    match Session::read(&client, &context.environment, context.loader.as_deref()) {
        Ok(session) => Message::Installed { result, session },
        Err(failure) => Message::Installed {
            result: Err(format!(
                "the session could not be read again after the install: {failure}"
            )),
            session: before,
        },
    }
}

fn take(command: Command, model: &Model, context: &Context) {
    match command {
        Command::None => {}
        Command::RunAction { .. } => {
            let _ = context
                .sender
                .send(Message::Finished(Err(NO_CHILD_START.to_owned())));
        }
        Command::Install(request) => {
            let worker = Context {
                runtime_library: context.runtime_library.clone(),
                loader: context.loader.clone(),
                environment: context.environment.clone(),
                sender: context.sender.clone(),
            };
            let before = model.session().clone();
            std::thread::spawn(move || {
                let message = installed(&worker, &request, before);
                let _ = worker.sender.send(message);
            });
        }
    }
}

fn dispatch(
    message: Message,
    model: &mut Model,
    cursor: &mut Cursor,
    client: &RuntimeClient,
    context: &Context,
) {
    if matches!(message, Message::Open(_) | Message::Back) {
        *cursor = Cursor::default();
    }
    let command = model.update(message, client);
    take(command, model, context);
}

fn event_loop(
    terminal: &mut DefaultTerminal,
    model: &mut Model,
    client: &RuntimeClient,
    context: &Context,
    receiver: &Receiver<Message>,
) -> Result<(), String> {
    let depth = ColourDepth::from_environment(|name| std::env::var_os(name));
    let system = terminal_scheme(|name| std::env::var_os(name));
    let mut cursor = Cursor::default();
    let mut themed: Option<(Tree, Theme)> = None;
    loop {
        if themed
            .as_ref()
            .is_none_or(|(preferences, _)| *preferences != model.preferences.0)
        {
            let theme = Theme::of_preferences(&model.preferences.0, system);
            themed = Some((model.preferences.0.clone(), theme));
        }
        let theme = themed.as_ref().expect("the theme was just chosen").1;
        terminal
            .draw(|frame| draw(frame, model, &cursor, &theme, depth))
            .map_err(|error| format!("the terminal could not be drawn: {error}"))?;
        while let Ok(message) = receiver.try_recv() {
            dispatch(message, model, &mut cursor, client, context);
        }
        if !event::poll(POLL_INTERVAL)
            .map_err(|error| format!("the terminal's events could not be read: {error}"))?
        {
            continue;
        }
        let Event::Key(key) = event::read()
            .map_err(|error| format!("the terminal's events could not be read: {error}"))?
        else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match keys::handle(key, model, &mut cursor) {
            Outcome::Nothing => {}
            Outcome::Quit => return Ok(()),
            Outcome::Send(message) => dispatch(message, model, &mut cursor, client, context),
        }
    }
}

/// Draws the session of the request's loader, or spisor-host's own, in this terminal until the user quits.
pub fn run(request: &UiRequest) -> Result<(), String> {
    let environment = environment();
    let client = RuntimeClient::open(&request.runtime_library)?;
    let session = Session::read(&client, &environment, request.loader.as_deref())?;
    let mut model = Model::open(&client, session)?;
    if !std::io::stdout().is_terminal() {
        return Err(NO_TERMINAL.to_owned());
    }
    let (sender, receiver) = channel();
    let context = Context {
        runtime_library: request.runtime_library.clone(),
        loader: request.loader.clone(),
        environment,
        sender,
    };
    let mut terminal = ratatui::try_init().map_err(|error| {
        ratatui::restore();
        format!("the terminal could not be set up: {error}")
    })?;
    let outcome = event_loop(&mut terminal, &mut model, &client, &context, &receiver);
    ratatui::restore();
    outcome
}
