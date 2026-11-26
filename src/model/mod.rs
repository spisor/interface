//! The program's model: the screen state and its messages, built from runtime's answers, with no drawing type in it.

mod message;
mod screen;

use weivel_rust::host::Tree;

use crate::runtime_client::{
    CatalogSource, ConfigPlugin, EntryKind, InstallRequest, Installed, NavigationEntry,
    PluginGroups, RuntimeClient,
};

pub use message::{Command, Message};
pub use screen::{ActionResult, Field, Screen};

/// One plugin the session shows: its manifest as `ui` takes it, and the scope `config` reads and writes it in.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionPlugin {
    pub description: Tree,
    pub config: ConfigPlugin,
}

/// Where an install the Plugins screen asks for installs from and into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallScope {
    pub sources: Vec<CatalogSource>,
    pub portable: String,
    pub state: String,
    pub cache: String,
    pub environment: Vec<(String, String)>,
    pub platform: Option<String>,
}

/// The facts the model is built over, every one handed in by its caller, so the model reads no file itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub plugins: Vec<SessionPlugin>,
    pub ui_settings: Tree,
    pub plugin_groups: PluginGroups,
    pub install: InstallScope,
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

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub screen: Screen,
    pub navigation: Vec<NavigationEntry>,
    pub preferences: Preferences,
    pub pending: Option<Pending>,
    /// Why the last message could not do what it asked, in C's words; none once a later one did.
    pub failure: Option<String>,
    session: Session,
}

impl Model {
    /// The navigation screen of `session`, its entries as `ui.navigation` lists them.
    pub fn open(client: &RuntimeClient, session: Session) -> Result<Model, String> {
        let descriptions: Vec<Tree> = session
            .plugins
            .iter()
            .map(|plugin| plugin.description.clone())
            .collect();
        let navigation = client.navigation(&descriptions, &session.ui_settings)?;
        Ok(Model {
            screen: Screen::Navigation,
            navigation: navigation.entries,
            preferences: Preferences(navigation.preferences),
            pending: None,
            failure: None,
            session,
        })
    }

    pub fn update(&mut self, message: Message, client: &RuntimeClient) -> Command {
        let outcome = match message {
            Message::Open(entry) => self.open_entry(&entry, client).map(|()| Command::None),
            Message::Edit { field, value } => {
                self.edit(&field, value);
                Ok(Command::None)
            }
            Message::Save => self.save(client).map(|()| Command::None),
            Message::Run => Ok(self.run()),
            Message::Install { plugin } => Ok(self.install(&plugin)),
            Message::Finished(result) => self.finish(result).map(|()| Command::None),
            Message::Installed(installed) => {
                self.installed(installed, client).map(|()| Command::None)
            }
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
                Ok(Field {
                    value: client.config_get(&session_plugin.config, &declaration.key)?,
                    declaration,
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
                field.value = Some(value);
                field.edited = true;
            }
        }
    }

    fn save(&mut self, client: &RuntimeClient) -> Result<(), String> {
        let Screen::Settings { plugin, fields, .. } = &self.screen else {
            return Ok(());
        };
        let config = &self.plugin(plugin)?.config;
        let mut saved = fields.clone();
        for field in saved.iter_mut().filter(|field| field.edited) {
            let value = field.value.clone().unwrap_or(Tree::Null);
            client.config_set(config, &field.declaration.key, &value)?;
            field.value = client.config_get(config, &field.declaration.key)?;
            field.edited = false;
        }
        if let Screen::Settings { fields, .. } = &mut self.screen {
            *fields = saved;
        }
        Ok(())
    }

    fn run(&mut self) -> Command {
        let Screen::Action {
            plugin,
            action,
            result,
            ..
        } = &mut self.screen
        else {
            return Command::None;
        };
        if self.pending.is_some() {
            return Command::None;
        }
        *result = None;
        self.pending = Some(Pending::Action {
            plugin: plugin.clone(),
            action: action.clone(),
        });
        Command::RunAction {
            plugin: plugin.clone(),
            action: action.clone(),
            input: Tree::Record(Vec::new()),
        }
    }

    fn install(&mut self, plugin: &str) -> Command {
        let Screen::Plugins { rows, .. } = &self.screen else {
            return Command::None;
        };
        let installable = rows.iter().any(|row| row.id == plugin && row.install);
        if !installable || self.pending.is_some() {
            return Command::None;
        }
        self.pending = Some(Pending::Install {
            plugin: plugin.to_owned(),
        });
        let scope = &self.session.install;
        Command::Install(InstallRequest {
            sources: scope.sources.clone(),
            portable: scope.portable.clone(),
            state: scope.state.clone(),
            cache: scope.cache.clone(),
            environment: scope.environment.clone(),
            requested: vec![plugin.to_owned()],
            platform: scope.platform.clone(),
        })
    }

    fn finish(&mut self, finished: Result<Tree, String>) -> Result<(), String> {
        let Some(Pending::Action { plugin, action }) = self.pending.take() else {
            return finished.map(|_| ());
        };
        match &mut self.screen {
            Screen::Action {
                plugin: shown,
                action: shown_action,
                result,
                ..
            } if plugin == *shown && action == *shown_action => {
                *result = Some(match finished {
                    Ok(answer) => ActionResult::Answered(answer),
                    Err(failure) => ActionResult::Failed(failure),
                });
                Ok(())
            }
            _ => finished.map(|_| ()),
        }
    }

    fn installed(
        &mut self,
        installed: Result<Installed, String>,
        client: &RuntimeClient,
    ) -> Result<(), String> {
        let Some(Pending::Install { plugin }) = self.pending.take() else {
            return installed.map(|_| ());
        };
        let installed = installed?;
        if let Screen::Plugins { title, rows } = &mut self.screen {
            let list = client.plugin_list(&self.session.plugin_groups)?;
            *title = list.title;
            *rows = list.rows;
        }
        match installed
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
