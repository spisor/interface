//! Each screen drawn as the window draws it, read through iced's headless test harness: its title, every label it
//! shows, the messages its buttons send, and what the window does with what is typed into it; and, without the
//! harness, that every component C lists and every screen builds an element.

#[path = "../../tests/fixture_home.rs"]
mod fixture_home;

use fixture_home::{
    ACTION, FAILING_ACTION, FAILURE, FixtureHome, HANG_ACTION, PATIENCE, PLUGIN, client, support,
};
use iced_test::{Simulator, simulator};
use spisor_interface::components::Component;
use spisor_interface::model::{
    ActionResult, Chosen, Command, FieldValue, Message as ModelMessage, Model, Page, Redacted,
    Screen,
};
use spisor_interface::presentation::{SECRET_MASK, field_value};
use spisor_interface::runtime_client::{
    EntryKind, Environment, LoaderFacts, NavigationEntry, Problem, RuntimeClient,
};
use spisor_interface::theme::{Scheme, Theme};
use spisor_interface::window::{Message, Typing, Window, component, run_until_closed, view};
use spisor_interface::work::Worker;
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
            "fixture-plugin settings",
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
    assert_eq!(labels, ["Greeting", "Loud", "Routes", "Token"]);
    let mut shown = vec!["fixture-plugin settings", "hello"];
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
        Command::RunAction(_)
    ));
    assert_shows(&model, &Typing::default(), &["Running..."]);
    model.update(
        ModelMessage::Finished(ActionResult::Answered(Tree::Text("hello".to_owned()))),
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

const TOKEN: &str = "token";

fn window_on_the_settings(home: &FixtureHome) -> Window {
    let client = client();
    let mut model = model_in(home, &client);
    open(&mut model, &client, EntryKind::Settings, None);
    let worker = Worker {
        runtime_library: support::runtime_library(),
        weivel: fixture_home::weivel(),
        loader: None,
        environment: Environment::default(),
    };
    Window::new(model, client, worker)
}

fn token(window: &Window) -> &FieldValue {
    let Screen::Settings { fields, .. } = &window.model().screen else {
        panic!("the settings are not open: {:?}", window.model().screen);
    };
    &fields
        .iter()
        .find(|field| field.declaration.key == TOKEN)
        .expect("the fixture declares a token")
        .value
}

fn token_placeholder(window: &Window) -> String {
    let Screen::Settings { fields, .. } = &window.model().screen else {
        panic!("the settings are not open: {:?}", window.model().screen);
    };
    let field = fields
        .iter()
        .find(|field| field.declaration.key == TOKEN)
        .expect("the fixture declares a token");
    field_value(field).text
}

/// `text` typed into the token's input one key a frame, as a person types: each frame's window drawn anew from the
/// update before it, so its input holds nothing typed in an earlier frame.
fn type_into_the_token(window: &mut Window, text: &str) {
    for (index, character) in text.chars().enumerate() {
        let shown = if index == 0 {
            token_placeholder(window)
        } else {
            SECRET_MASK.to_owned()
        };
        drive(window, |ui| {
            ui.click(shown.as_str())
                .expect("the token's input is shown");
            ui.typewrite(&character.to_string());
        });
    }
}

/// `act` done to the window as drawn now, then every message it sent handed to the window's update.
fn drive(window: &mut Window, act: impl FnOnce(&mut Simulator<'_, Message>)) {
    let messages: Vec<Message> = {
        let mut ui = simulator(window.view());
        act(&mut ui);
        ui.into_messages().collect()
    };
    for message in messages {
        drop(window.update(message));
    }
}

#[test]
fn a_secret_typed_into_the_window_is_kept_whole_and_shown_only_as_the_mask() {
    let home = FixtureHome::lay_out("window-secret-typed");
    let mut window = window_on_the_settings(&home);
    type_into_the_token(&mut window, SECRET_TEXT);
    {
        let mut ui = simulator(window.view());
        assert!(ui.find(SECRET_MASK).is_ok(), "the mask is not shown");
        assert!(ui.find(SECRET_TEXT).is_err(), "the secret is shown");
    }
    drop(window.update(Message::Submit {
        field: TOKEN.to_owned(),
    }));
    assert_eq!(
        token(&window),
        &FieldValue::SecretEdited(Redacted(Tree::Text(SECRET_TEXT.to_owned())))
    );
}

#[test]
fn a_secret_cleared_then_saved_is_left_as_it_was() {
    let home = FixtureHome::lay_out("window-secret-cleared");
    let mut window = window_on_the_settings(&home);
    let before = token(&window).clone();
    type_into_the_token(&mut window, SECRET_TEXT);
    drive(&mut window, |ui| {
        ui.click("Clear").expect("a typed secret can be cleared");
    });
    drop(window.update(Message::Save));
    assert_eq!(window.model().failure, None);
    assert_eq!(token(&window), &before);
}

#[test]
fn a_blank_text_typed_for_a_secret_then_saved_leaves_it_as_it_was() {
    let home = FixtureHome::lay_out("window-secret-blank");
    let mut window = window_on_the_settings(&home);
    let before = token(&window).clone();
    type_into_the_token(&mut window, "  ");
    drop(window.update(Message::Save));
    assert_eq!(window.model().failure, None);
    assert_eq!(token(&window), &before);
}

#[test]
fn an_action_c_ran_shows_its_result_and_a_failing_one_its_failure() {
    let home = FixtureHome::lay_out_with_actions("window-ran");
    let client = client();
    assert_shows(
        &home.ran(&client, ACTION),
        &Typing::default(),
        &["Result", "hello"],
    );
    assert_shows(
        &home.ran(&client, FAILING_ACTION),
        &Typing::default(),
        &["Failed", FAILURE],
    );
}

#[test]
fn a_running_action_offers_cancel_and_shows_its_cancel() {
    let home = FixtureHome::lay_out("window-action-cancel");
    let client = client();
    let mut model = model_in(&home, &client);
    open(&mut model, &client, EntryKind::Action, Some(ACTION));
    assert_never_shows(&model, &Typing::default(), "Cancel");
    model.update(ModelMessage::Run, &client);
    assert_never_shows(&model, &Typing::default(), "Run");
    let theme = Theme::new(Scheme::Light, None);
    let typing = Typing::default();
    let mut ui = simulator(view(&model, &typing, &theme));
    ui.click("Cancel").expect("the cancel is shown");
    let messages: Vec<Message> = ui.into_messages().collect();
    assert_eq!(messages, vec![Message::Model(ModelMessage::Cancel)]);
    model.update(
        ModelMessage::Finished(ActionResult::Cancelled(
            "the action was cancelled".to_owned(),
        )),
        &client,
    );
    assert_shows(
        &model,
        &Typing::default(),
        &["Cancelled", "the action was cancelled", "Run"],
    );
}

#[test]
fn what_was_typed_and_left_unsaved_is_forgotten_with_its_screen() {
    let home = FixtureHome::lay_out("window-left-typing");
    let mut window = window_on_the_settings(&home);
    let _ = window.update(Message::Typed {
        field: TOKEN.to_owned(),
        text: Redacted(Tree::Text(SECRET_TEXT.to_owned())),
    });
    let _ = window.update(Message::Model(ModelMessage::Back));
    let settings = window
        .model()
        .navigation
        .iter()
        .find(|entry| entry.kind == EntryKind::Settings)
        .cloned()
        .expect("the settings are listed");
    let _ = window.update(Message::Model(ModelMessage::Open(settings)));
    let _ = window.update(Message::Save);
    assert_eq!(token(&window), &FieldValue::SecretUnread);
}

/// A window over the session of the loader whose action hangs, its run already asked for and started on a worker
/// under the window's own actions, as the window's task starts it.
fn window_running_a_hung_action(
    home: &FixtureHome,
) -> (
    Window,
    std::sync::mpsc::Receiver<ModelMessage>,
    fixture_home::HungProcesses,
) {
    let (model, request) = home.running(&client(), HANG_ACTION);
    let window = Window::new(model, client(), home.worker());
    let run = home.run_on_a_worker(&request, window.actions());
    let hung = home.hung_processes();
    (window, run, hung)
}

#[test]
fn the_window_requests_a_running_action_s_cancel_when_the_user_cancels_it() {
    let home = FixtureHome::lay_out_with_actions("window-cancel-run");
    let (mut window, run, hung) = window_running_a_hung_action(&home);
    let _ = window.update(Message::Model(ModelMessage::Cancel));
    let finished = run
        .recv_timeout(PATIENCE)
        .expect("the run answered once the window took the cancel");
    assert!(
        matches!(
            &finished,
            ModelMessage::Finished(ActionResult::Cancelled(_))
        ),
        "{finished:?}"
    );
    assert!(hung.all_stopped(), "still running: {:?}", hung.0);
}

#[test]
fn the_window_returns_only_once_a_running_action_was_stopped() {
    let home = FixtureHome::lay_out_with_actions("window-close-run");
    let (window, _run, hung) = window_running_a_hung_action(&home);
    let (closed, returned) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = closed.send(run_until_closed(window, |window| {
            drop(window);
            Ok(())
        }));
    });
    returned
        .recv_timeout(PATIENCE)
        .expect("the window returned")
        .expect("the window ran");
    assert!(hung.all_stopped(), "still running: {:?}", hung.0);
}

