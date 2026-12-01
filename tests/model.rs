mod fixture_home;

use std::path::PathBuf;

use fixture_home::{
    ACTION, AVAILABLE_ACTION, AVAILABLE_PLUGIN, FixtureHome, OTHER_ACTION, PLUGIN, client,
    real_places_snapshot,
};
use spisor_interface::model::{
    ActionResult, Command, FieldValue, Message, Model, Pending, Redacted, Screen,
};
use spisor_interface::runtime_client::{
    EntryKind, FieldKind, ListState, NavigationEntry, RuntimeClient,
};
use weivel_rust::host::Tree;

const SECRET_TEXT: &str = "s3cr3t-fixture-token";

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

fn action_entry(model: &Model, plugin: &str, action: &str) -> NavigationEntry {
    model
        .navigation
        .iter()
        .find(|entry| {
            entry.kind == EntryKind::Action
                && entry.plugin.as_deref() == Some(plugin)
                && entry.id == action
        })
        .unwrap_or_else(|| {
            panic!(
                "navigation lists no action {action}: {:?}",
                model.navigation
            )
        })
        .clone()
}

fn open_settings(model: &mut Model, client: &RuntimeClient) {
    let settings = entry(model, EntryKind::Settings);
    assert_eq!(model.update(Message::Open(settings), client), Command::None);
    assert_eq!(model.failure, None);
}

fn edit(model: &mut Model, client: &RuntimeClient, field: &str, value: Tree) {
    model.update(
        Message::Edit {
            field: field.to_owned(),
            value: Redacted(value),
        },
        client,
    );
}

fn field_value(model: &Model, key: &str) -> FieldValue {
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

fn portable_settings_file(home: &FixtureHome, client: &RuntimeClient) -> PathBuf {
    let portable = home.session(client).install.portable;
    PathBuf::from(portable)
        .join("plugins")
        .join(PLUGIN)
        .join("config.json")
}

fn action_result(model: &Model) -> Option<ActionResult> {
    let Screen::Action { result, .. } = &model.screen else {
        panic!("not an action screen: {:?}", model.screen);
    };
    result.clone()
}

#[test]
fn navigation_lists_the_plugin_s_settings_and_its_actions() {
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
    assert!(
        listed.contains(&(Some(PLUGIN), EntryKind::Action, OTHER_ACTION, Some("Wave"))),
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
            ("routes", FieldKind::Structured, Some("Routes"), None),
            ("token", FieldKind::Secret, Some("Token"), None),
        ]
    );
    assert_eq!(
        field_value(&model, "greeting"),
        FieldValue::Plain(Some(text("hello")))
    );
    assert_eq!(field_value(&model, "loud"), FieldValue::Plain(None));
    assert_eq!(field_value(&model, "token"), FieldValue::SecretUnread);
}

#[test]
fn edit_then_save_writes_a_setting_that_config_get_reads_back() {
    let home = FixtureHome::lay_out("model-save");
    let client = client();
    let mut model = model_in(&home, &client);
    let config = home.session(&client).plugins[0].config.clone();
    open_settings(&mut model, &client);
    edit(&mut model, &client, "greeting", text("hi"));
    edit(&mut model, &client, "loud", Tree::Boolean(true));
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
    assert_eq!(
        field_value(&model, "greeting"),
        FieldValue::Plain(Some(text("hi")))
    );
}

#[test]
fn save_writes_only_the_fields_the_user_edited() {
    let home = FixtureHome::lay_out("model-save-edited");
    let client = client();
    let mut model = model_in(&home, &client);
    open_settings(&mut model, &client);
    edit(&mut model, &client, "greeting", text("hi"));
    model.update(Message::Save, &client);
    assert_eq!(model.failure, None);
    assert_eq!(field_value(&model, "loud"), FieldValue::Plain(None));
    let file = portable_settings_file(&home, &client);
    let written: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&file)
            .unwrap_or_else(|error| panic!("{} is not written: {error}", file.display())),
    )
    .expect("the settings file is JSON");
    assert_eq!(written["greeting"], serde_json::json!("hi"), "{written}");
    assert!(written.get("loud").is_none(), "{written}");
    assert!(written.get("token").is_none(), "{written}");
}

