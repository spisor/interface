//! Reading a described answer's members, and the numbers of C's enums by the names its description gives them.

use weivel_rust::host::{BoundDefinition, Members, Tree, Value};

pub fn members<'a>(value: Option<&'a Value>, what: &str) -> Result<&'a Members, String> {
    match value {
        Some(Value::Struct(members)) => Ok(members),
        other => Err(format!("{what} answered no struct but {other:?}")),
    }
}

pub fn text(members: &Members, name: &str) -> Result<String, String> {
    optional_text(members, name).ok_or_else(|| format!("the answer carries no text {name}"))
}

pub fn optional_text(members: &Members, name: &str) -> Option<String> {
    match members.get(name) {
        Some(Value::Text(Some(text))) => Some(text.clone()),
        _ => None,
    }
}

pub fn number(members: &Members, name: &str) -> Result<u32, String> {
    match members.get(name) {
        Some(Value::U32(number)) => Ok(*number),
        other => Err(format!("the answer's {name} is no number but {other:?}")),
    }
}

pub fn flag(members: &Members, name: &str) -> Result<bool, String> {
    number(members, name).map(|number| number != 0)
}

/// The array at `name`, none when the answer leaves it out, as it leaves out a NULL array.
pub fn elements<'a>(members: &'a Members, name: &str) -> Result<&'a [Value], String> {
    match members.get(name) {
        Some(Value::Array(elements)) => Ok(elements),
        None => Ok(&[]),
        Some(other) => Err(format!("the answer's {name} is no array but {other:?}")),
    }
}

/// The texts at `name`, none when the answer leaves them out, as it leaves out a NULL array.
pub fn texts(members: &Members, name: &str) -> Result<Vec<String>, String> {
    match members.get(name) {
        Some(Value::Texts(texts)) => Ok(texts.iter().flatten().cloned().collect()),
        None => Ok(Vec::new()),
        Some(other) => Err(format!("the answer's {name} is no texts but {other:?}")),
    }
}

pub fn tree(members: &Members, name: &str) -> Option<Tree> {
    match members.get(name) {
        Some(Value::Tree(tree)) => Some(tree.clone()),
        _ => None,
    }
}

/// The name C's description gives `number` in the enum `enum_name`.
pub fn entry_name(
    definition: &BoundDefinition,
    enum_name: &str,
    number: u32,
) -> Result<String, String> {
    definition
        .enums()
        .entries(enum_name)
        .and_then(|entries| {
            entries
                .iter()
                .find(|(_, value)| **value == number)
                .map(|(name, _)| name.clone())
        })
        .ok_or_else(|| {
            format!(
                "{enum_name} has no value {number} in {}'s description",
                definition.name()
            )
        })
}

/// The number C's description gives the entry `entry` of the enum `enum_name`.
pub fn entry_number(
    definition: &BoundDefinition,
    enum_name: &str,
    entry: &str,
) -> Result<u32, String> {
    definition.enums().number(enum_name, entry).ok_or_else(|| {
        format!(
            "{enum_name} has no {entry} in {}'s description",
            definition.name()
        )
    })
}

/// What the record `tree` holds at `name`, none for one that holds nothing there and for any other tree.
pub fn in_record<'a>(tree: &'a Tree, name: &str) -> Option<&'a Tree> {
    let Tree::Record(members) = tree else {
        return None;
    };
    members
        .iter()
        .find(|(held, _)| held == name)
        .map(|(_, value)| value)
}
