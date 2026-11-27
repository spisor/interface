//! Turns `theme/tokens.json` into Rust data for both renderers. Every shape the file may take is read strictly, so a
//! token this reader does not know fails the build naming its path instead of being skipped.

use std::fmt::Write as _;
use std::path::Path;

use serde_json::{Map, Value};

const SCHEMES: [&str; 2] = ["light", "dark"];
const STEPS: usize = 12;
const ALIAS_GROUPS: [&str; 2] = ["neutral", "accent"];
const ANSI16: [(&str, &str); 16] = [
    ("black", "Black"),
    ("red", "Red"),
    ("green", "Green"),
    ("yellow", "Yellow"),
    ("blue", "Blue"),
    ("magenta", "Magenta"),
    ("cyan", "Cyan"),
    ("gray", "Gray"),
    ("dark-gray", "DarkGray"),
    ("light-red", "LightRed"),
    ("light-green", "LightGreen"),
    ("light-yellow", "LightYellow"),
    ("light-blue", "LightBlue"),
    ("light-magenta", "LightMagenta"),
    ("light-cyan", "LightCyan"),
    ("white", "White"),
];
const ROLE_USES: [(&str, &str); 3] = [
    ("background", "Background"),
    ("border", "Border"),
    ("text", "Text"),
];

fn refuse(path: &str, why: &str) -> ! {
    panic!("theme/tokens.json: {path}: {why}");
}

fn child(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_owned()
    } else {
        format!("{path}.{name}")
    }
}

/// Refuses the first member of `group` that `allowed` does not name, naming its path.
fn only_members(group: &Map<String, Value>, allowed: &[&str], path: &str) {
    if let Some(unknown) = group.keys().find(|name| !allowed.contains(&name.as_str())) {
        refuse(&child(path, unknown), "is no member this reader knows");
    }
}

fn object<'a>(value: &'a Value, path: &str) -> &'a Map<String, Value> {
    value
        .as_object()
        .unwrap_or_else(|| refuse(path, "is no group"))
}

fn member<'a>(group: &'a Map<String, Value>, name: &str, path: &str) -> &'a Value {
    group
        .get(name)
        .unwrap_or_else(|| refuse(path, &format!("has no {name}")))
}

fn text<'a>(value: &'a Value, path: &str) -> &'a str {
    value.as_str().unwrap_or_else(|| refuse(path, "is no text"))
}

fn expect_type(group: &Map<String, Value>, expected: &str, path: &str) {
    if text(member(group, "$type", path), &format!("{path}.$type")) != expected {
        refuse(path, &format!("its $type is not {expected}"));
    }
}

/// The `spisor` extension of a token or group, which holds only `allowed`; no other vendor's extension is read.
fn spisor_extension<'a>(
    token: &'a Map<String, Value>,
    allowed: &[&str],
    path: &str,
) -> &'a Map<String, Value> {
    let extensions_path = child(path, "$extensions");
    let extensions = object(member(token, "$extensions", path), &extensions_path);
    only_members(extensions, &["spisor"], &extensions_path);
    let spisor_path = child(&extensions_path, "spisor");
    let spisor = object(member(extensions, "spisor", path), &spisor_path);
    only_members(spisor, allowed, &spisor_path);
    spisor
}

fn ansi16_variant(name: &str, path: &str) -> &'static str {
    ANSI16
        .iter()
        .find(|(token_name, _)| *token_name == name)
        .map(|(_, variant)| *variant)
        .unwrap_or_else(|| refuse(path, &format!("names no terminal colour of the 16: {name}")))
}

