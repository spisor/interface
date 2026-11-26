//! The screens the model shows, each built from C's answers.

use weivel_rust::host::Tree;

use crate::runtime_client::{FieldDeclaration, PluginRow};

/// One setting's field: what C declared of it, the value config holds for it, and whether the user changed it.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub declaration: FieldDeclaration,
    pub value: Option<Tree>,
    pub edited: bool,
}

/// How a declared action's run ended.
#[derive(Debug, Clone, PartialEq)]
pub enum ActionResult {
    Answered(Tree),
    Failed(String),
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
}
