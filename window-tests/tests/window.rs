//! Each screen drawn as the window draws it, read through iced's headless test harness: its title, every label it
//! shows, and the messages its buttons send; and, without the harness, that every component C lists and every screen
//! builds an element.

#[path = "../../tests/fixture_home.rs"]
mod fixture_home;

use fixture_home::{ACTION, FixtureHome, PLUGIN, client};
use iced_test::simulator;
use spisor_interface::components::Component;
use spisor_interface::model::{Command, Message as ModelMessage, Model, Redacted, Screen};
use spisor_interface::runtime_client::{EntryKind, NavigationEntry, Problem, RuntimeClient};
use spisor_interface::theme::{Scheme, Theme};
use spisor_interface::window::{Message, Typing, component, view};
use weivel_rust::host::Tree;

const SECRET_TEXT: &str = "s3cr3t-fixture-token";

fn model_in(home: &FixtureHome, client: &RuntimeClient) -> Model {
    let mut session = home.session(client);
    session.problems.push(Problem {
        id: "fixture-broken".to_owned(),
        version: Some("2.0.0".to_owned()),
        detail: "its manifest could not be read".to_owned(),
        fix: Some("install the plugin again".to_owned()),
    });
    Model::open(client, session).expect("the model opens")
}

fn open(model: &mut Model, client: &RuntimeClient, kind: EntryKind, id: Option<&str>) {
    let entry = model
        .navigation
        .iter()
        .find(|entry| {
            entry.kind == kind
                && entry.plugin.as_deref() == Some(PLUGIN)
                && id.is_none_or(|id| entry.id == id)
        })
        .cloned()
        .unwrap_or_else(|| panic!("no {kind:?} entry: {:?}", model.navigation));
    model.update(ModelMessage::Open(entry), client);
    assert_eq!(model.failure, None);
}

fn assert_shows(model: &Model, typing: &Typing, texts: &[&str]) {
    for scheme in Scheme::ALL {
        let theme = Theme::new(scheme, None);
        let mut ui = simulator(view(model, typing, &theme));
        for text in texts {
            assert!(
                ui.find(*text).is_ok(),
                "{text:?} is not shown in the {scheme:?} scheme"
            );
        }
    }
}

fn assert_never_shows(model: &Model, typing: &Typing, text: &str) {
    let theme = Theme::new(Scheme::Dark, None);
    let mut ui = simulator(view(model, typing, &theme));
    assert!(ui.find(text).is_err(), "{text:?} is shown");
}

#[test]
fn the_navigation_screen_shows_the_host_every_entry_and_what_cannot_be_drawn() {
    let home = FixtureHome::lay_out("window-navigation");
    let client = client();
    let model = model_in(&home, &client);
    assert_shows(
        &model,
        &Typing::default(),
        &[
            "spisor-host",
            "Settings",
            "Greet",
            "Wave",
            "Plugins",
            "Cannot be drawn",
            "fixture-broken",
            "its manifest could not be read",
            "install the plugin again",
        ],
    );
}

#[test]
fn an_entry_clicked_in_the_window_opens_it_through_the_model() {
    let home = FixtureHome::lay_out("window-click");
    let client = client();
    let model = model_in(&home, &client);
    let theme = Theme::new(Scheme::Light, None);
    let typing = Typing::default();
    let mut ui = simulator(view(&model, &typing, &theme));
    ui.click("Greet").expect("the entry is shown");
    let messages: Vec<Message> = ui.into_messages().collect();
    let greet = model
        .navigation
        .iter()
        .find(|entry| entry.id == ACTION)
        .cloned()
        .expect("the action is listed");
    assert_eq!(messages, vec![Message::Model(ModelMessage::Open(greet))]);
}

#[test]
fn the_settings_screen_shows_its_title_and_every_label_and_never_a_secret() {
    let home = FixtureHome::lay_out("window-settings");
    let client = client();
    let mut model = model_in(&home, &client);
    open(&mut model, &client, EntryKind::Settings, None);
    let Screen::Settings { fields, .. } = &model.screen else {
        panic!("the settings did not open: {:?}", model.screen);
    };
    let labels: Vec<String> = fields
        .iter()
        .map(|field| {
            field
                .declaration
                .label
                .clone()
                .expect("every field is labelled")
        })
        .collect();
    assert_eq!(labels, ["Greeting", "Loud", "Token"]);
    let mut shown = vec!["Settings", "hello"];
    shown.extend(labels.iter().map(String::as_str));
    assert_shows(&model, &Typing::default(), &shown);
    model.update(
        ModelMessage::Edit {
            field: "token".to_owned(),
            value: Redacted(Tree::Text(SECRET_TEXT.to_owned())),
        },
        &client,
    );
    assert_never_shows(&model, &Typing::default(), SECRET_TEXT);
    let mut typing = Typing::default();
    typing.draft("token", SECRET_TEXT);
    assert_never_shows(&model, &typing, SECRET_TEXT);
    assert_shows(&model, &typing, &["Token"]);
}

