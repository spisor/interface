//! runtime loaded through `weivel_rust::host`, and the operations of it the interface calls, each answer typed. It
//! reads no manifest and no settings file: every fact comes from C or from its caller.

mod read;
mod session;
mod types;

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use weivel_rust::core::CoreBinary;
use weivel_rust::host::{
    BoundDefinition, DescribedAnswer, DescribedCallError, DescribedHandle, Host, HostOptions,
    Inputs, Members, Tree, Value,
};
use weivel_rust::standard::{Standard, StandardJson};

use read::{
    elements, entry_name, entry_number, flag, in_record, members, number, optional_text, text,
    texts, tree,
};
pub use types::{
    CatalogSource, CatalogSourceKind, ConfigPlugin, EntryKind, Environment, FieldDeclaration,
    FieldKind, InstallRequest, Installed, ListState, LoaderFacts, ModelMapPlace, Navigation,
    NavigationEntry, Places, PluginGroups, PluginList, PluginRow, Problem, Reach, RunActionAnswer,
    RunActionRequest, SecretPlaces, SessionAnswer, SessionAnswerPlugin, SettingDeclaration,
    SettingsLayer, SettingsView, Unavailable,
};

const DECLARATION_FILE_NAME: &str = "library.json";
const UI_KIND: &str = "runtime_ui_kind";
const FIELD_KIND: &str = "runtime_ui_field_kind";
const LIST_STATE: &str = "runtime_list_state";
/// What the host's settings hold of a front door whose models the user chose, beside its switch.
const MODELS_CHOSEN: &str = "modelsChosen";
const SETTINGS_LAYER: &str = "runtime_settings_layer";
const CATALOG_SOURCE_KIND: &str = "runtime_catalog_source_kind";

/// The weivel core and standard the client's host is made with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeivelLibraries {
    pub core: PathBuf,
    pub standard: PathBuf,
}

impl WeivelLibraries {
    /// The core and the standard beside the running program, where an interface item carries them.
    pub fn beside_the_program() -> Result<WeivelLibraries, String> {
        Ok(WeivelLibraries {
            core: beside_the_program("weivel_core")?,
            standard: beside_the_program("weivel_standard")?,
        })
    }
}

fn beside_the_program(name: &str) -> Result<PathBuf, String> {
    let file = format!("{DLL_PREFIX}{name}{DLL_SUFFIX}");
    let program = std::env::current_exe().map_err(|error| {
        format!(
            "the program's own path could not be read, so {file} cannot be found beside it: {error}"
        )
    })?;
    program
        .parent()
        .map(|directory| directory.join(&file))
        .ok_or_else(|| {
            format!(
                "the program's path {} has no folder to find {file} in",
                program.display()
            )
        })
}

fn host_checked_by(standard: &Standard, core_library: &Path) -> Result<Host, String> {
    let core = CoreBinary::load(core_library).map_err(|failure| {
        format!(
            "the core {} could not be loaded: {failure}",
            core_library.display()
        )
    })?;
    Host::create(
        &core,
        HostOptions {
            description_check: Some(Arc::new(standard.descriptions().clone())),
            ..HostOptions::default()
        },
    )
    .map_err(|answer| format!("the host could not be made: {answer}"))
}

struct Services {
    ui: BoundDefinition,
    config: BoundDefinition,
    places: BoundDefinition,
    install: BoundDefinition,
    processes: BoundDefinition,
    settings: BoundDefinition,
}

fn services_of(
    host: &Host,
    standard: &Standard,
    runtime_library: &Path,
) -> Result<Services, String> {
    let declaration = runtime_library
        .parent()
        .unwrap_or(Path::new(""))
        .join(DECLARATION_FILE_NAME);
    let json = std::fs::read(&declaration).map_err(|error| {
        format!(
            "the declaration {} could not be read: {error}",
            declaration.display()
        )
    })?;
    let declared = standard.read_library(&json).map_err(|refused| {
        format!(
            "the standard refused the declaration {}: {refused}",
            declaration.display()
        )
    })?;
    let library = host
        .load_library(runtime_library, &declared)
        .map_err(|answer| {
            format!(
                "{} could not be loaded: {answer}",
                runtime_library.display()
            )
        })?;
    let service = |id: &str| {
        library
            .described(id)
            .ok_or_else(|| format!("{} serves no described {id}", runtime_library.display()))
    };
    Ok(Services {
        ui: service("ui")?,
        config: service("config")?,
        places: service("places")?,
        install: service("install")?,
        processes: service("processes")?,
        settings: service("settings")?,
    })
}