#[test]
fn a_secret_is_never_read_into_the_model_and_its_edit_never_shows_in_debug_output() {
    let home = FixtureHome::lay_out("model-secret");
    let client = client();
    let mut model = model_in(&home, &client);
    let config = home.session(&client).plugins[0].config.clone();
    open_settings(&mut model, &client);
    edit(&mut model, &client, "token", text(SECRET_TEXT));
    assert!(
        !format!("{model:?}").contains(SECRET_TEXT),
        "the edit shows in {model:?}"
    );
    model.update(Message::Save, &client);
    assert_eq!(model.failure, None);
    assert_eq!(field_value(&model, "token"), FieldValue::SecretSaved);
    assert!(!format!("{model:?}").contains(SECRET_TEXT));
    assert!(!format!("{:?}", model.screen).contains(SECRET_TEXT));
    assert_eq!(
        client.config_get(&config, "token"),
        Ok(Some(text(SECRET_TEXT)))
    );
    open_settings(&mut model, &client);
    assert_eq!(field_value(&model, "token"), FieldValue::SecretUnread);
    assert!(!format!("{model:?}").contains(SECRET_TEXT));
}

#[test]
fn an_edit_message_never_shows_its_value_in_debug_output() {
    for field in ["token", "greeting"] {
        let message = Message::Edit {
            field: field.to_owned(),
            value: Redacted(text(SECRET_TEXT)),
        };
        assert!(
            !format!("{message:?}").contains(SECRET_TEXT),
            "{field}: {message:?}"
        );
    }
}

