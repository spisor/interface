//! Which models serve what the application asks for: the map as the front door's setting holds it, each slot an
//! ordered chain, the first serving and the next one taken when it cannot.

use weivel_rust::host::Tree;

use super::declared::{member, text};

/// The slot routing reads for whatever no other slot names.
const DEFAULT_SLOT: &str = "default";
const OWN_LOGIN_MEMBER: &str = "ownLogin";

/// What answers a request: one model of one provider, or the application's own login with the model it asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Model {
        provider: String,
        model: String,
        name: Option<String>,
    },
    OwnLogin,
}

impl Target {
    /// Whether both are answered by the same model, whatever name each was stored with.
    fn is_same_as(&self, other: &Target) -> bool {
        match (self, other) {
            (Target::OwnLogin, Target::OwnLogin) => true,
            (
                Target::Model {
                    provider, model, ..
                },
                Target::Model {
                    provider: other_provider,
                    model: other_model,
                    ..
                },
            ) => provider == other_provider && model == other_model,
            _ => false,
        }
    }

    fn of(entry: &Tree) -> Option<Target> {
        if member(entry, OWN_LOGIN_MEMBER) == Some(&Tree::Boolean(true)) {
            return Some(Target::OwnLogin);
        }
        Some(Target::Model {
            provider: text(entry, "provider")?.to_owned(),
            model: text(entry, "model")?.to_owned(),
            name: text(entry, "name").map(str::to_owned),
        })
    }

    fn to_tree(&self) -> Tree {
        let named = |name: &str, value: &str| (name.to_owned(), Tree::Text(value.to_owned()));
        Tree::Record(match self {
            Target::OwnLogin => vec![(OWN_LOGIN_MEMBER.to_owned(), Tree::Boolean(true))],
            Target::Model {
                provider,
                model,
                name,
            } => {
                let mut members = vec![named("provider", provider), named("model", model)];
                members.extend(name.as_deref().map(|name| named("name", name)));
                members
            }
        })
    }
}

/// The stored map, every slot kept in its order, the ones this program shows nothing of too.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mapping {
    slots: Vec<(String, Vec<Target>)>,
}

impl Mapping {
    /// The map `stored` holds, none stored being an empty one; why not, when it has another shape, since writing over
    /// it would drop what the user has there.
    pub fn read(stored: Option<&Tree>) -> Result<Mapping, String> {
        let slots = match stored {
            None | Some(Tree::Null) => return Ok(Mapping::default()),
            Some(Tree::Record(slots)) => slots,
            Some(_) => return Err("the stored choice of models cannot be read".to_owned()),
        };
        slots
            .iter()
            .map(|(slot, chain)| {
                let Tree::List(entries) = chain else {
                    return Err(format!("the models stored for {slot} cannot be read"));
                };
                entries
                    .iter()
                    .map(Target::of)
                    .collect::<Option<Vec<Target>>>()
                    .map(|chain| (slot.clone(), chain))
                    .ok_or_else(|| format!("the models stored for {slot} cannot be read"))
            })
            .collect::<Result<Vec<_>, String>>()
            .map(|slots| Mapping { slots })
    }

    pub fn to_tree(&self) -> Tree {
        Tree::Record(
            self.slots
                .iter()
                .map(|(slot, chain)| {
                    (
                        slot.clone(),
                        Tree::List(chain.iter().map(Target::to_tree).collect()),
                    )
                })
                .collect(),
        )
    }

    /// The chain of `slot`, whose name counts whatever the case of its letters, as routing reads it.
    pub fn chain(&self, slot: &str) -> &[Target] {
        self.slots
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(slot))
            .map_or(&[], |(_, chain)| chain)
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(|(_, chain)| chain.is_empty())
    }

    /// The target that answers a slot nothing is chosen for: the first one that `is_there` of the chain that stands in for it,
    /// `default`'s as it stands, else that of the first of `slots` with one, else any other. The application's own login stands
    /// in from another slot only at the front of its chain, since behind a provider it is that slot's alone.
    pub fn stand_in(
        &self,
        slots: &[String],
        is_there: impl Fn(&Target) -> bool,
    ) -> Option<&Target> {
        let default = self.chain(DEFAULT_SLOT);
        if !default.is_empty() {
            return default.iter().find(|target| is_there(target));
        }
        slots
            .iter()
            .map(|slot| self.chain(slot))
            .chain(self.slots.iter().map(|(_, chain)| chain.as_slice()))
            .find_map(|chain| {
                let leads = chain.first() == Some(&Target::OwnLogin);
                let stands_in = |target: &&Target| leads || **target != Target::OwnLogin;
                chain.iter().any(|target| stands_in(&target)).then(|| {
                    chain
                        .iter()
                        .filter(stands_in)
                        .find(|target| is_there(target))
                })
            })
            .flatten()
    }

    pub fn targets(&self) -> impl Iterator<Item = &Target> {
        self.slots.iter().flat_map(|(_, chain)| chain)
    }

    /// Takes every one of `gone` out of each chain, and each slot out whose chain is then empty.
    pub fn drop_targets(&mut self, gone: &[Target]) {
        for (_, chain) in &mut self.slots {
            chain.retain(|target| !gone.contains(target));
        }
        self.slots.retain(|(_, chain)| !chain.is_empty());
    }

    /// Puts `target` at `position` of `slot`'s chain, in the place of the one there, or at its end, and out of any other
    /// place it had.
    pub fn choose(&mut self, slot: &str, position: usize, target: Target) {
        let chain = self.chain_mut(slot);
        let position = position.min(chain.len());
        let behind = chain.split_off(position);
        chain.retain(|other| !other.is_same_as(&target));
        let kept: Vec<Target> = behind
            .into_iter()
            .skip(1)
            .filter(|other| !other.is_same_as(&target))
            .collect();
        chain.push(target);
        chain.extend(kept);
    }

    /// Takes the target at `position` out of `slot`'s chain, and the slot out of the map once its chain is empty.
    pub fn take_out(&mut self, slot: &str, position: usize) {
        let chain = self.chain_mut(slot);
        if position < chain.len() {
            chain.remove(position);
        }
        self.slots.retain(|(_, chain)| !chain.is_empty());
    }

    fn chain_mut(&mut self, slot: &str) -> &mut Vec<Target> {
        let found = self
            .slots
            .iter()
            .position(|(name, _)| name.eq_ignore_ascii_case(slot));
        let position = found.unwrap_or_else(|| {
            self.slots.push((slot.to_owned(), Vec::new()));
            self.slots.len() - 1
        });
        &mut self.slots[position].1
    }
}