fn hex_of(token: &Value, path: &str) -> [u8; 3] {
    let token = object(token, path);
    only_members(token, &["$value"], path);
    let value_path = child(path, "$value");
    let value = object(member(token, "$value", path), &value_path);
    only_members(
        value,
        &["colorSpace", "components", "hex", "alpha"],
        &value_path,
    );
    if value
        .get("alpha")
        .is_some_and(|alpha| alpha.as_f64() != Some(1.0))
    {
        refuse(path, "is not opaque: its alpha is not 1");
    }
    if text(member(value, "colorSpace", path), path) != "srgb" {
        refuse(path, "is not an srgb colour");
    }
    let hex = text(member(value, "hex", path), path);
    let digits = hex.strip_prefix('#').filter(|digits| digits.len() == 6);
    let digits = digits.unwrap_or_else(|| refuse(path, &format!("has no #rrggbb hex: {hex}")));
    let channel = |index: usize| {
        u8::from_str_radix(&digits[index * 2..index * 2 + 2], 16)
            .unwrap_or_else(|_| refuse(path, &format!("has a hex that is no number: {hex}")))
    };
    let rgb = [channel(0), channel(1), channel(2)];
    let components = member(value, "components", path)
        .as_array()
        .filter(|components| components.len() == 3)
        .unwrap_or_else(|| refuse(path, "has no three components"));
    for (component, channel) in components.iter().zip(rgb) {
        let component = component
            .as_f64()
            .unwrap_or_else(|| refuse(path, "has a component that is no number"));
        if (component * 255.0 - f64::from(channel)).abs() > 0.5 {
            refuse(path, "has components that disagree with its hex");
        }
    }
    rgb
}

/// `{a.b.c}` read as its path's parts.
fn alias(value: &Value, path: &str) -> Vec<String> {
    let reference = text(value, path)
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .unwrap_or_else(|| refuse(path, "is no alias of the form {group.token}"));
    reference.split('.').map(str::to_owned).collect()
}

/// A scale's own terminal colours of the 16: its hue, its light form, and the one that reads on white.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Hues {
    hue: &'static str,
    light_hue: &'static str,
    on_light: &'static str,
}

const HUE_KEYWORDS: [&str; 3] = ["hue", "light-hue", "on-light"];

struct Scale {
    name: String,
    steps: [[[u8; 3]; STEPS]; 2],
    hues: Option<Hues>,
}

fn is_step(name: &str) -> bool {
    name.parse::<usize>()
        .is_ok_and(|step| (1..=STEPS).contains(&step))
}

fn read_scale(scale: &Map<String, Value>, path: &str) -> ([[u8; 3]; STEPS], Option<Hues>) {
    let mut steps = [[0u8; 3]; STEPS];
    let mut hues = None;
    for (name, token) in scale {
        let token_path = format!("{path}.{name}");
        if name == "$extensions" {
            let ansi_path = format!("{path}.$extensions.spisor.ansi16");
            let ansi = object(
                member(spisor_extension(scale, &["ansi16"], path), "ansi16", path),
                &ansi_path,
            );
            only_members(ansi, &HUE_KEYWORDS, &ansi_path);
            let named = |key: &str| {
                ansi16_variant(text(member(ansi, key, &ansi_path), &ansi_path), &ansi_path)
            };
            hues = Some(Hues {
                hue: named("hue"),
                light_hue: named("light-hue"),
                on_light: named("on-light"),
            });
        } else if is_step(name) {
            steps[name.parse::<usize>().unwrap() - 1] = hex_of(token, &token_path);
        } else {
            refuse(&token_path, "is no step of 1 to 12");
        }
    }
    if scale.keys().filter(|name| is_step(name)).count() != STEPS {
        refuse(path, "does not hold all 12 steps");
    }
    (steps, hues)
}

/// The raw scale an alias group points every step at, which every step must point at alike.
fn alias_target(group: &Map<String, Value>, scheme: &str, path: &str) -> String {
    let mut target = None;
    for step in 1..=STEPS {
        let step_path = format!("{path}.{step}");
        let token = object(member(group, &step.to_string(), path), &step_path);
        only_members(token, &["$value"], &step_path);
        let parts = alias(member(token, "$value", &step_path), &step_path);
        let [color, alias_scheme, scale, alias_step] = parts.as_slice() else {
            refuse(&step_path, "is no alias of a colour step");
        };
        if color != "color" || alias_scheme != scheme || *alias_step != step.to_string() {
            refuse(&step_path, "aliases another scheme or step than its own");
        }
        if target.get_or_insert_with(|| scale.clone()) != scale {
            refuse(path, "aliases more than one scale");
        }
    }
    if group.len() != STEPS {
        refuse(path, "holds more than its 12 steps");
    }
    target.unwrap()
}

struct Colours {
    scales: Vec<Scale>,
    neutral: usize,
    accent: usize,
}

