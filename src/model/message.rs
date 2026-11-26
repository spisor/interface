//! What the user asks of the model, and the long work the model hands its renderer.

use weivel_rust::host::Tree;

use crate::runtime_client::{InstallRequest, Installed, NavigationEntry};

#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Open(NavigationEntry),
    Edit { field: String, value: Tree },
    Save,
    Run,
    Install { plugin: String },
    Finished(Result<Tree, String>),
    Installed(Result<Installed, String>),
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