/// The home of a loader whose one provider lists an account and signs in with a code.
fn loader_home(home: &FixtureHome, client: &RuntimeClient) -> Model {
    let mut session = home.session(client);
    session.loader = Some(LoaderFacts {
        application: "Example Code".to_owned(),
        provider_capability: Some("fixture:models".to_owned()),
        model_map: None,
        slots: Vec::new(),
        own_login: None,
        is_shortened: true,
    });
    let mut manifest = fixture_home::manifest();
    manifest["displayName"] = serde_json::json!("Example accounts");
    manifest["capabilities"] = serde_json::json!({"provides": ["fixture:models"]});
    manifest["actions"] = serde_json::json!({
        "list": {"label": "List", "answers": "items", "call": {"service": "a", "method": "list"}},
        "remove": {"label": "Remove", "item": "id", "confirm": "Remove this account?", "call": {"service": "a", "method": "remove"},
            "inputs": {"id": {"type": "text"}}},
        "rename": {"label": "Rename", "call": {"service": "a", "method": "rename"}, "inputs": {"name": {"type": "text", "label": "New name", "help": "any"}}}
    });
    session.plugins[0].description = fixture_home::tree(&manifest);
    Model::open(client, session).expect("the model opens")
}

#[test]
fn a_loaders_home_is_drawn_with_its_accounts_its_question_and_its_form_and_offers_no_start() {
    let home = FixtureHome::lay_out("window-loader-home");
    let client = client();
    let mut model = loader_home(&home, &client);
    let typing = Typing::default();
    assert_shows(&model, &typing, &["Example Code", "Providers", "Accounts"]);
    assert_never_shows(&model, &typing, "Start Example Code");
    let Command::List(requests) = model.list_all() else {
        panic!("the provider is not asked");
    };
    let answer = serde_json::json!({"items": [{"id": "one", "label": "one@example.com", "state": "ready", "said": "signed in"}]});
    let listed = ModelMessage::Listed {
        plugin: requests[0].run.plugin.clone(),
        round: requests[0].round,
        result: ActionResult::Answered(fixture_home::tree(&answer)),
    };
    model.update(listed, &client);
    model.update(ModelMessage::Show(Page::Accounts), &client);
    assert_shows(
        &model,
        &typing,
        &[
            "Example accounts",
            "one@example.com",
            "signed in",
            "Check again",
        ],
    );
    let act = |action: &str, item: Option<Chosen>| ModelMessage::Act {
        plugin: PLUGIN.to_owned(),
        action: action.to_owned(),
        item,
    };
    let one = Chosen {
        id: "one".to_owned(),
        label: "one@example.com".to_owned(),
    };
    model.update(act("remove", Some(one)), &client);
    assert_shows(&model, &typing, &["Remove this account?", "No, leave it"]);
    model.update(ModelMessage::Back, &client);
    model.update(act("rename", None), &client);
    assert_shows(&model, &typing, &["New name", "any", "Send"]);
}
