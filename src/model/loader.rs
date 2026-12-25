//! A loader's home: the pages its user walks through, the actions its plugins offer there, and the models its
//! application is mapped to.

use weivel_rust::host::Tree;

use super::answering::Gone;
use super::declared::{
    self, Asked, Declared, ItemState, Items, Ready, actions, listed, plugin_name, provides, text,
};
use super::mapping::{Mapping, Target};
use super::ready::Pick;
use super::{
    ActionResult, CHECKING, Choosing, Command, Field, FieldValue, ListRequest, Model, Pending,
    Redacted, Screen, Session, SessionPlugin,
};
use crate::runtime_client::{
    FieldKind, ModelMapPlace, Problem, Reach, RunActionRequest, RuntimeClient,
};

const MODELS_LOST: &str = "the models you chose are missing from your settings, so choose them again or start with your \
                           own login";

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
    /// What the user picked instead of typing the inputs it gives.
    pub picked: Option<Ready>,
    /// What the user agreed to let the plugin reach for this very action, so it is asked for once.
    pub agreed: Option<String>,
    /// What the action's last answer asked for, shown above the fields.
    pub asked: Option<Asked>,
}

impl Form {
    /// @implNote What the action says of an input that may stay empty is wrong for a picked entry, which needs it.
    pub fn help(&self, key: &str) -> Option<&str> {
        self.action
            .inputs
            .iter()
            .find(|input| input.declaration.key == key)
            .filter(|input| self.picked.is_none() || !input.optional)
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

    /// The page that helps with what is asked, an answer's own before the picked entry's.
    pub fn address(&self) -> Option<&str> {
        match &self.asked {
            Some(asked) => asked.url.as_deref(),
            None => self
                .picked
                .as_ref()?
                .link
                .as_ref()
                .map(|link| link.url.as_str()),
        }
    }

    /// @implNote A picked entry names each input it has no use for, so none that is asked for may stay empty.
    fn is_optional(&self, key: &str) -> bool {
        self.asked.is_none()
            && self.picked.is_none()
            && self
                .action
                .inputs
                .iter()
                .any(|input| input.declaration.key == key && input.optional)
    }
}

/// What a yes does.
#[derive(Debug, Clone, PartialEq)]
enum Then {
    /// Goes on to the form of what the action still needs.
    Ask(Declared),
    Run {
        action: Declared,
        input: Vec<(String, Redacted)>,
        approved_reach: Option<String>,
    },
    SwitchOff,
    /// Gets the plugin a picked entry is for.
    Get(Pick),
}

/// Something that asks first: nothing is done until the user says yes.
#[derive(Debug, Clone, PartialEq)]
pub struct Confirmation {
    pub plugin: String,
    pub item: Option<Chosen>,
    pub question: String,
    /// What the yes lets the plugin reach, or no longer reach.
    pub reach: Option<Reach>,
    /// What the yes is called.
    pub yes: String,
    pub danger: bool,
    then: Then,
}

impl Confirmation {
    /// Asks whether to get the plugin called `name` that the pick is for.
    pub(super) fn to_get(pick: &Pick, name: String, question: String, yes: &str) -> Confirmation {
        Confirmation {
            plugin: name,
            item: None,
            question,
            reach: None,
            yes: yes.to_owned(),
            danger: false,
            then: Then::Get(pick.clone()),
        }
    }

    /// What is gone after a yes, none when nothing is.
    pub fn gone(&self) -> Option<Gone> {
        let plugin = self.plugin.clone();
        match &self.then {
            Then::SwitchOff => Some(Gone::Provider { plugin }),
            Then::Ask(action) | Then::Run { action, .. } if action.takes_out => {
                let item = self.item.as_ref()?.id.clone();
                Some(Gone::Item { plugin, item })
            }
            _ => None,
        }
    }
}

/// An item whose action takes it out of its plugin's settings, with the models that go with it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Leaving {
    plugin: String,
    item: Chosen,
    targets: Vec<Target>,
    /// Whether its action was stopped or failed, so that nobody knows yet what it did.
    is_cut_short: bool,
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
        advanced: false,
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

/// The input that takes the item an action runs on, given that item.
fn given_for(action: &Declared, item: Option<&Chosen>) -> Vec<(String, Redacted)> {
    action
        .item
        .iter()
        .zip(item)
        .map(|(input, item)| (input.clone(), Redacted(Tree::Text(item.id.clone()))))
        .collect()
}

/// The inputs of `action` its user still has to give.
fn asked_of<'a>(action: &'a Declared, given: &[(String, Redacted)]) -> Vec<&'a declared::Input> {
    action
        .inputs
        .iter()
        .filter(|input| !input.asked)
        .filter(|input| !given.iter().any(|(name, _)| *name == input.declaration.key))
        .collect()
}

