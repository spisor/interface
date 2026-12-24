//! What each page of a loader's home says, decided once for both renderers: where the user is, the lines above the
//! rows, and the rows with what choosing one asks of the model. No row claims more than its provider told.

use crate::model::declared::{
    Declared, Item, ItemState, Items, Ready, actions, plugin_name, setting_count,
};
use crate::model::mapping::{Mapping, Target};
use crate::model::{
    Answering, Choosing, Chosen, Confirmation, Form, Gone, Listing, Message, Model, Page, Pending,
    Pickable, Screen, SessionPlugin,
};
use crate::runtime_client::{EntryKind, NavigationEntry, Problem};
use crate::theme::Role;

/// One line of a page: what it is, how it stands, and what choosing it does, nothing for a line that only tells.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub label: String,
    pub detail: String,
    pub role: Role,
    pub message: Option<Message>,
    pub heading: bool,
    /// What is told beneath it.
    pub more: Option<String>,
}

impl Row {
    fn choice(label: impl Into<String>, detail: impl Into<String>, message: Message) -> Row {
        Row {
            label: label.into(),
            detail: detail.into(),
            role: Role::TextMuted,
            message: Some(message),
            heading: false,
            more: None,
        }
    }

    fn heading(label: impl Into<String>, detail: impl Into<String>) -> Row {
        Row {
            message: None,
            heading: true,
            ..Row::choice(label, detail, Message::Back)
        }
    }

    fn told(label: impl Into<String>, detail: impl Into<String>, role: Role) -> Row {
        Row {
            message: None,
            role,
            ..Row::choice(label, detail, Message::Back)
        }
    }

    fn standing(self, role: Role) -> Row {
        Row { role, ..self }
    }

    fn telling(self, more: Option<String>) -> Row {
        Row { more, ..self }
    }

    /// Tells beneath the row what the user can do about how it stands.
    fn advising(self, fix: Option<&String>) -> Row {
        self.telling(fix.map(|fix| format!("To do: {fix}")))
    }
}

/// A page as a renderer draws it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shown {
    pub path: Vec<String>,
    pub lead: Vec<String>,
    pub rows: Vec<Row>,
}

impl Shown {
    pub fn title(&self) -> String {
        self.path.join(" / ")
    }

    /// The row to stand on when `wanted` cannot be chosen: the next one that can, else the last one before it.
    pub fn settled(&self, wanted: usize) -> usize {
        let can = |index: &usize| {
            self.rows
                .get(*index)
                .is_some_and(|row| row.message.is_some())
        };
        (wanted..self.rows.len())
            .find(can)
            .or_else(|| (0..wanted.min(self.rows.len())).rev().find(can))
            .unwrap_or(0)
    }

    /// The row `steps` choices further down, or up for fewer than none, staying on the outermost one.
    pub fn moved(&self, from: usize, down: bool) -> usize {
        let from = self.settled(from);
        let can = |index: &usize| self.rows[*index].message.is_some();
        let next = if down {
            (from + 1..self.rows.len()).find(can)
        } else {
            (0..from).rev().find(can)
        };
        next.unwrap_or(from)
    }
}

fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
}

fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn capitalised(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

fn application(model: &Model) -> String {
    model.session().loader.as_ref().map_or_else(
        || model.session().host.clone(),
        |loader| loader.application.clone(),
    )
}

/// When the item's limit ends by the user's clock, none for one that is not limited or no longer is.
fn limited_until(model: &Model, item: &Item) -> Option<String> {
    (item.state == ItemState::Limited)
        .then(|| item.until.and_then(|until| model.clock.until(until)))
        .flatten()
}

/// How an item stands in one short line, its own words first, and the role it is drawn in.
fn standing_of(model: &Model, item: &Item) -> (String, Role) {
    let said = |otherwise: &str| item.said.clone().unwrap_or_else(|| otherwise.to_owned());
    match item.state {
        ItemState::Ready => (said("added"), Role::SuccessText),
        ItemState::Limited => match (limited_until(model, item), item.until) {
            (Some(until), _) => (format!("limited until {until}"), Role::WarningText),
            (None, Some(_)) => ("its limit is over".to_owned(), Role::SuccessText),
            (None, None) => (
                "limited, nobody said until when".to_owned(),
                Role::WarningText,
            ),
        },
        ItemState::Paused => ("paused".to_owned(), Role::TextMuted),
        ItemState::Problem => (said("needs attention"), Role::DangerText),
        ItemState::Unused => (said("not used"), Role::TextMuted),
        ItemState::Other => (said(&item.state_name), Role::TextMuted),
    }
}

fn is_limited(model: &Model, item: &Item) -> bool {
    item.state == ItemState::Limited
        && (item.until.is_none() || limited_until(model, item).is_some())
}

/// How a provider stands, by what its listing says and never by a guess.
fn provider_standing(model: &Model, plugin: &str) -> (String, Role) {
    let items = match model.listing(plugin) {
        None => return ("on, it does not say more".to_owned(), Role::TextMuted),
        Some(Listing::Asking) => return ("checking...".to_owned(), Role::TextMuted),
        Some(Listing::Failed(why)) => {
            return (
                format!("does not work: {}", first_line(why)),
                Role::DangerText,
            );
        }
        Some(Listing::Answered(items)) => &items.items,
    };
    if items.is_empty() {
        return ("on, nothing added yet".to_owned(), Role::WarningText);
    }
    if let Some(item) = items.iter().find(|item| item.state == ItemState::Problem) {
        let (said, role) = standing_of(model, item);
        return (format!("{}: {said}", item.label), role);
    }
    let limited = items.iter().filter(|item| is_limited(model, item)).count();
    if limited > 0 {
        return (
            format!("{limited} of {} limited", items.len()),
            Role::WarningText,
        );
    }
    if let [only] = items.as_slice() {
        let (said, role) = standing_of(model, only);
        return (format!("{}: {said}", only.label), role);
    }
    (format!("{} added", items.len()), Role::SuccessText)
}

fn needs_attention(model: &Model, plugin: &str) -> bool {
    match model.listing(plugin) {
        Some(Listing::Failed(_)) => true,
        Some(Listing::Answered(items)) => items
            .items
            .iter()
            .any(|item| item.state == ItemState::Problem),
        _ => false,
    }
}

fn answered<'a>(model: &'a Model, plugin: &SessionPlugin) -> Option<&'a Items> {
    match model.listing(&plugin.config.plugin) {
        Some(Listing::Answered(items)) => Some(items),
        _ => None,
    }
}

