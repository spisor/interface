//! A home runtime-testing lays out under a test's own scratch folder, holding one test plugin that declares three
//! settings, a secret among them, and two actions, and the sessions the model is built over in it; or a loader's home
//! whose plugin runs its actions in a native language layer, the library's action fixture as its host's entry.

#![allow(dead_code)]

#[path = "support/mod.rs"]
pub mod support;

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use spisor_interface::model::{Command, InstallScope, Message, Model, Session, SessionPlugin};
use spisor_interface::runtime_client::RunActionRequest;
use spisor_interface::runtime_client::{
    CatalogSource, CatalogSourceKind, ConfigPlugin, EntryKind, Environment, Places, PluginGroups,
    RuntimeClient, SettingDeclaration, SettingsLayer, WeivelLibraries,
};
use spisor_interface::work::{Actions, Worker};
use support::Scratch;
use weivel_rust::host::{DescribedAnswer, Inputs, Members, Tree, Value};
use weivel_rust::testing::{DescribedLibrary, DescribedLibraryOptions, described_library};

pub const PLUGIN: &str = "fixture-plugin";
pub const ACTION: &str = "greet";
pub const OTHER_ACTION: &str = "wave";
pub const AVAILABLE_PLUGIN: &str = "fixture-available";
pub const AVAILABLE_ACTION: &str = "ping";
pub const LOADER: &str = "fixture-loader";
pub const LANGUAGE: &str = "fixture-one";
pub const NATIVE_PLUGIN: &str = "fixture-native";
/// The action fixture's actions: one answering "hello", one failing with [`FAILURE`], one writing a result that is no
/// JSON, and one that starts a grandchild and never exits, both writing their pids to [`FixtureHome::pids`].
pub const FAILING_ACTION: &str = "fail";
pub const GARBAGE_ACTION: &str = "garbage";
pub const HANG_ACTION: &str = "hang";
/// Takes a place out of the plugin's access setting and then hangs, as a removal its user stops.
pub const REMOVE_ACTION: &str = "remove";
/// Puts a place into the plugin's access setting.
pub const ADD_ACTION: &str = "add";
pub const FAILURE: &str = "the fixture's action failed";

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

