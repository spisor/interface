//! The long work a [`Command`](crate::model::Command) names, done the same way off either renderer's drawing thread.

use std::path::PathBuf;

use crate::model::{Message, Session};
use crate::runtime_client::{InstallRequest, RuntimeClient};

pub const NO_CHILD_START: &str = "running an action needs runtime's child start, which this build of the interface does not have yet";

/// The process's environment, each variable whose name and value are text.
pub fn environment() -> Vec<(String, String)> {
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}

/// What a worker needs to open a client of its own and read the session again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worker {
    pub runtime_library: PathBuf,
    pub loader: Option<String>,
    pub environment: Vec<(String, String)>,
}

impl Worker {
    /// How an action's run ends, until runtime's child start exists.
    pub fn action_finished(&self) -> Message {
        Message::Finished(Err(NO_CHILD_START.to_owned()))
    }

    /// The install and the session read again after it, on a client of the worker's own, answered as the model
    /// takes it.
    pub fn installed(&self, request: &InstallRequest, before: Session) -> Message {
        let client = match RuntimeClient::open(&self.runtime_library) {
            Ok(client) => client,
            Err(failure) => {
                return Message::Installed {
                    result: Err(failure),
                    session: before,
                };
            }
        };
        let result = client.install(request);
        match Session::read(&client, &self.environment, self.loader.as_deref()) {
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
