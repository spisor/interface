//! The program's model: the screen state and its messages, built from runtime's answers, with no drawing type in it.

mod answering;
pub mod declared;
mod loader;
pub mod mapping;
mod message;
mod ready;
mod screen;
mod session;

use mapping::Mapping;
use weivel_rust::host::Tree;

use crate::clock::Clock;
use crate::runtime_client::{
    CatalogSource, ConfigPlugin, EntryKind, Environment, FieldKind, InstallRequest, Installed,
    JsonReader, LoaderFacts, NavigationEntry, PluginGroups, Problem, RunActionRequest,
    RuntimeClient,
};

pub use answering::{Answering, Gone};
pub use loader::{Chosen, Confirmation, Form, Listing, OWN_LOGIN_ITEM, Page};
pub use message::{Command, ListRequest, Message};
pub use ready::{Choosing, Pick, Pickable};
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
    /// What the loader says of its application, none for spisor-host's own home.
    pub loader: Option<LoaderFacts>,
}

/// Everything under the user's ui settings but its plugins, as navigation answers it.
#[derive(Debug, Clone, PartialEq)]
pub struct Preferences(pub Tree);

/// What a refresh says until every plugin asked has answered.
const CHECKING: &str = "Checking again...";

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

/// How the user left the interface: for good, or to have the application started in its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    Quit,
    Start,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub screen: Screen,
    pub navigation: Vec<NavigationEntry>,
    pub preferences: Preferences,
    pub pending: Option<Pending>,
    /// Why the last message could not do what it asked; none once a later one did.
    pub failure: Option<String>,
    /// What the last message did, until a later one says otherwise.
    pub notice: Option<String>,
    /// How the user left the interface, none while it runs.
    pub left: Option<Left>,
    /// What each provider's listing says, as far as they were asked.
    pub listings: Vec<(String, Listing)>,
    /// How often listings were asked for, and which time each provider was asked last, so an answer that a later one
    /// overtook is dropped.
    rounds: u32,
    awaited: Vec<(String, u32)>,
    /// The models chosen for what the application asks for, or why they cannot be read.
    pub mapping: Result<Mapping, String>,
    /// What the user is told when models were chosen that the settings hold no more, or that cannot be told; no choice of none.
    pub missing_choice: Option<String>,
    /// Whether the models chosen for this application alone are lost, so the ones shared with the others answer.
    pub is_own_choice_replaced: bool,
    pub clock: Clock,
    /// Whether the user can leave for the application, which only a terminal the application can take over offers.
    pub can_start: bool,
    /// The screens under the one shown, the last the one `Back` returns to.
    trail: Vec<Screen>,
    /// Work a failed message still asks for.
    after_failure: Option<Command>,
    /// An item being taken out of its plugin's settings, until the plugin's next listing tells whether it is.
    leaving: Option<loader::Leaving>,
    /// The entry picked whose plugin is being installed.
    picking: Option<ready::Pick>,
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
            notice: None,
            left: None,
            listings: Vec::new(),
            rounds: 0,
            awaited: Vec::new(),
            mapping: Ok(Mapping::default()),
            missing_choice: None,
            is_own_choice_replaced: false,
            clock: Clock::System,
            can_start: false,
            trail: Vec::new(),
            after_failure: None,
            leaving: None,
            picking: None,
            session,
            json: client.json_reader(),
        };
        model.navigate(client)?;
        if model.session.loader.is_some() {
            model.screen = Screen::Page(Page::Home);
            model.read_mapping(client);
        }
        Ok(model)
    }

    /// How many screens lie under the one shown.
    pub fn depth(&self) -> usize {
        self.trail.len()
    }

    /// Opens on `page` instead of the home, which lies under it.
    pub fn open_on(&mut self, page: Page, client: &RuntimeClient) {
        self.show(page, client);
    }

    fn push(&mut self, screen: Screen) {
        self.trail.push(std::mem::replace(&mut self.screen, screen));
    }

    /// Returns to the screen under this one, the home when there is none.
    fn back(&mut self) {
        let home = if self.session.loader.is_some() {
            Screen::Page(Page::Home)
        } else {
            Screen::Navigation
        };
        self.screen = self.trail.pop().unwrap_or(home);
    }

    fn refuse_while_busy(&self) -> Result<(), String> {
        match &self.pending {
            Some(pending) => Err(format!("{} is still running", pending.what())),
            None => Ok(()),
        }
    }

    fn show(&mut self, page: Page, client: &RuntimeClient) {
        if page == Page::Models {
            self.read_mapping(client);
        }
        self.push(Screen::Page(page));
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
        if !matches!(message, Message::Listed { .. }) {
            self.notice = None;
        }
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
            Message::Finished(result) => self.finish(result),
            Message::Installed { result, session } => self.installed(result, session, client),
            Message::Back => {
                self.back();
                Ok(Command::None)
            }
            Message::Show(page) => {
                self.show(page, client);
                Ok(Command::None)
            }
            Message::Listed {
                plugin,
                round,
                result,
            } => return self.take_listing(&plugin, round, result, client),
            Message::Act {
                plugin,
                action,
                item,
            } => self.act(&plugin, &action, item, client),
            Message::Refresh => {
                self.notice = Some(CHECKING.to_owned());
                Ok(self.list_all())
            }
            Message::Pick(pick) => self.pick(&pick),
            Message::Toggle(place) => self.toggle(place, client),
            Message::Narrow(narrowed) => {
                self.narrow(narrowed);
                Ok(Command::None)
            }
            Message::GoOn => self.go_on_with_chosen(client),
            Message::TypeInstead => {
                self.type_instead();
                Ok(Command::None)
            }
            Message::Confirmed => self.confirmed(client),
            Message::Submit => self.submit(client),
            Message::SwitchOff { plugin } => self.ask_to_switch_off(&plugin),
            Message::SwitchOn { plugin } => self.switch(client, &plugin, true),
            Message::Choose(target) => self.choose(client, target),
            Message::TakeOut => self.take_out(client),
            Message::StartWithOwnLogin => self.start_with_own_login(client),
            Message::InstallProvider { plugin } => self.install_provider(&plugin),
            Message::Start => self.refuse_while_busy().map(|()| {
                self.left = Some(Left::Start);
                Command::None
            }),
            Message::Leave => {
                self.left = Some(Left::Quit);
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
                self.after_failure.take().unwrap_or(Command::None)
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
        let screen = match (entry.kind, entry.plugin.as_deref()) {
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
        self.push(screen);
        Ok(())
    }

    fn settings_screen(&self, plugin: &str, client: &RuntimeClient) -> Result<Screen, String> {
        let session_plugin = self.plugin(plugin)?;
        let view = client.settings_view(&session_plugin.description)?;
        let mut fields = view
            .fields
            .into_iter()
            .map(|declaration| {
                let value = if declaration.kind == FieldKind::Secret {
                    FieldValue::SecretUnread
                } else {
                    FieldValue::Plain(client.config_get(&session_plugin.config, &declaration.key)?)
                };
                Ok(Field {
                    advanced: declared::is_advanced(&session_plugin.description, &declaration.key),
                    declaration,
                    value,
                    edited: false,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        fields.sort_by_key(|field| field.advanced);
        Ok(Screen::Settings {
            plugin: plugin.to_owned(),
            title: view.title,
            fields,
        })
    }

    fn edit(&mut self, key: &str, value: Tree) {
        if let Screen::Settings { fields, .. } | Screen::Form(Form { fields, .. }) =
            &mut self.screen
            && let Some(field) = fields.iter_mut().find(|field| field.declaration.key == key)
        {
            field.value = if field.declaration.kind == FieldKind::Secret {
                FieldValue::SecretEdited(Redacted(value))
            } else {
                FieldValue::Plain(Some(value))
            };
            field.edited = true;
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
        if outcome.is_ok() {
            self.notice = Some("Saved.".to_owned());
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
            approved_reach: None,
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
        self.start_install(plugin)
    }

    fn start_install(&mut self, plugin: &str) -> Result<Command, String> {
        self.refuse_while_busy()?;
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
            host: self
                .session
                .loader
                .is_some()
                .then(|| self.session.host.clone()),
            platform: scope.platform.clone(),
        }))
    }

    fn finish(&mut self, finished: ActionResult) -> Result<Command, String> {
        let Some(Pending::Action { plugin, action }) = self.pending.as_ref() else {
            return unshown(finished).map(|()| Command::None);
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
                Ok(Command::None)
            }
            _ if self.session.loader.is_some() => self.finish_on_a_page(&ran.0, &ran.1, finished),
            _ => unshown(finished).map(|()| Command::None),
        }
    }

    fn installed(
        &mut self,
        installed: Result<Installed, String>,
        session: Session,
        client: &RuntimeClient,
    ) -> Result<Command, String> {
        let Some(Pending::Install { plugin }) = self.pending.as_ref() else {
            return installed.map(|_| Command::None);
        };
        let plugin = plugin.clone();
        self.pending = None;
        self.take_session(session, client)?;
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
            None if self.session.loader.is_some() => {
                self.go_on_picking(&plugin)?;
                self.notice = Some(format!("{}: installed", self.name_of(&plugin)));
                Ok(self.list_all())
            }
            None => Ok(Command::None),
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
    client.config_set(config, key, &value).map_err(|refused| {
        let label = field.declaration.label.as_ref().unwrap_or(key);
        format!("{label} was not saved: {}", refused.said)
    })?;
    field.value = match field.value {
        FieldValue::Plain(_) => FieldValue::Plain(client.config_get(config, key)?),
        _ if value == Tree::Null => FieldValue::SecretRemoved,
        _ => FieldValue::SecretSaved,
    };
    field.edited = false;
    Ok(())
}
