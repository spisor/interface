//! The terminal: the model drawn with ratatui on crossterm, driven by key events, long work on a thread of
//! its own.

mod draw;
pub mod keys;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ratatui::crossterm::event::{self, Event};
use terminal_pages::paste::{Arrivals, Arrived, drop_the_rest};
use terminal_pages::signals;
use terminal_pages::stage::{self, Drawing, NO_TERMINAL, Stage};
use terminal_pages::theme::{ColourDepth, terminal_scheme};
use terminal_pages::typing::{Editing, wipe};
use weivel_rust::host::Tree;

pub use draw::draw;
use keys::Outcome;

use crate::browser::browse;
use crate::command_line::UiRequest;
use crate::model::{Choosing, Command, Left, Message, Model, Screen, Session};
use crate::presentation::{editing_text, title_of};
use crate::runtime_client::{FieldKind, RuntimeClient, WeivelLibraries};
use crate::theme::{Themed, of_preferences};
use crate::work::{Actions, Worker, environment};

const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// What the terminal shows beyond the model: the row the cursor is on, and a field being typed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cursor {
    pub selected: usize,
    pub editing: Option<Editing>,
    /// Whether the user was told that leaving the settings drops what is not saved.
    pub warned: bool,
    /// The rows the screens under this one are returned to at.
    pub under: Vec<usize>,
}

/// What tells one screen of the model from another, so the cursor starts anew on each.
type Place = (usize, String, Option<String>);

fn place_of(model: &Model) -> Place {
    let asked = match &model.screen {
        Screen::Form(form) | Screen::Choosing(Choosing { form, .. }) => {
            form.asked.as_ref().map(|asked| asked.input.clone())
        }
        _ => None,
    };
    (model.depth(), title_of(model), asked)
}

impl Cursor {
    /// Follows the model from the screen at `before` to the one it shows now: to the top of a new screen, and back to
    /// the row it left on one it returns to.
    fn follow(&mut self, before: &Place, model: &Model) {
        let now = place_of(model);
        if now == *before {
            return;
        }
        self.editing = None;
        self.warned = false;
        if now.0 > before.0 {
            self.under.push(self.selected);
            self.selected = 0;
        } else if now.0 < before.0 {
            let left = self.under.get(now.0).copied();
            self.under.truncate(now.0);
            self.selected = left.unwrap_or(0);
        } else {
            self.selected = 0;
        }
    }

    /// Hands `message` to the model and follows it to the screen it then shows.
    pub fn send(&mut self, model: &mut Model, message: Message, client: &RuntimeClient) -> Command {
        let before = place_of(model);
        let command = model.update(message, client);
        self.follow(&before, model);
        command
    }

    /// Starts the typing of the form's field the cursor stands on.
    pub fn settle(&mut self, model: &Model) {
        if let Screen::Form(form) = &model.screen {
            self.selected = self.selected.min(form.fields.len());
            if self.editing.is_none()
                && let Some(field) = form.fields.get(self.selected)
                && field.declaration.kind != FieldKind::Choice
            {
                let key = field.declaration.key.clone();
                self.editing = Some(Editing::new(key, editing_text(field)));
            }
        }
    }
}

/// The terminal's long work: each command run on a thread of its own, its answer sent back to the event loop.
#[derive(Clone)]
pub struct Work {
    pub worker: Worker,
    pub sender: Sender<Message>,
    pub actions: Actions,
}

impl Work {
    pub fn take(&self, command: Command, model: &Model) {
        match command {
            Command::None => {}
            Command::RunAction(request) => {
                let worker = self.worker.clone();
                let sender = self.sender.clone();
                let started = self.actions.start();
                std::thread::spawn(move || {
                    let _ = sender.send(worker.action_finished(&request, started));
                });
            }
            Command::List(requests) => {
                for request in requests {
                    let worker = self.worker.clone();
                    let sender = self.sender.clone();
                    let started = self.actions.start();
                    std::thread::spawn(move || {
                        let _ = sender.send(worker.listed(&request, started));
                    });
                }
            }
            Command::CancelAction => self.actions.cancel_all(),
            Command::Install(request) => {
                let worker = self.worker.clone();
                let sender = self.sender.clone();
                let before = model.session().clone();
                std::thread::spawn(move || {
                    let _ = sender.send(worker.installed(&request, before));
                });
            }
        }
    }
}

/// `session`'s answer, once every action `work` started was stopped.
pub fn run_until_quit<T>(work: &Work, session: impl FnOnce() -> T) -> T {
    let ran = session();
    work.actions.stop_all();
    ran
}