fn is_asking(model: &Model) -> bool {
    model
        .listings
        .iter()
        .any(|(_, listing)| *listing == Listing::Asking)
}

fn providers_summary(model: &Model) -> (String, Role) {
    let providers = model.providers();
    if providers.is_empty() {
        let is_alone = !model.maps_models() || model.mapping.as_ref().is_ok_and(Mapping::is_empty);
        let own = if is_alone {
            format!("none, {} uses its own login", application(model))
        } else {
            "none".to_owned()
        };
        return (own, Role::TextMuted);
    }
    let attention = providers
        .iter()
        .filter(|plugin| needs_attention(model, &plugin.config.plugin))
        .count();
    if attention > 0 {
        let needs = if attention == 1 { "needs" } else { "need" };
        let said = format!("{} on, {attention} {needs} attention", providers.len());
        return (said, Role::WarningText);
    }
    (format!("{} on", providers.len()), Role::TextMuted)
}

fn accounts_summary(model: &Model) -> (String, Role) {
    let items: Vec<&Item> = model
        .providers()
        .into_iter()
        .filter_map(|plugin| answered(model, plugin))
        .flat_map(|items| &items.items)
        .chain(model.own_login_item())
        .collect();
    let limited: Vec<&&Item> = items
        .iter()
        .filter(|item| is_limited(model, item))
        .collect();
    if items.is_empty() {
        let said = if is_asking(model) {
            "checking..."
        } else {
            "none yet"
        };
        return (said.to_owned(), Role::TextMuted);
    }
    let until = match limited.as_slice() {
        [] => return (items.len().to_string(), Role::TextMuted),
        [only] => {
            limited_until(model, only).map_or_else(String::new, |until| format!(" until {until}"))
        }
        _ => String::new(),
    };
    let said = format!("{}, {} limited{until}", items.len(), limited.len());
    (said, Role::WarningText)
}

