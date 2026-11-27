//! A home runtime-testing lays out under a test's own scratch folder, holding one test plugin that declares three
//! settings, a secret among them, and two actions, and the sessions the model is built over in it.

#![allow(dead_code)]

#[path = "support/mod.rs"]
pub mod support;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::json;
use spisor_interface::model::{InstallScope, Session, SessionPlugin};
use spisor_interface::runtime_client::{
    CatalogSource, CatalogSourceKind, ConfigPlugin, Places, PluginGroups, RuntimeClient,
    SettingDeclaration, SettingsLayer, WeivelLibraries,
};
use support::Scratch;
use weivel_rust::host::{DescribedAnswer, Inputs, Members, Tree, Value};
use weivel_rust::testing::{DescribedLibrary, DescribedLibraryOptions, described_library};

pub const PLUGIN: &str = "fixture-plugin";
pub const ACTION: &str = "greet";
pub const OTHER_ACTION: &str = "wave";
pub const AVAILABLE_PLUGIN: &str = "fixture-available";
pub const AVAILABLE_ACTION: &str = "ping";

pub fn weivel() -> WeivelLibraries {
    WeivelLibraries {
        core: support::core_library(),
        standard: support::standard_library(),
    }
}

pub fn client() -> RuntimeClient {
    RuntimeClient::open_with(&support::runtime_library(), &weivel()).expect("runtime binds")
}

/// `json` as the standard's value tree, a record keeping its keys in the order serde_json gives them.
pub fn tree(json: &serde_json::Value) -> Tree {
    match json {
        serde_json::Value::Null => Tree::Null,
        serde_json::Value::Bool(boolean) => Tree::Boolean(*boolean),
        serde_json::Value::Number(number) => {
            Tree::Number(number.as_f64().expect("a finite number"))
        }
        serde_json::Value::String(text) => Tree::Text(text.clone()),
        serde_json::Value::Array(items) => Tree::List(items.iter().map(tree).collect()),
        serde_json::Value::Object(members) => Tree::Record(
            members
                .iter()
                .map(|(name, value)| (name.clone(), tree(value)))
                .collect(),
        ),
    }
}

pub fn manifest() -> serde_json::Value {
    json!({
        "id": PLUGIN,
        "version": "1.0.0",
        "entry": "index.js",
        "api": 1,
        "config": {"defaults": {"greeting": "hello"}},
        "settings": {
            "greeting": {"type": "text", "label": "Greeting"},
            "loud": {"type": "toggle", "label": "Loud", "layer": "portable"},
            "token": {"type": "secret", "label": "Token"}
        },
        "actions": {
            ACTION: {"label": "Greet", "call": {"service": "fixture.greeter", "method": "greet"}},
            OTHER_ACTION: {"label": "Wave", "call": {"service": "fixture.greeter", "method": "wave"}}
        }
    })
}

pub fn available_manifest() -> serde_json::Value {
    json!({
        "id": AVAILABLE_PLUGIN,
        "version": "1.0.0",
        "entry": "index.js",
        "api": 1,
        "actions": {
            AVAILABLE_ACTION: {"label": "Ping", "call": {"service": "fixture.available", "method": "ping"}}
        }
    })
}

/// The declarations `manifest` makes, as the session's caller hands them to config.
fn declarations() -> Vec<SettingDeclaration> {
    vec![
        SettingDeclaration {
            key: "greeting".to_owned(),
            kind: Some("text".to_owned()),
            layer: SettingsLayer::Default,
        },
        SettingDeclaration {
            key: "loud".to_owned(),
            kind: Some("toggle".to_owned()),
            layer: SettingsLayer::Portable,
        },
        SettingDeclaration {
            key: "token".to_owned(),
            kind: Some("secret".to_owned()),
            layer: SettingsLayer::Default,
        },
    ]
}

fn text(value: &str) -> Value {
    Value::Text(Some(value.to_owned()))
}

fn testing() -> DescribedLibrary {
    described_library(
        &support::native().join("runtime-testing"),
        &DescribedLibraryOptions {
            core_library: support::core_library(),
            standard_library: support::standard_library(),
        },
    )
    .expect("runtime-testing binds")
}

fn variable_of(variable: &Value) -> (String, String) {
    let Value::Struct(members) = variable else {
        panic!("a variable is no struct: {variable:?}");
    };
    let member = |name: &str| match members.get(name) {
        Some(Value::Text(Some(text))) => text.clone(),
        other => panic!("a variable's {name} is {other:?}"),
    };
    (member("name"), member("value"))
}

fn answer_of(
    called: Result<DescribedAnswer, weivel_rust::host::DescribedCallError>,
    what: &str,
) -> Members {
    let Ok(DescribedAnswer::Answered(answers)) = called else {
        panic!("{what} answered {called:?}");
    };
    let Some(Value::Struct(answer)) = answers.value() else {
        panic!("{what} answered no struct");
    };
    answer.clone()
}

pub struct FixtureHome {
    pub scratch: Scratch,
    pub base: PathBuf,
    pub variables: Vec<(String, String)>,
    pub application_home: String,
}

