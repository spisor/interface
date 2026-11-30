//! The terminal renderer: the model drawn with ratatui on crossterm, driven by key events, long work on a thread of
//! its own.

mod draw;
pub mod keys;

use std::io::IsTerminal;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use weivel_rust::host::Tree;

pub use draw::draw;
use keys::Outcome;

use crate::command_line::UiRequest;
use crate::model::{Command, Message, Model, Session};
use crate::presentation::Editing;
use crate::runtime_client::{RuntimeClient, WeivelLibraries};
use crate::signals::{end_after, stop_actions_on_signal};
use crate::theme::{ColourDepth, Theme, terminal_scheme};
use crate::work::{Actions, Worker, environment};

pub const NO_TERMINAL: &str =
    "the terminal interface needs a terminal, and standard output is not one";
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// What the terminal shows beyond the model: the row the cursor is on, and a field being typed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cursor {
    pub selected: usize,
    pub editing: Option<Editing>,
}

struct Context {
    worker: Worker,
    sender: Sender<Message>,
    actions: Actions,
}

fn take(command: Command, model: &Model, context: &Context) {
    match command {
        Command::None => {}
        Command::RunAction(request) => {
            let worker = context.worker.clone();
            let sender = context.sender.clone();
            let stop = context.actions.start();
            std::thread::spawn(move || {
                let _ = sender.send(worker.action_finished(&request, &stop));
            });
        }
        Command::CancelAction => context.actions.cancel_all(),
        Command::Install(request) => {
            let worker = context.worker.clone();
            let sender = context.sender.clone();
            let before = model.session().clone();
            std::thread::spawn(move || {
                let _ = sender.send(worker.installed(&request, before));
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
    let depth = ColourDepth::of_terminal(model.session().no_color, |name| std::env::var_os(name));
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
    let weivel = WeivelLibraries::beside_the_program()?;
    let client = RuntimeClient::open_with(&request.runtime_library, &weivel)?;
    let session = Session::read(&client, &environment.0, request.loader.as_deref())?;
    let mut model = Model::open(&client, session)?;
    if !std::io::stdout().is_terminal() {
        return Err(NO_TERMINAL.to_owned());
    }
    let (sender, receiver) = channel();
    let actions = Actions::default();
    stop_actions_on_signal(actions.clone(), |signal| {
        ratatui::restore();
        end_after(signal);
    })?;
    let context = Context {
        worker: Worker {
            runtime_library: request.runtime_library.clone(),
            weivel,
            loader: request.loader.clone(),
            environment,
        },
        sender,
        actions,
    };
    let mut terminal = ratatui::try_init().map_err(|error| {
        ratatui::restore();
        format!("the terminal could not be set up: {error}")
    })?;
    let outcome = event_loop(&mut terminal, &mut model, &client, &context, &receiver);
    ratatui::restore();
    context.actions.stop_all();
    outcome
}