impl Model {
    pub(super) fn provider_capability(&self) -> Option<&str> {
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
            .map(|plugin| plugin_name(&plugin.description))
            .or_else(|| {
                let off = self.switched_off_providers();
                off.into_iter()
                    .find(|(off, _)| off == id)
                    .map(|(_, name)| name)
            })
            .unwrap_or_else(|| id.to_owned())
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
            .filter(|row| {
                declared::states_capability(row, capability) && !declared::is_switched_off(row)
            })
            .filter_map(|row| {
                let id = text(row, "id")?.to_owned();
                Some((id, plugin_name(row)))
            })
            .collect()
    }

    /// The providers the user switched off, each with its name.
    pub fn switched_off_providers(&self) -> Vec<(String, String)> {
        let Some(capability) = self.provider_capability() else {
            return Vec::new();
        };
        self.session()
            .plugin_groups
            .detected
            .iter()
            .filter(|row| {
                declared::states_capability(row, capability) && declared::is_switched_off(row)
            })
            .filter_map(|row| Some((text(row, "id")?.to_owned(), plugin_name(row))))
            .collect()
    }

    fn listing_request(&self, plugin: &SessionPlugin) -> Option<RunActionRequest> {
        let action = actions(&plugin.description)
            .into_iter()
            .find(|action| action.lists)?;
        Some(self.request(&plugin.config.plugin, &action.id, Vec::new()))
    }

