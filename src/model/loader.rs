//! A loader's home: the pages its user walks through, the actions its plugins offer there, and the models its
//! application is mapped to.

use weivel_rust::host::Tree;

use super::declared::{self, Asked, Declared, Items, actions, listed, plugin_name, provides, text};
use super::mapping::{Mapping, Target};
use super::{
    ActionResult, Command, Field, FieldValue, ListRequest, Model, Pending, Redacted, Screen,
    SessionPlugin,
};
use crate::runtime_client::{FieldKind, ModelMapPlace, RunActionRequest, RuntimeClient};

/// The item a front door lists the application's own login under.
pub const OWN_LOGIN_ITEM: &str = "own-login";

/// One page of a loader's home, each built anew from the session and the listings whenever it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Home,
    Providers,
    Provider {
        plugin: String,
    },
    Add,
    Accounts,
    Item {
        plugin: String,
        item: String,
    },
    Models,
    Slot {
        slot: String,
    },
    /// The models to put at `position` of the slot's chain.
    Pick {
        slot: String,
        position: usize,
    },
    Settings,
}

impl Page {
    /// The page the command line's `--screen` names.
    pub fn named(name: &str) -> Option<Page> {
        match name {
            "providers" => Some(Page::Providers),
            "accounts" => Some(Page::Accounts),
            "models" => Some(Page::Models),
            "settings" => Some(Page::Settings),
            _ => None,
        }
    }
}

/// What a provider's own listing says, or that it was asked and has not answered yet.
#[derive(Debug, Clone, PartialEq)]
pub enum Listing {
    Asking,
    Answered(Items),
    Failed(String),
}

/// The item an action runs on, by its id, and what the user knows it as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub id: String,
    pub label: String,
}

/// An action whose inputs are being filled in, beside what was given for it already.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub plugin: String,
    pub action: Declared,
    pub item: Option<Chosen>,
    pub given: Vec<(String, Redacted)>,
    pub fields: Vec<Field>,
    /// What the action's last answer asked for, shown above the fields.
    pub asked: Option<Asked>,
}

impl Form {
    pub fn help(&self, key: &str) -> Option<&str> {
        self.action
            .inputs
            .iter()
            .find(|input| input.declaration.key == key)
            .and_then(|input| input.help.as_deref())
    }

    /// What the user knows the field as, and that it may stay empty when it may.
    pub fn label(&self, field: &Field) -> String {
        let key = &field.declaration.key;
        let label = field.declaration.label.as_ref().unwrap_or(key);
        if self.is_optional(key) {
            format!("{label} (optional)")
        } else {
            label.clone()
        }
    }

    fn is_optional(&self, key: &str) -> bool {
        self.asked.is_none()
            && self
                .action
                .inputs
                .iter()
                .any(|input| input.declaration.key == key && input.optional)
    }
}

/// An action that asks first: nothing runs until the user says yes.
#[derive(Debug, Clone, PartialEq)]
pub struct Confirmation {
    pub plugin: String,
    pub action: Declared,
    pub item: Option<Chosen>,
    pub question: String,
}

fn field_of(input: &declared::Input) -> Field {
    let declaration = input.declaration.clone();
    let value = match declaration.kind {
        FieldKind::Secret => FieldValue::SecretUnread,
        FieldKind::Choice => FieldValue::Plain(
            declaration
                .choices
                .first()
                .map(|first| Tree::Text(first.clone())),
        ),
        _ => FieldValue::Plain(None),
    };
    Field {
        declaration,
        value,
        edited: false,
    }
}

fn is_blank(value: &Tree) -> bool {
    match value {
        Tree::Null => true,
        Tree::Text(text) => text.trim().is_empty(),
        Tree::List(items) => items.is_empty(),
        _ => false,
    }
}

/// The value the user gave a form's field, none while it holds nothing.
fn given(field: &Field) -> Option<Redacted> {
    let value = match &field.value {
        FieldValue::Plain(value) => value.clone()?,
        FieldValue::SecretEdited(Redacted(value)) => value.clone(),
        FieldValue::SecretUnread | FieldValue::SecretSaved | FieldValue::SecretRemoved => {
            return None;
        }
    };
    (!is_blank(&value)).then_some(Redacted(value))
}

impl Model {
    fn provider_capability(&self) -> Option<&str> {
        self.session()
            .loader
            .as_ref()
            .and_then(|loader| loader.provider_capability.as_deref())
    }

    /// The plugins whose manifest provides what the loader's application takes from a provider.
    pub fn providers(&self) -> Vec<&SessionPlugin> {
        let capability = self.provider_capability();
        self.session()
            .plugins
            .iter()
            .filter(|plugin| {
                capability.is_some_and(|capability| provides(&plugin.description, capability))
            })
            .collect()
    }

