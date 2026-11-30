//! The long work a [`Command`](crate::model::Command) names, done the same way off either renderer's drawing thread.

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use weivel_rust::host::Tree;

use crate::model::{ActionResult, Message, Session};
use crate::runtime_client::{
    Cancel, Environment, InstallRequest, RunActionAnswer, RunActionRequest, RuntimeClient,
    WeivelLibraries,
};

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
pub struct Stop {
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

/// Marks its stop answered when dropped, on every path out of a run.
struct Answering<'a>(&'a Stop);

impl Drop for Answering<'_> {
    fn drop(&mut self) {
        self.0.state().answered = true;
        self.0.shared.1.notify_all();
    }
}

/// Every action a worker runs, so the user's cancel, a quit or a terminal signal stops them from the thread that sees
/// it.
#[derive(Clone, Default)]
pub struct Actions {
    running: Arc<Mutex<Vec<Stop>>>,
}

impl Actions {
    fn running(&self) -> MutexGuard<'_, Vec<Stop>> {
        self.running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The stop of an action about to run, which counts as running until the worker given it has answered.
    pub fn start(&self) -> Stop {
        let stop = Stop::default();
        let mut running = self.running();
        running.retain(|running| !running.is_answered());
        running.push(stop.clone());
        stop
    }

    /// Requests every running action's cancel.
    pub fn cancel_all(&self) {
        for stop in self.running().iter() {
            stop.request();
        }
    }

    /// Requests every running action's cancel and returns once each run has answered, its child and everything the
    /// child started stopped and its result file gone.
    pub fn stop_all(&self) {
        let running: Vec<Stop> = self.running().clone();
        for stop in &running {
            stop.request();
        }
        for stop in &running {
            stop.wait_until_answered();
        }
    }
}

impl Worker {
    fn client(&self) -> Result<RuntimeClient, String> {
        RuntimeClient::open_with(&self.runtime_library, &self.weivel)
    }

    /// The action run as a child process C starts, on a client of the worker's own, under `stop`, answered as the
    /// model takes it. It is never run without a cancel, since one that cannot be stopped outlives the interface.
    pub fn action_finished(&self, request: &RunActionRequest, stop: &Stop) -> Message {
        let _answering = Answering(stop);
        finished(self.client().and_then(|client| {
            let cancel = client.open_cancel()?;
            stop.holding(cancel, |cancel| client.run_action(request, cancel))
        }))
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