    /// Asks every plugin that lists its items to list them, on the terminal's worker: the providers, and a front door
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
            approved_reach: None,
        }
    }

    /// Takes a listing's answer, and leaves the page of an item that is gone from it. One the user's cancel of an
    /// action stopped along with it is asked for again.
    pub(super) fn take_listing(
        &mut self,
        plugin: &str,
        round: u32,
        result: ActionResult,
        client: &RuntimeClient,
    ) -> Command {
        let answered = (plugin.to_owned(), round);
        if !self.awaited.contains(&answered) {
            return Command::None;
        }
        self.awaited.retain(|awaited| *awaited != answered);
        if self.awaited.is_empty() && self.notice.as_deref() == Some(CHECKING) {
            self.notice = None;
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
        if self
            .leaving
            .as_ref()
            .is_some_and(|leaving| leaving.plugin == plugin)
        {
            self.settle_leaving(client);
        }
        if let Screen::Page(Page::Item { plugin, item }) = &self.screen
            && self.item(plugin, item).is_none()
        {
            self.back();
        }
        Command::None
    }

    /// Takes the models of an item that is out of its plugin's settings out of the map too, and says so of one whose
    /// action was cut short, since the settings are changed before the action's call.
    fn settle_leaving(&mut self, client: &RuntimeClient) {
        let Some(leaving) = self.leaving.take() else {
            return;
        };
        let is_known = matches!(self.listing(&leaving.plugin), Some(Listing::Answered(_)));
        let is_out = self
            .item(&leaving.plugin, &leaving.item.id)
            .is_none_or(|item| item.state == ItemState::Unused);
        if !is_known || !is_out {
            return;
        }
        if leaving.is_cut_short {
            let label = &leaving.item.label;
            self.notice = Some(format!(
                "{label} was removed all the same, before the stop."
            ));
        }
        let targets = leaving.targets;
        if !targets.is_empty()
            && let Err(why) = self.change_mapping(client, |mapping| mapping.drop_targets(&targets))
        {
            self.failure = Some(why);
        }
    }

    pub fn item(&self, plugin: &str, id: &str) -> Option<&declared::Item> {
        match self.listing(plugin)? {
            Listing::Answered(items) => items.items.iter().find(|item| item.id == id),
            _ => None,
        }
    }

    pub(super) fn declared(&self, plugin: &str, action: &str) -> Result<Declared, String> {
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
        client: &RuntimeClient,
    ) -> Result<Command, String> {
        self.refuse_while_busy()?;
        let action = self.declared(plugin, action)?;
        let given = given_for(&action, item.as_ref());
        let lacks_nothing = asked_of(&action, &given).iter().all(|input| input.optional);
        let then = if lacks_nothing {
            None
        } else {
            Some(Then::Ask(action.clone()))
        };
        if let Some(then) = then {
            return match action.confirm.clone() {
                Some(question) => {
                    self.confirm(plugin, item, question, None, &action, then);
                    Ok(Command::None)
                }
                None => {
                    self.show_form(plugin.to_owned(), action, item);
                    Ok(Command::None)
                }
            };
        }
        let question = action.confirm.clone();
        self.run_once_agreed(plugin, action, item, given, question, client)
    }

    /// Runs `action` with all it needs, once the user answered its question and agreed to what it changes of what the
    /// plugin may reach, where it has either.
    pub(super) fn run_once_agreed(
        &mut self,
        plugin: &str,
        action: Declared,
        item: Option<Chosen>,
        input: Vec<(String, Redacted)>,
        question: Option<String>,
        client: &RuntimeClient,
    ) -> Result<Command, String> {
        self.refuse_while_busy()?;
        let reach = if action.changes_a_setting {
            client.action_reach(&self.request(plugin, &action.id, input.clone()))?
        } else {
            None
        };
        let agreed = self
            .agreed_for(plugin, &action.id)
            .filter(|agreed| reach.as_ref().is_some_and(|reach| reach.places == *agreed));
        if question.is_none() && (reach.is_none() || agreed.is_some()) {
            return self.start_action(plugin, &action, item, input, agreed);
        }
        let question = question.unwrap_or_else(|| format!("{}?", action.label));
        let then = Then::Run {
            action: action.clone(),
            input,
            approved_reach: reach.as_ref().map(|reach| reach.places.clone()),
        };
        self.confirm(plugin, item, question, reach, &action, then);
        Ok(Command::None)
    }

    fn confirm(
        &mut self,
        plugin: &str,
        item: Option<Chosen>,
        question: String,
        reach: Option<Reach>,
        action: &Declared,
        then: Then,
    ) {
        self.push(Screen::Confirm(Confirmation {
            plugin: plugin.to_owned(),
            item,
            question,
            reach,
            yes: action.label.clone(),
            danger: action.danger,
            then,
        }));
    }

    pub(super) fn confirmed(&mut self, client: &RuntimeClient) -> Result<Command, String> {
        let Screen::Confirm(confirmation) = self.screen.clone() else {
            return Err("there is nothing to confirm".to_owned());
        };
        self.back();
        let Confirmation {
            plugin, item, then, ..
        } = confirmation;
        match then {
            Then::Ask(action) => {
                self.show_form(plugin, action, item);
                Ok(Command::None)
            }
            Then::Run {
                action,
                input,
                approved_reach,
            } => {
                if let Screen::Form(form) | Screen::Choosing(Choosing { form, .. }) =
                    &mut self.screen
                {
                    form.agreed.clone_from(&approved_reach);
                }
                self.start_action(&plugin, &action, item, input, approved_reach)
            }
            Then::SwitchOff => self.switch(client, &plugin, false),
            Then::Get(pick) => self.get(pick, client),
        }
    }

    fn show_form(&mut self, plugin: String, action: Declared, item: Option<Chosen>) {
        let given = given_for(&action, item.as_ref());
        let fields = asked_of(&action, &given)
            .into_iter()
            .map(field_of)
            .collect();
        self.push(Screen::Form(Form {
            plugin,
            action,
            item,
            given,
            fields,
            picked: None,
            agreed: None,
            asked: None,
        }));
    }

    /// The form of what `entry` leaves open, shown even where that is nothing, since it says what the entry is.
    pub(super) fn show_picked_form(&mut self, plugin: String, action: Declared, entry: Ready) {
        let fields = action
            .inputs
            .iter()
            .filter(|input| !input.asked && entry.leaves_open(&input.declaration.key))
            .map(field_of)
            .collect();
        let given = action
            .ready_input
            .iter()
            .map(|input| (input.clone(), Redacted(Tree::Text(entry.id.clone()))))
            .collect();
        self.push(Screen::Form(Form {
            plugin,
            action,
            item: None,
            given,
            fields,
            picked: Some(entry),
            agreed: None,
            asked: None,
        }));
    }

    /// What the user agreed to let the plugin reach for the action whose form is shown.
    fn agreed_for(&self, plugin: &str, action: &str) -> Option<String> {
        match &self.screen {
            Screen::Form(form) | Screen::Choosing(Choosing { form, .. })
                if form.plugin == plugin && form.action.id == action =>
            {
                form.agreed.clone()
            }
            _ => None,
        }
    }

    fn start_action(
        &mut self,
        plugin: &str,
        action: &Declared,
        item: Option<Chosen>,
        input: Vec<(String, Redacted)>,
        approved_reach: Option<String>,
    ) -> Result<Command, String> {
        self.refuse_while_busy()?;
        self.leaving = item.filter(|_| action.takes_out).map(|item| {
            let gone = Gone::Item {
                plugin: plugin.to_owned(),
                item: item.id.clone(),
            };
            Leaving {
                plugin: plugin.to_owned(),
                targets: self.targets_of(&gone),
                item,
                is_cut_short: false,
            }
        });
        self.pending = Some(Pending::Action {
            plugin: plugin.to_owned(),
            action: action.id.clone(),
        });
        Ok(Command::RunAction(RunActionRequest {
            approved_reach,
            ..self.request(plugin, &action.id, input)
        }))
    }

    /// Runs the form's action once everything it needs is filled in.
    pub(super) fn submit(&mut self, client: &RuntimeClient) -> Result<Command, String> {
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
        let (plugin, action, item) = (form.plugin.clone(), form.action.clone(), form.item.clone());
        self.run_once_agreed(&plugin, action, item, input, None, client)
    }

    pub(super) fn ask_to_switch_off(&mut self, plugin: &str) -> Result<Command, String> {
        self.refuse_while_busy()?;
        self.push(Screen::Confirm(Confirmation {
            plugin: plugin.to_owned(),
            item: None,
            question: format!("Switch {} off?", self.name_of(plugin)),
            reach: None,
            yes: "Switch it off".to_owned(),
            danger: false,
            then: Then::SwitchOff,
        }));
        Ok(Command::None)
    }

    /// Switches a provider on or off for this loader alone, and reads the session anew.
    pub(super) fn switch(
        &mut self,
        client: &RuntimeClient,
        plugin: &str,
        on: bool,
    ) -> Result<Command, String> {
        self.refuse_while_busy()?;
        let session = self.session();
        let beside = session
            .plugins
            .first()
            .ok_or("nothing here is installed, so nothing can be switched")?;
        client.switch_plugin(&beside.config, plugin, on)?;
        let name = self.name_of(plugin);
        let read = Session::read(
            client,
            &session.install.environment.0,
            session.loader.is_some().then_some(session.host.as_str()),
        )?;
        self.take_session(read, client)?;
        self.notice = Some(format!("{name} is {}.", if on { "on" } else { "off" }));
        Ok(self.list_all())
    }

    /// Shows `session` from now on, with nothing kept of what a plugin that is gone from it said.
    pub(super) fn take_session(
        &mut self,
        session: Session,
        client: &RuntimeClient,
    ) -> Result<(), String> {
        self.session = session;
        let plugins: Vec<String> = self
            .session
            .plugins
            .iter()
            .map(|plugin| plugin.config.plugin.clone())
            .collect();
        self.listings.retain(|(plugin, _)| plugins.contains(plugin));
        self.awaited.retain(|(plugin, _)| plugins.contains(plugin));
        self.read_mapping(client);
        self.navigate(client)
    }

    pub(super) fn shows_form_of(&self, plugin: &str, action: &str) -> bool {
        matches!(
            &self.screen,
            Screen::Form(form) | Screen::Choosing(Choosing { form, .. })
                if form.plugin == plugin && form.action.id == action
        )
    }

    /// What the action that is shown is called: what was picked for it, else its own label.
    fn called(&self, plugin: &str, action: &str) -> String {
        match &self.screen {
            Screen::Form(Form {
                picked: Some(picked),
                ..
            })
            | Screen::Choosing(Choosing {
                form:
                    Form {
                        picked: Some(picked),
                        ..
                    },
                ..
            }) => picked.label.clone(),
            _ => self
                .declared(plugin, action)
                .map_or_else(|_| action.to_owned(), |declared| declared.label),
        }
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
        if let Some(leaving) = &mut self.leaving {
            leaving.is_cut_short = !matches!(finished, ActionResult::Answered(_));
        }
        match finished {
            ActionResult::Answered(answer) => {
                if let Some(asked) = declared::asked(&answer) {
                    return self.ask_more(plugin, action, asked).map(|()| again);
                }
                let label = self.called(plugin, action);
                self.leave_action(plugin, action);
                self.notice = Some(match declared::text(&answer, "said") {
                    Some(said) => format!("{label}: done. {said}"),
                    None => format!("{label}: done"),
                });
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
            picked: None,
            agreed: None,
            asked: None,
        };
        let replaces = self.shows_form_of(plugin, action);
        if let (true, Screen::Form(before) | Screen::Choosing(Choosing { form: before, .. })) =
            (replaces, &self.screen)
        {
            form.item.clone_from(&before.item);
            form.picked.clone_from(&before.picked);
            form.agreed.clone_from(&before.agreed);
            form.given.clone_from(&before.given);
            for field in &before.fields {
                let key = &field.declaration.key;
                if let (true, Some(value)) = (*key != asked.input, given(field)) {
                    form.given.push((key.clone(), value));
                }
            }
        }
        form.asked = Some(asked.clone());
        if !asked.choices.is_empty() {
            self.offer(form, &asked);
        } else if replaces {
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

    /// Why `page` has nothing to show for this application, none for one that has.
    pub fn refusal_of(&self, page: &Page) -> Option<String> {
        let loader = self.session().loader.as_ref()?;
        (*page == Page::Models && !self.maps_models()).then(|| {
            let application = &loader.application;
            format!("{application} lists the providers' models itself, so they are chosen there and there is no page for them here")
        })
    }

    /// Whether the application's models can be mapped here at all.
    pub fn maps_models(&self) -> bool {
        self.model_map_place().is_some()
    }

    /// What is wrong with a plugin that is on all the same, such as settings of it that cannot be read.
    ///
    /// Another version of it that lies damaged beside is no problem of the one that is on.
    fn problem_of(&self, plugin: &str) -> Option<String> {
        let version = declared::member(&self.plugin_named(plugin)?.description, "version");
        let is_its = |problem: &&Problem| {
            problem.id == plugin && problem.version.clone().map(Tree::Text).as_ref() == version
        };
        let problem = self.session().problems.iter().find(is_its)?;
        Some(problem.detail.clone())
    }

    /// Reads the map anew as the front door's setting holds it.
    pub(super) fn read_mapping(&mut self, client: &RuntimeClient) {
        self.missing_choice = None;
        self.is_own_choice_replaced = false;
        let Some(place) = self.model_map_place().cloned() else {
            return;
        };
        if let Some(problem) = self.problem_of(&place.front_door) {
            self.mapping = Err(problem);
            return;
        }
        let Some(front_door) = self.plugin_named(&place.front_door) else {
            self.mapping = Err(format!("{} is not on", place.front_door));
            return;
        };
        let front_door = front_door.config.clone();
        self.mapping = client
            .config_get(&front_door, &place.setting)
            .and_then(|stored| Mapping::read(stored.as_ref()));
        if let Ok(mapping) = &self.mapping {
            let is_chosen = !mapping.is_empty();
            match client.config_note(&front_door, &place.setting) {
                Ok(told) if is_chosen => {
                    self.is_own_choice_replaced = told.is_some_and(|note| note.is_lost);
                }
                Ok(told) => {
                    self.missing_choice = told.map(|note| match note.is_lost {
                        true => MODELS_LOST.to_owned(),
                        false => note.said,
                    });
                }
                Err(why) => self.mapping = Err(why),
            }
        }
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
        client
            .config_set(&plugin.config, &place.setting, &mapping.to_tree())
            .map_err(|refused| {
                let why = if refused.is_for_the_value {
                    format!("{} does not take it", self.name_of(&place.front_door))
                } else {
                    refused.said
                };
                format!("Your choice was not saved: {why}.")
            })?;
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

    /// Has the application's own login answer, as the user wants no more of the models that are missing.
    pub(super) fn start_with_own_login(
        &mut self,
        client: &RuntimeClient,
    ) -> Result<Command, String> {
        self.change_mapping(client, |mapping| *mapping = Mapping::default())?;
        self.notice = Some("Saved. It answers until you choose a model.".to_owned());
        Ok(Command::None)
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
