//! The program's model: the screen state and its messages, built from runtime's answers, with no drawing type in it.

mod message;
mod screen;
mod session;

use weivel_rust::host::Tree;

use crate::runtime_client::{
    CatalogSource, ConfigPlugin, EntryKind, Environment, FieldKind, InstallRequest, Installed,
    JsonReader, NavigationEntry, PluginGroups, Problem, RunActionRequest, RuntimeClient,
};

pub use message::{Command, Message};
pub use screen::{ActionResult, Field, FieldValue, Redacted, Screen};

/// One plugin the session shows: its manifest as `ui` takes it, and the scope `config` reads and writes it in.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionPlugin {
    pub description: Tree,
    pub config: ConfigPlugin,
}

/// Where an install the Plugins screen asks for installs from and into, and the places and environment an action runs
/// in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallScope {
    pub sources: Vec<CatalogSource>,
    pub portable: String,
    pub state: String,
    pub cache: String,
    pub environment: Environment,
    pub platform: Option<String>,
}

/// The facts the model is built over, every one handed in by its caller, so the model reads no file itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    /// The host whose home this is.
    pub host: String,
    pub plugins: Vec<SessionPlugin>,
    /// What the home cannot draw, each with C's reason.
    pub problems: Vec<Problem>,
    pub ui_settings: Tree,
    pub plugin_groups: PluginGroups,
    pub install: InstallScope,
    /// Whether the user's environment asks for no colour, as C answered it.
    pub no_color: bool,
}

/// Everything under the user's ui settings but its plugins, as navigation answers it.
#[derive(Debug, Clone, PartialEq)]
pub struct Preferences(pub Tree);

/// Long work in flight, which [`Message::Finished`] or [`Message::Installed`] ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pending {
    Action { plugin: String, action: String },
    Install { plugin: String },
}

