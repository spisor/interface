//! `ui.session`, the session a host's interface draws, read into its typed answer.

use weivel_rust::host::{Members, Tree, Value};

use super::read::{elements, entry_name, flag, members, number, optional_text, text, texts, tree};
use super::types::{
    CatalogSource, CatalogSourceKind, ConfigPlugin, LoaderFacts, ModelMapPlace, Places,
    PluginGroups, Problem, SecretPlaces, SessionAnswer, SessionAnswerPlugin, SettingDeclaration,
    SettingsLayer,
};
use super::{
    CATALOG_SOURCE_KIND, RuntimeClient, SETTINGS_LAYER, argument, optional_text_value, text_value,
    variables_value,
};

fn places_value(places: &Places) -> Value {
    Value::Struct(Members::from([
        ("home", text_value(&places.home)),
        ("portable", text_value(&places.portable)),
        ("state", text_value(&places.state)),
        ("cache", text_value(&places.cache)),
        ("secrets_file", text_value(&places.secrets.secrets_file)),
        (
            "force_file_store",
            Value::U32(u32::from(places.secrets.force_file_store)),
        ),
    ]))
}

fn list(members: &Members, name: &str) -> Result<Vec<Tree>, String> {
    match tree(members, name) {
        Some(Tree::List(items)) => Ok(items),
        None | Some(Tree::Null) => Ok(Vec::new()),
        Some(other) => Err(format!("ui.session's {name} is no list but {other:?}")),
    }
}

fn record_text(record: &[(String, Tree)], name: &str) -> Option<String> {
    record.iter().find_map(|(key, value)| match value {
        Tree::Text(text) if key == name => Some(text.clone()),
        _ => None,
    })
}

fn problem_of(problem: &Tree) -> Result<Problem, String> {
    let Tree::Record(record) = problem else {
        return Err(format!(
            "ui.session answered a problem that is no record: {problem:?}"
        ));
    };
    let required = |name: &str| {
        record_text(record, name)
            .ok_or_else(|| format!("ui.session answered a problem with no {name}: {problem:?}"))
    };
    Ok(Problem {
        id: required("id")?,
        version: record_text(record, "version"),
        detail: required("detail")?,
        fix: record_text(record, "fix"),
    })
}

/// The answer's loader, none when it leaves it out, as it does for a host that is none.
fn loader_of(answer: &Members) -> Result<Option<LoaderFacts>, String> {
    let Some(loader @ Value::Struct(_)) = answer.get("loader") else {
        return Ok(None);
    };
    let loader = members(Some(loader), "a session's loader")?;
    let front_door = optional_text(loader, "front_door");
    let setting = optional_text(loader, "model_map");
    Ok(Some(LoaderFacts {
        application: text(loader, "application")?,
        provider_capability: optional_text(loader, "provider_capability"),
        model_map: front_door
            .zip(setting)
            .map(|(front_door, setting)| ModelMapPlace {
                front_door,
                setting,
            }),
        slots: texts(loader, "slots")?,
        own_login: optional_text(loader, "own_login"),
        is_shortened: flag(loader, "is_shortened")?,
    }))
}

impl RuntimeClient {
    fn layer_of(&self, number: u32) -> Result<SettingsLayer, String> {
        match entry_name(&self.services.config, SETTINGS_LAYER, number)?.as_str() {
            "RUNTIME_SETTINGS_LAYER_DEFAULT" => Ok(SettingsLayer::Default),
            "RUNTIME_SETTINGS_LAYER_APPLICATION" => Ok(SettingsLayer::Application),
            "RUNTIME_SETTINGS_LAYER_PORTABLE" => Ok(SettingsLayer::Portable),
            other => Err(format!(
                "ui.session answered a settings layer this program cannot write: {other}"
            )),
        }
    }