#[test]
fn a_structured_value_off_its_declared_shape_is_refused_in_c_s_words_naming_the_place_inside_it() {
    let home = FixtureHome::lay_out("model-structured");
    let client = client();
    let mut model = model_in(&home, &client);
    let config = home.session(&client).plugins[0].config.clone();
    open_settings(&mut model, &client);
    let off_shape = model
        .read_json(r#"{"opus": [{"provider": "alpha"}]}"#)
        .expect("the text is JSON");
    edit(&mut model, &client, "routes", off_shape);
    model.update(Message::Save, &client);
    let failure = model.failure.clone().expect("the refusal is shown");
    assert!(failure.contains("opus[0]"), "{failure}");
    assert_eq!(client.config_get(&config, "routes"), Ok(None));
    let routes = model
        .read_json(r#"{"opus": [{"provider": "alpha", "model": "claude-opus"}]}"#)
        .expect("the text is JSON");
    edit(&mut model, &client, "routes", routes.clone());
    model.update(Message::Save, &client);
    assert_eq!(model.failure, None);
    assert_eq!(client.config_get(&config, "routes"), Ok(Some(routes)));
}

#[test]
fn a_save_that_c_refuses_part_way_keeps_what_it_saved_before_the_refusal() {
    let home = FixtureHome::lay_out("model-save-partial");
    let client = client();
    let mut model = model_in(&home, &client);
    open_settings(&mut model, &client);
    edit(&mut model, &client, "greeting", text("hi"));
    edit(&mut model, &client, "token", Tree::Number(1.0));
    model.update(Message::Save, &client);
    assert!(model.failure.is_some(), "the secret's refusal is not shown");
    let Screen::Settings { fields, .. } = &model.screen else {
        panic!("not a settings screen: {:?}", model.screen);
    };
    let field = |key: &str| {
        fields
            .iter()
            .find(|field| field.declaration.key == key)
            .unwrap_or_else(|| panic!("no field {key}"))
    };
    assert!(!field("greeting").edited);
    assert_eq!(field("greeting").value, FieldValue::Plain(Some(text("hi"))));
    assert!(field("token").edited);
}

#[test]
fn run_hands_the_renderer_the_declared_action_and_finished_shows_its_result() {
    let home = FixtureHome::lay_out("model-action");
    let client = client();
    let mut model = model_in(&home, &client);
    model.update(Message::Open(action_entry(&model, PLUGIN, ACTION)), &client);
    let Command::RunAction(request) = model.update(Message::Run, &client) else {
        panic!("the run asks for no child start: {:?}", model.failure);
    };
    assert_eq!(
        (request.plugin.as_str(), request.action.as_str()),
        (PLUGIN, ACTION)
    );
    assert_eq!(
        model.pending,
        Some(Pending::Action {
            plugin: PLUGIN.to_owned(),
            action: ACTION.to_owned()
        })
    );
    assert_eq!(model.update(Message::Run, &client), Command::None);
    assert!(
        model
            .failure
            .as_deref()
            .is_some_and(|failure| failure.ends_with("is still running")),
        "{:?}",
        model.failure
    );
    model.update(
        Message::Finished(ActionResult::Answered(text("hello"))),
        &client,
    );
    assert_eq!(model.pending, None);
    assert_eq!(
        action_result(&model),
        Some(ActionResult::Answered(text("hello")))
    );
    assert_eq!(model.update(Message::Back, &client), Command::None);
    assert_eq!(model.screen, Screen::Navigation);
}

#[test]
fn a_result_shows_only_on_the_action_that_ran() {
    let home = FixtureHome::lay_out("model-action-moved");
    let client = client();
    let mut model = model_in(&home, &client);
    model.update(Message::Open(action_entry(&model, PLUGIN, ACTION)), &client);
    model.update(Message::Run, &client);
    model.update(Message::Back, &client);
    model.update(
        Message::Open(action_entry(&model, PLUGIN, OTHER_ACTION)),
        &client,
    );
    model.update(
        Message::Finished(ActionResult::Answered(text("hello"))),
        &client,
    );
    assert_eq!(model.pending, None);
    assert_eq!(action_result(&model), None);
}

#[test]
fn the_plugins_screen_installs_only_a_row_c_marks_installable_and_refreshes_from_the_new_session() {
    let home = FixtureHome::lay_out("model-plugins");
    let client = client();
    let mut model = model_in(&home, &client);
    model.update(Message::Open(NavigationEntry::plugins_screen()), &client);
    assert_eq!(model.failure, None);
    let rows_shown = |model: &Model| -> Vec<(String, ListState, bool)> {
        let Screen::Plugins { rows, .. } = &model.screen else {
            panic!("not the plugins screen: {:?}", model.screen);
        };
        rows.iter()
            .map(|row| (row.id.clone(), row.state, row.install))
            .collect()
    };
    assert_eq!(
        rows_shown(&model),
        vec![
            (PLUGIN.to_owned(), ListState::Installed, false),
            (AVAILABLE_PLUGIN.to_owned(), ListState::Available, true),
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
    assert_eq!(
        model.failure,
        Some(format!("{PLUGIN} is not a row that can be installed"))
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
    let installed = client.install(&request);
    assert!(
        installed.as_ref().is_err_and(|refused| refused
            .starts_with("ecosystem answered Returned(3): no catalog source yields a catalog")),
        "{installed:?}"
    );
    model.update(
        Message::Installed {
            result: installed,
            session: home.session_after_install(&client),
        },
        &client,
    );
    assert_eq!(model.pending, None);
    assert!(
        model
            .failure
            .as_deref()
            .is_some_and(|failure| failure.contains("no catalog source yields a catalog")),
        "{:?}",
        model.failure
    );
    assert_eq!(
        rows_shown(&model),
        vec![
            (AVAILABLE_PLUGIN.to_owned(), ListState::Installed, false),
            (PLUGIN.to_owned(), ListState::Installed, false),
        ]
    );
    action_entry(&model, AVAILABLE_PLUGIN, AVAILABLE_ACTION);
}

#[test]
fn an_action_that_failed_shows_why_on_its_screen() {
    let home = FixtureHome::lay_out("model-action-failed");
    let client = client();
    let mut model = model_in(&home, &client);
    model.update(Message::Open(entry(&model, EntryKind::Action)), &client);
    model.update(Message::Run, &client);
    model.update(
        Message::Finished(ActionResult::Failed("the action threw".to_owned())),
        &client,
    );
    assert_eq!(
        action_result(&model),
        Some(ActionResult::Failed("the action threw".to_owned()))
    );
}

/// The snapshot sees only files in the real places, so another spisor process writing there while this runs reads
/// as this test's write, and the OS credential store lies outside it: which is why the session must keep secrets in
/// the file store, its `force_file_store` held true.
#[test]
fn the_whole_flow_writes_nothing_outside_the_scratch_home() {
    let before = real_places_snapshot();
    let home = FixtureHome::lay_out("model-places");
    let client = client();
    let session = home.session(&client);
    assert!(
        session.plugins[0]
            .config
            .places
            .as_ref()
            .is_some_and(|places| places.force_file_store),
        "{session:?}"
    );
    let mut model = Model::open(&client, session).expect("the model opens");
    open_settings(&mut model, &client);
    edit(&mut model, &client, "greeting", text("hi"));
    edit(&mut model, &client, "token", text(SECRET_TEXT));
    model.update(Message::Save, &client);
    assert_eq!(model.failure, None);
    model.update(Message::Open(NavigationEntry::plugins_screen()), &client);
    let Command::Install(request) = model.update(
        Message::Install {
            plugin: AVAILABLE_PLUGIN.to_owned(),
        },
        &client,
    ) else {
        panic!("an installable row asks for no install");
    };
    let result = client.install(&request);
    model.update(
        Message::Installed {
            result,
            session: home.session_after_install(&client),
        },
        &client,
    );
    drop(client);
    assert_eq!(real_places_snapshot(), before);
}