/// Why a setting was not saved: for the value it was to take, or for something else, such as a file nobody can write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotSaved {
    pub said: String,
    pub is_for_the_value: bool,
}

/// `detail` without the call a refused setting begins with, `config.set("<key>"): `, which tells its user nothing.
fn without_call(detail: &str) -> &str {
    detail
        .strip_prefix("config.set(")
        .and_then(|rest| rest.split_once("): "))
        .map_or(detail, |(_, said)| said)
}

/// A refusal in C's own words, what repairs it on a line of its own; a failure C says nothing of by where it came from.
fn refused(error: DescribedCallError) -> String {
    let said = error.detail.map_or_else(
        || format!("{} answered {:?}", error.operation, error.status),
        |detail| without_call(&detail).to_owned(),
    );
    match error.fix {
        Some(fix) => format!("{said}\nTo do: {fix}"),
        None => said,
    }
}

fn argument(members: Members) -> Inputs {
    Inputs::from([("argument".to_owned(), Value::Struct(members))])
}

fn text_value(text: &str) -> Value {
    Value::Text(Some(text.to_owned()))
}

fn optional_text_value(text: Option<&str>) -> Value {
    Value::Text(text.map(str::to_owned))
}

fn variables_value(environment: &[(String, String)]) -> Value {
    Value::Array(
        environment
            .iter()
            .map(|(name, value)| {
                Value::Struct(Members::from([
                    ("name", text_value(name)),
                    ("value", text_value(value)),
                ]))
            })
            .collect(),
    )
}

fn texts_value(texts: &[String]) -> Value {
    Value::Texts(texts.iter().cloned().map(Some).collect())
}

fn trees_value(trees: &[Tree]) -> Value {
    Value::Tree(Tree::List(trees.to_vec()))
}

/// A cancel processes opened, which stops the run it is given from any thread. It must be dropped before the client
/// that opened it.
#[derive(Debug, Clone)]
pub struct Cancel {
    processes: BoundDefinition,
    handle: DescribedHandle,
}

impl Cancel {
    /// Stops the run holding the cancel, its child and every process the child started, before it returns; a run
    /// given it later stops as soon as its child starts.
    pub fn request(&self) -> Result<(), String> {
        RuntimeClient::answered(
            &self.processes,
            "request_cancel",
            &Inputs::from([("cancel".to_owned(), Value::Handle(self.handle.clone()))]),
        )
        .map(|_| ())
    }
}

/// The standard's JSON reader, which reads a structured field's typed text into the value it stands for. Every reader
/// reads alike, so two are always equal.
#[derive(Debug, Clone)]
pub struct JsonReader(StandardJson);

impl PartialEq for JsonReader {
    fn eq(&self, _other: &JsonReader) -> bool {
        true
    }
}

impl JsonReader {
    /// The value `text` is as one JSON document, or where it is none.
    pub fn read(&self, text: &str) -> Result<Tree, String> {
        self.0
            .parse_in_order(text.as_bytes())
            .map_err(|refusal| refusal.to_string())
    }
}

/// runtime, loaded on a host of the client's own until the client is dropped.
pub struct RuntimeClient {
    host: Host,
    services: Services,
    json: JsonReader,
}

impl Drop for RuntimeClient {
    fn drop(&mut self) {
        self.host.destroy().wait();
    }
}

