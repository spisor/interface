//! A value tree as the JSON text C takes for an action's input.

use weivel_rust::host::Tree;

/// `tree` as compact JSON, each record's members in order; a number that is not finite has no JSON form.
pub fn text_of(tree: &Tree) -> Result<String, String> {
    let mut written = String::new();
    write(tree, &mut written)?;
    Ok(written)
}

fn write(tree: &Tree, written: &mut String) -> Result<(), String> {
    match tree {
        Tree::Null => written.push_str("null"),
        Tree::Boolean(flag) => written.push_str(if *flag { "true" } else { "false" }),
        Tree::Number(number) if number.is_finite() => written.push_str(&number.to_string()),
        Tree::Number(number) => return Err(format!("{number} has no JSON form")),
        Tree::Text(text) => write_text(text, written),
        Tree::List(items) => {
            written.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    written.push(',');
                }
                write(item, written)?;
            }
            written.push(']');
        }
        Tree::Record(members) => {
            written.push('{');
            for (index, (name, value)) in members.iter().enumerate() {
                if index > 0 {
                    written.push(',');
                }
                write_text(name, written);
                written.push(':');
                write(value, written)?;
            }
            written.push('}');
        }
    }
    Ok(())
}

fn write_text(text: &str, written: &mut String) {
    written.push('"');
    for character in text.chars() {
        match character {
            '"' => written.push_str("\\\""),
            '\\' => written.push_str("\\\\"),
            '\n' => written.push_str("\\n"),
            '\r' => written.push_str("\\r"),
            '\t' => written.push_str("\\t"),
            control if u32::from(control) < 0x20 => {
                written.push_str(&format!("\\u{:04x}", u32::from(control)));
            }
            other => written.push(other),
        }
    }
    written.push('"');
}

#[cfg(test)]
mod tests {
    use super::text_of;
    use weivel_rust::host::Tree;

    #[test]
    fn a_tree_is_written_as_compact_json_in_member_order() {
        let tree = Tree::Record(vec![
            (
                "b".to_owned(),
                Tree::List(vec![Tree::Number(1.5), Tree::Null]),
            ),
            ("a".to_owned(), Tree::Text("say \"hi\"\n\u{1}".to_owned())),
            ("c".to_owned(), Tree::Boolean(false)),
        ]);
        assert_eq!(
            text_of(&tree),
            Ok(r#"{"b":[1.5,null],"a":"say \"hi\"\n\u0001","c":false}"#.to_owned())
        );
        assert!(text_of(&Tree::Number(f64::NAN)).is_err());
    }
}