    pub fn plugin_named(&self, id: &str) -> Option<&SessionPlugin> {
        self.session()
            .plugins
            .iter()
            .find(|plugin| plugin.config.plugin == id)
    }

    /// What people call the plugin `id`.
    pub fn name_of(&self, id: &str) -> String {
        self.plugin_named(id)
            .map_or_else(|| id.to_owned(), |plugin| plugin_name(&plugin.description))
    }

    pub fn listing(&self, plugin: &str) -> Option<&Listing> {
        self.listings
            .iter()
            .find(|(id, _)| id == plugin)
            .map(|(_, listing)| listing)
    }

    fn set_listing(&mut self, plugin: &str, listing: Listing) {
        match self.listings.iter_mut().find(|(id, _)| id == plugin) {
            Some((_, held)) => *held = listing,
            None => self.listings.push((plugin.to_owned(), listing)),
        }
    }

    /// The plugins the catalog offers that are not on yet and provide what a provider does, each with its name.
    pub fn installable_providers(&self) -> Vec<(String, String)> {
        let Some(capability) = self.provider_capability() else {
            return Vec::new();
        };
        let groups = &self.session().plugin_groups;
        groups
            .detected
            .iter()
            .chain(&groups.available)
            .filter(|row| declared::states_capability(row, capability))
            .filter_map(|row| {
                let id = text(row, "id")?.to_owned();
                Some((id, plugin_name(row)))
            })
            .collect()
    }

    fn listing_request(&self, plugin: &SessionPlugin) -> Option<RunActionRequest> {
        let action = actions(&plugin.description)
            .into_iter()
            .find(|action| action.lists)?;
        Some(self.request(&plugin.config.plugin, &action.id, Vec::new()))
    }

    /// Asks every plugin that lists its items to list them, on the renderer's worker: the providers, and a front door
    /// that knows how the application's own login stands.
    pub fn list_all(&mut self) -> Command {
        let runs: Vec<RunActionRequest> = self
            .session()
            .plugins
            .iter()
            .filter_map(|plugin| self.listing_request(plugin))
            .collect();
        self.list(runs)
    }

    fn list_provider(&mut self, plugin: &str) -> Command {
        let run = self
            .plugin_named(plugin)
            .and_then(|plugin| self.listing_request(plugin));
        self.list(run.into_iter().collect())
    }

    fn list(&mut self, runs: Vec<RunActionRequest>) -> Command {
        self.rounds += 1;
        for run in &runs {
            self.awaited.retain(|(plugin, _)| *plugin != run.plugin);
            self.awaited.push((run.plugin.clone(), self.rounds));
            if self.listing(&run.plugin).is_none() {
                self.set_listing(&run.plugin, Listing::Asking);
            }
        }
        let round = self.rounds;
        Command::List(
            runs.into_iter()
                .map(|run| ListRequest { round, run })
                .collect(),
        )
    }

    fn request(
        &self,
        plugin: &str,
        action: &str,
        input: Vec<(String, Redacted)>,
    ) -> RunActionRequest {
        let session = self.session();
        RunActionRequest {
            cache: session.install.cache.clone(),
            state: session.install.state.clone(),
            environment: session.install.environment.clone(),
            loader: session.host.clone(),
            plugin: plugin.to_owned(),
            action: action.to_owned(),
            input: Tree::Record(
                input
                    .into_iter()
                    .map(|(name, Redacted(value))| (name, value))
                    .collect(),
            ),
        }
    }

    /// Takes a listing's answer, and leaves the page of an item that is gone from it. One the user's cancel of an
    /// action stopped along with it is asked for again.
    pub(super) fn take_listing(
        &mut self,
        plugin: &str,
        round: u32,
        result: ActionResult,
    ) -> Command {
        if !self.awaited.contains(&(plugin.to_owned(), round)) {
            return Command::None;
        }
        let listing = match result {
            ActionResult::Cancelled(_) => return self.list_provider(plugin),
            ActionResult::Failed(why) => Listing::Failed(why),
            ActionResult::Answered(answer) => listed(&answer).map_or_else(
                || Listing::Failed("its answer lists nothing this program can read".to_owned()),
                Listing::Answered,
            ),
        };
        self.set_listing(plugin, listing);
        if let Screen::Page(Page::Item { plugin, item }) = &self.screen
            && self.item(plugin, item).is_none()
        {
            self.back();
        }
        Command::None
    }

    pub fn item(&self, plugin: &str, id: &str) -> Option<&declared::Item> {
        match self.listing(plugin)? {
            Listing::Answered(items) => items.items.iter().find(|item| item.id == id),
            _ => None,
        }
    }