/// The shape the fixture's structured setting declares: each name's chain of the own login or a
/// provider and a model.
pub fn routes_shape() -> serde_json::Value {
    json!({"record": {"list": {"any": [
        {"fields": {"ownLogin": "on"}, "required": ["ownLogin"]},
        {"fields": {"provider": "non-empty-text", "model": "non-empty-text"}, "required": ["provider", "model"]}
    ]}}})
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
            "token": {"type": "secret", "label": "Token"},
            "routes": {"type": "structured", "label": "Routes", "shape": routes_shape(), "remembered": true}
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

pub fn native_manifest() -> serde_json::Value {
    let action = |label: &str, method: &str| json!({"label": label, "call": {"service": "fixture.native", "method": method}});
    json!({
        "id": NATIVE_PLUGIN,
        "version": "1.0.0",
        "entry": "plugin.bin",
        "api": 1,
        "language": LANGUAGE,
        "actions": {
            ACTION: action("Greet", ACTION),
            FAILING_ACTION: action("Fail", FAILING_ACTION),
            GARBAGE_ACTION: action("Garbage", GARBAGE_ACTION),
            HANG_ACTION: action("Hang", HANG_ACTION),
            ADD_ACTION: {
                "label": "Add place",
                "call": {"service": "fixture.native", "method": HANG_ACTION},
                "inputs": {
                    "place": {"type": "text", "label": "Name"},
                    "url": {"type": "text", "label": "Address"}
                },
                "setting": {"key": "places", "add": {"id": "place", "url": "url"}}
            },
            REMOVE_ACTION: {
                "label": "Remove place",
                "call": {"service": "fixture.native", "method": HANG_ACTION},
                "item": "place",
                "inputs": {"place": {"type": "text"}},
                "setting": {"key": "places", "remove": {"id": "place"}}
            }
        },
        "settings": {
            "places": {
                "type": "structured",
                "layer": "portable",
                "shape": {"list": {"fields": {"id": "text", "url": "text"}, "required": ["id"]}}
            }
        },
        "access": [{
            "kind": "network",
            "mode": "connect",
            "target": "setting:places",
            "member": "url",
            "why": "the places it reaches"
        }]
    })
}

/// A declaration of `key` with no choices and no shape.
pub fn declaration(key: &str, kind: &str, layer: SettingsLayer) -> SettingDeclaration {
    SettingDeclaration {
        key: key.to_owned(),
        kind: Some(kind.to_owned()),
        layer,
        choices: None,
        shape: None,
        is_remembered: false,
    }
}

/// The declarations `manifest` makes, as the session's caller hands them to config.
pub fn declarations() -> Vec<SettingDeclaration> {
    vec![
        declaration("greeting", "text", SettingsLayer::Default),
        declaration("loud", "toggle", SettingsLayer::Portable),
        declaration("token", "secret", SettingsLayer::Default),
        SettingDeclaration {
            shape: Some(tree(&routes_shape())),
            is_remembered: true,
            ..declaration("routes", "structured", SettingsLayer::Default)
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

/// How long a test waits on a child process before it fails rather than hangs.
pub const PATIENCE: Duration = Duration::from_secs(60);

pub struct FixtureHome {
    pub scratch: Scratch,
    pub base: PathBuf,
    pub variables: Vec<(String, String)>,
    pub application_home: String,
    /// Where the action fixture's hung child and grandchild write their pids.
    pub pids: PathBuf,
}

/// The folder `stage-bundle` would stage the native language host `<LANGUAGE>-host` into, the action fixture its
/// entry.
fn staged_language_host(scratch: &Scratch) -> PathBuf {
    let folder = scratch.0.join("staged").join(format!("{LANGUAGE}-host"));
    std::fs::create_dir_all(&folder).expect("the staged folder is made");
    let entry = format!("action_fixture{}", std::env::consts::EXE_SUFFIX);
    std::fs::copy(
        support::gathered(&Path::new("action-fixture").join(&entry)),
        folder.join(&entry),
    )
    .expect("the action fixture is staged");
    let host = json!({
        "kind": "language-host",
        "id": format!("{LANGUAGE}-host"),
        "version": "2.0.0",
        "language": LANGUAGE,
        "runtime": "native",
        "entry": entry
    });
    std::fs::write(folder.join("host.json"), host.to_string()).expect("host.json is written");
    folder
}

fn runtime_hinted() -> Value {
    let runtime = support::runtime_library();
    Value::Struct(Members::from([
        ("id", text("runtime")),
        ("version", Value::Text(None)),
        (
            "directory",
            text(
                &runtime
                    .parent()
                    .expect("runtime's folder")
                    .to_string_lossy(),
            ),
        ),
        ("binary", text(&runtime.to_string_lossy())),
    ]))
}

impl FixtureHome {
    /// Lays the home out under a scratch folder named after `name`, the test plugin installed in it.
    pub fn lay_out(name: &str) -> FixtureHome {
        FixtureHome::lay_out_for("spisor-host", manifest(), name, false)
    }

    /// Lays out the home of [`LOADER`], its plugin [`NATIVE_PLUGIN`] running its actions in the native layer whose
    /// host's entry is the library's action fixture.
    pub fn lay_out_with_actions(name: &str) -> FixtureHome {
        FixtureHome::lay_out_for(LOADER, native_manifest(), name, true)
    }

    fn lay_out_for(
        host_id: &str,
        manifest: serde_json::Value,
        name: &str,
        native_layer: bool,
    ) -> FixtureHome {
        let scratch = Scratch::new(name);
        let base = scratch.0.join("home");
        std::fs::create_dir_all(&base).expect("the home's base is made");
        let entry = scratch.0.join("index.js");
        std::fs::write(&entry, "").expect("the plugin's entry is written");
        let install = Members::from([
            ("manifest", Value::Tree(tree(&manifest))),
            ("entry_source", text(&entry.to_string_lossy())),
        ]);
        let mut argument = Members::from([
            ("base", text(&base.to_string_lossy())),
            ("host_id", text(host_id)),
            ("installs", Value::Array(vec![Value::Struct(install)])),
            ("libraries", Value::Array(Vec::new())),
            ("holder", Value::I64(0)),
        ]);
        if native_layer {
            let staged = staged_language_host(&scratch);
            argument.insert("libraries", Value::Array(vec![runtime_hinted()]));
            argument.insert(
                "items",
                Value::Texts(vec![Some(staged.to_string_lossy().into_owned())]),
            );
        }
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
        let pids = scratch.0.join("pids");
        std::fs::create_dir_all(&pids).expect("the pids folder is made");
        let mut variables: Vec<(String, String)> = variables.iter().map(variable_of).collect();
        variables.push((
            "SPISOR_FIXTURE_PIDS".to_owned(),
            pids.to_string_lossy().into_owned(),
        ));
        FixtureHome {
            variables,
            application_home: application_home.clone(),
            pids,
            base,
            scratch,
        }
    }

    /// A worker in this home's environment, on [`LOADER`]'s layer, as a renderer hands one its long work.
    pub fn worker(&self) -> Worker {
        Worker {
            runtime_library: support::runtime_library(),
            weivel: weivel(),
            loader: Some(LOADER.to_owned()),
            environment: Environment(self.variables.clone()),
        }
    }

    /// The model of [`LOADER`]'s session as C reads it, on the screen of [`NATIVE_PLUGIN`]'s `action` once the worker
    /// ran it through C's child start and handed back how it ended, as either renderer does.
    pub fn ran(&self, client: &RuntimeClient, action: &str) -> Model {
        let (mut model, request) = self.running(client, action);
        let actions = Actions::default();
        let finished = self.worker().action_finished(&request, actions.start());
        model.update(finished, client);
        model
    }

    /// `request` run on a worker thread under a stop `actions` hands out, as a renderer runs it, its answer sent on the
    /// receiver.
    pub fn run_on_a_worker(
        &self,
        request: &RunActionRequest,
        actions: &Actions,
    ) -> Receiver<Message> {
        let (sender, receiver) = channel();
        let worker = self.worker();
        let request = request.clone();
        let started = actions.start();
        std::thread::spawn(move || {
            let _ = sender.send(worker.action_finished(&request, started));
        });
        receiver
    }

    /// The pids the hung action's child and grandchild wrote, each before when it started, once both have.
    pub fn hung_processes(&self) -> HungProcesses {
        let started = Instant::now();
        let read = |name: &str| {
            std::fs::read_to_string(self.pids.join(name))
                .ok()
                .and_then(|text| text.split_whitespace().next()?.parse::<u32>().ok())
        };
        loop {
            if let (Some(child), Some(grandchild)) = (read("child"), read("grandchild")) {
                return HungProcesses(vec![child, grandchild]);
            }
            assert!(
                started.elapsed() < PATIENCE,
                "the hung action's child and grandchild wrote no pids to {}",
                self.pids.display()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The model of [`LOADER`]'s session on the screen of [`NATIVE_PLUGIN`]'s `action`, its run asked for.
    pub fn running(&self, client: &RuntimeClient, action: &str) -> (Model, RunActionRequest) {
        let session =
            Session::read(client, &self.variables, Some(LOADER)).expect("the session reads");
        let mut model = Model::open(client, session).expect("the model opens");
        let entry = model
            .navigation
            .iter()
            .find(|entry| {
                entry.kind == EntryKind::Action
                    && entry.plugin.as_deref() == Some(NATIVE_PLUGIN)
                    && entry.id == action
            })
            .cloned()
            .unwrap_or_else(|| panic!("no action {action}: {:?}", model.navigation));
        model.update(Message::Open(entry), client);
        let Command::RunAction(request) = model.update(Message::Run, client) else {
            panic!(
                "the action's run asks for no child start: {:?}",
                model.failure
            );
        };
        (model, request)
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
                access: None,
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
                environment: Environment(self.variables.clone()),
                platform: None,
            },
            no_color: false,
            loader: None,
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

/// Whether a process with `pid` is still running.
pub fn process_alive(pid: u32) -> bool {
    if cfg!(windows) {
        let listed = Process::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .expect("tasklist runs");
        String::from_utf8_lossy(&listed.stdout).contains(&format!("\"{pid}\""))
    } else {
        Process::new("kill")
            .args(["-0", &pid.to_string()])
            .output()
            .expect("kill runs")
            .status
            .success()
    }
}

/// The hung action's child and grandchild, killed when dropped so a test that fails leaves neither running.
pub struct HungProcesses(pub Vec<u32>);

impl HungProcesses {
    /// Whether every one has stopped, given a while for the system to take it away.
    pub fn all_stopped(&self) -> bool {
        let started = Instant::now();
        while self.0.iter().any(|pid| process_alive(*pid)) {
            if started.elapsed() > Duration::from_secs(10) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        true
    }
}

impl Drop for HungProcesses {
    fn drop(&mut self) {
        for pid in &self.0 {
            let _ = if cfg!(windows) {
                Process::new("taskkill")
                    .args(["/F", "/PID", &pid.to_string()])
                    .output()
            } else {
                Process::new("kill").args(["-9", &pid.to_string()]).output()
            };
        }
    }
}
