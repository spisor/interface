//! What the user asks of the model, and the long work the model hands its renderer.

use weivel_rust::host::Tree;

use super::{Redacted, Session};
use crate::runtime_client::{InstallRequest, Installed, NavigationEntry};

#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Open(NavigationEntry),
    /// An edit of one field, its value redacted in Debug output whichever field it is, since a renderer that logs
    /// messages cannot tell a secret field from another.
    Edit {
        field: String,
        value: Redacted,
    },
    Save,
    Run,
    Install {
        plugin: String,
    },
    Finished(Result<Tree, String>),
    /// An install's answer, with the session as it stands after it, which the caller reads again from C.
    Installed {
        result: Result<Installed, String>,
        session: Session,
    },
    Back,
}

/// Work too long for a renderer's drawing thread: it runs it elsewhere and answers [`Message::Finished`] for an
/// action and [`Message::Installed`] for an install.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    None,
    RunAction {
        plugin: String,
        action: String,
        input: Tree,
    },
    Install(InstallRequest),
}
