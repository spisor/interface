//! The screens the model shows, each built from C's answers.

use std::fmt;

use weivel_rust::host::Tree;

use super::loader::{Confirmation, Form, Page};
use super::ready::Choosing;
use crate::runtime_client::{FieldDeclaration, PluginRow};

/// A value the user typed into a secret field, which its Debug output never shows.
#[derive(Clone, PartialEq)]
pub struct Redacted(pub Tree);

impl fmt::Debug for Redacted {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Redacted")
    }
}

/// What a field holds. A secret's stored value is never read into the model, so its field knows only what this
/// screen typed or saved.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    Plain(Option<Tree>),
    SecretUnread,
    SecretEdited(Redacted),
    SecretSaved,
    SecretRemoved,
}

/// One setting's field: what C declared of it, what it holds, and whether the user changed it since the last save.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub declaration: FieldDeclaration,
    pub value: FieldValue,
    pub edited: bool,
    /// Whether few users need it, so it stands below the others.
    pub advanced: bool,
}

/// How a declared action's run ended; a cancelled one with what C said of its stop.
#[derive(Debug, Clone, PartialEq)]
pub enum ActionResult {
    Answered(Tree),
    Failed(String),
    Cancelled(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Screen {
    Navigation,
    Settings {
        plugin: String,
        title: String,
        fields: Vec<Field>,
    },
    Action {
        plugin: String,
        action: String,
        title: Option<String>,
        result: Option<ActionResult>,
    },
    Plugins {
        title: String,
        rows: Vec<PluginRow>,
    },
    /// A page of a loader's home.
    Page(Page),
    Form(Form),
    /// The choices an action's answer offers.
    Choosing(Choosing),
    Confirm(Confirmation),
}
