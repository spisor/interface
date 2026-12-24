//! Picking what a plugin has ready instead of typing an action's inputs, and picking among the choices its answer offers.

use weivel_rust::host::Tree;

use super::declared::{self, Asked, Offer, Ready, actions, text};
use super::loader::Confirmation;
use super::{Command, Form, Model, Page, Redacted, Screen};
use crate::runtime_client::{FieldKind, RuntimeClient};

/// An entry a plugin has ready for one of its actions, the plugin on or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub plugin: String,
    pub action: String,
    pub entry: String,
}

/// A pick as a page offers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pickable {
    pub pick: Pick,
    pub label: String,
    pub said: Option<String>,
    /// The item it was added as already.
    pub item: Option<String>,
}

/// The choices an action's answer offers for one of its inputs, over the form its other inputs were given in.
#[derive(Debug, Clone, PartialEq)]
pub struct Choosing {
    pub form: Form,
    pub offers: Vec<Offer>,
    /// Whether each offer is chosen, in their order.
    pub chosen: Vec<bool>,
    /// Only the offers with this in their name are shown.
    pub narrowed: String,
}

impl Choosing {
    /// Whether the user takes as many as they like.
    pub fn takes_several(&self) -> bool {
        self.form
            .fields
            .iter()
            .any(|field| field.declaration.kind == FieldKind::List)
    }

    /// The places of the offers shown now.
    pub fn shown(&self) -> Vec<usize> {
        let wanted = self.narrowed.to_lowercase();
        let has = |name: &str| name.to_lowercase().contains(&wanted);
        (0..self.offers.len())
            .filter(|place| {
                let offer = &self.offers[*place];
                has(&offer.label) || offer.said.as_deref().is_some_and(has)
            })
            .collect()
    }

    pub fn count(&self) -> usize {
        self.chosen.iter().filter(|chosen| **chosen).count()
    }

    fn value(&self) -> Option<Tree> {
        let mut values = self
            .offers
            .iter()
            .zip(&self.chosen)
            .filter(|(_, chosen)| **chosen)
            .map(|(offer, _)| offer.value.clone());
        if self.takes_several() {
            let all: Vec<Tree> = values.collect();
            (!all.is_empty()).then_some(Tree::List(all))
        } else {
            values.next()
        }
    }
}

impl Model {
    /// Everything ready to pick, that of the providers that are on first.
    pub fn pickable(&self) -> Vec<Pickable> {
        let mut picks: Vec<Pickable> = Vec::new();
        for plugin in self.providers() {
            let id = &plugin.config.plugin;
            for action in actions(&plugin.description) {
                picks.extend(action.ready.iter().map(|entry| {
                    Pickable {
                        pick: Pick {
                            plugin: id.clone(),
                            action: action.id.clone(),
                            entry: entry.id.clone(),
                        },
                        label: entry.label.clone(),
                        said: entry.said.clone(),
                        item: action
                            .named_by
                            .as_ref()
                            .and_then(|input| entry.given_text(input))
                            .filter(|item| self.item(id, item).is_some())
                            .map(str::to_owned),
                    }
                }));
            }
        }
        picks.extend(self.pickable_of_plugins_not_on());
        picks
    }

    fn pickable_of_plugins_not_on(&self) -> Vec<Pickable> {
        let Some(capability) = self.provider_capability() else {
            return Vec::new();
        };
        let groups = &self.session().plugin_groups;
        groups
            .detected
            .iter()
            .chain(&groups.available)
            .filter(|row| declared::states_capability(row, capability))
            .filter_map(|row| Some((text(row, "id")?, row)))
            .flat_map(|(plugin, row)| {
                declared::ready_in_short(row)
                    .into_iter()
                    .map(|short| Pickable {
                        pick: Pick {
                            plugin: plugin.to_owned(),
                            action: short.action,
                            entry: short.id,
                        },
                        label: short.label,
                        said: short.said,
                        item: None,
                    })
            })
            .collect()
    }

    fn ready_entry(&self, pick: &Pick) -> Result<(declared::Declared, Ready), String> {
        let action = self.declared(&pick.plugin, &pick.action)?;
        let entry = action
            .ready
            .iter()
            .find(|entry| entry.id == pick.entry)
            .cloned()
            .ok_or_else(|| format!("{} is not offered any more", pick.entry))?;
        Ok((action, entry))
    }

    /// Goes to the form of the entry, or asks first to get the plugin it is for.
    pub(super) fn pick(&mut self, pick: &Pick) -> Result<Command, String> {
        self.refuse_while_busy()?;
        if self.plugin_named(&pick.plugin).is_none() {
            return self.ask_to_get(pick).map(|()| Command::None);
        }
        let (action, entry) = self.ready_entry(pick)?;
        self.show_picked_form(pick.plugin.clone(), action, entry);
        Ok(Command::None)
    }