#[cfg(test)]
mod tests {
    use super::{Mapping, Target};
    use weivel_rust::host::Tree;

    fn target(model: &str) -> Target {
        Target::Model {
            provider: "one".to_owned(),
            model: model.to_owned(),
            name: None,
        }
    }

    fn models(mapping: &Mapping, slot: &str) -> Vec<String> {
        mapping
            .chain(slot)
            .iter()
            .map(|target| match target {
                Target::Model { model, .. } => model.clone(),
                Target::OwnLogin => "own login".to_owned(),
            })
            .collect()
    }

    #[test]
    fn a_chain_keeps_its_order_when_a_target_is_added_replaced_or_taken_out() {
        let mut mapping = Mapping::default();
        mapping.choose("deep", 0, target("a"));
        mapping.choose("deep", 1, target("b"));
        mapping.choose("Deep", 0, target("c"));
        assert_eq!(models(&mapping, "deep"), ["c", "b"]);
        let read = Mapping::read(Some(&mapping.to_tree())).expect("it reads what it wrote");
        assert_eq!(read, mapping);
        mapping.take_out("deep", 0);
        assert_eq!(models(&mapping, "deep"), ["b"]);
        mapping.take_out("deep", 0);
        assert!(mapping.is_empty());
        assert_eq!(mapping.to_tree(), Tree::Record(Vec::new()));
    }

    #[test]
    fn a_target_chosen_again_moves_and_never_stands_twice() {
        let mut mapping = Mapping::default();
        for (position, model) in ["a", "b", "c"].into_iter().enumerate() {
            mapping.choose("deep", position, target(model));
        }
        let renamed = Target::Model {
            provider: "one".to_owned(),
            model: "c".to_owned(),
            name: Some("C".to_owned()),
        };
        mapping.choose("deep", 0, renamed);
        assert_eq!(models(&mapping, "deep"), ["c", "b"]);
        mapping.choose("deep", 2, target("c"));
        assert_eq!(models(&mapping, "deep"), ["b", "c"]);
    }

    #[test]
    fn the_own_login_is_stored_by_its_member_alone_and_stands_in_only_from_the_front() {
        let slots = ["deep".to_owned(), "quick".to_owned()];
        let mut mapping = Mapping::default();
        assert_eq!(mapping.stand_in(&slots, |_| true), None);
        mapping.choose("quick", 0, target("a"));
        mapping.choose("quick", 1, Target::OwnLogin);
        let stored = mapping.to_tree();
        assert_eq!(Mapping::read(Some(&stored)), Ok(mapping.clone()));
        assert_eq!(mapping.stand_in(&slots, |_| true), Some(&target("a")));
        mapping.choose("deep", 0, Target::OwnLogin);
        assert_eq!(mapping.stand_in(&slots, |_| true), Some(&Target::OwnLogin));
        mapping.choose("default", 0, target("b"));
        assert_eq!(mapping.stand_in(&slots, |_| true), Some(&target("b")));
        assert_eq!(
            mapping.stand_in(&slots, |target| *target == Target::OwnLogin),
            None,
            "no other slot's choice answers for the one that stands in"
        );
        mapping.choose("default", 1, Target::OwnLogin);
        assert_eq!(
            mapping.stand_in(&slots, |target| *target == Target::OwnLogin),
            Some(&Target::OwnLogin),
            "the default stands in as it was chosen"
        );
        let entry = Tree::Record(vec![("ownLogin".to_owned(), Tree::Boolean(false))]);
        let stored = Tree::Record(vec![("deep".to_owned(), Tree::List(vec![entry]))]);
        assert!(Mapping::read(Some(&stored)).is_err());
    }

    #[test]
    fn a_stored_map_of_another_shape_is_refused_and_never_written_over() {
        for stored in [
            Tree::Text("deep".to_owned()),
            Tree::Record(vec![("deep".to_owned(), Tree::Text("a".to_owned()))]),
            Tree::Record(vec![("deep".to_owned(), Tree::List(vec![Tree::Null]))]),
        ] {
            assert!(Mapping::read(Some(&stored)).is_err(), "{stored:?}");
        }
        assert_eq!(Mapping::read(None), Ok(Mapping::default()));
    }
}
