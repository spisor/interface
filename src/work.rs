//! The long work a [`Command`](crate::model::Command) names, done the same way off either renderer's drawing thread.

use std::path::PathBuf;

use weivel_rust::host::Tree;

use crate::model::{Message, Session};
use crate::runtime_client::{
    Environment, InstallRequest, RunActionAnswer, RunActionRequest, RuntimeClient, WeivelLibraries,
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

/// A run's answer as the model takes it: C's failure when it names one, else the result it answered, `null` for none.
pub fn finished(answer: Result<RunActionAnswer, String>) -> Message {
    Message::Finished(answer.and_then(|answer| match answer.failure {
        Some(failure) => Err(failure),
        None => Ok(answer.result.unwrap_or(Tree::Null)),
    }))
}

impl Worker {
    fn client(&self) -> Result<RuntimeClient, String> {
        RuntimeClient::open_with(&self.runtime_library, &self.weivel)
    }

    /// The action run as a child process C starts, on a client of the worker's own, answered as the model takes it.
    pub fn action_finished(&self, request: &RunActionRequest) -> Message {
        finished(self.client().and_then(|client| client.run_action(request)))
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