impl Pending {
    fn what(&self) -> String {
        match self {
            Pending::Action { plugin, action } => format!("the action {action} of {plugin}"),
            Pending::Install { plugin } => format!("the install of {plugin}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub screen: Screen,
    pub navigation: Vec<NavigationEntry>,
    pub preferences: Preferences,
    pub pending: Option<Pending>,
    /// Why the last message could not do what it asked; none once a later one did.
    pub failure: Option<String>,
    session: Session,
    json: JsonReader,
}

impl Model {
    /// The navigation screen of `session`, its entries as `ui.navigation` lists them.
    pub fn open(client: &RuntimeClient, session: Session) -> Result<Model, String> {
        let mut model = Model {
            screen: Screen::Navigation,
            navigation: Vec::new(),
            preferences: Preferences(Tree::Record(Vec::new())),
            pending: None,
            failure: None,
            session,
            json: client.json_reader(),
        };
        model.navigate(client)?;
        Ok(model)
    }

    /// The value `text` is as JSON, as a structured field's typed text is read.
    pub fn read_json(&self, text: &str) -> Result<Tree, String> {
        self.json.read(text)
    }

    /// The session the model was last built over.
    pub fn session(&self) -> &Session {
        &self.session
    }

    fn navigate(&mut self, client: &RuntimeClient) -> Result<(), String> {
        let descriptions: Vec<Tree> = self
            .session
            .plugins
            .iter()
            .map(|plugin| plugin.description.clone())
            .collect();
        let navigation = client.navigation(&descriptions, &self.session.ui_settings)?;
        self.navigation = navigation.entries;
        self.preferences = Preferences(navigation.preferences);
        Ok(())
    }

    pub fn update(&mut self, message: Message, client: &RuntimeClient) -> Command {
        let outcome = match message {
            Message::Open(entry) => self.open_entry(&entry, client).map(|()| Command::None),
            Message::Edit {
                field,
                value: Redacted(value),
            } => {
                self.edit(&field, value);
                Ok(Command::None)
            }
            Message::Save => self.save(client).map(|()| Command::None),
            Message::Run => self.run(),
            Message::Cancel => self.cancel(),
            Message::Install { plugin } => self.install(&plugin),
            Message::Finished(result) => self.finish(result).map(|()| Command::None),
            Message::Installed { result, session } => self
                .installed(result, session, client)
                .map(|()| Command::None),
            Message::Back => {
                self.screen = Screen::Navigation;
                Ok(Command::None)
            }
        };
        match outcome {
            Ok(command) => {
                self.failure = None;
                command
            }
            Err(failure) => {
                self.failure = Some(failure);
                Command::None
            }
        }
    }

    fn plugin(&self, id: &str) -> Result<&SessionPlugin, String> {
        self.session
            .plugins
            .iter()
            .find(|plugin| plugin.config.plugin == id)
            .ok_or_else(|| format!("the session holds no plugin {id}"))
    }

    fn open_entry(
        &mut self,
        entry: &NavigationEntry,
        client: &RuntimeClient,
    ) -> Result<(), String> {
        self.screen = match (entry.kind, entry.plugin.as_deref()) {
            (EntryKind::Settings, Some(plugin)) => self.settings_screen(plugin, client)?,
            (EntryKind::Action, Some(plugin)) => Screen::Action {
                plugin: plugin.to_owned(),
                action: entry.id.clone(),
                title: entry.title.clone(),
                result: None,
            },
            (EntryKind::Host, None) => {
                let list = client.plugin_list(&self.session.plugin_groups)?;
                Screen::Plugins {
                    title: list.title,
                    rows: list.rows,
                }
            }
            (EntryKind::View, _) => {
                return Err(format!("the view {} cannot be drawn yet", entry.id));
            }
            _ => return Err(format!("no screen opens the entry {entry:?}")),
        };
        Ok(())
    }

    fn settings_screen(&self, plugin: &str, client: &RuntimeClient) -> Result<Screen, String> {
        let session_plugin = self.plugin(plugin)?;
        let view = client.settings_view(&session_plugin.description)?;
        let fields = view
            .fields
            .into_iter()
            .map(|declaration| {
                let value = if declaration.kind == FieldKind::Secret {
                    FieldValue::SecretUnread
                } else {
                    FieldValue::Plain(client.config_get(&session_plugin.config, &declaration.key)?)
                };
                Ok(Field {
                    declaration,
                    value,
                    edited: false,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Screen::Settings {
            plugin: plugin.to_owned(),
            title: view.title,
            fields,
        })
    }

    fn edit(&mut self, key: &str, value: Tree) {
        if let Screen::Settings { fields, .. } = &mut self.screen {
            if let Some(field) = fields.iter_mut().find(|field| field.declaration.key == key) {
                field.value = if field.declaration.kind == FieldKind::Secret {
                    FieldValue::SecretEdited(Redacted(value))
                } else {
                    FieldValue::Plain(Some(value))
                };
                field.edited = true;
            }
        }
    }

    fn save(&mut self, client: &RuntimeClient) -> Result<(), String> {
        let Screen::Settings { plugin, fields, .. } = &self.screen else {
            return Ok(());
        };
        let config = self.plugin(plugin)?.config.clone();
        let mut saved = fields.clone();
        let outcome = saved
            .iter_mut()
            .filter(|field| field.edited)
            .try_for_each(|field| save_field(client, &config, field));
        if let Screen::Settings { fields, .. } = &mut self.screen {
            *fields = saved;
        }
        outcome
    }

    fn run(&mut self) -> Result<Command, String> {
        let Screen::Action {
            plugin,
            action,
            result,
            ..
        } = &mut self.screen
        else {
            return Err("only an action's screen runs anything".to_owned());
        };
        if let Some(pending) = &self.pending {
            return Err(format!("{} is still running", pending.what()));
        }
        *result = None;
        self.pending = Some(Pending::Action {
            plugin: plugin.clone(),
            action: action.clone(),
        });
        let scope = &self.session.install;
        Ok(Command::RunAction(RunActionRequest {
            cache: scope.cache.clone(),
            state: scope.state.clone(),
            environment: scope.environment.clone(),
            loader: self.session.host.clone(),
            plugin: plugin.clone(),
            action: action.clone(),
            input: Tree::Record(Vec::new()),
        }))
    }

    fn cancel(&self) -> Result<Command, String> {
        match &self.pending {
            Some(Pending::Action { .. }) => Ok(Command::CancelAction),
            _ => Err("no action is running to cancel".to_owned()),
        }
    }

    fn install(&mut self, plugin: &str) -> Result<Command, String> {
        let Screen::Plugins { rows, .. } = &self.screen else {
            return Err("only the Plugins screen installs anything".to_owned());
        };
        if !rows.iter().any(|row| row.id == plugin && row.install) {
            return Err(format!("{plugin} is not a row that can be installed"));
        }
        if let Some(pending) = &self.pending {
            return Err(format!("{} is still running", pending.what()));
        }
        self.pending = Some(Pending::Install {
            plugin: plugin.to_owned(),
        });
        let scope = &self.session.install;
        Ok(Command::Install(InstallRequest {
            sources: scope.sources.clone(),
            portable: scope.portable.clone(),
            state: scope.state.clone(),
            cache: scope.cache.clone(),
            environment: scope.environment.clone(),
            requested: vec![plugin.to_owned()],
            platform: scope.platform.clone(),
        }))
    }

    fn finish(&mut self, finished: ActionResult) -> Result<(), String> {
        let Some(Pending::Action { plugin, action }) = self.pending.as_ref() else {
            return unshown(finished);
        };
        let ran = (plugin.clone(), action.clone());
        self.pending = None;
        match &mut self.screen {
            Screen::Action {
                plugin: shown,
                action: shown_action,
                result,
                ..
            } if ran.0 == *shown && ran.1 == *shown_action => {
                *result = Some(finished);
                Ok(())
            }
            _ => unshown(finished),
        }
    }

    fn installed(
        &mut self,
        installed: Result<Installed, String>,
        session: Session,
        client: &RuntimeClient,
    ) -> Result<(), String> {
        let Some(Pending::Install { plugin }) = self.pending.as_ref() else {
            return installed.map(|_| ());
        };
        let plugin = plugin.clone();
        self.pending = None;
        self.session = session;
        self.navigate(client)?;
        if let Screen::Plugins { title, rows } = &mut self.screen {
            let list = client.plugin_list(&self.session.plugin_groups)?;
            *title = list.title;
            *rows = list.rows;
        }
        match installed?
            .unavailable
            .into_iter()
            .find(|item| item.id == plugin)
        {
            Some(unavailable) => Err(format!(
                "{plugin} was not installed: {}",
                unavailable.detail.unwrap_or_default()
            )),
            None => Ok(()),
        }
    }
}

/// A run's end when no screen shows it: what it said when it did not answer.
fn unshown(finished: ActionResult) -> Result<(), String> {
    match finished {
        ActionResult::Answered(_) => Ok(()),
        ActionResult::Failed(said) | ActionResult::Cancelled(said) => Err(said),
    }
}

/// Writes one edited field and records what it holds now: a plain setting read back as config merges it, a secret
/// only as saved or removed, since its value is never read back.
fn save_field(
    client: &RuntimeClient,
    config: &ConfigPlugin,
    field: &mut Field,
) -> Result<(), String> {
    let key = &field.declaration.key;
    let value = match &field.value {
        FieldValue::Plain(value) => value.clone().unwrap_or(Tree::Null),
        FieldValue::SecretEdited(Redacted(value)) => value.clone(),
        FieldValue::SecretUnread | FieldValue::SecretSaved | FieldValue::SecretRemoved => {
            return Ok(());
        }
    };
    client.config_set(config, key, &value)?;
    field.value = match field.value {
        FieldValue::Plain(_) => FieldValue::Plain(client.config_get(config, key)?),
        _ if value == Tree::Null => FieldValue::SecretRemoved,
        _ => FieldValue::SecretSaved,
    };
    field.edited = false;
    Ok(())
}
