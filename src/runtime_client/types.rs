//! What runtime's answers mean, each fact C decides a field, and the facts a caller hands C in.

use std::fmt;

use weivel_rust::host::Tree;

/// What a navigation entry or a screen is, a `runtime_ui_kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    View,
    Settings,
    Action,
    Host,
}

/// One navigation entry as `ui.navigation` answers it; `plugin` is none only for the host's own screen.
#[derive(Debug, Clone, PartialEq)]
pub struct NavigationEntry {
    pub plugin: Option<String>,
    pub kind: EntryKind,
    pub id: String,
    pub title: Option<String>,
    pub pinned: bool,
}

impl NavigationEntry {
    /// The host's own Plugins screen, which `plugin_list` answers and no plugin declares.
    pub fn plugins_screen() -> NavigationEntry {
        NavigationEntry {
            plugin: None,
            kind: EntryKind::Host,
            id: "plugins".to_owned(),
            title: None,
            pinned: false,
        }
    }
}

/// The entries in the order every host lists them, and the user's ui preferences, a record.
#[derive(Debug, Clone, PartialEq)]
pub struct Navigation {
    pub entries: Vec<NavigationEntry>,
    pub preferences: Tree,
}

/// What a setting's field edits, a `runtime_ui_field_kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Secret,
    Number,
    Toggle,
    Choice,
    MultiChoice,
    Path,
    List,
    KeyValue,
    Structured,
}

/// One field of a settings view: the setting's key, its label, its type, its choices and its default.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldDeclaration {
    pub key: String,
    pub label: Option<String>,
    pub kind: FieldKind,
    pub choices: Vec<String>,
    pub default: Option<Tree>,
}

/// The view that edits a plugin's settings, its fields in the order C lists them.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsView {
    pub title: String,
    pub fields: Vec<FieldDeclaration>,
}

/// Which settings file a declaration writes, a `runtime_settings_layer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsLayer {
    Default,
    Application,
    Portable,
}

/// One setting a plugin declares, as `runtime_setting_declaration` carries it, its choices and shape what config's set
/// checks a value against.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingDeclaration {
    pub key: String,
    pub kind: Option<String>,
    pub layer: SettingsLayer,
    pub choices: Option<Tree>,
    pub shape: Option<Tree>,
    /// Whether config tells its loss from never having been set.
    pub is_remembered: bool,
}

/// What config tells the user of a setting as it stands, as a clause with what to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingNote {
    pub said: String,
    /// Whether the setting is lost: it holds nothing, though it did and nobody emptied it.
    pub is_lost: bool,
}

/// Where secrets live, as places' resolve answers them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretPlaces {
    pub secrets_file: String,
    pub force_file_store: bool,
}

/// The plugin whose settings config reads and writes, as `runtime_config_plugin` carries it.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigPlugin {
    pub home: String,
    pub names: Option<Tree>,
    pub portable: Option<String>,
    pub plugin: String,
    pub config: Option<Tree>,
    pub settings: Vec<SettingDeclaration>,
    pub places: Option<SecretPlaces>,
    /// The manifest's access list, by which config keeps a setting naming what the plugin may reach apart.
    pub access: Option<Tree>,
}

/// Every place as places' resolve answers it for an environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    pub home: String,
    pub portable: String,
    pub state: String,
    pub cache: String,
    pub secrets: SecretPlaces,
}

/// The three groups the host's Plugins screen lists, each a list of records with a text `id`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PluginGroups {
    pub installed: Vec<Tree>,
    pub detected: Vec<Tree>,
    pub available: Vec<Tree>,
}

/// A row's group, a `runtime_list_state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListState {
    Installed,
    Detected,
    Available,
}

/// One row of the host's Plugins screen, each fact C decides a field and the caller's row as it was given.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginRow {
    pub id: String,
    pub state: ListState,
    pub unavailable: bool,
    pub install: bool,
    pub row: Tree,
}

/// The host's own Plugins screen.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginList {
    pub title: String,
    pub rows: Vec<PluginRow>,
}

/// Where a catalog source's index is read from, a `runtime_catalog_source_kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogSourceKind {
    Local,
    Https,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogSource {
    pub kind: CatalogSourceKind,
    pub location: String,
}

/// An install of the plugins `requested`: for `host` alone, or, with none, of the ecosystem the sources describe with
/// them beside its defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallRequest {
    pub sources: Vec<CatalogSource>,
    pub portable: String,
    pub state: String,
    pub cache: String,
    pub environment: Environment,
    pub requested: Vec<String>,
    pub host: Option<String>,
    pub platform: Option<String>,
}

