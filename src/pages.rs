//! What each page of a loader's home says, decided once for both renderers: where the user is, the lines above the
//! rows, and the rows with what choosing one asks of the model. No row claims more than its provider told.

use crate::model::declared::{
    Declared, Item, ItemState, Items, actions, plugin_name, setting_count,
};
use crate::model::mapping::Target;
use crate::model::{
    Chosen, Confirmation, Form, Listing, Message, Model, Page, Pending, Screen, SessionPlugin,
};
use crate::runtime_client::{EntryKind, NavigationEntry};
use crate::theme::Role;

/// One line of a page: what it is, how it stands, and what choosing it does, nothing for a line that only tells.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub label: String,
    pub detail: String,
    pub role: Role,
    pub message: Option<Message>,
    pub heading: bool,
    /// What the user can do about how the row stands, told beneath it.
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
        let own = format!("none, {} uses its own login", application(model));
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

fn slots(model: &Model) -> &[String] {
    model
        .session()
        .loader
        .as_ref()
        .map_or(&[], |loader| loader.slots.as_slice())
}

fn models_summary(model: &Model) -> (String, Role) {
    match &model.mapping {
        Err(why) => (first_line(why).to_owned(), Role::DangerText),
        Ok(mapping) if mapping.is_empty() && !model.providers().is_empty() => (
            "none chosen yet, choose at least one".to_owned(),
            Role::WarningText,
        ),
        Ok(mapping) => {
            let chosen = slots(model)
                .iter()
                .filter(|slot| !mapping.chain(slot).is_empty())
                .count();
            let said = format!("{chosen} of {} chosen", slots(model).len());
            (said, Role::TextMuted)
        }
    }
}

fn summary_row(label: &str, summary: (String, Role), page: Page) -> Row {
    Row::choice(label, summary.0, Message::Show(page)).standing(summary.1)
}

/// The enabled plugins the loader cannot run, each with why and what to do about it.
fn problem_rows(model: &Model) -> Vec<Row> {
    let problems = &model.session().problems;
    if problems.is_empty() {
        return Vec::new();
    }
    let mut rows = vec![Row::heading("Cannot start", "")];
    for problem in problems {
        rows.push(
            Row::told(&problem.id, &problem.detail, Role::DangerText).telling(problem.fix.clone()),
        );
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
        .telling(item.fix.clone())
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

fn provider(model: &Model, plugin: &str) -> Shown {
    let Some(session_plugin) = model.plugin_named(plugin) else {
        return Shown {
            lead: vec!["This provider is not on any more.".to_owned()],
            ..Shown::default()
        };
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
    Shown {
        lead,
        rows,
        ..Shown::default()
    }
}

fn add(model: &Model) -> Shown {
    let mut rows = Vec::new();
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
    Some(Row::told(own_login_name(model), said, role).telling(item.fix.clone()))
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

/// What is said of a slot nothing is chosen for: who answers it, as routing decides that, by a model whose id holds the
/// slot's name before the one that stands in for every unset slot, and no name while that is not known for sure.
fn unset(model: &Model, slot: &str) -> String {
    if is_asking(model) {
        return "not chosen".to_owned();
    }
    let alike: Vec<String> = model
        .providers()
        .into_iter()
        .filter_map(|plugin| answered(model, plugin))
        .flat_map(|items| &items.models)
        .filter(|offered| offered.id.to_lowercase().contains(&slot.to_lowercase()))
        .map(|offered| offered.name.clone())
        .collect();
    let stand_in = || {
        let mapping = model.mapping.as_ref().ok()?;
        let target = mapping.stand_in(slots(model))?;
        Some(target_name(model, target))
    };
    let answers = match alike.as_slice() {
        [] => stand_in(),
        [only] => Some(only.clone()),
        _ => Some(format!("a model with {slot} in its name")),
    };
    answers.map_or_else(
        || "not chosen".to_owned(),
        |answers| format!("not chosen: {answers} answers"),
    )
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
    let rows = slots(model)
        .iter()
        .map(|slot| {
            let names: Vec<String> = mapping
                .chain(slot)
                .iter()
                .map(|target| target_name(model, target))
                .collect();
            let (said, role) = if names.is_empty() {
                (unset(model, slot), Role::WarningText)
            } else {
                (names.join(", then "), Role::SuccessText)
            };
            let page = Page::Slot { slot: slot.clone() };
            Row::choice(capitalised(slot), said, Message::Show(page)).standing(role)
        })
        .collect();
    let mut lead = vec![format!(
        "What {} asks for, and the model that answers. Enter chooses one.",
        application(model)
    )];
    if mapping.is_empty() && !model.providers().is_empty() {
        lead.push(
            "Choose at least one: a provider is on, and a request no model is chosen for can fail."
                .to_owned(),
        );
    }
    Shown {
        lead,
        rows,
        ..Shown::default()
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
            Row::choice(place, target_name(model, target), pick(position))
                .standing(Role::SuccessText)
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
        lead: vec![
            "The first model answers. The next one does while the first is limited or cannot be reached.".to_owned(),
        ],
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
        rows.push(Row::choice("Take it out", "", Message::TakeOut).standing(Role::DangerText));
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
        Page::Home => only(home(model)),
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

fn confirmation(model: &Model, asked: &Confirmation) -> Shown {
    let mut path = vec![application(model), model.name_of(&asked.plugin)];
    path.extend(asked.item.iter().map(|item| item.label.clone()));
    let yes = if asked.action.danger {
        Role::DangerText
    } else {
        Role::Text
    };
    Shown {
        path,
        lead: vec![asked.question.clone()],
        rows: vec![
            Row::choice("No, leave it", "", Message::Back),
            Row::choice(
                format!("Yes: {}", asked.action.label),
                "",
                Message::Confirmed,
            )
            .standing(yes),
        ],
    }
}

/// The page the model shows, none on a screen that is no page of a loader's.
pub fn shown(model: &Model) -> Option<Shown> {
    match &model.screen {
        Screen::Page(at) => Some(page(model, at)),
        Screen::Confirm(asked) => Some(confirmation(model, asked)),
        _ => None,
    }
}

pub fn form_title(model: &Model, form: &Form) -> String {
    let mut path = vec![application(model), model.name_of(&form.plugin)];
    path.extend(form.item.iter().map(|item| item.label.clone()));
    path.push(form.action.label.clone());
    path.join(" / ")
}

/// The lines above a form's fields: what its action asked for last, else what the user is told of the action.
pub fn form_lead(form: &Form) -> Vec<String> {
    match &form.asked {
        Some(asked) => std::iter::once(asked.say.clone())
            .chain(asked.url.clone())
            .collect(),
        None => form.action.note.iter().cloned().collect(),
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
