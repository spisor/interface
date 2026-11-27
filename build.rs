//! Generates `Component` from `runtime_ui_component` in the pinned library's `ui.h`, read line by line in the strict
//! form the library's `ui_component_enum_test` holds that header to, so a component C appends reaches every renderer's
//! match at the next build and a line of another form fails this build instead of being skipped; and the theme from
//! `theme/tokens.json`.

#[path = "theme/generate.rs"]
mod theme;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const ENUM_OPENING: &str = "typedef enum runtime_ui_component {";
const ENUM_CLOSING: &str = "} runtime_ui_component;";
const VALUE_PREFIX: &str = "    RUNTIME_UI_COMPONENT_";
const DOC_PREFIX: &str = "    /** ";
const DOC_SUFFIX: &str = " */";

struct ReadComponent {
    upper_snake_name: String,
    value: u32,
}

fn is_doc_line(line: &str) -> bool {
    line.len() > DOC_PREFIX.len() + DOC_SUFFIX.len()
        && line.starts_with(DOC_PREFIX)
        && line.ends_with(DOC_SUFFIX)
        && line[DOC_PREFIX.len()..].find("*/")
            == Some(line.len() - DOC_PREFIX.len() - DOC_SUFFIX.len() + 1)
}

fn is_name_character(character: char) -> bool {
    character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_'
}

fn read_value_line(line: &str) -> Option<ReadComponent> {
    let rest = line.strip_prefix(VALUE_PREFIX)?;
    if !rest.starts_with(|character: char| character.is_ascii_uppercase()) {
        return None;
    }
    let name_length = rest.find(|character: char| !is_name_character(character))?;
    let (name, rest) = rest.split_at(name_length);
    let digits = rest.strip_prefix(" = ")?.strip_suffix(',')?;
    let is_decimal = !digits.is_empty()
        && digits.chars().all(|character| character.is_ascii_digit())
        && !(digits.starts_with('0') && digits.len() > 1);
    if name.ends_with('_') || !is_decimal {
        return None;
    }
    Some(ReadComponent {
        upper_snake_name: name.to_owned(),
        value: digits.parse().ok()?,
    })
}

fn refuse(header: &Path, line: &str, why: &str) -> ! {
    panic!("{}: {why}: \"{line}\"", header.display());
}

fn read_components(header: &Path) -> Vec<ReadComponent> {
    let text = std::fs::read_to_string(header).unwrap_or_else(|error| {
        panic!(
            "{} could not be read ({error}): check spisor/library out at siblings/library at the commit repo.json pins",
            header.display()
        )
    });
    let mut lines = text
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line));
    if !lines.by_ref().any(|line| line == ENUM_OPENING) {
        panic!(
            "{}: the enum runtime_ui_component is not there",
            header.display()
        );
    }
    let mut components = Vec::new();
    let mut documented = false;
    for line in lines {
        if line == ENUM_CLOSING {
            if documented {
                panic!(
                    "{}: the enum runtime_ui_component ends on a doc comment",
                    header.display()
                );
            }
            return components;
        }
        if !documented && is_doc_line(line) {
            documented = true;
        } else if !documented {
            refuse(
                header,
                line,
                "a line where a value's one-line doc comment belongs",
            );
        } else {
            let component = read_value_line(line).unwrap_or_else(|| {
                refuse(
                    header,
                    line,
                    "a line under a doc comment that is no value line of the enum's form",
                )
            });
            components.push(component);
            documented = false;
        }
    }
    panic!(
        "{}: the enum runtime_ui_component is not closed",
        header.display()
    );
}

fn variant_name(upper_snake_name: &str) -> String {
    upper_snake_name
        .split('_')
        .map(|word| {
            let mut characters = word.chars();
            characters.next().map_or_else(String::new, |first| {
                first.to_string() + &characters.as_str().to_ascii_lowercase()
            })
        })
        .collect()
}

fn generated(components: &[ReadComponent]) -> String {
    let mut source = String::new();
    source.push_str(
        "/// Every component a view's node may name, as runtime's `ui.h` numbers it.\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\n#[repr(u32)]\npub enum Component {\n",
    );
    for component in components {
        let _ = writeln!(
            source,
            "    {} = {},",
            variant_name(&component.upper_snake_name),
            component.value
        );
    }
    source.push_str("}\n\nimpl Component {\n");
    let _ = writeln!(
        source,
        "    /// Every component, in `ui.h`'s order.\n    pub const ALL: [Component; {}] = [",
        components.len()
    );
    for component in components {
        let _ = writeln!(
            source,
            "        Component::{},",
            variant_name(&component.upper_snake_name)
        );
    }
    source.push_str(
        "    ];\n\n    /// The component a node names, by its lower snake case name.\n    \
         pub fn from_name(name: &str) -> Option<Component> {\n        match name {\n",
    );
    for component in components {
        let _ = writeln!(
            source,
            "            \"{}\" => Some(Component::{}),",
            component.upper_snake_name.to_ascii_lowercase(),
            variant_name(&component.upper_snake_name)
        );
    }
    source.push_str("            _ => None,\n        }\n    }\n}\n");
    source
}

fn main() {
    let root = PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo names the manifest's directory"),
    );
    let header = root
        .join("siblings")
        .join("library")
        .join("include")
        .join("runtime")
        .join("ui.h");
    println!("cargo::rerun-if-changed={}", header.display());
    let components = read_components(&header);
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo names the output directory"));
    std::fs::write(out.join("components.rs"), generated(&components))
        .expect("components.rs is written");
    let tokens = root.join("theme").join("tokens.json");
    println!("cargo::rerun-if-changed={}", tokens.display());
    std::fs::write(out.join("theme.rs"), theme::generated(&tokens)).expect("theme.rs is written");
}