/// An enabled plugin the home cannot draw, or the catalog when no source yields one, as `ui.session` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub id: String,
    pub version: Option<String>,
    pub detail: String,
    pub fix: Option<String>,
}

/// One plugin a host runs, as `ui.session` answers it.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionAnswerPlugin {
    pub id: String,
    pub version: String,
    pub description: Tree,
    pub config: ConfigPlugin,
}

/// What `ui.session` answers a host's home from.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionAnswer {
    pub host: String,
    pub plugins: Vec<SessionAnswerPlugin>,
    pub ui: Tree,
    pub groups: PluginGroups,
    pub problems: Vec<Problem>,
    pub sources: Vec<CatalogSource>,
    /// Whether the environment the session was read in asks for no colour, as C decides it for every colour it draws.
    pub no_color: bool,
    /// What a loader says of its application, none for a host that is none.
    pub loader: Option<LoaderFacts>,
}

/// Where the models an application asks for are mapped: the front door's setting holding the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelMapPlace {
    pub front_door: String,
    pub setting: String,
}

/// What a loader says of its application, as `ui.session` answers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderFacts {
    pub application: String,
    pub provider_capability: Option<String>,
    pub model_map: Option<ModelMapPlace>,
    /// What the application asks for by name, each to be mapped to models.
    pub slots: Vec<String>,
    /// What the application's own login is called, none when a map cannot name it.
    pub own_login: Option<String>,
    /// Whether a conversation on that login is shortened for a model that stands beside it.
    pub is_shortened: bool,
}

/// An item an install could not install, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unavailable {
    pub id: String,
    pub detail: Option<String>,
    pub fix: Option<String>,
}

/// What an install did: the items it installed as id and version, the plugins it enabled and what was unavailable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub installed: Vec<(String, String)>,
    pub enabled: Vec<String>,
    pub unavailable: Vec<Unavailable>,
}

/// Variables C or a child is given, each name with its value. Its Debug output shows the names alone, since a value
/// can be a secret.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Environment(pub Vec<(String, String)>);

impl fmt::Debug for Environment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Environment")?;
        formatter
            .debug_list()
            .entries(self.0.iter().map(|(name, _)| name))
            .finish()
    }
}

/// One declared action to run as a child process C starts: `loader`'s `plugin` running `action` with `input`, in
/// `environment`, whose places `cache` and `state` are as places' resolve answered them for it.
#[derive(Debug, Clone, PartialEq)]
pub struct RunActionRequest {
    pub cache: String,
    pub state: String,
    pub environment: Environment,
    pub loader: String,
    pub plugin: String,
    pub action: String,
    pub input: Tree,
    /// What the user agreed to have changed of what the plugin may reach, as [`Reach`] names it.
    pub approved_reach: Option<String>,
}

/// What an action's run changes of what its plugin may reach: the addresses, and whether it adds or takes them out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reach {
    pub places: String,
    pub adds: bool,
}

/// How an action's run ended, as processes' run_action answers it: `failure` is none exactly when it exited 0,
/// `result` none when the run wrote none, and `cancelled` whether its cancel stopped it, `failure` then saying so.
#[derive(Debug, Clone, PartialEq)]
pub struct RunActionAnswer {
    pub exit_code: i64,
    pub result: Option<Tree>,
    pub failure: Option<String>,
    pub cancelled: bool,
}

#[cfg(test)]
mod tests {
    use super::{Environment, RunActionRequest, Tree};

    #[test]
    fn a_run_s_debug_output_names_its_variables_and_shows_none_of_their_values() {
        let request = RunActionRequest {
            cache: "cache".to_owned(),
            state: "state".to_owned(),
            environment: Environment(vec![
                ("API_TOKEN".to_owned(), "the-token-itself".to_owned()),
                ("HOME".to_owned(), "the-home-itself".to_owned()),
            ]),
            loader: "loader".to_owned(),
            plugin: "plugin".to_owned(),
            action: "action".to_owned(),
            input: Tree::Null,
            approved_reach: None,
        };
        let shown = format!("{request:?}");
        assert!(
            shown.contains(r#"Environment["API_TOKEN", "HOME"]"#),
            "{shown}"
        );
        assert!(!shown.contains("itself"), "{shown}");
    }
}