    fn declared(&self, plugin: &str, action: &str) -> Result<Declared, String> {
        self.plugin_named(plugin)
            .and_then(|plugin| {
                actions(&plugin.description)
                    .into_iter()
                    .find(|declared| declared.id == action)
            })
            .ok_or_else(|| format!("{} offers no such action any more", self.name_of(plugin)))
    }

    /// Starts `action` as far as it goes by itself: to its question, to the form of what it needs, or to its run
    /// when every input may be left out, since its answer asks for what it then lacks.
    pub(super) fn act(
        &mut self,
        plugin: &str,
        action: &str,
        item: Option<Chosen>,
    ) -> Result<Command, String> {
        self.refuse_while_busy()?;
        let action = self.declared(plugin, action)?;
        if let Some(question) = action.confirm.clone() {
            self.push(Screen::Confirm(Confirmation {
                plugin: plugin.to_owned(),
                action,
                item,
                question,
            }));
            return Ok(Command::None);
        }
        self.proceed(plugin.to_owned(), action, item)
    }

    pub(super) fn confirmed(&mut self) -> Result<Command, String> {
        let Screen::Confirm(confirmation) = self.screen.clone() else {
            return Err("there is nothing to confirm".to_owned());
        };
        self.back();
        self.proceed(confirmation.plugin, confirmation.action, confirmation.item)
    }

    fn proceed(
        &mut self,
        plugin: String,
        action: Declared,
        item: Option<Chosen>,
    ) -> Result<Command, String> {
        let given: Vec<(String, Redacted)> = action
            .item
            .iter()
            .zip(&item)
            .map(|(input, item)| (input.clone(), Redacted(Tree::Text(item.id.clone()))))
            .collect();
        let asked: Vec<&declared::Input> = action
            .inputs
            .iter()
            .filter(|input| !given.iter().any(|(name, _)| *name == input.declaration.key))
            .collect();
        let lacks_nothing = asked.iter().all(|input| input.optional);
        let fields = asked.into_iter().map(field_of).collect();
        if lacks_nothing {
            return self.start_action(&plugin, &action, given);
        }
        self.push(Screen::Form(Form {
            plugin,
            action,
            item,
            given,
            fields,
            asked: None,
        }));
        Ok(Command::None)
    }

    fn start_action(
        &mut self,
        plugin: &str,
        action: &Declared,
        input: Vec<(String, Redacted)>,
    ) -> Result<Command, String> {
        self.refuse_while_busy()?;
        self.pending = Some(Pending::Action {
            plugin: plugin.to_owned(),
            action: action.id.clone(),
        });
        Ok(Command::RunAction(self.request(plugin, &action.id, input)))
    }

    /// Runs the form's action once everything it needs is filled in.
    pub(super) fn submit(&mut self) -> Result<Command, String> {
        let Screen::Form(form) = &self.screen else {
            return Err("there is no form to send".to_owned());
        };
        let mut input = form.given.clone();
        for field in &form.fields {
            let key = &field.declaration.key;
            match given(field) {
                Some(value) => input.push((key.clone(), value)),
                None if form.is_optional(key) => {}
                None => {
                    let label = field.declaration.label.as_ref().unwrap_or(key);
                    return Err(format!("{label} is still empty"));
                }
            }
        }
        let (plugin, action) = (form.plugin.clone(), form.action.clone());
        self.start_action(&plugin, &action, input)
    }

    fn shows_form_of(&self, plugin: &str, action: &str) -> bool {
        matches!(&self.screen, Screen::Form(form) if form.plugin == plugin && form.action.id == action)
    }

    /// Ends the run of an action a page started: its next question, or back where it was started with its provider
    /// asked again, since whatever the action did shows there.
    pub(super) fn finish_on_a_page(
        &mut self,
        plugin: &str,
        action: &str,
        finished: ActionResult,
    ) -> Result<Command, String> {
        let again = self.list_provider(plugin);
        match finished {
            ActionResult::Answered(answer) => {
                if let Some(asked) = declared::asked(&answer) {
                    return self.ask_more(plugin, action, asked).map(|()| again);
                }
                let label = self
                    .declared(plugin, action)
                    .map_or_else(|_| action.to_owned(), |declared| declared.label);
                if self.shows_form_of(plugin, action) {
                    self.back();
                }
                self.notice = Some(format!("{label}: done"));
                Ok(again)
            }
            ActionResult::Cancelled(_) => {
                self.notice = Some("Stopped before it finished.".to_owned());
                Ok(again)
            }
            ActionResult::Failed(why) => {
                self.after_failure = Some(again);
                Err(why)
            }
        }
    }