impl FixtureHome {
    /// Lays the home out under a scratch folder named after `name`, the test plugin installed in it.
    pub fn lay_out(name: &str) -> FixtureHome {
        let scratch = Scratch::new(name);
        let base = scratch.0.join("home");
        std::fs::create_dir_all(&base).expect("the home's base is made");
        let entry = scratch.0.join("index.js");
        std::fs::write(&entry, "").expect("the plugin's entry is written");
        let install = Members::from([
            ("manifest", Value::Tree(tree(&manifest()))),
            ("entry_source", text(&entry.to_string_lossy())),
        ]);
        let argument = Members::from([
            ("base", text(&base.to_string_lossy())),
            ("host_id", text("spisor-host")),
            ("installs", Value::Array(vec![Value::Struct(install)])),
            ("libraries", Value::Array(Vec::new())),
            ("holder", Value::I64(0)),
        ]);
        let testing = testing();
        let home = answer_of(
            testing
                .get("runtime.testing")
                .expect("runtime.testing is described")
                .call(
                    "lay_out_home",
                    &Inputs::from([("argument".to_owned(), Value::Struct(argument))]),
                ),
            "lay_out_home",
        );
        let Some(Value::Array(variables)) = home.get("variables") else {
            panic!("the home carries no variables");
        };
        let Some(Value::Text(Some(application_home))) = home.get("home") else {
            panic!("the home names no application home");
        };
        FixtureHome {
            variables: variables.iter().map(variable_of).collect(),
            application_home: application_home.clone(),
            base,
            scratch,
        }
    }

    /// The session over this home: the test plugin installed, one more available, the places C resolves.
    pub fn session(&self, client: &RuntimeClient) -> Session {
        self.session_of(client, false)
    }

    /// The session as a caller reads it again once the available plugin is installed.
    pub fn session_after_install(&self, client: &RuntimeClient) -> Session {
        self.session_of(client, true)
    }

    fn session_plugin(
        &self,
        places: &Places,
        manifest: serde_json::Value,
        settings: Vec<SettingDeclaration>,
    ) -> SessionPlugin {
        SessionPlugin {
            config: ConfigPlugin {
                home: self.application_home.clone(),
                names: None,
                portable: Some(places.portable.clone()),
                plugin: manifest["id"].as_str().expect("a manifest id").to_owned(),
                config: manifest.get("config").map(tree),
                settings,
                places: Some(places.secrets.clone()),
            },
            description: tree(&manifest),
        }
    }

    fn session_of(&self, client: &RuntimeClient, available_installed: bool) -> Session {
        let places = client
            .places(&self.variables)
            .expect("the home's places resolve");
        let mut plugins = vec![self.session_plugin(&places, manifest(), declarations())];
        let mut installed = vec![tree(&json!({"id": PLUGIN}))];
        let mut available = vec![tree(&json!({"id": AVAILABLE_PLUGIN}))];
        if available_installed {
            plugins.push(self.session_plugin(&places, available_manifest(), Vec::new()));
            installed.append(&mut available);
        }
        Session {
            host: "spisor-host".to_owned(),
            plugins,
            problems: Vec::new(),
            ui_settings: Tree::Record(Vec::new()),
            plugin_groups: PluginGroups {
                installed,
                detected: Vec::new(),
                available,
            },
            install: InstallScope {
                sources: vec![CatalogSource {
                    kind: CatalogSourceKind::Local,
                    location: self
                        .base
                        .join("no-catalog.json")
                        .to_string_lossy()
                        .into_owned(),
                }],
                portable: places.portable,
                state: places.state,
                cache: places.cache,
                environment: self.variables.clone(),
                platform: None,
            },
        }
    }
}

/// The real places, as runtime resolves them from this process's own environment before any home moves them.
fn real_places() -> Vec<PathBuf> {
    let environment: Vec<Value> = std::env::vars()
        .map(|(name, value)| {
            Value::Struct(Members::from([
                ("name", text(&name)),
                ("value", text(&value)),
            ]))
        })
        .collect();
    let testing = testing();
    let answer = answer_of(
        testing
            .get("runtime.testing")
            .expect("runtime.testing is described")
            .call(
                "real_places",
                &Inputs::from([(
                    "argument".to_owned(),
                    Value::Struct(Members::from([("environment", Value::Array(environment))])),
                )]),
            ),
        "real_places",
    );
    match answer.get("paths") {
        Some(Value::Texts(paths)) => paths.iter().flatten().map(PathBuf::from).collect(),
        other => panic!("real_places answered paths {other:?}"),
    }
}

fn described(path: &Path) -> Option<(PathBuf, u64, Option<SystemTime>)> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    Some((path.to_owned(), metadata.len(), metadata.modified().ok()))
}

fn files_at(path: &Path, found: &mut Vec<(PathBuf, u64, Option<SystemTime>)>) {
    found.extend(described(path));
    if let Ok(children) = std::fs::read_dir(path) {
        for child in children.flatten() {
            files_at(&child.path(), found);
        }
    }
}

/// Every file and folder in the real places with its size and modified time, so a write into any shows.
pub fn real_places_snapshot() -> Vec<(PathBuf, u64, Option<SystemTime>)> {
    let mut found = Vec::new();
    for place in real_places() {
        files_at(&place, &mut found);
    }
    found.sort();
    found.dedup();
    found
}