impl RuntimeClient {
    /// Loads `runtime_library`, its `library.json` beside it, with the weivel libraries `weivel` names.
    pub fn open_with(
        runtime_library: &Path,
        weivel: &WeivelLibraries,
    ) -> Result<RuntimeClient, String> {
        let standard = Standard::load(&weivel.standard).map_err(|failure| {
            format!(
                "the standard {} could not be loaded: {failure}",
                weivel.standard.display()
            )
        })?;
        let host = host_checked_by(&standard, &weivel.core)?;
        match services_of(&host, &standard, runtime_library) {
            Ok(services) => Ok(RuntimeClient {
                host,
                services,
                json: JsonReader(standard.json().clone()),
            }),
            Err(failure) => {
                host.destroy().wait();
                Err(failure)
            }
        }
    }

    pub fn json_reader(&self) -> JsonReader {
        self.json.clone()
    }

    fn answered(
        definition: &BoundDefinition,
        operation: &str,
        inputs: &Inputs,
    ) -> Result<Option<Value>, String> {
        match definition.call(operation, inputs) {
            Ok(DescribedAnswer::Answered(answers)) => Ok(answers.value().cloned()),
            Ok(DescribedAnswer::None) => Ok(None),
            Err(error) => Err(refused(error)),
        }
    }

    fn struct_answer(
        definition: &BoundDefinition,
        operation: &str,
        inputs: &Inputs,
    ) -> Result<Members, String> {
        let what = format!("{}.{operation}", definition.name());
        let answer = RuntimeClient::answered(definition, operation, inputs)?;
        members(answer.as_ref(), &what).cloned()
    }