fn read_colours(tokens: &Map<String, Value>) -> Colours {
    let colour = object(member(tokens, "color", "color"), "color");
    only_members(colour, &["$type", "light", "dark"], "color");
    expect_type(colour, "color", "color");
    let mut scales: Vec<Scale> = Vec::new();
    let mut aliases: Vec<Vec<String>> = Vec::new();
    for (scheme_index, scheme) in SCHEMES.iter().enumerate() {
        let path = format!("color.{scheme}");
        let group = object(member(colour, scheme, "color"), &path);
        let mut names: Vec<&String> = group
            .keys()
            .filter(|name| !ALIAS_GROUPS.contains(&name.as_str()))
            .collect();
        names.sort();
        if scheme_index == 1
            && names
                .iter()
                .map(|name| name.as_str())
                .ne(scales.iter().map(|scale| scale.name.as_str()))
        {
            refuse(&path, "names other scales than color.light");
        }
        for name in names {
            let scale_path = format!("{path}.{name}");
            let (steps, hues) = read_scale(object(&group[name], &scale_path), &scale_path);
            if scheme_index == 0 {
                scales.push(Scale {
                    name: name.clone(),
                    steps: [steps, [[0; 3]; STEPS]],
                    hues,
                });
            } else {
                let scale = scales.iter_mut().find(|scale| scale.name == *name).unwrap();
                if scale.hues != hues {
                    refuse(
                        &scale_path,
                        "falls back to other terminal colours than its light scale",
                    );
                }
                scale.steps[1] = steps;
            }
        }
        aliases.push(
            ALIAS_GROUPS
                .iter()
                .map(|alias_group| {
                    let alias_path = format!("{path}.{alias_group}");
                    alias_target(
                        object(member(group, alias_group, &path), &alias_path),
                        scheme,
                        &alias_path,
                    )
                })
                .collect(),
        );
    }
    if aliases[0] != aliases[1] {
        refuse(
            "color",
            "the neutral or the accent differs between the schemes",
        );
    }
    let index_of = |name: &str| {
        scales
            .iter()
            .position(|scale| scale.name == name)
            .unwrap_or_else(|| {
                refuse(
                    "color",
                    &format!("aliases a scale it does not hold: {name}"),
                )
            })
    };
    let neutral = index_of(&aliases[0][0]);
    let accent = index_of(&aliases[0][1]);
    if scales[neutral].hues.is_some()
        || scales
            .iter()
            .enumerate()
            .any(|(index, scale)| index != neutral && scale.hues.is_none())
    {
        refuse("color", "only the neutral scale may lack terminal hues");
    }
    Colours {
        scales,
        neutral,
        accent,
    }
}

struct RoleStep {
    scale: String,
    step: usize,
    ansi16: String,
}

struct Role {
    name: String,
    use_variant: &'static str,
    steps: [RoleStep; 2],
}

fn read_role(
    token: &Map<String, Value>,
    scheme: &str,
    colours: &Colours,
    path: &str,
) -> (&'static str, RoleStep) {
    only_members(token, &["$value", "$description", "$extensions"], path);
    let parts = alias(member(token, "$value", path), path);
    let [color, alias_scheme, scale, step] = parts.as_slice() else {
        refuse(path, "is no alias of a colour step");
    };
    let step = step
        .parse::<usize>()
        .ok()
        .filter(|step| (1..=STEPS).contains(step));
    let known = ALIAS_GROUPS.contains(&scale.as_str())
        || colours.scales.iter().any(|known| known.name == *scale);
    if color != "color" || alias_scheme != scheme || step.is_none() || !known {
        refuse(path, "aliases no step of a scale of its own scheme");
    }
    let extension = spisor_extension(token, &["use", "ansi16"], path);
    let use_name = text(member(extension, "use", path), path);
    let use_variant = ROLE_USES
        .iter()
        .find(|(name, _)| *name == use_name)
        .map(|(_, variant)| *variant)
        .unwrap_or_else(|| {
            refuse(
                path,
                &format!("has a use that is no background, border or text: {use_name}"),
            )
        });
    let ansi16 = text(member(extension, "ansi16", path), path).to_owned();
    let names_a_hue = HUE_KEYWORDS.contains(&ansi16.as_str());
    if names_a_hue && scale == "neutral" {
        refuse(
            path,
            "falls back to its scale's hue, and the neutral has none",
        );
    } else if !names_a_hue {
        ansi16_variant(&ansi16, path);
    }
    if text(member(token, "$description", path), path).is_empty() {
        refuse(path, "has no description");
    }
    (
        use_variant,
        RoleStep {
            scale: scale.clone(),
            step: step.unwrap(),
            ansi16,
        },
    )
}

