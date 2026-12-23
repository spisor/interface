//! Which models serve what the application asks for: the map as the front door's setting holds it, each slot an
//! ordered chain, the first serving and the next one taken when it cannot.

use weivel_rust::host::Tree;

use super::declared::text;

/// One model of one provider, as a map's entry names both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub provider: String,
    pub model: String,
    pub name: Option<String>,
}

impl Target {
    fn of(entry: &Tree) -> Option<Target> {
        Some(Target {
            provider: text(entry, "provider")?.to_owned(),
            model: text(entry, "model")?.to_owned(),
            name: text(entry, "name").map(str::to_owned),
        })
    }

    fn to_tree(&self) -> Tree {
        let named = |name: &str, value: &str| (name.to_owned(), Tree::Text(value.to_owned()));
        let mut members = vec![
            named("provider", &self.provider),
            named("model", &self.model),
        ];
        members.extend(self.name.as_deref().map(|name| named("name", name)));
        Tree::Record(members)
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

    /// Puts `target` at `position` of `slot`'s chain, in the place of the one there, or at its end.
    pub fn choose(&mut self, slot: &str, position: usize, target: Target) {
        let chain = self.chain_mut(slot);
        match chain.get_mut(position) {
            Some(replaced) => *replaced = target,
            None => chain.push(target),
        }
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
        Target {
            provider: "one".to_owned(),
            model: model.to_owned(),
            name: None,
        }
    }

    fn models(mapping: &Mapping, slot: &str) -> Vec<String> {
        mapping
            .chain(slot)
            .iter()
            .map(|target| target.model.clone())
            .collect()
    }

    #[test]
    fn a_chain_keeps_its_order_when_a_target_is_added_replaced_or_taken_out() {
        let mut mapping = Mapping::default();
        mapping.choose("opus", 0, target("a"));
        mapping.choose("opus", 1, target("b"));
        mapping.choose("Opus", 0, target("c"));
        assert_eq!(models(&mapping, "opus"), ["c", "b"]);
        let read = Mapping::read(Some(&mapping.to_tree())).expect("it reads what it wrote");
        assert_eq!(read, mapping);
        mapping.take_out("opus", 0);
        assert_eq!(models(&mapping, "opus"), ["b"]);
        mapping.take_out("opus", 0);
        assert!(mapping.is_empty());
        assert_eq!(mapping.to_tree(), Tree::Record(Vec::new()));
    }

    #[test]
    fn a_stored_map_of_another_shape_is_refused_and_never_written_over() {
        for stored in [
            Tree::Text("opus".to_owned()),
            Tree::Record(vec![("opus".to_owned(), Tree::Text("a".to_owned()))]),
            Tree::Record(vec![("opus".to_owned(), Tree::List(vec![Tree::Null]))]),
        ] {
            assert!(Mapping::read(Some(&stored)).is_err(), "{stored:?}");
        }
        assert_eq!(Mapping::read(None), Ok(Mapping::default()));
    }
}
