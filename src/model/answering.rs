//! Who answers what the application asks for, as routing decides it: the application's own login while no model is chosen
//! at all, else the first of a slot's chain that is there, else a model whose id holds the slot's name, else what stands in
//! for every slot without one, else nobody.

use super::declared::{Items, Offered};
use super::loader::Listing;
use super::mapping::{Mapping, Target};
use super::{Model, SessionPlugin};

/// What is looked at as if it were gone already, to tell what then answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gone {
    Provider { plugin: String },
    Item { plugin: String, item: String },
}

impl Gone {
    fn takes(&self, plugin: &str, offered: &Offered) -> bool {
        match self {
            Gone::Provider { plugin: gone } => gone == plugin,
            Gone::Item { plugin: gone, item } => {
                gone == plugin && offered.item.as_ref() == Some(item)
            }
        }
    }

    fn is_provider(&self, plugin: &str) -> bool {
        matches!(self, Gone::Provider { plugin: gone } if gone == plugin)
    }
}

/// Who answers a slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answering {
    /// The application asks its own service on its own login, as without this program.
    Itself,
    Target(Target),
    /// The one model whose id holds the slot's name.
    Alike(String),
    /// One of several such models.
    SomeAlike,
    Nobody,
    /// Not known while a provider has not said which models it offers.
    Unknown,
}

fn name_of<'a>(plugin: &'a SessionPlugin, items: &'a Items) -> &'a str {
    items.provider.as_ref().unwrap_or(&plugin.config.plugin)
}

fn is_offered_as(target: &Target, provider: &str, offered: &Offered) -> bool {
    matches!(target, Target::Model { provider: name, model, .. } if name == provider && *model == offered.id)
}

impl Model {
    /// Each model offered now but for what is gone, with its plugin and the name its provider has in a map.
    fn offered(&self, gone: Option<&Gone>) -> Vec<(&str, &Offered)> {
        self.providers()
            .into_iter()
            .filter_map(|plugin| match self.listing(&plugin.config.plugin) {
                Some(Listing::Answered(items)) => Some((plugin, items)),
                _ => None,
            })
            .flat_map(|(plugin, items)| {
                items
                    .models
                    .iter()
                    .filter(move |offered| {
                        !gone.is_some_and(|gone| gone.takes(&plugin.config.plugin, offered))
                    })
                    .map(move |offered| (name_of(plugin, items), offered))
            })
            .collect()
    }

    /// Whether a provider that is on and stays has not said which models it offers.
    fn is_offer_unknown(&self, gone: Option<&Gone>) -> bool {
        self.providers().into_iter().any(|plugin| {
            let id = &plugin.config.plugin;
            !gone.is_some_and(|gone| gone.is_provider(id))
                && !matches!(self.listing(id), Some(Listing::Answered(_)))
        })
    }

    /// Whether `target` can be asked, as far as the providers said; one of a provider that said nothing counts as there.
    pub fn is_there(&self, target: &Target, gone: Option<&Gone>) -> bool {
        if *target == Target::OwnLogin {
            return true;
        }
        let is_offered = |offers: Vec<(&str, &Offered)>| {
            offers
                .into_iter()
                .any(|(provider, offered)| is_offered_as(target, provider, offered))
        };
        is_offered(self.offered(gone))
            || (self.is_offer_unknown(gone) && !is_offered(self.offered(None)))
    }

    /// The map as it stands once `gone` is: the models of an item are taken out of it, those of a provider that may come
    /// back are not.
    fn mapping_without(&self, gone: Option<&Gone>) -> Result<Mapping, String> {
        let mut mapping = self.mapping.clone()?;
        if let Some(gone @ Gone::Item { .. }) = gone {
            mapping.drop_targets(&self.targets_of(gone));
        }
        Ok(mapping)
    }

    /// Whether no provider is on, or would be once `gone` is.
    fn is_alone(&self, gone: Option<&Gone>) -> bool {
        self.providers()
            .into_iter()
            .all(|plugin| gone.is_some_and(|gone| gone.is_provider(&plugin.config.plugin)))
    }

    /// Whether the application's own login answers because no model is chosen, though a provider is on.
    pub fn is_own_login_left_alone(&self) -> bool {
        self.own_login().is_some()
            && !self.is_alone(None)
            && self.missing_choice.is_none()
            && self.mapping.as_ref().is_ok_and(Mapping::is_empty)
    }

    /// Whether nothing is sent until the user chooses their missing models again or their own login; without a provider it
    /// goes on answering, as nobody else can be meant.
    pub fn is_waiting_for_choice(&self) -> bool {
        self.missing_choice.is_some() && !self.is_alone(None)
    }

    /// Who answers `slot`, or would once `gone` is.
    pub fn answering(&self, slot: &str, gone: Option<&Gone>) -> Answering {
        let is_alone = self.is_alone(gone);
        let Ok(mapping) = self.mapping_without(gone) else {
            return if is_alone {
                Answering::Itself
            } else {
                Answering::Nobody
            };
        };
        if mapping.is_empty() && !is_alone && self.missing_choice.is_some() {
            return Answering::Nobody;
        }
        if mapping.is_empty() && (is_alone || self.own_login().is_some()) {
            return Answering::Itself;
        }
        let is_there = |target: &Target| self.is_there(target, gone);
        if let Some(target) = mapping.chain(slot).iter().find(|target| is_there(target)) {
            return Answering::Target(target.clone());
        }
        let sought = slot.to_lowercase();
        let alike: Vec<&Offered> = self
            .offered(gone)
            .into_iter()
            .map(|(_, offered)| offered)
            .filter(|offered| offered.id.to_lowercase().contains(&sought))
            .collect();
        match alike.as_slice() {
            [only] => return Answering::Alike(only.name.clone()),
            [] => {}
            _ => return Answering::SomeAlike,
        }
        if self.is_offer_unknown(gone) {
            return Answering::Unknown;
        }
        mapping
            .stand_in(self.slots(), is_there)
            .map_or(Answering::Nobody, |target| {
                Answering::Target(target.clone())
            })
    }

    /// The models of a map that go with `gone`.
    pub fn targets_of(&self, gone: &Gone) -> Vec<Target> {
        let Ok(mapping) = &self.mapping else {
            return Vec::new();
        };
        mapping
            .targets()
            .filter(|target| self.is_there(target, None) && !self.is_there(target, Some(gone)))
            .cloned()
            .collect()
    }

    /// The item that alone serves `target`, none when others of its provider can.
    pub fn item_behind(&self, target: &Target) -> Option<&str> {
        self.offered(None)
            .into_iter()
            .find(|(provider, offered)| is_offered_as(target, provider, offered))
            .and_then(|(_, offered)| offered.item.as_deref())
    }

    /// What the application asks for by name, each to be mapped to models.
    pub fn slots(&self) -> &[String] {
        self.session()
            .loader
            .as_ref()
            .map_or(&[], |loader| loader.slots.as_slice())
    }
}