fn read_roles(tokens: &Map<String, Value>, colours: &Colours) -> Vec<Role> {
    let roles = object(member(tokens, "role", "role"), "role");
    only_members(roles, &["$type", "light", "dark"], "role");
    expect_type(roles, "color", "role");
    let light = object(member(roles, "light", "role"), "role.light");
    let dark = object(member(roles, "dark", "role"), "role.dark");
    if light.keys().ne(dark.keys()) {
        refuse("role", "the schemes name other roles or another order");
    }
    light
        .keys()
        .map(|name| {
            let light_path = format!("role.light.{name}");
            let dark_path = format!("role.dark.{name}");
            let (light_use, light_step) = read_role(
                object(&light[name], &light_path),
                "light",
                colours,
                &light_path,
            );
            let (dark_use, dark_step) =
                read_role(object(&dark[name], &dark_path), "dark", colours, &dark_path);
            if light_use != dark_use {
                refuse(&dark_path, "has another use than its light role");
            }
            Role {
                name: name.clone(),
                use_variant: light_use,
                steps: [light_step, dark_step],
            }
        })
        .collect()
}

fn dimensions(tokens: &Map<String, Value>, name: &str, keys: &[&str]) -> Vec<u16> {
    let group = object(member(tokens, name, name), name);
    expect_type(group, "dimension", name);
    if group.len() != keys.len() + 1 {
        refuse(name, &format!("holds other tokens than {keys:?}"));
    }
    keys.iter()
        .map(|key| {
            let path = format!("{name}.{key}");
            let token = object(member(group, key, name), &path);
            only_members(token, &["$value"], &path);
            let value_path = child(&path, "$value");
            let value = object(member(token, "$value", &path), &value_path);
            only_members(value, &["value", "unit"], &value_path);
            if text(member(value, "unit", &path), &path) != "px" {
                refuse(&path, "is not in px");
            }
            member(value, "value", &path)
                .as_u64()
                .and_then(|value| u16::try_from(value).ok())
                .unwrap_or_else(|| refuse(&path, "is no whole number of px"))
        })
        .collect()
}

fn families(tokens: &Map<String, Value>, name: &str) -> Vec<String> {
    let group = object(member(tokens, "font-family", "font-family"), "font-family");
    expect_type(group, "fontFamily", "font-family");
    if group.len() != 3 {
        refuse("font-family", "holds other families than ui and monospace");
    }
    let path = format!("font-family.{name}");
    let token = object(member(group, name, "font-family"), &path);
    only_members(token, &["$value"], &path);
    member(token, "$value", &path)
        .as_array()
        .filter(|names| !names.is_empty())
        .unwrap_or_else(|| refuse(&path, "is no list of family names"))
        .iter()
        .map(|family| text(family, &path).to_owned())
        .collect()
}

fn variant_name(kebab_name: &str) -> String {
    kebab_name
        .split('-')
        .map(|word| {
            let mut characters = word.chars();
            characters.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + characters.as_str()
            })
        })
        .collect()
}

fn scale_of(scale: &str, colours: &Colours) -> String {
    match scale {
        "neutral" => "ScaleOf::Neutral".to_owned(),
        "accent" => "ScaleOf::Accent".to_owned(),
        named => format!(
            "ScaleOf::Named({})",
            colours
                .scales
                .iter()
                .position(|known| known.name == named)
                .unwrap()
        ),
    }
}

fn ansi16_of(ansi16: &str) -> String {
    match ansi16 {
        "hue" => "Ansi16Of::Hue".to_owned(),
        "light-hue" => "Ansi16Of::LightHue".to_owned(),
        "on-light" => "Ansi16Of::OnLight".to_owned(),
        named => format!("Ansi16Of::Fixed(Color::{})", ansi16_variant(named, "role")),
    }
}

