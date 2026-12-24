//! What the user asks of the model, and the long work the model hands its renderer.

use super::loader::{Chosen, Page};
use super::mapping::Target;
use super::ready::Pick;
use super::{ActionResult, Redacted, Session};
use crate::runtime_client::{InstallRequest, Installed, NavigationEntry, RunActionRequest};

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
    Cancel,
    Install {
        plugin: String,
    },
    Finished(ActionResult),
    /// An install's answer, with the session as it stands after it, which the caller reads again from C.
    Installed {
        result: Result<Installed, String>,
        session: Session,
    },
    Back,
    Show(Page),
    /// A provider's listing, answered or not.
    Listed {
        plugin: String,
        /// The round [`ListRequest`] asked in.
        round: u32,
        result: ActionResult,
    },
    /// Has a plugin's action run, on an item when it takes one, asking first and for what it needs.
    Act {
        plugin: String,
        action: String,
        item: Option<Chosen>,
    },
    /// Goes to the form of an entry that is ready to pick, or asks to get the plugin it is for.
    Pick(Pick),
    /// Takes one of the choices an answer offers in or out.
    Toggle(usize),
    /// Shows only the choices with this in their name.
    Narrow(String),
    /// Goes on with the choices taken.
    GoOn,
    /// Types what the choices lack instead.
    TypeInstead,
    /// Asks every provider again.
    Refresh,
    Confirmed,
    /// Sends the form that is filled in.
    Submit,
    /// Puts a model where the Pick page stands in the slot's chain.
    Choose(Target),
    TakeOut,
    /// Has the application's own login answer in the place of chosen models that are missing.
    StartWithOwnLogin,
    InstallProvider {
        plugin: String,
    },
    /// Asks whether the provider is to be switched off, saying what then answers.
    SwitchOff {
        plugin: String,
    },
    SwitchOn {
        plugin: String,
    },
    /// Leaves the interface for the loader's application, in the same terminal.
    Start,
    /// Leaves the interface.
    Leave,
}

/// Work too long for a renderer's drawing thread: it runs it elsewhere and answers [`Message::Finished`] for an
/// action and [`Message::Installed`] for an install; or the running action's cancel, which the renderer requests.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    None,
    RunAction(RunActionRequest),
    CancelAction,
    Install(InstallRequest),
    /// Provider listings, each answered with [`Message::Listed`] whatever becomes of the others.
    List(Vec<ListRequest>),
}

/// One provider's listing asked for in the round `round`.
#[derive(Debug, Clone, PartialEq)]
pub struct ListRequest {
    pub round: u32,
    pub run: RunActionRequest,
}