fn listed_in_words(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [only] => only.clone(),
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

/// The slots `is_wanted` of who answers them, as the user reads them, none when there are none.
fn slots_where(
    model: &Model,
    gone: Option<&Gone>,
    is_wanted: impl Fn(&Answering) -> bool,
) -> Option<String> {
    let names: Vec<String> = model
        .slots()
        .iter()
        .filter(|slot| is_wanted(&model.answering(slot, gone)))
        .map(|slot| capitalised(slot))
        .collect();
    (!names.is_empty()).then(|| listed_in_words(&names))
}

/// Whose login answers while no model is chosen though a provider is on, and how to choose one.
fn left_to_own_login(model: &Model) -> Option<String> {
    let login = model.own_login()?;
    model.is_own_login_left_alone().then(|| {
        format!(
            "No model is chosen, so \"{login}\" still answers, as long as you are signed in with it, and no provider is \
             asked. To use a provider, choose one of its models under Models."
        )
    })
}

/// That the models chosen for this application alone are lost, and which answer instead.
fn replaced_choice(model: &Model) -> Option<String> {
    model.is_own_choice_replaced.then(|| {
        format!(
            "The models you chose for {} alone are missing from its settings, so the ones you chose for all your \
             applications answer. Choosing again changes those for all of them.",
            application(model)
        )
    })
}

/// What the way back to the application's own login is called, none where a map cannot name it.
fn start_with_own_login(model: &Model) -> Option<String> {
    let login = model.own_login()?;
    let named = login
        .strip_prefix("Your ")
        .map_or_else(|| login.to_owned(), |rest| format!("your {rest}"));
    Some(format!("Start with {named}"))
}

/// The way on for a user whose chosen models are missing and who wants none of them any more.
fn way_back_row(model: &Model) -> Option<Row> {
    let label = start_with_own_login(model).filter(|_| model.is_waiting_for_choice())?;
    Some(Row::choice(label, "", Message::StartWithOwnLogin))
}

/// Who answers once the only model that is chosen is taken out, nothing while more are chosen.
fn left_after_the_last(model: &Model) -> String {
    let is_last = model
        .mapping
        .as_ref()
        .is_ok_and(|mapping| mapping.targets().count() == 1);
    match model.own_login() {
        Some(login) if is_last => format!("no model is chosen then, and {login} answers"),
        _ => String::new(),
    }
}

/// Which requests nobody answers, and what to do about it, none while each has an answer or it is not known.
fn unanswered(model: &Model) -> Option<String> {
    if !model.maps_models() {
        return None;
    }
    if model.is_waiting_for_choice() {
        let why = model.missing_choice.as_deref().unwrap_or_default();
        return Some(format!(
            "{}. Until then prompts are refused, unless a session that still runs knows your earlier choice.",
            capitalised(why)
        ));
    }
    let refused = slots_where(model, None, |answering| *answering == Answering::Nobody)?;
    let why = match &model.mapping {
        Err(why) => {
            let why = first_line(why);
            return Some(format!(
                "{why}, so nobody knows what you chose for {refused}. An open window goes on with the models it had, and any \
                 other prompt is refused. Repair it, then open this again."
            ));
        }
        Ok(mapping) if mapping.is_empty() => "a provider is on, and no model is chosen",
        Ok(_) => "the chosen model is not there any more",
    };
    let choose = model.own_login().map_or_else(
        || "Choose a model".to_owned(),
        |login| format!("Choose a model or \"{login}\""),
    );
    Some(format!(
        "Requests for {refused} are refused now: {why}. {choose} under Models."
    ))
}

fn models_summary(model: &Model) -> (String, Role) {
    match &model.mapping {
        Err(why) => (first_line(why).to_owned(), Role::DangerText),
        Ok(_) if model.is_waiting_for_choice() => {
            ("missing, choose them again".to_owned(), Role::DangerText)
        }
        Ok(_) if model.is_own_login_left_alone() => (
            format!("none chosen, {} answers", own_login_name(model)),
            Role::TextMuted,
        ),
        Ok(mapping) if mapping.is_empty() && !model.providers().is_empty() => (
            "none chosen yet, choose at least one".to_owned(),
            Role::WarningText,
        ),
        Ok(_) if unanswered(model).is_some() => {
            ("one is not there any more".to_owned(), Role::WarningText)
        }
        Ok(mapping) => {
            let chosen = model
                .slots()
                .iter()
                .filter(|slot| !mapping.chain(slot).is_empty())
                .count();
            let said = format!("{chosen} of {} chosen", model.slots().len());
            (said, Role::TextMuted)
        }
    }
}

fn summary_row(label: &str, summary: (String, Role), page: Page) -> Row {
    Row::choice(label, summary.0, Message::Show(page)).standing(summary.1)
}

/// The problems of the session, each with why and what to do about it: the enabled plugins the loader cannot run, and those
/// that run on settings that cannot be read.
fn problem_rows(model: &Model) -> Vec<Row> {
    let (running, stopped): (Vec<&Problem>, Vec<&Problem>) = model
        .session()
        .problems
        .iter()
        .partition(|problem| model.plugin_named(&problem.id).is_some());
    let mut rows = Vec::new();
    for (heading, problems) in [("Cannot start", stopped), ("Needs a repair", running)] {
        if !problems.is_empty() {
            rows.push(Row::heading(heading, ""));
        }
        rows.extend(problems.into_iter().map(|problem| {
            Row::told(&problem.id, &problem.detail, Role::DangerText).advising(problem.fix.as_ref())
        }));
    }
    rows
}

fn home(model: &Model) -> Vec<Row> {
    let mut rows = Vec::new();
    if model.can_start {
        rows.push(Row::choice(
            format!("Start {}", application(model)),
            "",
            Message::Start,
        ));
    }
    rows.push(summary_row(
        "Providers",
        providers_summary(model),
        Page::Providers,
    ));
    rows.push(summary_row(
        "Accounts",
        accounts_summary(model),
        Page::Accounts,
    ));
    if model.maps_models() {
        rows.push(summary_row("Models", models_summary(model), Page::Models));
        rows.extend(way_back_row(model));
    }
    rows.push(Row::choice("Settings", "", Message::Show(Page::Settings)));
    rows.push(Row::choice("Leave", "", Message::Leave));
    rows.extend(problem_rows(model));
    rows
}

fn add_row(label: &str) -> Row {
    Row::choice(label, "", Message::Show(Page::Add))
}

fn providers(model: &Model) -> Vec<Row> {
    let mut rows: Vec<Row> = model
        .providers()
        .into_iter()
        .map(|plugin| {
            let id = &plugin.config.plugin;
            let (said, role) = provider_standing(model, id);
            let page = Page::Provider { plugin: id.clone() };
            Row::choice(plugin_name(&plugin.description), said, Message::Show(page)).standing(role)
        })
        .collect();
    rows.extend(
        model
            .switched_off_providers()
            .into_iter()
            .map(|(id, name)| {
                Row::choice(name, "off", Message::Show(Page::Provider { plugin: id }))
            }),
    );
    rows.push(add_row("+ Add a provider"));
    rows.extend(problem_rows(model));
    rows
}

fn item_row(model: &Model, plugin: &str, item: &Item) -> Row {
    let (said, role) = standing_of(model, item);
    let page = Page::Item {
        plugin: plugin.to_owned(),
        item: item.id.clone(),
    };
    Row::choice(&item.label, said, Message::Show(page))
        .standing(role)
        .advising(item.fix.as_ref())
}

fn act(plugin: &str, action: &Declared, item: Option<Chosen>) -> Row {
    let role = if action.danger {
        Role::DangerText
    } else {
        Role::TextMuted
    };
    let message = Message::Act {
        plugin: plugin.to_owned(),
        action: action.id.clone(),
        item,
    };
    Row::choice(&action.label, "", message).standing(role)
}

/// The actions of a plugin that stand on their own, what it lists aside.
fn own_actions(plugin: &SessionPlugin) -> Vec<Declared> {
    actions(&plugin.description)
        .into_iter()
        .filter(|action| action.item.is_none() && !action.lists)
        .collect()
}

fn settings_row(plugin: &SessionPlugin, label: String) -> Option<Row> {
    let count = setting_count(&plugin.description);
    let entry = NavigationEntry {
        plugin: Some(plugin.config.plugin.clone()),
        kind: EntryKind::Settings,
        id: "settings".to_owned(),
        title: None,
        pinned: false,
    };
    (count > 0).then(|| {
        Row::choice(
            label,
            counted(count, "setting", "settings"),
            Message::Open(entry),
        )
    })
}

/// What switching a provider off or on means for the windows of the application, open ones too.
fn on_open_windows(model: &Model, on: bool) -> String {
    let application = application(model);
    if on {
        format!(
            "Open {application} windows that had it before use it again at once. Others get it once all of them are \
             closed."
        )
    } else {
        format!(
            "From now on no {application} window sends it anything, open ones included. An answer that is running ends \
             as it is."
        )
    }
}

/// What a change of the models means for the windows that are open, which keep what they were started with.
fn change_on_open_windows(model: &Model) -> String {
    let application = application(model);
    let without_login = model.own_login().map_or_else(String::new, |login| {
        format!(
            "A window that was opened without \"{login}\" cannot use it: open a new window, until then the next \
             model answers, if there is one. "
        )
    });
    format!(
        "Open {application} windows follow a change with their next prompt, but only a new window shows the new name \
         and takes the new model's size. {without_login}\
         Shorten a long conversation before you choose a smaller model, since that one may no longer be able to."
    )
}

fn switched_off(model: &Model, plugin: &str) -> Shown {
    let is_known = model
        .switched_off_providers()
        .iter()
        .any(|(id, _)| id == plugin);
    if !is_known {
        return Shown {
            lead: vec!["This provider is not there any more.".to_owned()],
            ..Shown::default()
        };
    }
    let on = Message::SwitchOn {
        plugin: plugin.to_owned(),
    };
    Shown {
        lead: vec!["It is off: its models answer nothing.".to_owned()],
        rows: vec![Row::choice("Switch on", "", on).telling(Some(on_open_windows(model, true)))],
        ..Shown::default()
    }
}

fn provider(model: &Model, plugin: &str) -> Shown {
    let Some(session_plugin) = model.plugin_named(plugin) else {
        return switched_off(model, plugin);
    };
    let mut rows = Vec::new();
    let mut lead = Vec::new();
    match model.listing(plugin) {
        Some(Listing::Answered(items)) => {
            rows.extend(items.items.iter().map(|item| item_row(model, plugin, item)));
            if items.items.is_empty() {
                lead.push("Nothing is added here yet.".to_owned());
            }
        }
        Some(Listing::Failed(why)) => lead.push(format!("It does not work: {}", why.trim())),
        Some(Listing::Asking) => lead.push("Checking...".to_owned()),
        None => lead.push("It is on and says nothing of how it stands.".to_owned()),
    }
    rows.extend(
        own_actions(session_plugin)
            .iter()
            .map(|action| act(plugin, action, None)),
    );
    rows.extend(settings_row(session_plugin, "Settings".to_owned()));
    let off = Message::SwitchOff {
        plugin: plugin.to_owned(),
    };
    rows.push(Row::choice("Switch off", "", off).telling(Some(on_open_windows(model, false))));
    Shown {
        lead,
        rows,
        ..Shown::default()
    }
}

/// An entry that is ready to pick, or the item it was added as already.
fn pick_row(offered: &Pickable) -> Row {
    match Model::page_of_pick(offered) {
        Some(page) => Row::choice(&offered.label, "added already", Message::Show(page))
            .standing(Role::SuccessText),
        None => Row::choice(
            &offered.label,
            offered.said.clone().unwrap_or_default(),
            Message::Pick(offered.pick.clone()),
        ),
    }
}

/// The lists of what is ready to pick that could not be read.
fn unread_lists(model: &Model) -> Vec<Row> {
    let mut rows = Vec::new();
    for plugin in model.providers() {
        for action in actions(&plugin.description) {
            if let Some(problem) = action.ready_problem {
                let name = plugin_name(&plugin.description);
                rows.push(Row::told(
                    format!("The list of {name} is missing"),
                    problem,
                    Role::WarningText,
                ));
            }
        }
    }
    rows
}

fn add(model: &Model) -> Shown {
    let mut rows: Vec<Row> = model.pickable().iter().map(pick_row).collect();
    rows.extend(unread_lists(model));
    let picks = rows.len();
    for plugin in model.providers() {
        let name = plugin_name(&plugin.description);
        rows.extend(own_actions(plugin).iter().map(|action| Row {
            detail: name.clone(),
            ..act(&plugin.config.plugin, action, None)
        }));
    }
    for (id, name) in model.installable_providers() {
        rows.push(Row::choice(
            format!("Install {name}"),
            "a further kind of provider",
            Message::InstallProvider { plugin: id },
        ));
    }
    if picks > 0 && rows.len() > picks {
        rows.insert(picks, Row::heading("Not in this list", ""));
    }
    let lead = if rows.is_empty() {
        "No provider can be added: none is on, and the catalog offers none."
    } else {
        "What do you want to add?"
    };
    Shown {
        lead: vec![lead.to_owned()],
        rows,
        ..Shown::default()
    }
}

fn own_login_account(model: &Model) -> Option<Row> {
    let item = model.own_login_item()?;
    let (said, role) = standing_of(model, item);
    Some(Row::told(own_login_name(model), said, role).advising(item.fix.as_ref()))
}

fn accounts(model: &Model) -> Vec<Row> {
    let mut rows: Vec<Row> = own_login_account(model).into_iter().collect();
    for plugin in model.providers() {
        let id = &plugin.config.plugin;
        let name = plugin_name(&plugin.description);
        match model.listing(id) {
            Some(Listing::Answered(items)) => {
                let none = if items.items.is_empty() {
                    "none yet"
                } else {
                    ""
                };
                rows.push(Row::heading(name, none));
                rows.extend(items.items.iter().map(|item| item_row(model, id, item)));
            }
            Some(_) => rows.push(Row::heading(name, provider_standing(model, id).0)),
            None => {}
        }
    }
    rows.push(add_row("+ Add an account"));
    rows
}

fn item(model: &Model, plugin: &str, id: &str) -> Shown {
    let (Some(session_plugin), Some(item)) = (model.plugin_named(plugin), model.item(plugin, id))
    else {
        return Shown {
            lead: vec!["It is not there any more.".to_owned()],
            ..Shown::default()
        };
    };
    let chosen = Chosen {
        id: item.id.clone(),
        label: item.label.clone(),
    };
    let offered = |action: &Declared| {
        action.item.is_some()
            && (action.states.is_empty() || action.states.contains(&item.state_name))
    };
    let mut lead = vec![capitalised(&standing_of(model, item).0)];
    lead.extend(item.fix.as_ref().map(|fix| format!("To do: {fix}")));
    Shown {
        lead,
        rows: actions(&session_plugin.description)
            .iter()
            .filter(|action| offered(action))
            .map(|action| act(plugin, action, Some(chosen.clone())))
            .collect(),
        ..Shown::default()
    }
}

/// What the provider's listing calls one of its models.
fn listed_name(model: &Model, provider: &str, id: &str) -> Option<String> {
    model.providers().into_iter().find_map(|plugin| {
        let items = answered(model, plugin)?;
        let name = items.provider.as_ref().unwrap_or(&plugin.config.plugin);
        (name == provider)
            .then(|| items.models.iter().find(|offered| offered.id == id))
            .flatten()
            .map(|offered| offered.name.clone())
    })
}

fn own_login_name(model: &Model) -> String {
    model
        .own_login()
        .map_or_else(|| "its own login".to_owned(), str::to_owned)
}

/// What the user knows a target as: the name the provider's listing or the map gives it, else the model's id; and
/// until when the application's own login is limited, where the front door knows.
fn target_name(model: &Model, target: &Target) -> String {
    match target {
        Target::OwnLogin => {
            let until = model
                .own_login_item()
                .and_then(|item| limited_until(model, item));
            let limit = until.map_or_else(String::new, |until| format!(" (limited until {until})"));
            own_login_name(model) + &limit
        }
        Target::Model {
            provider,
            model: id,
            name,
        } => listed_name(model, provider, id)
            .or_else(|| name.clone())
            .unwrap_or_else(|| format!("{id} ({provider})")),
    }
}

/// Who answers, as the user knows them, none where nobody does or it is not known.
fn answering_name(model: &Model, answering: &Answering) -> Option<String> {
    match answering {
        Answering::Itself => Some(own_login_name(model)),
        Answering::Target(target) => Some(target_name(model, target)),
        Answering::Nobody | Answering::Unknown => None,
    }
}

/// What is said of a slot nothing is chosen for: who answers it, and no name while that is not known for sure.
fn unset(model: &Model, slot: &str) -> String {
    let answering = model.answering(slot, None);
    if is_asking(model) && answering != Answering::Itself {
        return "not chosen".to_owned();
    }
    answering_name(model, &answering).map_or_else(
        || {
            if answering == Answering::Nobody {
                "not chosen: its requests are refused".to_owned()
            } else {
                "not chosen".to_owned()
            }
        },
        |answers| format!("not chosen: {answers} answers"),
    )
}

/// A chosen target as its slot shows it, one that is not there any more said to be so.
fn chosen_name(model: &Model, target: &Target) -> String {
    let name = target_name(model, target);
    if model.is_there(target, None) {
        name
    } else {
        format!("{name} (not there any more)")
    }
}

/// What `gone` changes of who answers, a line for each: where its models are chosen, and who answers then.
fn effects(model: &Model, gone: &Gone) -> Vec<String> {
    if !model.maps_models() {
        return Vec::new();
    }
    let targets = model.targets_of(gone);
    let is_chosen_in = |slot: &str| {
        let chain = model
            .mapping
            .as_ref()
            .map_or(&[][..], |mapping| mapping.chain(slot));
        chain.iter().any(|target| targets.contains(target))
    };
    let used: Vec<String> = model
        .slots()
        .iter()
        .filter(|slot| is_chosen_in(slot))
        .map(|slot| capitalised(slot))
        .collect();
    let mut lines = Vec::new();
    if !used.is_empty() {
        let goes = match gone {
            Gone::Item { .. } => ", and is taken out there too",
            Gone::Provider { .. } => "",
        };
        lines.push(format!("It is used for {}{goes}.", listed_in_words(&used)));
    }
    let mut after: Vec<(String, Vec<String>)> = Vec::new();
    for slot in model.slots() {
        let then = model.answering(slot, Some(gone));
        if then == model.answering(slot, None) {
            continue;
        }
        let said = match answering_name(model, &then) {
            Some(name) => format!("{name} answers"),
            None if then == Answering::Nobody => "the requests are refused".to_owned(),
            None => continue,
        };
        match after.iter_mut().find(|(known, _)| *known == said) {
            Some((_, slots)) => slots.push(capitalised(slot)),
            None => after.push((said, vec![capitalised(slot)])),
        }
    }
    lines.extend(
        after
            .into_iter()
            .map(|(said, slots)| format!("{}: {said} then.", listed_in_words(&slots))),
    );
    lines
}

fn models(model: &Model) -> Shown {
    let mapping = match &model.mapping {
        Ok(mapping) => mapping,
        Err(why) => {
            return Shown {
                lead: vec![format!("{}.", capitalised(why))],
                ..Shown::default()
            };
        }
    };
    let slots = model.slots().iter().map(|slot| {
        let names: Vec<String> = mapping
            .chain(slot)
            .iter()
            .map(|target| chosen_name(model, target))
            .collect();
        let is_all_there = mapping
            .chain(slot)
            .iter()
            .all(|target| model.is_there(target, None));
        let (said, role) = if names.is_empty() {
            let role = if model.is_own_login_left_alone() {
                Role::TextMuted
            } else {
                Role::WarningText
            };
            (unset(model, slot), role)
        } else if is_all_there {
            (names.join(", then "), Role::SuccessText)
        } else {
            (names.join(", then "), Role::WarningText)
        };
        let page = Page::Slot { slot: slot.clone() };
        Row::choice(capitalised(slot), said, Message::Show(page)).standing(role)
    });
    let rows = slots.chain(way_back_row(model)).collect();
    let mut lead = vec![format!(
        "What {} asks for, and the model that answers. Enter chooses one.",
        application(model)
    )];
    lead.extend(left_to_own_login(model));
    lead.extend(replaced_choice(model));
    lead.extend(unanswered(model));
    Shown {
        lead,
        rows,
        ..Shown::default()
    }
}

/// What holds for the order of `chain`: when the next one answers, and what two of them have in common.
fn order_lead(model: &Model, chain: &[Target]) -> Vec<String> {
    let mut lead = vec![
        "The first model answers. The next one does while the first is limited, paused, cannot be reached or has its key \
         refused."
            .to_owned(),
        change_on_open_windows(model),
    ];
    let shared = chain.iter().enumerate().find_map(|(place, target)| {
        let item = model.item_behind(target)?;
        let provider = provider_of(target);
        let other = chain[place + 1..].iter().find(|other| {
            provider_of(other) == provider && model.item_behind(other) == Some(item)
        })?;
        Some((target, other))
    });
    if let Some((one, other)) = shared {
        lead.push(format!(
            "{} and {} share one key: a limit stops both, so neither answers for the other then.",
            target_name(model, one),
            target_name(model, other)
        ));
    }
    let is_mixed = chain.contains(&Target::OwnLogin) && chain.len() > 1;
    let loader = model.session().loader.as_ref();
    if is_mixed && loader.is_some_and(|loader| loader.is_shortened) {
        lead.push(format!(
            "With another model beside it, {} may shorten a long conversation earlier, so that this model can take over.",
            application(model)
        ));
    }
    lead
}

fn provider_of(target: &Target) -> Option<&str> {
    match target {
        Target::Model { provider, .. } => Some(provider),
        Target::OwnLogin => None,
    }
}

fn slot(model: &Model, slot: &str) -> Shown {
    let chain = model
        .mapping
        .as_ref()
        .map_or(&[][..], |mapping| mapping.chain(slot));
    let pick = |position: usize| {
        Message::Show(Page::Pick {
            slot: slot.to_owned(),
            position,
        })
    };
    let mut rows: Vec<Row> = chain
        .iter()
        .enumerate()
        .map(|(position, target)| {
            let place = if position == 0 { "First" } else { "Then" };
            let role = if model.is_there(target, None) {
                Role::SuccessText
            } else {
                Role::WarningText
            };
            Row::choice(place, chosen_name(model, target), pick(position)).standing(role)
        })
        .collect();
    rows.push(Row::choice(
        if chain.is_empty() {
            "+ Choose a model"
        } else {
            "+ Add one behind it"
        },
        "",
        pick(chain.len()),
    ));
    Shown {
        lead: order_lead(model, chain),
        rows,
        ..Shown::default()
    }
}

/// The application's own login as the first thing to pick, with what answers through it.
fn own_login_row(model: &Model) -> Option<Row> {
    let name = model.own_login()?;
    let told = format!("the model {} asks for", application(model));
    Some(Row::choice(name, told, Message::Choose(Target::OwnLogin)))
}

fn pick(model: &Model, slot: &str, position: usize) -> Shown {
    let mut rows: Vec<Row> = own_login_row(model).into_iter().collect();
    for plugin in model.providers() {
        let Some(items) = answered(model, plugin).filter(|items| !items.models.is_empty()) else {
            continue;
        };
        rows.push(Row::heading(plugin_name(&plugin.description), ""));
        let provider = items.provider.as_ref().unwrap_or(&plugin.config.plugin);
        rows.extend(items.models.iter().map(|offered| {
            let target = Target::Model {
                provider: provider.clone(),
                model: offered.id.clone(),
                name: Some(offered.name.clone()),
            };
            Row::choice(&offered.name, "", Message::Choose(target))
        }));
    }
    let lead = if !rows.is_empty() {
        format!("Which model should answer for {}?", capitalised(slot))
    } else if is_asking(model) {
        "Checking which models there are...".to_owned()
    } else {
        "No provider offers a model yet.".to_owned()
    };
    if rows.is_empty() {
        rows.push(add_row("+ Add a provider"));
    }
    let is_set = model
        .mapping
        .as_ref()
        .is_ok_and(|mapping| position < mapping.chain(slot).len());
    if is_set {
        let then = left_after_the_last(model);
        rows.push(Row::choice("Take it out", then, Message::TakeOut).standing(Role::DangerText));
    }
    Shown {
        lead: vec![lead],
        rows,
        ..Shown::default()
    }
}

fn settings(model: &Model) -> Vec<Row> {
    model
        .session()
        .plugins
        .iter()
        .filter_map(|plugin| settings_row(plugin, plugin_name(&plugin.description)))
        .collect()
}

fn item_label(model: &Model, plugin: &str, item: &str) -> String {
    model
        .item(plugin, item)
        .map_or_else(|| item.to_owned(), |item| item.label.clone())
}

fn path_of(model: &Model, page: &Page) -> Vec<String> {
    let mut path = vec![application(model)];
    path.extend(match page {
        Page::Home => Vec::new(),
        Page::Providers => vec!["Providers".to_owned()],
        Page::Provider { plugin } => vec!["Providers".to_owned(), model.name_of(plugin)],
        Page::Add => vec!["Add".to_owned()],
        Page::Accounts => vec!["Accounts".to_owned()],
        Page::Item { plugin, item } => vec![model.name_of(plugin), item_label(model, plugin, item)],
        Page::Models => vec!["Models".to_owned()],
        Page::Slot { slot } | Page::Pick { slot, .. } => {
            vec!["Models".to_owned(), capitalised(slot)]
        }
        Page::Settings => vec!["Settings".to_owned()],
    });
    path
}

fn page(model: &Model, page: &Page) -> Shown {
    let only = |rows: Vec<Row>| Shown {
        rows,
        ..Shown::default()
    };
    let shown = match page {
        Page::Home => Shown {
            lead: left_to_own_login(model)
                .into_iter()
                .chain(replaced_choice(model))
                .chain(unanswered(model))
                .collect(),
            ..only(home(model))
        },
        Page::Providers => only(providers(model)),
        Page::Provider { plugin } => provider(model, plugin),
        Page::Add => add(model),
        Page::Accounts => only(accounts(model)),
        Page::Item { plugin, item: id } => item(model, plugin, id),
        Page::Models => models(model),
        Page::Slot { slot: name } => slot(model, name),
        Page::Pick { slot, position } => pick(model, slot, *position),
        Page::Settings => only(settings(model)),
    };
    Shown {
        path: path_of(model, page),
        ..shown
    }
}

/// What a yes lets the plugin reach, or no longer reach, by its very address.
fn reach_line(model: &Model, asked: &Confirmation) -> Option<String> {
    let reach = asked.reach.as_ref()?;
    let (name, places) = (model.name_of(&asked.plugin), &reach.places);
    Some(if reach.adds {
        format!("{name} may then reach {places}, and what you give it for that goes there.")
    } else {
        format!("{name} may then no longer reach {places}.")
    })
}

fn confirmation(model: &Model, asked: &Confirmation) -> Shown {
    let mut path = vec![application(model), model.name_of(&asked.plugin)];
    path.extend(asked.item.iter().map(|item| item.label.clone()));
    let yes = if asked.danger {
        Role::DangerText
    } else {
        Role::Text
    };
    let gone = asked.gone();
    let mut lead = vec![asked.question.clone()];
    lead.extend(reach_line(model, asked));
    lead.extend(gone.iter().flat_map(|gone| effects(model, gone)));
    if matches!(gone, Some(Gone::Provider { .. })) {
        lead.push(on_open_windows(model, false));
    }
    Shown {
        path,
        lead,
        rows: vec![
            Row::choice("No, leave it", "", Message::Back),
            Row::choice(format!("Yes: {}", asked.yes), "", Message::Confirmed).standing(yes),
        ],
    }
}

/// How many choices an answer may offer before their names are worth typing a part of.
const FEW_CHOICES: usize = 12;

/// How many of the choices are shown, and how to find one, none for a few.
fn choices_shown(choosing: &Choosing) -> Option<String> {
    let all = choosing.offers.len();
    if !choosing.narrowed.is_empty() {
        let shown = choosing.shown().len();
        return Some(format!(
            "{shown} of {all} have \"{}\" in their name.",
            choosing.narrowed
        ));
    }
    (all > FEW_CHOICES).then(|| format!("There are {all}. Type a part of a name to see fewer."))
}

fn choice_row(choosing: &Choosing, place: usize) -> Row {
    let offer = &choosing.offers[place];
    let label = match (choosing.takes_several(), choosing.chosen[place]) {
        (false, _) => offer.label.clone(),
        (true, true) => format!("[x] {}", offer.label),
        (true, false) => format!("[ ] {}", offer.label),
    };
    Row::choice(
        label,
        offer.said.clone().unwrap_or_default(),
        Message::Toggle(place),
    )
}

fn choices(model: &Model, choosing: &Choosing) -> Shown {
    let mut rows = Vec::new();
    if choosing.takes_several() {
        rows.push(match choosing.count() {
            0 => Row::told("Choose at least one", "", Role::TextMuted),
            count => Row::choice(format!("Go on with the {count} chosen"), "", Message::GoOn),
        });
    }
    rows.extend(
        choosing
            .shown()
            .into_iter()
            .map(|place| choice_row(choosing, place)),
    );
    if choosing.takes_several() {
        rows.push(Row::choice("Type them instead", "", Message::TypeInstead));
    }
    let say = choosing.form.asked.iter().map(|asked| asked.say.clone());
    Shown {
        path: form_path(model, &choosing.form),
        lead: say.chain(choices_shown(choosing)).collect(),
        rows,
    }
}

/// The page the model shows, none on a screen that is no page of a loader's.
pub fn shown(model: &Model) -> Option<Shown> {
    match &model.screen {
        Screen::Page(at) => Some(page(model, at)),
        Screen::Confirm(asked) => Some(confirmation(model, asked)),
        Screen::Choosing(choosing) => Some(choices(model, choosing)),
        _ => None,
    }
}

fn form_path(model: &Model, form: &Form) -> Vec<String> {
    let mut path = vec![application(model), model.name_of(&form.plugin)];
    path.extend(form.item.iter().map(|item| item.label.clone()));
    path.push(match &form.picked {
        Some(picked) => picked.label.clone(),
        None => form.action.label.clone(),
    });
    path
}

pub fn form_title(model: &Model, form: &Form) -> String {
    form_path(model, form).join(" / ")
}

fn picked_lead(picked: &Ready) -> Vec<String> {
    let link = picked
        .link
        .iter()
        .map(|link| format!("{}: {}", link.label, link.url));
    picked.notes.iter().cloned().chain(link).collect()
}

/// The lines above a form's fields: what its action asked for last, else what the user is told of the action.
pub fn form_lead(form: &Form) -> Vec<String> {
    match &form.asked {
        Some(asked) => std::iter::once(asked.say.clone())
            .chain(asked.url.clone())
            .collect(),
        None => match &form.picked {
            Some(picked) => picked_lead(picked),
            None => form.action.note.iter().cloned().collect(),
        },
    }
}

/// The work under way in words, none while there is none.
pub fn under_way(model: &Model) -> Option<String> {
    match model.pending.as_ref()? {
        Pending::Action { plugin, action } => {
            let label = model
                .plugin_named(plugin)
                .and_then(|plugin| {
                    actions(&plugin.description)
                        .into_iter()
                        .find(|declared| declared.id == *action)
                })
                .map_or_else(|| action.clone(), |declared| declared.label);
            Some(format!("Working: {label}..."))
        }
        Pending::Install { plugin } => Some(format!("Installing {plugin}...")),
    }
}
