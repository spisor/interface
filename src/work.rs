//! The long work a [`Command`](crate::model::Command) names, done the same way off either renderer's drawing thread.

use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use weivel_rust::host::Tree;

use crate::model::{ActionResult, ListRequest, Message, Session};
use crate::runtime_client::{
    Cancel, Environment, InstallRequest, RunActionAnswer, RunActionRequest, RuntimeClient,
    WeivelLibraries,
};

/// How long a provider may take to list what it has before it is said to give no answer.
pub const LISTING_PATIENCE: Duration = Duration::from_secs(20);

/// The process's environment, each variable whose name and value are text.
pub fn environment() -> Environment {
    Environment(
        std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .collect(),
    )
}

/// What a worker needs to open a client of its own and read the session again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worker {
    pub runtime_library: PathBuf,
    pub weivel: WeivelLibraries,
    pub loader: Option<String>,
    pub environment: Environment,
}

/// A run's answer as the model takes it: cancelled when its cancel stopped it, C's failure when it names one, else the
/// result it answered, `null` for none.
pub fn finished(answer: Result<RunActionAnswer, String>) -> Message {
    Message::Finished(match answer {
        Err(failure) => ActionResult::Failed(failure),
        Ok(answer) if answer.cancelled => {
            ActionResult::Cancelled(answer.failure.unwrap_or_default())
        }
        Ok(RunActionAnswer {
            failure: Some(failure),
            ..
        }) => ActionResult::Failed(failure),
        Ok(answer) => ActionResult::Answered(answer.result.unwrap_or(Tree::Null)),
    })
}

#[derive(Default)]
struct StopState {
    requested: bool,
    cancel: Option<Cancel>,
    answered: bool,
}

/// One action's stop: requested from any thread, it cancels the run the worker holds, or the run it starts later.
#[derive(Clone, Default)]
struct Stop {
    shared: Arc<(Mutex<StopState>, Condvar)>,
}

impl Stop {
    fn state(&self) -> MutexGuard<'_, StopState> {
        self.shared
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn request(&self) {
        let mut state = self.state();
        state.requested = true;
        if let Some(cancel) = &state.cancel {
            let _ = cancel.request();
        }
    }

    fn is_answered(&self) -> bool {
        self.state().answered
    }

    fn wait_until_answered(&self) {
        let mut state = self.state();
        while !state.answered {
            state = self
                .shared
                .1
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    /// `run` given `cancel`, which a request reaches only while `run` holds it, so none reaches a cancel whose client
    /// is gone.
    fn holding<T>(&self, cancel: Cancel, run: impl FnOnce(&Cancel) -> T) -> T {
        {
            let mut state = self.state();
            if state.requested {
                let _ = cancel.request();
            }
            state.cancel = Some(cancel.clone());
        }
        let ran = run(&cancel);
        self.state().cancel = None;
        ran
    }
}

/// An action's stop as its worker holds it: dropped, whether the worker ran it or not, it marks the run answered, so
/// no quit waits on a run nothing will start.
pub struct Started {
    stop: Stop,
}

impl Drop for Started {
    fn drop(&mut self) {
        self.stop.state().answered = true;
        self.stop.shared.1.notify_all();
    }
}

#[derive(Default)]
struct ActionsState {
    running: Vec<Stop>,
    closing: bool,
}

/// Every action a worker runs, so the user's cancel, a quit or a terminal signal stops them from the thread that sees
/// it.
#[derive(Clone, Default)]
pub struct Actions {
    state: Arc<Mutex<ActionsState>>,
}

impl Actions {
    fn state(&self) -> MutexGuard<'_, ActionsState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// An action about to run, counted as running until its worker answers it; once a quit began, already cancelled,
    /// so it stops as its child starts.
    pub fn start(&self) -> Started {
        let stop = Stop::default();
        let mut state = self.state();
        if state.closing {
            stop.state().requested = true;
        }
        state.running.retain(|running| !running.is_answered());
        state.running.push(stop.clone());
        Started { stop }
    }

    pub fn cancel_all(&self) {
        for stop in self.state().running.iter() {
            stop.request();
        }
    }

    fn unanswered(&self) -> Vec<Stop> {
        self.state()
            .running
            .iter()
            .filter(|stop| !stop.is_answered())
            .cloned()
            .collect()
    }

    /// Requests every running action's cancel, and every one started from now on, and returns once none is left
    /// unanswered, each child and everything it started stopped and each result file gone.
    pub fn stop_all(&self) {
        self.state().closing = true;
        loop {
            let unanswered = self.unanswered();
            if unanswered.is_empty() {
                return;
            }
            for stop in &unanswered {
                stop.request();
            }
            for stop in &unanswered {
                stop.wait_until_answered();
            }
        }
    }
}

impl Worker {
    fn client(&self) -> Result<RuntimeClient, String> {
        RuntimeClient::open_with(&self.runtime_library, &self.weivel)
    }

    /// The action run as a child process C starts, on a client of the worker's own, under `started`'s stop, answered
    /// as the model takes it. It is never run without a cancel, since one that cannot be stopped outlives the
    /// interface.
    pub fn action_finished(&self, request: &RunActionRequest, started: Started) -> Message {
        let stop = &started.stop;
        finished(self.client().and_then(|client| {
            let cancel = client.open_cancel()?;
            stop.holding(cancel, |cancel| client.run_action(request, cancel))
        }))
    }

    /// A provider's listing, answered as [`Message::Listed`] within [`LISTING_PATIENCE`]: a provider that hangs is
    /// stopped then and said to be silent, so one broken provider never keeps the others or the user waiting.
    pub fn listed(&self, request: &ListRequest, started: Started) -> Message {
        self.listed_within(request, started, LISTING_PATIENCE)
    }

    pub fn listed_within(
        &self,
        request: &ListRequest,
        started: Started,
        patience: Duration,
    ) -> Message {
        let (done, waited) = channel::<()>();
        let stop = started.stop.clone();
        let timer = std::thread::spawn(move || {
            let silent = waited.recv_timeout(patience) == Err(RecvTimeoutError::Timeout);
            if silent {
                stop.request();
            }
            silent
        });
        let finished = self.action_finished(&request.run, started);
        drop(done);
        let silent = timer.join().unwrap_or(false);
        Message::Listed {
            plugin: request.run.plugin.clone(),
            round: request.round,
            result: match finished {
                Message::Finished(ActionResult::Cancelled(_)) if silent => ActionResult::Failed(
                    format!("it gave no answer within {} seconds", patience.as_secs()),
                ),
                Message::Finished(result) => result,
                other => ActionResult::Failed(format!("it answered {other:?}")),
            },
        }
    }

    /// The install and the session read again after it, on a client of the worker's own, answered as the model
    /// takes it.
    pub fn installed(&self, request: &InstallRequest, before: Session) -> Message {
        let client = match self.client() {
            Ok(client) => client,
            Err(failure) => {
                return Message::Installed {
                    result: Err(failure),
                    session: before,
                };
            }
        };
        let result = client.install(request);
        match Session::read(&client, &self.environment.0, self.loader.as_deref()) {
            Ok(session) => Message::Installed { result, session },
            Err(failure) => Message::Installed {
                result: Err(format!(
                    "the session could not be read again after the install: {failure}"
                )),
                session: before,
            },
        }
    }
}
