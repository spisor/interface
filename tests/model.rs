mod fixture_home;

use fixture_home::{ACTION, AVAILABLE_PLUGIN, FixtureHome, PLUGIN, client, real_places_snapshot};
use spisor_interface::model::{ActionResult, Command, Message, Model, Pending, Screen};
use spisor_interface::runtime_client::{
    EntryKind, FieldKind, ListState, NavigationEntry, RuntimeClient,
};
use weivel_rust::host::Tree;

fn text(value: &str) -> Tree {
    Tree::Text(value.to_owned())
}

fn model_in(home: &FixtureHome, client: &RuntimeClient) -> Model {
    Model::open(client, home.session(client)).expect("the model opens")
}

fn entry(model: &Model, kind: EntryKind) -> NavigationEntry {
    model
        .navigation
        .iter()
        .find(|entry| entry.kind == kind)
        .unwrap_or_else(|| panic!("navigation lists no {kind:?} entry: {:?}", model.navigation))
        .clone()
}

fn open_settings(model: &mut Model, client: &RuntimeClient) {
    let settings = entry(model, EntryKind::Settings);
    assert_eq!(model.update(Message::Open(settings), client), Command::None);
    assert_eq!(model.failure, None);
}

fn field_value(model: &Model, key: &str) -> Option<Tree> {
    let Screen::Settings { fields, .. } = &model.screen else {
        panic!("not a settings screen: {:?}", model.screen);
    };
    fields
        .iter()
        .find(|field| field.declaration.key == key)
        .unwrap_or_else(|| panic!("no field {key}"))
        .value
        .clone()
}

#[test]
fn navigation_lists_the_plugin_s_settings_and_its_action() {
    let home = FixtureHome::lay_out("model-navigation");
    let client = client();
    let model = model_in(&home, &client);
    let listed: Vec<(Option<&str>, EntryKind, &str, Option<&str>)> = model
        .navigation
        .iter()
        .map(|entry| {
            (
                entry.plugin.as_deref(),
                entry.kind,
                entry.id.as_str(),
                entry.title.as_deref(),
            )
        })
        .collect();
    assert!(
        listed
            .iter()
            .any(|(plugin, kind, id, _)| *plugin == Some(PLUGIN)
                && *kind == EntryKind::Settings
                && *id == "settings"),
        "{listed:?}"
    );
    assert!(
        listed.contains(&(Some(PLUGIN), EntryKind::Action, ACTION, Some("Greet"))),
        "{listed:?}"
    );
    assert_eq!(model.screen, Screen::Navigation);
}

#[test]
fn the_settings_screen_carries_the_field_types_c_answered() {
    let home = FixtureHome::lay_out("model-field-types");
    let client = client();
    let mut model = model_in(&home, &client);
    open_settings(&mut model, &client);
    let Screen::Settings {
        plugin,
        title,
        fields,
    } = &model.screen
    else {
        panic!("not a settings screen: {:?}", model.screen);
    };
    assert_eq!(plugin, PLUGIN);
    assert!(!title.is_empty());
    let declared: Vec<(&str, FieldKind, Option<&str>, Option<&Tree>)> = fields
        .iter()
        .map(|field| {
            (
                field.declaration.key.as_str(),
                field.declaration.kind,
                field.declaration.label.as_deref(),
                field.declaration.default.as_ref(),
            )
        })
        .collect();
    assert_eq!(
        declared,
        vec![
            (
                "greeting",
                FieldKind::Text,
                Some("Greeting"),
                Some(&text("hello"))
            ),
            ("loud", FieldKind::Toggle, Some("Loud"), None),
        ]
    );
    assert_eq!(field_value(&model, "greeting"), Some(text("hello")));
    assert_eq!(field_value(&model, "loud"), None);
}

#[test]
fn edit_then_save_writes_a_setting_that_config_get_reads_back() {
    let home = FixtureHome::lay_out("model-save");
    let client = client();
    let mut model = model_in(&home, &client);
    let config = home.session(&client).plugins[0].config.clone();
    open_settings(&mut model, &client);
    model.update(
        Message::Edit {
            field: "greeting".to_owned(),
            value: text("hi"),
        },
        &client,
    );
    model.update(
        Message::Edit {
            field: "loud".to_owned(),
            value: Tree::Boolean(true),
        },
        &client,
    );
    assert_eq!(
        client.config_get(&config, "greeting"),
        Ok(Some(text("hello")))
    );
    assert_eq!(model.update(Message::Save, &client), Command::None);
    assert_eq!(model.failure, None);
    assert_eq!(client.config_get(&config, "greeting"), Ok(Some(text("hi"))));
    assert_eq!(
        client.config_get(&config, "loud"),
        Ok(Some(Tree::Boolean(true)))
    );
    let Screen::Settings { fields, .. } = &model.screen else {
        panic!("not a settings screen: {:?}", model.screen);
    };
    assert!(fields.iter().all(|field| !field.edited), "{fields:?}");
    assert_eq!(field_value(&model, "greeting"), Some(text("hi")));
}