#[test]
fn a_typed_number_that_is_not_one_says_why_in_the_window() {
    let home = FixtureHome::lay_out("window-not-a-number");
    let client = client();
    let mut model = model_in(&home, &client);
    open(&mut model, &client, EntryKind::Settings, None);
    if let Screen::Settings { fields, .. } = &mut model.screen {
        fields[0].declaration.kind = spisor_interface::runtime_client::FieldKind::Number;
    }
    let mut typing = Typing::default();
    typing.draft("greeting", "forty");
    assert_eq!(typing.submit(&model, "greeting"), None);
    assert_shows(&model, &typing, &["forty is not a number"]);
    typing.draft("greeting", "42");
    assert_eq!(
        typing.submit(&model, "greeting"),
        Some(ModelMessage::Edit {
            field: "greeting".to_owned(),
            value: Redacted(Tree::Number(42.0)),
        })
    );
}

#[test]
fn a_save_submits_every_typed_field_first_and_none_while_one_stands_for_no_value() {
    let home = FixtureHome::lay_out("window-save-typed");
    let client = client();
    let mut model = model_in(&home, &client);
    open(&mut model, &client, EntryKind::Settings, None);
    let mut typing = Typing::default();
    typing.draft("greeting", "hi");
    typing.draft("token", SECRET_TEXT);
    assert_eq!(
        typing.submit_all(&model),
        Some(vec![
            ModelMessage::Edit {
                field: "greeting".to_owned(),
                value: Redacted(Tree::Text("hi".to_owned())),
            },
            ModelMessage::Edit {
                field: "token".to_owned(),
                value: Redacted(Tree::Text(SECRET_TEXT.to_owned())),
            },
        ])
    );
    assert_eq!(typing, Typing::default());
    if let Screen::Settings { fields, .. } = &mut model.screen {
        fields[0].declaration.kind = spisor_interface::runtime_client::FieldKind::Number;
    }
    typing.draft("greeting", "forty");
    assert_eq!(typing.submit_all(&model), None);
    assert!(
        typing
            .of("greeting")
            .is_some_and(|editing| editing.problem.is_some())
    );
}

#[test]
fn the_action_screen_shows_its_title_its_labels_and_the_result() {
    let home = FixtureHome::lay_out("window-action");
    let client = client();
    let mut model = model_in(&home, &client);
    open(&mut model, &client, EntryKind::Action, Some(ACTION));
    assert_shows(
        &model,
        &Typing::default(),
        &["Greet", "Plugin", PLUGIN, "Action", ACTION, "Not run yet."],
    );
    assert!(matches!(
        model.update(ModelMessage::Run, &client),
        Command::RunAction { .. }
    ));
    assert_shows(&model, &Typing::default(), &["Running..."]);
    model.update(
        ModelMessage::Finished(Ok(Tree::Text("hello".to_owned()))),
        &client,
    );
    assert_shows(&model, &Typing::default(), &["Result", "hello"]);
}

#[test]
fn the_plugins_screen_shows_its_title_its_columns_and_every_row() {
    let home = FixtureHome::lay_out("window-plugins");
    let client = client();
    let mut model = model_in(&home, &client);
    model.update(
        ModelMessage::Open(NavigationEntry::plugins_screen()),
        &client,
    );
    assert!(matches!(model.screen, Screen::Plugins { .. }));
    assert_shows(
        &model,
        &Typing::default(),
        &[
            "Plugins",
            "Plugin",
            "State",
            PLUGIN,
            "installed",
            "fixture-available",
            "available",
            "Install",
        ],
    );
}

#[test]
fn a_failure_the_model_holds_is_shown() {
    let home = FixtureHome::lay_out("window-failure");
    let client = client();
    let mut model = model_in(&home, &client);
    model.failure = Some("the install could not start".to_owned());
    assert_shows(&model, &Typing::default(), &["the install could not start"]);
}

#[test]
fn every_component_and_every_screen_builds_an_element() {
    for scheme in Scheme::ALL {
        let theme = Theme::new(scheme, None);
        for each in Component::ALL {
            let _element = component(each, "content", &theme);
        }
    }
    let home = FixtureHome::lay_out("window-every-screen");
    let client = client();
    let mut model = model_in(&home, &client);
    let theme = Theme::new(Scheme::Dark, None);
    let typing = Typing::default();
    drop(view(&model, &typing, &theme));
    open(&mut model, &client, EntryKind::Settings, None);
    drop(view(&model, &typing, &theme));
    model.update(ModelMessage::Back, &client);
    open(&mut model, &client, EntryKind::Action, Some(ACTION));
    drop(view(&model, &typing, &theme));
    model.update(
        ModelMessage::Open(NavigationEntry::plugins_screen()),
        &client,
    );
    drop(view(&model, &typing, &theme));
}