    /// Every plugin's navigation entries, in the order C lists them, under the user's `ui` settings record.
    pub fn navigation(
        &self,
        descriptions: &[Tree],
        ui_settings: &Tree,
    ) -> Result<Navigation, String> {
        let ui = &self.services.ui;
        let answer = RuntimeClient::struct_answer(
            ui,
            "navigation",
            &argument(Members::from([
                ("descriptions", trees_value(descriptions)),
                ("ui", Value::Tree(ui_settings.clone())),
            ])),
        )?;
        let entries = elements(&answer, "entries")?
            .iter()
            .map(|entry| self.entry_of(members(Some(entry), "a navigation entry")?))
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Navigation {
            entries,
            preferences: tree(&answer, "preferences").unwrap_or(Tree::Record(Vec::new())),
        })
    }

    fn entry_of(&self, entry: &Members) -> Result<NavigationEntry, String> {
        let kind = entry_name(&self.services.ui, UI_KIND, number(entry, "kind")?)?;
        Ok(NavigationEntry {
            plugin: Some(text(entry, "plugin")?),
            kind: match kind.as_str() {
                "RUNTIME_UI_KIND_VIEW" => EntryKind::View,
                "RUNTIME_UI_KIND_SETTINGS" => EntryKind::Settings,
                "RUNTIME_UI_KIND_ACTION" => EntryKind::Action,
                "RUNTIME_UI_KIND_HOST" => EntryKind::Host,
                other => {
                    return Err(format!(
                        "ui answered a kind this program has no screen for: {other}"
                    ));
                }
            },
            id: text(entry, "id")?,
            title: optional_text(entry, "title"),
            pinned: flag(entry, "pinned")?,
        })
    }

    /// The view that edits the settings of the plugin `description` describes, its fields typed by C.
    pub fn settings_view(&self, description: &Tree) -> Result<SettingsView, String> {
        let ui = &self.services.ui;
        let answer = RuntimeClient::struct_answer(
            ui,
            "settings_view",
            &argument(Members::from([(
                "description",
                Value::Tree(description.clone()),
            )])),
        )?;
        let nodes = elements(&answer, "nodes")?;
        let types = elements(&answer, "fields")?;
        if nodes.len() != types.len() {
            return Err(format!(
                "ui.settings_view answered {} nodes and {} field types",
                nodes.len(),
                types.len()
            ));
        }
        let mut fields = Vec::new();
        for (node, field_type) in nodes.iter().zip(types) {
            let node = members(Some(node), "a settings node")?;
            if let Some(key) = optional_text(node, "field") {
                fields.push(self.field_of(
                    key,
                    node,
                    members(Some(field_type), "a field type")?,
                )?);
            }
        }
        Ok(SettingsView {
            title: text(&answer, "title")?,
            fields,
        })
    }

    fn field_of(
        &self,
        key: String,
        node: &Members,
        field_type: &Members,
    ) -> Result<FieldDeclaration, String> {
        let kind = entry_name(&self.services.ui, FIELD_KIND, number(field_type, "type")?)?;
        Ok(FieldDeclaration {
            key,
            label: optional_text(node, "label"),
            kind: match kind.as_str() {
                "RUNTIME_UI_FIELD_TEXT" => FieldKind::Text,
                "RUNTIME_UI_FIELD_SECRET" => FieldKind::Secret,
                "RUNTIME_UI_FIELD_NUMBER" => FieldKind::Number,
                "RUNTIME_UI_FIELD_TOGGLE" => FieldKind::Toggle,
                "RUNTIME_UI_FIELD_CHOICE" => FieldKind::Choice,
                "RUNTIME_UI_FIELD_MULTI_CHOICE" => FieldKind::MultiChoice,
                "RUNTIME_UI_FIELD_PATH" => FieldKind::Path,
                "RUNTIME_UI_FIELD_LIST" => FieldKind::List,
                "RUNTIME_UI_FIELD_KEY_VALUE" => FieldKind::KeyValue,
                "RUNTIME_UI_FIELD_STRUCTURED" => FieldKind::Structured,
                other => {
                    return Err(format!(
                        "ui answered a field type this program cannot edit: {other}"
                    ));
                }
            },
            choices: texts(field_type, "choices")?,
            default: tree(field_type, "default_value"),
        })
    }

    fn layer_number(&self, layer: SettingsLayer) -> Result<u32, String> {
        let entry = match layer {
            SettingsLayer::Default => "RUNTIME_SETTINGS_LAYER_DEFAULT",
            SettingsLayer::Application => "RUNTIME_SETTINGS_LAYER_APPLICATION",
            SettingsLayer::Portable => "RUNTIME_SETTINGS_LAYER_PORTABLE",
        };
        entry_number(&self.services.config, SETTINGS_LAYER, entry)
    }

    fn config_plugin_value(&self, plugin: &ConfigPlugin) -> Result<Value, String> {
        let settings = plugin
            .settings
            .iter()
            .map(|declaration| {
                let mut members = Members::from([
                    ("key", text_value(&declaration.key)),
                    ("type", optional_text_value(declaration.kind.as_deref())),
                    ("layer", Value::U32(self.layer_number(declaration.layer)?)),
                ]);
                if let Some(choices) = &declaration.choices {
                    members.insert("choices", Value::Tree(choices.clone()));
                }
                if let Some(shape) = &declaration.shape {
                    members.insert("shape", Value::Tree(shape.clone()));
                }
                Ok(Value::Struct(members))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut members = Members::from([
            ("home", text_value(&plugin.home)),
            ("portable", optional_text_value(plugin.portable.as_deref())),
            ("plugin", text_value(&plugin.plugin)),
            ("settings", Value::Array(settings)),
        ]);
        if let Some(names) = &plugin.names {
            members.insert("names", Value::Tree(names.clone()));
        }
        if let Some(config) = &plugin.config {
            members.insert("config", Value::Tree(config.clone()));
        }
        if let Some(access) = &plugin.access {
            members.insert("access", Value::Tree(access.clone()));
        }
        if let Some(places) = &plugin.places {
            members.insert(
                "places",
                Value::Struct(Members::from([
                    ("secrets_file", text_value(&places.secrets_file)),
                    (
                        "force_file_store",
                        Value::U32(u32::from(places.force_file_store)),
                    ),
                ])),
            );
        }
        Ok(Value::Struct(members))
    }

    /// The plugin's setting at `key` as config merges it, none when nothing holds it.
    pub fn config_get(&self, plugin: &ConfigPlugin, key: &str) -> Result<Option<Tree>, String> {
        let inputs = Inputs::from([
            ("plugin".to_owned(), self.config_plugin_value(plugin)?),
            (
                "argument".to_owned(),
                Value::Struct(Members::from([("key", text_value(key))])),
            ),
        ]);
        match RuntimeClient::answered(&self.services.config, "get", &inputs)? {
            Some(Value::Tree(value)) => Ok(Some(value)),
            None | Some(Value::NoValue) => Ok(None),
            Some(other) => Err(format!("config.get answered no value but {other:?}")),
        }
    }

    /// Writes the plugin's setting at `key` to the layer its declaration names, `Tree::Null` removing it.
    pub fn config_set(
        &self,
        plugin: &ConfigPlugin,
        key: &str,
        value: &Tree,
    ) -> Result<(), NotSaved> {
        let other = |said: String| NotSaved {
            said,
            is_for_the_value: false,
        };
        let inputs = Inputs::from([
            (
                "plugin".to_owned(),
                self.config_plugin_value(plugin).map_err(other)?,
            ),
            (
                "change".to_owned(),
                Value::Struct(Members::from([
                    ("key", text_value(key)),
                    ("value", Value::Tree(value.clone())),
                    (
                        "layer",
                        Value::U32(self.layer_number(SettingsLayer::Default).map_err(other)?),
                    ),
                ])),
            ),
        ]);
        match self.services.config.call("set", &inputs) {
            Ok(_) => Ok(()),
            Err(error) => {
                let detail = error.detail.as_deref().unwrap_or_default();
                Err(NotSaved {
                    is_for_the_value: without_call(detail) != detail,
                    said: refused(error),
                })
            }
        }
    }

    /// Switches the plugin `id` on or off for the host whose home `beside`, any plugin of it, is read in.
    pub fn switch_plugin(&self, beside: &ConfigPlugin, id: &str, on: bool) -> Result<(), String> {
        self.set_of_plugin(beside, id, "enabled", Tree::Boolean(on))
    }

    /// Notes beside the front door's switch that the user chose models, or takes the note away once they chose none, so a
    /// choice that is lost is told from none.
    pub fn note_models_chosen(
        &self,
        front_door: &ConfigPlugin,
        are_chosen: bool,
    ) -> Result<(), String> {
        let note = if are_chosen {
            Tree::Boolean(true)
        } else {
            Tree::Null
        };
        self.set_of_plugin(front_door, &front_door.plugin, MODELS_CHOSEN, note)
    }

    /// Whether the note stands that the user chose models of `front_door`.
    pub fn are_models_noted(&self, front_door: &ConfigPlugin) -> Result<bool, String> {
        let inputs = Inputs::from([(
            "scope".to_owned(),
            Value::Struct(RuntimeClient::settings_scope(front_door)),
        )]);
        let settings = match RuntimeClient::answered(&self.services.settings, "all", &inputs)? {
            Some(Value::Tree(settings)) => settings,
            other => {
                return Err(format!("settings.all answered no settings but {other:?}"));
            }
        };
        let noted = ["plugins", &front_door.plugin, MODELS_CHOSEN]
            .iter()
            .try_fold(&settings, |tree, name| in_record(tree, name));
        Ok(noted == Some(&Tree::Boolean(true)))
    }

    /// The host whose home `beside`, any plugin of it, is read in, as the settings service takes it.
    fn settings_scope(beside: &ConfigPlugin) -> Members {
        let mut scope = Members::from([
            ("home", text_value(&beside.home)),
            ("portable", optional_text_value(beside.portable.as_deref())),
        ]);
        if let Some(names) = &beside.names {
            scope.insert("names", Value::Tree(names.clone()));
        }
        scope
    }

    /// Writes what the host's settings hold of the plugin `id` at `member`, `Tree::Null` removing it.
    fn set_of_plugin(
        &self,
        beside: &ConfigPlugin,
        id: &str,
        member: &str,
        value: Tree,
    ) -> Result<(), String> {
        let inputs = Inputs::from([
            (
                "scope".to_owned(),
                Value::Struct(RuntimeClient::settings_scope(beside)),
            ),
            (
                "change".to_owned(),
                Value::Struct(Members::from([
                    ("key", text_value(&format!("plugins.{id}.{member}"))),
                    ("value", Value::Tree(value)),
                    (
                        "layer",
                        Value::U32(self.layer_number(SettingsLayer::Application)?),
                    ),
                ])),
            ),
        ]);
        RuntimeClient::answered(&self.services.settings, "set", &inputs).map(|_| ())
    }

    /// Every place, resolved from `environment` as a host given it and no home would.
    pub fn places(&self, environment: &[(String, String)]) -> Result<Places, String> {
        let answer = RuntimeClient::struct_answer(
            &self.services.places,
            "resolve",
            &argument(Members::from([(
                "environment",
                variables_value(environment),
            )])),
        )?;
        Ok(Places {
            home: text(&answer, "home")?,
            portable: text(&answer, "portable")?,
            state: text(&answer, "state")?,
            cache: text(&answer, "cache")?,
            secrets: SecretPlaces {
                secrets_file: text(&answer, "secrets_file")?,
                force_file_store: flag(&answer, "force_file_store")?,
            },
        })
    }

    /// The host's own Plugins screen over the three groups.
    pub fn plugin_list(&self, groups: &PluginGroups) -> Result<PluginList, String> {
        let answer = RuntimeClient::struct_answer(
            &self.services.ui,
            "plugin_list",
            &argument(Members::from([
                ("installed", trees_value(&groups.installed)),
                ("detected", trees_value(&groups.detected)),
                ("available", trees_value(&groups.available)),
            ])),
        )?;
        let rows = elements(&answer, "rows")?
            .iter()
            .map(|row| self.row_of(members(Some(row), "a plugin row")?))
            .collect::<Result<Vec<_>, String>>()?;
        Ok(PluginList {
            title: text(&answer, "title")?,
            rows,
        })
    }

    fn row_of(&self, row: &Members) -> Result<PluginRow, String> {
        let state = entry_name(&self.services.ui, LIST_STATE, number(row, "state")?)?;
        Ok(PluginRow {
            id: text(row, "id")?,
            state: match state.as_str() {
                "RUNTIME_LIST_INSTALLED" => ListState::Installed,
                "RUNTIME_LIST_DETECTED" => ListState::Detected,
                "RUNTIME_LIST_AVAILABLE" => ListState::Available,
                other => {
                    return Err(format!(
                        "ui answered a row state this program cannot show: {other}"
                    ));
                }
            },
            unavailable: flag(row, "unavailable")?,
            install: flag(row, "install")?,
            row: tree(row, "row").unwrap_or(Tree::Record(Vec::new())),
        })
    }

    /// Installs what the request asks for: its plugins for one host, or the ecosystem its sources describe with them.
    pub fn install(&self, request: &InstallRequest) -> Result<Installed, String> {
        match &request.host {
            Some(host) => self.install_plugins(request, host),
            None => self.install_ecosystem(request),
        }
    }

    fn install_plugins(&self, request: &InstallRequest, host: &str) -> Result<Installed, String> {
        let answer = RuntimeClient::struct_answer(
            &self.services.install,
            "plugins",
            &argument(Members::from([
                ("portable", text_value(&request.portable)),
                ("state", text_value(&request.state)),
                ("cache", text_value(&request.cache)),
                ("environment", variables_value(&request.environment.0)),
                ("host", text_value(host)),
                ("plugins", texts_value(&request.requested)),
            ])),
        )?;
        installed_of(&answer)
    }

    fn install_ecosystem(&self, request: &InstallRequest) -> Result<Installed, String> {
        let install = &self.services.install;
        let sources = request
            .sources
            .iter()
            .map(|source| {
                let kind = match source.kind {
                    CatalogSourceKind::Local => "RUNTIME_CATALOG_LOCAL",
                    CatalogSourceKind::Https => "RUNTIME_CATALOG_HTTPS",
                };
                Ok(Value::Struct(Members::from([
                    (
                        "kind",
                        Value::U32(entry_number(install, CATALOG_SOURCE_KIND, kind)?),
                    ),
                    ("location", text_value(&source.location)),
                ])))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let answer = RuntimeClient::struct_answer(
            install,
            "ecosystem",
            &argument(Members::from([
                ("sources", Value::Array(sources)),
                ("portable", text_value(&request.portable)),
                ("state", text_value(&request.state)),
                ("cache", text_value(&request.cache)),
                ("environment", variables_value(&request.environment.0)),
                ("requested", texts_value(&request.requested)),
                ("platform", optional_text_value(request.platform.as_deref())),
            ])),
        )?;
        installed_of(&answer)
    }

    pub fn open_cancel(&self) -> Result<Cancel, String> {
        let processes = &self.services.processes;
        match RuntimeClient::answered(processes, "open_cancel", &Inputs::new())? {
            Some(Value::Handle(handle)) => Ok(Cancel {
                processes: processes.clone(),
                handle,
            }),
            other => Err(format!(
                "processes.open_cancel answered no cancel but {other:?}"
            )),
        }
    }

    fn run_action_members(request: &RunActionRequest) -> Result<Members, String> {
        let input = request
            .input
            .to_json()
            .map_err(|refused| refused.to_string())?;
        Ok(Members::from([
            ("cache", text_value(&request.cache)),
            ("state", text_value(&request.state)),
            ("environment", variables_value(&request.environment.0)),
            ("loader_id", text_value(&request.loader)),
            ("plugin", text_value(&request.plugin)),
            ("action", text_value(&request.action)),
            ("input", text_value(&input)),
            (
                "approved_reach",
                optional_text_value(request.approved_reach.as_deref()),
            ),
        ]))
    }

    /// What the request's run would change of what its plugin may reach, none when nothing; it runs nothing.
    pub fn action_reach(&self, request: &RunActionRequest) -> Result<Option<Reach>, String> {
        let answer = RuntimeClient::struct_answer(
            &self.services.processes,
            "action_reach",
            &argument(RuntimeClient::run_action_members(request)?),
        )?;
        let adds = flag(&answer, "adds")?;
        Ok(optional_text(&answer, "reach").map(|places| Reach { places, adds }))
    }

    /// Runs the request's action as a child process C starts, waiting until it exits or `cancel` stops it.
    pub fn run_action(
        &self,
        request: &RunActionRequest,
        cancel: &Cancel,
    ) -> Result<RunActionAnswer, String> {
        let mut members = RuntimeClient::run_action_members(request)?;
        members.insert("cancel", Value::Handle(cancel.handle.clone()));
        let answer = RuntimeClient::struct_answer(
            &self.services.processes,
            "run_action",
            &argument(members),
        )?;
        let exit_code = match answer.get("exit_code") {
            Some(Value::I64(code)) => *code,
            other => {
                return Err(format!(
                    "processes.run_action answered an exit code that is no number but {other:?}"
                ));
            }
        };
        Ok(RunActionAnswer {
            exit_code,
            result: tree(&answer, "result"),
            failure: optional_text(&answer, "failure"),
            cancelled: flag(&answer, "cancelled")?,
        })
    }
}

fn installed_of(answer: &Members) -> Result<Installed, String> {
    let installed = elements(answer, "installed")?
        .iter()
        .map(|item| {
            let item = members(Some(item), "an installed item")?;
            Ok((text(item, "id")?, text(item, "version")?))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let unavailable = elements(answer, "unavailable")?
        .iter()
        .map(|item| {
            let item = members(Some(item), "an unavailable item")?;
            Ok(Unavailable {
                id: text(item, "id")?,
                detail: optional_text(item, "detail"),
                fix: optional_text(item, "fix"),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Installed {
        installed,
        enabled: texts(answer, "enabled")?,
        unavailable,
    })
}