fn write_scales(source: &mut String, colours: &Colours) {
    let _ = writeln!(
        source,
        "const SCALES: [ScaleColours; {}] = [",
        colours.scales.len()
    );
    for scale in &colours.scales {
        let _ = writeln!(
            source,
            "    ScaleColours {{\n        name: \"{}\",\n        steps: [",
            scale.name
        );
        for scheme in &scale.steps {
            source.push_str("            [");
            for [red, green, blue] in scheme {
                let _ = write!(source, "Rgb::new({red}, {green}, {blue}), ");
            }
            source.push_str("],\n");
        }
        let hues = scale.hues.map_or_else(
            || "None".to_owned(),
            |hues| {
                format!(
                    "Some(Hues {{ hue: Color::{}, light_hue: Color::{}, on_light: Color::{} }})",
                    hues.hue, hues.light_hue, hues.on_light
                )
            },
        );
        let _ = writeln!(source, "        ],\n        hues: {hues},\n    }},");
    }
    let _ = writeln!(
        source,
        "];\n\nconst NEUTRAL_SCALE: usize = {};\nconst DEFAULT_ACCENT_SCALE: usize = {};\n",
        colours.neutral, colours.accent
    );
}

fn write_roles(source: &mut String, roles: &[Role], colours: &Colours) {
    source.push_str(
        "/// Every role the token file names, the only colours a renderer draws with.\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\npub enum Role {\n",
    );
    for role in roles {
        let _ = writeln!(source, "    {},", variant_name(&role.name));
    }
    let _ = writeln!(
        source,
        "}}\n\nimpl Role {{\n    /// Every role, by name.\n    pub const ALL: [Role; {}] = [",
        roles.len()
    );
    for role in roles {
        let _ = writeln!(source, "        Role::{},", variant_name(&role.name));
    }
    source.push_str("    ];\n\n    /// The role's name in the token file.\n    pub fn name(self) -> &'static str {\n        match self {\n");
    for role in roles {
        let _ = writeln!(
            source,
            "            Role::{} => \"{}\",",
            variant_name(&role.name),
            role.name
        );
    }
    source.push_str("        }\n    }\n\n    /// What the role colours.\n    pub fn role_use(self) -> RoleUse {\n        match self {\n");
    for role in roles {
        let _ = writeln!(
            source,
            "            Role::{} => RoleUse::{},",
            variant_name(&role.name),
            role.use_variant
        );
    }
    source.push_str(
        "        }\n    }\n\n    fn steps(self) -> [RoleStep; 2] {\n        match self {\n",
    );
    for role in roles {
        let _ = write!(
            source,
            "            Role::{} => [",
            variant_name(&role.name)
        );
        for step in &role.steps {
            let _ = write!(
                source,
                "RoleStep {{ scale: {}, step: {}, ansi16: {} }}, ",
                scale_of(&step.scale, colours),
                step.step,
                ansi16_of(&step.ansi16)
            );
        }
        source.push_str("],\n");
    }
    source.push_str("        }\n    }\n}\n\n");
}

fn write_list<T: std::fmt::Debug>(
    source: &mut String,
    doc: &str,
    name: &str,
    kind: &str,
    values: &[T],
) {
    let listed: Vec<String> = values.iter().map(|value| format!("{value:?}")).collect();
    let _ = writeln!(
        source,
        "/// {doc}\npub const {name}: [{kind}; {}] = [{}];",
        values.len(),
        listed.join(", ")
    );
}

/// The Rust the token file at `path` turns into, for `$OUT_DIR/theme.rs`.
#[cfg_attr(test, allow(dead_code))]
pub fn generated(path: &Path) -> String {
    let json = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("{} could not be read: {error}", path.display()));
    generated_from(&json)
}