fn dispatch(
    message: Message,
    model: &mut Model,
    cursor: &mut Cursor,
    client: &RuntimeClient,
    work: &Work,
) {
    let command = cursor.send(model, message, client);
    work.take(command, model);
}

fn next_event(wait: Duration) -> std::io::Result<Option<Event>> {
    event::poll(wait)?.then(event::read).transpose()
}

fn event_loop(
    terminal: &mut Drawing,
    model: &mut Model,
    client: &RuntimeClient,
    work: &Work,
    receiver: &Receiver<Message>,
    screen: &Mutex<()>,
) -> Result<Left, String> {
    let depth = ColourDepth::of_terminal(model.session().no_color, |name| std::env::var_os(name));
    let system = terminal_scheme(|name| std::env::var_os(name));
    let mut cursor = Cursor::default();
    let mut arrivals = Arrivals::new(cfg!(windows));
    let mut themed: Option<(Tree, Themed)> = None;
    loop {
        if themed
            .as_ref()
            .is_none_or(|(preferences, _)| *preferences != model.preferences.0)
        {
            let theme = of_preferences(&model.preferences.0, system);
            themed = Some((model.preferences.0.clone(), theme));
        }
        let theme = themed.as_ref().expect("the theme was just chosen").1;
        cursor.settle(model);
        {
            let _drawing = screen.lock().unwrap_or_else(PoisonError::into_inner);
            terminal
                .draw(|frame| draw(frame, model, &cursor, &theme, depth))
                .map_err(|error| format!("the terminal could not be drawn: {error}"))?;
        }
        while let Ok(message) = receiver.try_recv() {
            dispatch(message, model, &mut cursor, client, work);
        }
        let arrived = arrivals
            .next(POLL_INTERVAL, &mut next_event)
            .map_err(|error| format!("the terminal's events could not be read: {error}"))?;
        let outcome = match arrived {
            None => continue,
            Some(Arrived::Key(key)) => keys::handle(key, model, &mut cursor),
            Some(Arrived::Paste(mut text)) => {
                keys::paste(&text, model, &mut cursor);
                wipe(&mut text);
                Outcome::Nothing
            }
            Some(Arrived::Other) => Outcome::Nothing,
        };
        match outcome {
            Outcome::Nothing => {}
            Outcome::Quit => return Ok(Left::Quit),
            Outcome::Browse(address) => browse(&address),
            Outcome::Send(message) => dispatch(message, model, &mut cursor, client, work),
        }
        if let Some(left) = model.left {
            return Ok(left);
        }
    }
}

/// On a terminal's signal, stops every action `actions` holds and then calls `then` with the signal, whose job is to
/// end the interface. A POSIX action leads a process group of its own, so the signal that ends the interface never
/// reaches it, and a Windows action runs in a job of its own that the interface's end leaves running.
pub fn stop_actions_on_signal(
    actions: Actions,
    then: impl Fn(i32) + Send + Sync + 'static,
) -> Result<signals::Taken, String> {
    signals::take(
        |_| {},
        move |signal| {
            actions.stop_all();
            then(signal);
        },
    )
}

/// Draws the session of the request's loader, or spisor-host's own, in this terminal until the user leaves, and answers
/// how.
pub fn run(request: &UiRequest) -> Result<Left, String> {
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
    if !stage::is_there() {
        return Err(NO_TERMINAL.to_owned());
    }
    let (sender, receiver) = channel();
    let actions = Actions::default();
    let screen = Arc::new(Mutex::new(()));
    let restored_by_the_signal = Arc::clone(&screen);
    let _signals = stop_actions_on_signal(actions.clone(), move |signal| {
        let _drawing = restored_by_the_signal
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        stage::put_back();
        signals::end_after(signal);
    })?;
    let work = Work {
        worker: Worker {
            runtime_library: request.runtime_library.clone(),
            weivel,
            loader: request.loader.clone(),
            environment,
        },
        sender,
        actions,
    };
    stage::put_back_on_panic();
    let mut stage = Stage::take()?;
    if model.session().loader.is_some() {
        if let Some(page) = request.screen.clone() {
            model.open_on(page, &client);
        }
        let listings = model.list_all();
        work.take(listings, &model);
    }
    run_until_quit(&work, || {
        let outcome = event_loop(
            &mut stage.drawing,
            &mut model,
            &client,
            &work,
            &receiver,
            &screen,
        );
        drop_the_rest(&mut next_event);
        let _drawing = screen.lock().unwrap_or_else(PoisonError::into_inner);
        stage::put_back();
        outcome
    })
}