    fn ask_to_get(&mut self, pick: &Pick) -> Result<(), String> {
        let label = self
            .pickable()
            .into_iter()
            .find(|offered| offered.pick == *pick)
            .map(|offered| offered.label)
            .ok_or_else(|| format!("{} is not offered any more", pick.entry))?;
        let is_off = |(id, _): &(String, String)| *id == pick.plugin;
        let switched_off = self.switched_off_providers().into_iter().find(is_off);
        let (name, question, yes) = match switched_off {
            Some((_, name)) => {
                let question =
                    format!("{label} is reached through {name}, which is off. Switch it on?");
                (name, question, "Switch it on")
            }
            None => {
                let name = self
                    .installable_providers()
                    .into_iter()
                    .find(is_off)
                    .map_or_else(|| pick.plugin.clone(), |(_, name)| name);
                let question = format!(
                    "{label} is reached through {name}, which is not installed. Install it?"
                );
                (name, question, "Install it")
            }
        };
        self.push(Screen::Confirm(Confirmation::to_get(
            pick, name, question, yes,
        )));
        Ok(())
    }

    /// Gets the plugin the pick is for, which goes on in [`Model::go_on_picking`] once it is on.
    pub(super) fn get(&mut self, pick: Pick, client: &RuntimeClient) -> Result<Command, String> {
        let plugin = pick.plugin.clone();
        if self
            .switched_off_providers()
            .iter()
            .any(|(id, _)| *id == plugin)
        {
            let listing = self.switch(client, &plugin, true)?;
            self.pick(&pick)?;
            return Ok(listing);
        }
        let command = self.install_provider(&plugin)?;
        self.picking = Some(pick);
        Ok(command)
    }

    /// Goes to the form of the entry that waited for `plugin` to be installed.
    pub(super) fn go_on_picking(&mut self, plugin: &str) -> Result<(), String> {
        match self.picking.take() {
            Some(pick) if pick.plugin == plugin => self.pick(&pick).map(|_| ()),
            _ => Ok(()),
        }
    }

    /// Shows the choices an answer offers over the form it was asked from, which `Back` returns to.
    pub(super) fn offer(&mut self, form: Form, asked: &Asked) {
        let choosing = Choosing {
            form,
            chosen: asked.choices.iter().map(|offer| offer.marked).collect(),
            offers: asked.choices.clone(),
            narrowed: String::new(),
        };
        if matches!(self.screen, Screen::Choosing(_)) {
            self.screen = Screen::Choosing(choosing);
        } else {
            self.push(Screen::Choosing(choosing));
        }
    }

    pub(super) fn narrow(&mut self, narrowed: String) {
        if let Screen::Choosing(choosing) = &mut self.screen {
            choosing.narrowed = narrowed;
        }
    }

    /// Takes the offer in or out, and goes on at once where only one is taken.
    pub(super) fn toggle(
        &mut self,
        place: usize,
        client: &RuntimeClient,
    ) -> Result<Command, String> {
        let Screen::Choosing(choosing) = &mut self.screen else {
            return Ok(Command::None);
        };
        if choosing.takes_several() {
            if let Some(chosen) = choosing.chosen.get_mut(place) {
                *chosen = !*chosen;
            }
            return Ok(Command::None);
        }
        for (index, chosen) in choosing.chosen.iter_mut().enumerate() {
            *chosen = index == place;
        }
        self.go_on_with_chosen(client)
    }

    /// Runs the action again with what was chosen.
    pub(super) fn go_on_with_chosen(&mut self, client: &RuntimeClient) -> Result<Command, String> {
        let Screen::Choosing(choosing) = &mut self.screen else {
            return Err("there is nothing to choose from".to_owned());
        };
        let value = choosing.value().ok_or("choose at least one")?;
        let form = &mut choosing.form;
        let key = form
            .asked
            .as_ref()
            .map(|asked| asked.input.clone())
            .ok_or("nothing was asked for")?;
        form.given.retain(|(name, _)| *name != key);
        form.given.push((key, Redacted(value)));
        let input = form.given.clone();
        let (plugin, action, item) = (form.plugin.clone(), form.action.clone(), form.item.clone());
        self.run_once_agreed(&plugin, action, item, input, None, client)
    }

    /// Goes to the form the choices stand for, to type what they lack.
    pub(super) fn type_instead(&mut self) {
        if let Screen::Choosing(choosing) = &self.screen {
            self.push(Screen::Form(choosing.form.clone()));
        }
    }

    /// Leaves every screen of the action, once it is done.
    pub(super) fn leave_action(&mut self, plugin: &str, action: &str) {
        while self.shows_form_of(plugin, action) {
            self.back();
        }
    }

    /// Whether the page offers the entry's own item instead, which is added already.
    pub fn page_of_pick(offered: &Pickable) -> Option<Page> {
        offered.item.as_ref().map(|item| Page::Item {
            plugin: offered.pick.plugin.clone(),
            item: item.clone(),
        })
    }
}
