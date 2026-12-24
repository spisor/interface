//! What a plugin's manifest says of itself and its actions, and what its listing action answers, as C's CONTENT.md
//! gives both shapes. C refused a manifest of another shape already, so what is read here is only taken apart.

use weivel_rust::host::Tree;

use crate::runtime_client::{FieldDeclaration, FieldKind};

pub fn member<'a>(tree: &'a Tree, name: &str) -> Option<&'a Tree> {
    match tree {
        Tree::Record(members) => members
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value),
        _ => None,
    }
}

pub fn text<'a>(tree: &'a Tree, name: &str) -> Option<&'a str> {
    match member(tree, name) {
        Some(Tree::Text(text)) if !text.is_empty() => Some(text),
        _ => None,
    }
}

fn owned(tree: &Tree, name: &str) -> Option<String> {
    text(tree, name).map(str::to_owned)
}

fn items(tree: Option<&Tree>) -> &[Tree] {
    match tree {
        Some(Tree::List(items)) => items,
        _ => &[],
    }
}

fn texts(tree: Option<&Tree>) -> Vec<String> {
    items(tree)
        .iter()
        .filter_map(|item| match item {
            Tree::Text(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// What people call the plugin `description` describes: its display name, else its id.
pub fn plugin_name(description: &Tree) -> String {
    owned(description, "displayName")
        .or_else(|| owned(description, "id"))
        .unwrap_or_default()
}

pub fn provides(description: &Tree, capability: &str) -> bool {
    let provided = member(description, "capabilities").and_then(|all| member(all, "provides"));
    texts(provided).iter().any(|name| name == capability)
}

/// Whether a catalog's row states that its plugin provides `capability`.
pub fn states_capability(row: &Tree, capability: &str) -> bool {
    texts(member(row, "provides"))
        .iter()
        .any(|name| name == capability)
}

pub fn setting_count(description: &Tree) -> usize {
    match member(description, "settings") {
        Some(Tree::Record(settings)) => settings.len(),
        _ => 0,
    }
}

/// Whether the user switched the plugin of a session's row off.
pub fn is_switched_off(row: &Tree) -> bool {
    member(row, "switchedOff") == Some(&Tree::Boolean(true))
}

/// Whether `description` calls its setting `key` one few users need.
pub fn is_advanced(description: &Tree, key: &str) -> bool {
    member(description, "settings")
        .and_then(|settings| member(settings, key))
        .and_then(|setting| member(setting, "advanced"))
        == Some(&Tree::Boolean(true))
}

/// One thing an action takes: how it is asked for, what helps to answer, and whether it may be left out.
#[derive(Debug, Clone, PartialEq)]
pub struct Input {
    pub declaration: FieldDeclaration,
    pub help: Option<String>,
    pub optional: bool,
    /// Whether only the action's own answer asks for it.
    pub asked: bool,
}

/// A page that helps, such as where a key is made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub label: String,
    pub url: String,
}

/// What a user can pick for an action instead of typing its inputs.
#[derive(Debug, Clone, PartialEq)]
pub struct Ready {
    pub id: String,
    pub label: String,
    pub said: Option<String>,
    /// What the user is told before giving anything.
    pub notes: Vec<String>,
    pub link: Option<Link>,
    /// The inputs it gives.
    pub gives: Vec<(String, Tree)>,
    /// The inputs it has no use for.
    pub without: Vec<String>,
}

impl Ready {
    /// The text it gives for `input`.
    pub fn given_text(&self, input: &str) -> Option<&str> {
        self.gives.iter().find_map(|(name, value)| match value {
            Tree::Text(text) if name == input => Some(text.as_str()),
            _ => None,
        })
    }

    /// Whether the user has to give `input` all the same.
    pub fn leaves_open(&self, input: &str) -> bool {
        !self.gives.iter().any(|(name, _)| name == input)
            && !self.without.iter().any(|name| name == input)
    }
}

/// An entry as a catalog tells it of a plugin that is not on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadyInShort {
    pub action: String,
    pub id: String,
    pub label: String,
    pub said: Option<String>,
}

/// One action a plugin declares, as an interface offers it.
#[derive(Debug, Clone, PartialEq)]
pub struct Declared {
    pub id: String,
    pub label: String,
    /// What the user is told while its inputs are asked for.
    pub note: Option<String>,
    pub confirm: Option<String>,
    pub danger: bool,
    /// Whether it answers the plugin's items.
    pub lists: bool,
    /// The input that takes the id of the item it runs on, none for an action that stands on its own.
    pub item: Option<String>,
    /// The states of an item it is offered for, every one when there are none.
    pub states: Vec<String>,
    pub inputs: Vec<Input>,
    /// Whether it changes a setting of its plugin before its call.
    pub changes_a_setting: bool,
    /// Whether that change takes the item out.
    pub takes_out: bool,
    /// The input that names the item that change adds.
    pub named_by: Option<String>,
    pub ready: Vec<Ready>,
    /// Why nothing is ready though the plugin has a list of it.
    pub ready_problem: Option<String>,
    /// The input that takes the id of the entry picked of them.
    pub ready_input: Option<String>,
}

fn input_of(name: &str, declaration: &Tree) -> Input {
    Input {
        declaration: FieldDeclaration {
            key: name.to_owned(),
            label: owned(declaration, "label"),
            kind: match text(declaration, "type") {
                Some("secret") => FieldKind::Secret,
                Some("choice") => FieldKind::Choice,
                Some("list") => FieldKind::List,
                _ => FieldKind::Text,
            },
            choices: texts(member(declaration, "choices")),
            default: None,
        },
        help: owned(declaration, "help"),
        optional: is_set(declaration, "optional"),
        asked: is_set(declaration, "asked"),
    }
}

fn is_set(tree: &Tree, name: &str) -> bool {
    member(tree, name) == Some(&Tree::Boolean(true))
}

fn link_of(tree: &Tree) -> Option<Link> {
    Some(Link {
        label: owned(tree, "label")?,
        url: owned(tree, "url")?,
    })
}

fn ready_of(entry: &Tree) -> Option<Ready> {
    Some(Ready {
        id: owned(entry, "id")?,
        label: owned(entry, "label")?,
        said: owned(entry, "said"),
        notes: texts(member(entry, "notes")),
        link: member(entry, "link").and_then(link_of),
        gives: match member(entry, "input") {
            Some(Tree::Record(gives)) => gives.clone(),
            _ => Vec::new(),
        },
        without: texts(member(entry, "withoutInputs")),
    })
}

/// What is ready to pick in the plugin of a session's row.
pub fn ready_in_short(row: &Tree) -> Vec<ReadyInShort> {
    items(member(row, "ready"))
        .iter()
        .filter_map(|entry| {
            Some(ReadyInShort {
                action: owned(entry, "action")?,
                id: owned(entry, "id")?,
                label: owned(entry, "label")?,
                said: owned(entry, "said"),
            })
        })
        .collect()
}

/// The input that names what an action's change adds: the one its first member takes.
fn named_by(action: &Tree) -> Option<String> {
    match member(member(action, "setting")?, "add")? {
        Tree::Record(members) => match members.first() {
            Some((_, Tree::Text(input))) => Some(input.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn action_of(id: &str, action: &Tree) -> Declared {
    Declared {
        id: id.to_owned(),
        label: owned(action, "label").unwrap_or_else(|| id.to_owned()),
        note: owned(action, "note"),
        confirm: owned(action, "confirm"),
        danger: text(action, "tone") == Some("danger"),
        lists: text(action, "answers") == Some("items"),
        item: owned(action, "item"),
        states: texts(member(action, "states")),
        inputs: match member(action, "inputs") {
            Some(Tree::Record(inputs)) => inputs
                .iter()
                .map(|(name, declaration)| input_of(name, declaration))
                .collect(),
            _ => Vec::new(),
        },
        changes_a_setting: member(action, "setting").is_some(),
        takes_out: member(action, "setting")
            .is_some_and(|setting| member(setting, "remove").is_some()),
        named_by: named_by(action),
        ready: member(action, "ready").map_or_else(Vec::new, |ready| {
            items(member(ready, "entries"))
                .iter()
                .filter_map(ready_of)
                .collect()
        }),
        ready_problem: member(action, "ready").and_then(|ready| owned(ready, "problem")),
        ready_input: member(action, "ready").and_then(|ready| owned(ready, "input")),
    }
}

/// The actions `description` declares, in its order.
pub fn actions(description: &Tree) -> Vec<Declared> {
    match member(description, "actions") {
        Some(Tree::Record(actions)) => actions
            .iter()
            .map(|(id, action)| action_of(id, action))
            .collect(),
        _ => Vec::new(),
    }
}

/// How an item of a plugin stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemState {
    Ready,
    Limited,
    Paused,
    Problem,
    Unused,
    /// One this program does not know, shown by what the plugin says of it.
    Other,
}

impl ItemState {
    fn of(name: &str) -> ItemState {
        match name {
            "ready" => ItemState::Ready,
            "limited" => ItemState::Limited,
            "paused" => ItemState::Paused,
            "problem" => ItemState::Problem,
            "unused" => ItemState::Unused,
            _ => ItemState::Other,
        }
    }
}

/// One thing a plugin manages, such as an account.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub label: String,
    pub state: ItemState,
    pub state_name: String,
    pub said: Option<String>,
    /// When its limit ends, in milliseconds since the Unix epoch.
    pub until: Option<f64>,
    pub fix: Option<String>,
}

/// A model a provider offers under its own id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub id: String,
    pub name: String,
    /// The one item that serves it, none when any of them can.
    pub item: Option<String>,
}

/// What a plugin's listing action answered.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Items {
    /// The name its models are mapped under.
    pub provider: Option<String>,
    pub items: Vec<Item>,
    pub models: Vec<Offered>,
}

fn item_of(tree: &Tree) -> Option<Item> {
    let id = owned(tree, "id")?;
    let state_name = owned(tree, "state").unwrap_or_default();
    Some(Item {
        label: owned(tree, "label").unwrap_or_else(|| id.clone()),
        state: ItemState::of(&state_name),
        state_name,
        said: owned(tree, "said"),
        until: match member(tree, "until") {
            Some(Tree::Number(until)) => Some(*until),
            _ => None,
        },
        fix: owned(tree, "fix"),
        id,
    })
}

fn offered(tree: &Tree) -> Option<Offered> {
    let id = owned(tree, "id")?;
    Some(Offered {
        name: owned(tree, "name").unwrap_or_else(|| id.clone()),
        item: owned(tree, "item"),
        id,
    })
}

/// The items `answer` lists, none when it is no listing.
pub fn listed(answer: &Tree) -> Option<Items> {
    let Some(Tree::List(listed)) = member(answer, "items") else {
        return None;
    };
    Some(Items {
        provider: owned(answer, "provider"),
        items: listed.iter().filter_map(item_of).collect(),
        models: items(member(answer, "models"))
            .iter()
            .filter_map(offered)
            .collect(),
    })
}

/// One choice an action's answer offers, whose value its input takes as it stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub value: Tree,
    pub label: String,
    pub said: Option<String>,
    /// Whether it is chosen to begin with.
    pub marked: bool,
}

fn offer_of(tree: &Tree) -> Option<Offer> {
    Some(Offer {
        value: member(tree, "value")?.clone(),
        label: owned(tree, "label")?,
        said: owned(tree, "said"),
        marked: is_set(tree, "marked"),
    })
}

/// The one more thing an action's answer asks for before it can finish.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub input: String,
    pub say: String,
    pub url: Option<String>,
    /// What the user picks from, none to type it.
    pub choices: Vec<Offer>,
}

pub fn asked(answer: &Tree) -> Option<Asked> {
    let ask = member(answer, "ask")?;
    Some(Asked {
        input: owned(ask, "input")?,
        say: owned(ask, "say").unwrap_or_default(),
        url: owned(ask, "url"),
        choices: items(member(ask, "choices"))
            .iter()
            .filter_map(offer_of)
            .collect(),
    })
}