/// The Rust a token file's text turns into.
pub fn generated_from(json: &str) -> String {
    let tokens: Value = serde_json::from_str(json)
        .unwrap_or_else(|error| panic!("theme/tokens.json is no JSON: {error}"));
    let tokens = object(&tokens, "the file");
    only_members(
        tokens,
        &[
            "$description",
            "color",
            "role",
            "spacing",
            "font-size",
            "font-family",
            "radius",
        ],
        "",
    );
    let colours = read_colours(tokens);
    let roles = read_roles(tokens, &colours);
    let mut source = String::new();
    write_scales(&mut source, &colours);
    write_roles(&mut source, &roles, &colours);
    write_list(
        &mut source,
        "The spacing scale, in px.",
        "SPACING",
        "u16",
        &dimensions(tokens, "spacing", &["1", "2", "3", "4", "5", "6", "7", "8"]),
    );
    write_list(
        &mut source,
        "The type sizes, in px.",
        "FONT_SIZES",
        "u16",
        &dimensions(tokens, "font-size", &["1", "2", "3", "4", "5", "6", "7"]),
    );
    write_list(
        &mut source,
        "The two corner radii, small then large, in px.",
        "RADII",
        "u16",
        &dimensions(tokens, "radius", &["small", "large"]),
    );
    write_list(
        &mut source,
        "The interface's family, most wanted first.",
        "UI_FONT_FAMILY",
        "&str",
        &families(tokens, "ui"),
    );
    write_list(
        &mut source,
        "The monospace family, most wanted first.",
        "MONOSPACE_FONT_FAMILY",
        "&str",
        &families(tokens, "monospace"),
    );
    source
}

#[cfg(test)]
mod tests {
    use super::generated_from;
    use serde_json::{Value, json};

    fn tokens() -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("theme/tokens.json");
        serde_json::from_str(&std::fs::read_to_string(path).expect("the token file reads"))
            .expect("the token file is JSON")
    }

    fn refusal_of(tokens: &Value) -> String {
        let text = tokens.to_string();
        let payload = std::panic::catch_unwind(|| generated_from(&text))
            .expect_err("the reader accepted a malformed token file");
        payload
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_default()
    }

    fn assert_refused(tokens: &Value, path: &str) {
        let refusal = refusal_of(tokens);
        assert!(
            refusal.starts_with(&format!("theme/tokens.json: {path}")),
            "{refusal}"
        );
    }

    #[test]
    fn the_committed_token_file_is_read() {
        assert!(generated_from(&tokens().to_string()).contains("pub enum Role"));
    }

    #[test]
    fn an_unknown_group_under_color_or_role_is_refused_naming_it() {
        let mut colour = tokens();
        colour["color"]["sepia"] = json!({});
        assert_refused(&colour, "color.sepia");
        let mut role = tokens();
        role["role"]["sepia"] = json!({});
        assert_refused(&role, "role.sepia");
    }

    #[test]
    fn an_unknown_member_of_a_role_is_refused_naming_it() {
        let mut tokens = tokens();
        tokens["role"]["light"]["text"]["$deprecated"] = json!(true);
        assert_refused(&tokens, "role.light.text.$deprecated");
    }

    #[test]
    fn an_unknown_spisor_extension_is_refused_naming_it() {
        let mut role = tokens();
        role["role"]["dark"]["text"]["$extensions"]["spisor"]["weight"] = json!("bold");
        assert_refused(&role, "role.dark.text.$extensions.spisor.weight");
        let mut scale = tokens();
        scale["color"]["light"]["blue"]["$extensions"]["other.vendor"] = json!({});
        assert_refused(&scale, "color.light.blue.$extensions.other.vendor");
    }

    #[test]
    fn a_colour_s_alpha_is_refused_unless_it_is_absent_or_exactly_1() {
        let mut transparent = tokens();
        transparent["color"]["light"]["slate"]["1"]["$value"]["alpha"] = json!(0.5);
        assert_refused(&transparent, "color.light.slate.1");
        let mut opaque = tokens();
        opaque["color"]["light"]["slate"]["1"]["$value"]["alpha"] = json!(1);
        generated_from(&opaque.to_string());
    }

    #[test]
    fn an_unknown_member_of_a_colour_value_or_a_dimension_is_refused_naming_it() {
        let mut colour = tokens();
        colour["color"]["dark"]["red"]["9"]["$value"]["gamut"] = json!("p3");
        assert_refused(&colour, "color.dark.red.9.$value.gamut");
        let mut dimension = tokens();
        dimension["spacing"]["1"]["$value"]["scale"] = json!(2);
        assert_refused(&dimension, "spacing.1.$value.scale");
    }
}