    /// Shows what an action's answer asked for, what was given for it before kept for its next run.
    fn ask_more(&mut self, plugin: &str, action: &str, asked: Asked) -> Result<(), String> {
        let declared = self.declared(plugin, action)?;
        let field = declared
            .inputs
            .iter()
            .find(|input| input.declaration.key == asked.input)
            .map(field_of)
            .ok_or_else(|| {
                format!(
                    "{} asks for something this program cannot give",
                    self.name_of(plugin)
                )
            })?;
        let mut form = Form {
            plugin: plugin.to_owned(),
            action: declared,
            item: None,
            given: Vec::new(),
            fields: vec![field],
            asked: None,
        };
        let replaces = self.shows_form_of(plugin, action);
        if let (true, Screen::Form(before)) = (replaces, &self.screen) {
            form.item.clone_from(&before.item);
            form.given.clone_from(&before.given);
            for field in &before.fields {
                let key = &field.declaration.key;
                if let (true, Some(value)) = (*key != asked.input, given(field)) {
                    form.given.push((key.clone(), value));
                }
            }
        }
        form.asked = Some(asked);
        if replaces {
            self.screen = Screen::Form(form);
        } else {
            self.push(Screen::Form(form));
        }
        Ok(())
    }

    /// What the application's own login is called, none where a map cannot name it.
    pub fn own_login(&self) -> Option<&str> {
        self.model_map_place()?;
        self.session().loader.as_ref()?.own_login.as_deref()
    }

    /// How the application's own login stands, as the front door lists it.
    pub fn own_login_item(&self) -> Option<&declared::Item> {
        self.item(&self.model_map_place()?.front_door, OWN_LOGIN_ITEM)
    }

    fn model_map_place(&self) -> Option<&ModelMapPlace> {
        self.session().loader.as_ref()?.model_map.as_ref()
    }

    /// Whether the application's models can be mapped here at all.
    pub fn maps_models(&self) -> bool {
        self.model_map_place().is_some()
    }

    /// Reads the map anew as the front door's setting holds it.
    pub(super) fn read_mapping(&mut self, client: &RuntimeClient) {
        let Some(place) = self.model_map_place().cloned() else {
            return;
        };
        self.mapping = match self.plugin_named(&place.front_door) {
            Some(plugin) => client
                .config_get(&plugin.config, &place.setting)
                .and_then(|stored| Mapping::read(stored.as_ref())),
            None => Err(format!("{} is not on", place.front_door)),
        };
    }

    /// Changes the map as it is stored now and writes it whole, so a change made elsewhere meanwhile is kept.
    fn change_mapping(
        &mut self,
        client: &RuntimeClient,
        change: impl FnOnce(&mut Mapping),
    ) -> Result<(), String> {
        self.read_mapping(client);
        let mut mapping = self.mapping.clone()?;
        change(&mut mapping);
        let place = self
            .model_map_place()
            .ok_or("this application's models cannot be chosen")?;
        let plugin = self
            .plugin_named(&place.front_door)
            .ok_or_else(|| format!("{} is not on", place.front_door))?;
        client.config_set(&plugin.config, &place.setting, &mapping.to_tree())?;
        self.read_mapping(client);
        self.mapping.clone().map(|_| ())
    }

    /// Changes the chain the Pick page stands in and returns to its slot.
    fn change_picked(
        &mut self,
        client: &RuntimeClient,
        change: impl FnOnce(&mut Mapping, &str, usize),
    ) -> Result<Command, String> {
        let Screen::Page(Page::Pick { slot, position }) = self.screen.clone() else {
            return Err("no model is being chosen".to_owned());
        };
        self.change_mapping(client, |mapping| change(mapping, &slot, position))?;
        self.back();
        self.notice = Some("Saved.".to_owned());
        Ok(Command::None)
    }

    pub(super) fn choose(
        &mut self,
        client: &RuntimeClient,
        target: Target,
    ) -> Result<Command, String> {
        self.change_picked(client, |mapping, slot, position| {
            mapping.choose(slot, position, target);
        })
    }

    pub(super) fn take_out(&mut self, client: &RuntimeClient) -> Result<Command, String> {
        self.change_picked(client, Mapping::take_out)
    }

    /// Installs a provider the Add page offers, for this loader alone.
    pub(super) fn install_provider(&mut self, plugin: &str) -> Result<Command, String> {
        if !self
            .installable_providers()
            .iter()
            .any(|(id, _)| id == plugin)
        {
            return Err(format!("{plugin} is not offered here"));
        }
        self.start_install(plugin)
    }
}