    fn declaration_of(&self, declaration: &Value) -> Result<SettingDeclaration, String> {
        let declaration = members(Some(declaration), "a setting declaration")?;
        Ok(SettingDeclaration {
            key: text(declaration, "key")?,
            kind: optional_text(declaration, "type"),
            layer: self.layer_of(number(declaration, "layer")?)?,
            choices: tree(declaration, "choices"),
            shape: tree(declaration, "shape"),
            is_remembered: flag(declaration, "remembered")?,
        })
    }

    fn config_of(&self, config: &Members) -> Result<ConfigPlugin, String> {
        let places = match config.get("places") {
            Some(places @ Value::Struct(_)) => {
                let places = members(Some(places), "a plugin's secret places")?;
                Some(SecretPlaces {
                    secrets_file: text(places, "secrets_file")?,
                    force_file_store: flag(places, "force_file_store")?,
                })
            }
            _ => None,
        };
        Ok(ConfigPlugin {
            home: text(config, "home")?,
            names: tree(config, "names"),
            portable: optional_text(config, "portable"),
            plugin: text(config, "plugin")?,
            config: tree(config, "config"),
            settings: elements(config, "settings")?
                .iter()
                .map(|declaration| self.declaration_of(declaration))
                .collect::<Result<Vec<_>, String>>()?,
            places,
            access: tree(config, "access"),
        })
    }

    fn session_plugin_of(&self, plugin: &Value) -> Result<SessionAnswerPlugin, String> {
        let plugin = members(Some(plugin), "a session plugin")?;
        Ok(SessionAnswerPlugin {
            id: text(plugin, "id")?,
            version: text(plugin, "version")?,
            description: tree(plugin, "description")
                .ok_or_else(|| "ui.session answered a plugin with no description".to_owned())?,
            config: self.config_of(members(plugin.get("config"), "a plugin's config")?)?,
        })
    }

    fn source_of(&self, source: &Value) -> Result<CatalogSource, String> {
        let source = members(Some(source), "a catalog source")?;
        let kind = entry_name(
            &self.services.install,
            CATALOG_SOURCE_KIND,
            number(source, "kind")?,
        )?;
        Ok(CatalogSource {
            kind: match kind.as_str() {
                "RUNTIME_CATALOG_LOCAL" => CatalogSourceKind::Local,
                "RUNTIME_CATALOG_HTTPS" => CatalogSourceKind::Https,
                other => {
                    return Err(format!(
                        "ui.session answered a catalog source kind this program cannot read: {other}"
                    ));
                }
            },
            location: text(source, "location")?,
        })
    }

    /// The session the home of `loader`'s layer is drawn from, or spisor-host's own with no loader, for the user's
    /// `environment`, whose NO_COLOR C reads.
    pub fn session(
        &self,
        places: &Places,
        loader: Option<&str>,
        environment: &[(String, String)],
    ) -> Result<SessionAnswer, String> {
        let answer = RuntimeClient::struct_answer(
            &self.services.ui,
            "session",
            &argument(Members::from([
                ("places", places_value(places)),
                ("loader", optional_text_value(loader)),
                ("environment", variables_value(environment)),
            ])),
        )?;
        Ok(SessionAnswer {
            host: text(&answer, "host")?,
            plugins: elements(&answer, "plugins")?
                .iter()
                .map(|plugin| self.session_plugin_of(plugin))
                .collect::<Result<Vec<_>, String>>()?,
            ui: tree(&answer, "ui").unwrap_or(Tree::Record(Vec::new())),
            groups: PluginGroups {
                installed: list(&answer, "installed")?,
                detected: list(&answer, "detected")?,
                available: list(&answer, "available")?,
            },
            problems: list(&answer, "problems")?
                .iter()
                .map(problem_of)
                .collect::<Result<Vec<_>, String>>()?,
            sources: elements(&answer, "sources")?
                .iter()
                .map(|source| self.source_of(source))
                .collect::<Result<Vec<_>, String>>()?,
            no_color: flag(&answer, "no_color")?,
            loader: loader_of(&answer)?,
        })
    }
}