#[test]
fn run_hands_the_renderer_the_declared_action_and_finished_shows_its_result() {
    let home = FixtureHome::lay_out("model-action");
    let client = client();
    let mut model = model_in(&home, &client);
    let action = entry(&model, EntryKind::Action);
    model.update(Message::Open(action), &client);
    assert_eq!(
        model.update(Message::Run, &client),
        Command::RunAction {
            plugin: PLUGIN.to_owned(),
            action: ACTION.to_owned(),
            input: Tree::Record(Vec::new()),
        }
    );
    assert_eq!(
        model.pending,
        Some(Pending::Action {
            plugin: PLUGIN.to_owned(),
            action: ACTION.to_owned()
        })
    );
    assert_eq!(model.update(Message::Run, &client), Command::None);
    model.update(Message::Finished(Ok(text("hello"))), &client);
    assert_eq!(model.pending, None);
    let Screen::Action { result, .. } = &model.screen else {
        panic!("not an action screen: {:?}", model.screen);
    };
    assert_eq!(result, &Some(ActionResult::Answered(text("hello"))));
    assert_eq!(model.update(Message::Back, &client), Command::None);
    assert_eq!(model.screen, Screen::Navigation);
}

#[test]
fn the_plugins_screen_shows_c_s_rows_and_installs_only_a_row_c_marks_installable() {
    let home = FixtureHome::lay_out("model-plugins");
    let client = client();
    let mut model = model_in(&home, &client);
    model.update(Message::Open(NavigationEntry::plugins_screen()), &client);
    assert_eq!(model.failure, None);
    let Screen::Plugins { rows, .. } = &model.screen else {
        panic!("not the plugins screen: {:?}", model.screen);
    };
    let shown: Vec<(&str, ListState, bool)> = rows
        .iter()
        .map(|row| (row.id.as_str(), row.state, row.install))
        .collect();
    assert_eq!(
        shown,
        vec![
            (PLUGIN, ListState::Installed, false),
            (AVAILABLE_PLUGIN, ListState::Available, true),
        ]
    );
    assert_eq!(
        model.update(
            Message::Install {
                plugin: PLUGIN.to_owned()
            },
            &client
        ),
        Command::None
    );
    let Command::Install(request) = model.update(
        Message::Install {
            plugin: AVAILABLE_PLUGIN.to_owned(),
        },
        &client,
    ) else {
        panic!("an installable row asks for no install");
    };
    assert_eq!(request.requested, vec![AVAILABLE_PLUGIN.to_owned()]);
    let installed = client.install(&request).expect("install answers");
    assert!(
        installed
            .unavailable
            .iter()
            .any(|item| item.id == AVAILABLE_PLUGIN),
        "{installed:?}"
    );
    model.update(Message::Installed(Ok(installed)), &client);
    assert_eq!(model.pending, None);
    assert!(
        model
            .failure
            .as_deref()
            .is_some_and(|failure| failure.starts_with(&format!(
                "{AVAILABLE_PLUGIN} was not installed: no catalog source lists"
            ))),
        "{:?}",
        model.failure
    );
    assert!(matches!(model.screen, Screen::Plugins { .. }));
}

#[test]
fn an_action_that_failed_shows_why_on_its_screen() {
    let home = FixtureHome::lay_out("model-action-failed");
    let client = client();
    let mut model = model_in(&home, &client);
    model.update(Message::Open(entry(&model, EntryKind::Action)), &client);
    model.update(Message::Run, &client);
    model.update(
        Message::Finished(Err("the action threw".to_owned())),
        &client,
    );
    let Screen::Action { result, .. } = &model.screen else {
        panic!("not an action screen: {:?}", model.screen);
    };
    assert_eq!(
        result,
        &Some(ActionResult::Failed("the action threw".to_owned()))
    );
}

#[test]
fn the_whole_flow_writes_nothing_outside_the_scratch_home() {
    let before = real_places_snapshot();
    let home = FixtureHome::lay_out("model-places");
    let client = client();
    let mut model = model_in(&home, &client);
    open_settings(&mut model, &client);
    model.update(
        Message::Edit {
            field: "greeting".to_owned(),
            value: text("hi"),
        },
        &client,
    );
    model.update(Message::Save, &client);
    assert_eq!(model.failure, None);
    model.update(Message::Open(NavigationEntry::plugins_screen()), &client);
    if let Command::Install(request) = model.update(
        Message::Install {
            plugin: AVAILABLE_PLUGIN.to_owned(),
        },
        &client,
    ) {
        let installed = client.install(&request);
        model.update(Message::Installed(installed), &client);
    }
    drop(client);
    assert_eq!(real_places_snapshot(), before);
}
