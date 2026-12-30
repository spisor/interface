//! A loader's home walked through by its keys: what each page says and does over runtime's own answers, each page equal
//! to its committed snapshot. `SPISOR_WRITE_SNAPSHOTS=1` writes the snapshots from the run instead.

mod fixture_home;

use std::path::PathBuf;

use fixture_home::{FixtureHome, LOADER, NATIVE_PLUGIN, PLUGIN, client, support, tree};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Color;
use serde_json::{Value, json};
use spisor_interface::clock::Clock;
use spisor_interface::model::mapping::Target;
use spisor_interface::model::{
    ActionResult, Command, Left, Message, Model, Page, Session, SessionPlugin,
};
use spisor_interface::runtime_client::{
    Installed, LoaderFacts, ModelMapPlace, Problem, RunActionRequest, RuntimeClient, SettingsLayer,
};
use spisor_interface::terminal::keys::{self, Outcome};
use spisor_interface::terminal::{Cursor, draw};
use spisor_interface::theme::themed;
use terminal_pages::theme::{ColourDepth, Scheme};
use weivel_rust::host::Tree;

const CAPABILITY: &str = "fixture:models";
const PROVIDER: &str = "fixture-provider";
const SIGN_IN: &str = "fixture-sign-in";
const SECRET_TEXT: &str = "s3cr3t-fixture-key";
/// 2026-12-23 12:00:00 UTC.
const NOON: f64 = 1_798_027_200_000.0;
const HOUR: f64 = 3_600_000.0;

fn provider_manifest() -> Value {
    let call = |method: &str| json!({"service": "fixture.endpoints", "method": method});
    json!({
        "id": PROVIDER,
        "version": "1.0.0",
        "displayName": "Custom endpoints",
        "capabilities": {"provides": [CAPABILITY]},
        "actions": {
            "add": {
                "label": "Add an endpoint",
                "note": "Its address gets the key and every prompt sent to it.",
                "call": call("add"),
                "inputs": {
                    "a-name": {"type": "text", "label": "Short name", "help": "such as work"},
                    "b-address": {"type": "text", "label": "Address", "help": "such as https://api.example.com/v1"},
                    "c-format": {"type": "choice", "label": "Format", "choices": ["packed", "spaced"]},
                    "d-models": {"type": "list", "label": "Models", "optional": true, "help": "with commas between them"},
                    "e-key": {"type": "secret", "label": "Key"}
                }
            },
            "list": {"label": "List", "answers": "items", "call": call("list")},
            "pause": {"label": "Pause", "item": "id", "states": ["ready", "limited"], "call": call("pause"),
                "inputs": {"id": {"type": "text"}}},
            "remove": {"label": "Remove", "item": "id", "tone": "danger", "call": call("remove"),
                "confirm": "Remove this endpoint? Its key stays saved.", "inputs": {"id": {"type": "text"}}},
            "resume": {"label": "Resume", "item": "id", "states": ["paused"], "call": call("resume"),
                "inputs": {"id": {"type": "text"}}}
        }
    })
}

fn sign_in_manifest() -> Value {
    let call = |method: &str| json!({"service": "fixture.accounts", "method": method});
    json!({
        "id": SIGN_IN,
        "version": "1.0.0",
        "displayName": "Example accounts",
        "capabilities": {"provides": [CAPABILITY]},
        "actions": {
            "list": {"label": "List", "answers": "items", "call": call("list")},
            "sign-in": {"label": "Sign in", "call": call("signIn"), "inputs": {"code": {"type": "text", "label": "Code", "optional": true}}}
        }
    })
}

fn endpoints() -> Value {
    json!({
        "provider": "custom",
        "items": [
            {"id": "work", "label": "work", "state": "ready", "said": "key saved"},
            {"id": "home", "label": "home", "state": "limited", "until": NOON + 1.5 * HOUR},
            {"id": "old", "label": "old", "state": "problem", "said": "the key was refused", "fix": "Set a new key"},
            {"id": "lab", "label": "lab", "state": "paused"}
        ],
        "models": [
            {"id": "work/large", "name": "work large", "item": "work"},
            {"id": "work/fast", "name": "work fast", "item": "work"},
            {"id": "home/small", "name": "home small", "item": "home"}
        ]
    })
}

struct Home {
    _fixture: FixtureHome,
    client: RuntimeClient,
    model: Model,
    cursor: Cursor,
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn loader_facts() -> LoaderFacts {
    LoaderFacts {
        application: "Example Code".to_owned(),
        provider_capability: Some(CAPABILITY.to_owned()),
        model_map: Some(ModelMapPlace {
            front_door: PLUGIN.to_owned(),
            setting: "routes".to_owned(),
        }),
        slots: vec!["deep".to_owned(), "quick".to_owned()],
        own_login: Some("Your example login".to_owned()),
        is_shortened: true,
    }
}

impl Home {
    fn lay_out(name: &str, providers: &[Value]) -> Home {
        let fixture = FixtureHome::lay_out(name);
        let client = client();
        let mut session = fixture.session(&client);
        for manifest in providers {
            let mut config = session.plugins[0].config.clone();
            config.plugin = manifest["id"].as_str().expect("an id").to_owned();
            config.settings = Vec::new();
            session.plugins.push(SessionPlugin {
                description: tree(manifest),
                config,
            });
        }
        session.loader = Some(loader_facts());
        Home::over(fixture, client, session)
    }

    fn over(fixture: FixtureHome, client: RuntimeClient, session: Session) -> Home {
        let mut model = Model::open(&client, session).expect("the model opens");
        model.clock = Clock::Fixed {
            now: NOON,
            offset_minutes: 60,
        };
        Home {
            _fixture: fixture,
            client,
            model,
            cursor: Cursor::default(),
        }
    }

    /// The home with both providers on, the endpoints answering theirs and the accounts none.
    fn with_providers(name: &str) -> Home {
        let mut home = Home::lay_out(name, &[provider_manifest(), sign_in_manifest()]);
        home.listed(PROVIDER, ActionResult::Answered(tree(&endpoints())));
        home.listed(SIGN_IN, ActionResult::Answered(tree(&json!({"items": []}))));
        home
    }

    /// The same home as the user finds it when they open the interface again.
    fn open_again(&mut self) {
        let session = self.model.session().clone();
        self.model = Model::open(&self.client, session).expect("the model opens");
        self.cursor = Cursor::default();
        self.listed(PROVIDER, ActionResult::Answered(tree(&endpoints())));
        self.listed(SIGN_IN, ActionResult::Answered(tree(&json!({"items": []}))));
    }

    /// Loses the chosen models as an editor or another program would, past the interface.
    fn lose_the_choice(&self) {
        let mut front_door = self.model.session().plugins[0].config.clone();
        for declaration in &mut front_door.settings {
            declaration.is_remembered = false;
        }
        self.client
            .config_set(&front_door, "routes", &Tree::Null)
            .expect("the map goes");
    }

    /// Chooses a model for Deep from the home.
    fn choose_a_model(&mut self) {
        self.choose("Models");
        self.choose("Deep");
        self.choose("+ Choose a model");
        self.choose("work large");
    }

    fn send(&mut self, message: Message) -> Command {
        let command = self.cursor.send(&mut self.model, message, &self.client);
        self.cursor.settle(&self.model);
        command
    }

    /// Asks every provider and answers for `plugin` alone.
    fn listed(&mut self, plugin: &str, result: ActionResult) {
        let Command::List(requests) = self.model.list_all() else {
            panic!("the providers are asked for no listing");
        };
        let request = requests
            .iter()
            .find(|request| request.run.plugin == plugin)
            .expect("the provider is asked");
        self.send(Message::Listed {
            plugin: plugin.to_owned(),
            round: request.round,
            result,
        });
    }

    fn press(&mut self, code: KeyCode) -> Command {
        self.cursor.settle(&self.model);
        match keys::handle(key(code), &self.model, &mut self.cursor) {
            Outcome::Send(message) => self.send(message),
            Outcome::Nothing => {
                self.cursor.settle(&self.model);
                Command::None
            }
            other => panic!("{code:?} asked for {other:?}"),
        }
    }

    fn enter(&mut self) -> Command {
        self.press(KeyCode::Enter)
    }

    fn type_text(&mut self, text: &str) {
        for character in text.chars() {
            self.press(KeyCode::Char(character));
        }
    }

    /// Moves down to the row whose line holds `label` and chooses it.
    fn choose(&mut self, label: &str) -> Command {
        self.press(KeyCode::Up);
        for _ in 0..40 {
            self.press(KeyCode::Up);
        }
        for _ in 0..40 {
            let drawn = self.drawn();
            let selected = drawn
                .lines()
                .find(|line| line.contains('\u{203a}'))
                .unwrap_or_else(|| panic!("no row is selected:\n{drawn}"));
            if selected.contains(label) {
                return self.enter();
            }
            self.press(KeyCode::Down);
        }
        panic!("no row {label}:\n{}", self.drawn());
    }

    fn buffer(&mut self, width: u16, height: u16, depth: ColourDepth) -> Buffer {
        self.cursor.settle(&self.model);
        let mut terminal =
            Terminal::new(TestBackend::new(width, height)).expect("the test terminal is made");
        let theme = themed(Scheme::Dark, None);
        terminal
            .draw(|frame| draw(frame, &self.model, &self.cursor, &theme, depth))
            .expect("the frame draws");
        terminal.backend().buffer().clone()
    }

    fn drawn(&mut self) -> String {
        text_of(&self.buffer(80, 24, ColourDepth::TrueColour))
    }

    fn assert_snapshot(&mut self, name: &str) {
        let drawn = self.drawn();
        assert_text(name, &drawn);
    }

    fn assert_narrow_snapshot(&mut self, name: &str) {
        let drawn = text_of(&self.buffer(40, 24, ColourDepth::TrueColour));
        assert_text(name, &drawn);
    }
}

fn text_of(buffer: &Buffer) -> String {
    let area = buffer.area;
    (area.top()..area.bottom())
        .map(|row| {
            let line: String = (area.left()..area.right())
                .map(|column| buffer[(column, row)].symbol())
                .collect();
            line.trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

fn assert_text(name: &str, drawn: &str) {
    let path: PathBuf = support::repository_root()
        .join("tests")
        .join("snapshots")
        .join("loader")
        .join(format!("{name}.txt"));
    if std::env::var_os("SPISOR_WRITE_SNAPSHOTS").is_some_and(|value| value == "1") {
        std::fs::create_dir_all(path.parent().unwrap()).expect("the snapshot folder is made");
        std::fs::write(&path, drawn).expect("the snapshot is written");
        return;
    }
    let committed = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} could not be read ({error})", path.display()))
        .replace("\r\n", "\n");
    assert!(
        drawn == committed,
        "{name} differs:\n--- drawn\n{drawn}--- committed\n{committed}"
    );
}

fn action_of(command: Command) -> RunActionRequest {
    match command {
        Command::RunAction(request) => request,
        other => panic!("no action runs: {other:?}"),
    }
}

fn input_text(request: &RunActionRequest, name: &str) -> Option<String> {
    let Tree::Record(members) = &request.input else {
        panic!("the input is no record");
    };
    members.iter().find_map(|(member, value)| match value {
        Tree::Text(text) if member == name => Some(text.clone()),
        _ => None,
    })
}

#[test]
fn the_home_starts_the_application_with_its_first_entry() {
    let mut home = Home::with_providers("loader-home");
    home.assert_snapshot("home");
    home.assert_narrow_snapshot("home-narrow");
    home.enter();
    assert_eq!(home.model.left, Some(Left::Start));
}

/// Until a model is chosen no provider is asked, so nothing is refused either, and the user reads how to choose.
#[test]
fn with_nothing_chosen_the_own_login_answers_and_the_home_says_how_to_choose() {
    let mut home = Home::with_providers("loader-nothing-chosen");
    let drawn = home.drawn();
    assert!(
        drawn.contains("so \"Your example login\" still answers, as long as"),
        "{drawn}"
    );
    assert!(!drawn.contains("refused"), "{drawn}");
    home.choose("Models");
    let drawn = home.drawn();
    assert_eq!(
        drawn
            .matches("not chosen: Your example login answers")
            .count(),
        2,
        "{drawn}"
    );
    home.choose("Deep");
    home.choose("+ Choose a model");
    home.choose("work large");
    home.press(KeyCode::Esc);
    let drawn = home.drawn();
    assert!(
        !drawn.contains("still answers") && drawn.contains("not chosen: work large answers"),
        "{drawn}"
    );
    home.choose("Deep");
    home.choose("work large");
    let drawn = home.drawn();
    assert!(
        drawn.contains("no model is chosen then, and Your example"),
        "{drawn}"
    );
    home.choose("Take it out");
    home.press(KeyCode::Esc);
    home.press(KeyCode::Esc);
    let drawn = home.drawn();
    assert!(drawn.contains("still answers"), "{drawn}");
}

#[test]
fn an_application_whose_own_login_no_map_can_name_refuses_what_nobody_was_chosen_for() {
    let mut home = Home::with_providers("loader-no-own-login");
    let mut session = home.model.session().clone();
    let loader = session.loader.as_mut().expect("the loader is there");
    loader.own_login = None;
    home.model = Model::open(&home.client, session).expect("the model opens");
    home.cursor = Cursor::default();
    home.listed(PROVIDER, ActionResult::Answered(tree(&endpoints())));
    home.listed(SIGN_IN, ActionResult::Answered(tree(&json!({"items": []}))));
    let drawn = home.drawn();
    assert!(
        drawn.contains("are refused now: a provider is on, and no"),
        "{drawn}"
    );
}

/// The note of a choice outlives the file the choice was in, so its loss is no choice of none.
#[test]
fn chosen_models_that_are_missing_wait_for_the_user_to_choose_again_or_their_own_login() {
    let mut home = Home::with_providers("loader-choice-missing");
    home.choose_a_model();
    home.lose_the_choice();
    home.open_again();
    let drawn = home.drawn();
    assert!(drawn.contains("Until then prompts are refused"), "{drawn}");
    assert!(!drawn.contains("still answers"), "{drawn}");
    home.assert_snapshot("home-missing");
    home.choose("Models");
    assert!(
        home.drawn().contains("its requests are refused"),
        "{}",
        home.drawn()
    );
    home.choose("Start with your example login");
    let drawn = home.drawn();
    assert!(drawn.contains("still answers"), "{drawn}");
    home.open_again();
    assert!(home.drawn().contains("still answers"), "{}", home.drawn());

    home.choose_a_model();
    home.lose_the_choice();
    home.open_again();
    home.choose_a_model();
    home.open_again();
    let drawn = home.drawn();
    assert!(!drawn.contains("missing"), "{drawn}");
    home.choose("Models");
    home.choose("Deep");
    home.choose("work large");
    home.choose("Take it out");
    home.open_again();
    let drawn = home.drawn();
    assert!(drawn.contains("still answers"), "{drawn}");
}

/// The shared models answer in place of the lost ones, which is said until the user chooses again.
#[test]
fn models_chosen_for_one_application_that_are_missing_beside_shared_ones_are_said() {
    let mut home = Home::with_providers("loader-choice-replaced");
    home.choose_a_model();
    let mut own = home.model.session().plugins[0].config.clone();
    for declaration in &mut own.settings {
        declaration.layer = SettingsLayer::Application;
    }
    let shared = home
        .client
        .config_get(&own, "routes")
        .expect("the map reads");
    let shared = shared.expect("a map is there");
    home.client
        .config_set(&own, "routes", &shared)
        .expect("an own map is stored");
    for declaration in &mut own.settings {
        declaration.is_remembered = false;
    }
    home.client
        .config_set(&own, "routes", &tree(&json!({})))
        .expect("the own map goes");
    home.open_again();
    let drawn = home.drawn();
    assert!(drawn.contains("alone are missing from"), "{drawn}");
    assert!(!drawn.contains("refused"), "{drawn}");
    home.assert_snapshot("home-replaced");
    home.choose("Models");
    assert!(
        home.drawn().contains("alone are missing from"),
        "{}",
        home.drawn()
    );
    home.choose("Deep");
    home.choose("work large");
    home.choose("Take it out");
    home.open_again();
    let drawn = home.drawn();
    assert!(!drawn.contains("alone are missing"), "{drawn}");
}

/// A file that is damaged reads as one that says nothing, which would show a choice that is there as none.
#[test]
fn settings_that_cannot_be_read_are_said_and_are_no_missing_choice() {
    let damaged = Problem {
        id: PLUGIN.to_owned(),
        version: Some("1.0.0".to_owned()),
        detail: "config.json cannot be read".to_owned(),
        fix: Some("repair the file, or put it back".to_owned()),
    };
    let mut home = Home::with_providers("loader-damaged");
    let mut session = home.model.session().clone();
    session.problems.push(damaged.clone());
    home.model = Model::open(&home.client, session).expect("the model opens");
    home.cursor = Cursor::default();
    let drawn = home.drawn();
    assert!(
        drawn.contains("config.json cannot be read, so nobody knows"),
        "{drawn}"
    );
    assert!(!drawn.contains("still answers"), "{drawn}");
    home.assert_snapshot("home-damaged");
    let mut alone = Home::lay_out("loader-damaged-alone", &[]);
    let mut session = alone.model.session().clone();
    session.problems.push(damaged);
    alone.model = Model::open(&alone.client, session).expect("the model opens");
    let drawn = alone.drawn();
    assert!(drawn.contains("config.json cannot be read"), "{drawn}");
    assert!(!drawn.contains("refused"), "{drawn}");
}

#[test]
fn a_home_without_providers_says_whose_login_the_application_uses() {
    let mut home = Home::lay_out("loader-home-empty", &[]);
    home.assert_snapshot("home-empty");
    home.choose("Leave");
    assert_eq!(home.model.left, Some(Left::Quit));
}

#[test]
fn a_broken_plugin_is_listed_with_why_and_what_to_do() {
    let mut home = Home::lay_out("loader-home-problem", &[]);
    let mut session = home.model.session().clone();
    session.problems.push(Problem {
        id: "fixture-broken".to_owned(),
        version: Some("2.0.0".to_owned()),
        detail: "its manifest could not be read".to_owned(),
        fix: Some("install the plugin again".to_owned()),
    });
    home.model = Model::open(&home.client, session).expect("the model opens");
    home.assert_snapshot("home-problem");
}

#[test]
fn providers_say_how_they_stand_and_a_silent_one_is_not_said_to_work() {
    let mut home = Home::with_providers("loader-providers");
    home.choose("Providers");
    home.assert_snapshot("providers");
    home.listed(
        SIGN_IN,
        ActionResult::Failed("it gave no answer within 20 seconds".to_owned()),
    );
    let drawn = home.drawn();
    assert!(
        drawn.contains("does not work: it gave no answer within 20"),
        "{drawn}"
    );
    home.choose("Custom endpoints");
    home.assert_snapshot("provider");
}

#[test]
fn the_cursor_stands_on_the_first_account_once_the_accounts_arrive() {
    let mut home = Home::lay_out("loader-arrive", &[provider_manifest()]);
    home.send(Message::Show(Page::Accounts));
    assert!(home.drawn().contains("\u{203a} + Add an account"));
    home.listed(PROVIDER, ActionResult::Answered(tree(&endpoints())));
    let drawn = home.drawn();
    assert!(drawn.contains("\u{203a} work"), "{drawn}");
}

#[test]
fn an_answer_a_later_one_overtook_is_dropped() {
    let mut home = Home::with_providers("loader-overtaken");
    let Command::List(first) = home.model.list_all() else {
        panic!("no listing is asked for");
    };
    home.listed(PROVIDER, ActionResult::Answered(tree(&endpoints())));
    let late = first
        .into_iter()
        .find(|request| request.run.plugin == PROVIDER)
        .expect("the provider is asked");
    home.send(Message::Listed {
        plugin: PROVIDER.to_owned(),
        round: late.round,
        result: ActionResult::Failed("late".to_owned()),
    });
    assert!(home.model.item(PROVIDER, "work").is_some());
}

#[test]
fn a_listing_stopped_with_a_cancelled_action_is_asked_for_again() {
    let mut home = Home::with_providers("loader-cancelled-listing");
    let Command::List(requests) = home.model.list_all() else {
        panic!("no listing is asked for");
    };
    let stopped = requests
        .iter()
        .find(|request| request.run.plugin == PROVIDER)
        .expect("the provider is asked");
    let again = home.send(Message::Listed {
        plugin: PROVIDER.to_owned(),
        round: stopped.round,
        result: ActionResult::Cancelled("stopped".to_owned()),
    });
    assert!(
        matches!(&again, Command::List(asked) if asked.len() == 1 && asked[0].run.plugin == PROVIDER),
        "{again:?}"
    );
    assert!(home.model.item(PROVIDER, "work").is_some());
}

#[test]
fn the_application_is_not_started_over_an_action_that_still_runs() {
    let mut home = Home::with_providers("loader-busy");
    home.send(Message::Show(Page::Accounts));
    home.choose("work");
    action_of(home.choose("Pause"));
    home.send(Message::Start);
    assert_eq!(home.model.left, None);
    assert!(
        home.model
            .failure
            .as_deref()
            .is_some_and(|why| why.contains("still running"))
    );
    home.send(Message::Finished(ActionResult::Answered(Tree::Null)));
    home.send(Message::Start);
    assert_eq!(home.model.left, Some(Left::Start));
}

#[test]
fn accounts_show_until_when_a_limit_holds_and_offer_what_fits_their_state() {
    let mut home = Home::with_providers("loader-accounts");
    home.choose("Accounts");
    home.assert_snapshot("accounts");
    home.assert_narrow_snapshot("accounts-narrow");
    home.choose("home");
    home.assert_snapshot("account");
    let drawn = home.drawn();
    assert!(drawn.contains("Limited until 14:30"), "{drawn}");
    assert!(
        drawn.contains("Pause") && !drawn.contains("Resume"),
        "{drawn}"
    );
    let request = action_of(home.choose("Pause"));
    assert_eq!(request.action, "pause");
    assert_eq!(input_text(&request, "id").as_deref(), Some("home"));
}

#[test]
fn removing_asks_first_and_stands_on_no() {
    let mut home = Home::with_providers("loader-remove");
    home.choose("Accounts");
    home.choose("work");
    assert_eq!(home.choose("Remove"), Command::None);
    home.assert_snapshot("remove");
    assert_eq!(home.enter(), Command::None, "the first row is no");
    assert!(home.model.pending.is_none());
    assert_eq!(home.choose("Remove"), Command::None);
    let request = action_of(home.choose("Yes"));
    assert_eq!(request.action, "remove");
    assert_eq!(input_text(&request, "id").as_deref(), Some("work"));
    let again = home.send(Message::Finished(ActionResult::Answered(Tree::Null)));
    assert!(matches!(again, Command::List(ref asked) if asked.len() == 1));
    assert_eq!(home.model.notice.as_deref(), Some("Remove: done"));
    home.listed(
        PROVIDER,
        ActionResult::Answered(tree(&json!({"items": []}))),
    );
    assert!(
        home.drawn().contains("Accounts"),
        "the page of an item that is gone is left:\n{}",
        home.drawn()
    );
}

#[test]
fn a_provider_is_added_through_its_form_and_the_key_is_never_shown() {
    let mut home = Home::with_providers("loader-add");
    home.choose("Providers");
    home.choose("+ Add a provider");
    home.assert_snapshot("add");
    home.choose("Add an endpoint");
    home.assert_snapshot("form");
    home.assert_narrow_snapshot("form-narrow");
    home.type_text("quark");
    home.enter();
    home.type_text("http://127.0.0.1:1/v1");
    home.enter();
    home.press(KeyCode::Char(' '));
    home.enter();
    home.enter();
    keys::paste(
        &format!("{SECRET_TEXT}\r\n"),
        &mut home.model,
        &mut home.cursor,
    );
    let drawn = home.drawn();
    assert!(!drawn.contains(SECRET_TEXT), "{drawn}");
    home.enter();
    home.assert_snapshot("form-filled");
    assert!(!format!("{:?}{:?}", home.model, home.cursor).contains(SECRET_TEXT));
    let request = action_of(home.enter());
    assert_eq!(request.action, "add");
    assert_eq!(input_text(&request, "a-name").as_deref(), Some("quark"));
    assert_eq!(input_text(&request, "c-format").as_deref(), Some("spaced"));
    assert_eq!(input_text(&request, "d-models"), None);
    assert_eq!(input_text(&request, "e-key").as_deref(), Some(SECRET_TEXT));
    let failed = ActionResult::Failed("the address answered nothing".to_owned());
    let again = home.send(Message::Finished(failed));
    assert!(matches!(again, Command::List(_)));
    home.assert_snapshot("form-failed");
    action_of(home.enter());
    home.send(Message::Finished(ActionResult::Answered(Tree::Null)));
    assert_eq!(home.model.notice.as_deref(), Some("Add an endpoint: done"));
    assert!(home.drawn().contains("What do you want to add?"));
}

#[test]
fn a_form_that_lacks_something_says_what_and_runs_nothing() {
    let mut home = Home::with_providers("loader-lacks");
    home.send(Message::Show(Page::Add));
    home.choose("Add an endpoint");
    for _ in 0..5 {
        home.press(KeyCode::Down);
    }
    assert_eq!(home.enter(), Command::None);
    assert_eq!(
        home.model.failure.as_deref(),
        Some("Short name is still empty")
    );
}

#[test]
fn a_sign_in_that_asks_for_a_code_is_finished_with_the_pasted_one() {
    let mut home = Home::with_providers("loader-sign-in");
    home.send(Message::Show(Page::Add));
    let first = action_of(home.choose("Sign in"));
    assert_eq!(input_text(&first, "code"), None);
    home.send(Message::Finished(ActionResult::Answered(tree(&json!({
        "ask": {
            "input": "code",
            "say": "Sign in on this page, then paste the code it shows.",
            "url": "https://sign-in.example/authorize?client=fixture&state=0123456789abcdef0123456789abcdef"
        }
    })))));
    home.assert_snapshot("sign-in");
    let opened = keys::handle(
        KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL),
        &home.model,
        &mut home.cursor,
    );
    assert!(
        matches!(opened, Outcome::Browse(ref address) if address.starts_with("https://sign-in.example/"))
    );
    keys::paste(" pasted-code\n", &mut home.model, &mut home.cursor);
    home.enter();
    let second = action_of(home.enter());
    assert_eq!(second.action, "sign-in");
    assert_eq!(input_text(&second, "code").as_deref(), Some("pasted-code"));
}

#[test]
fn a_paste_goes_into_a_field_as_one_line_and_nowhere_else() {
    let mut home = Home::with_providers("loader-paste");
    let before = home.model.screen.clone();
    keys::paste("q\r\nrm -rf x", &mut home.model, &mut home.cursor);
    assert_eq!(home.model.screen, before);
    assert_eq!(
        home.model.notice.as_deref(),
        Some("What you pasted was left out: only a field takes it.")
    );
    home.send(Message::Show(Page::Add));
    home.choose("Add an endpoint");
    keys::paste("first\r\nsecond\r\n", &mut home.model, &mut home.cursor);
    let drawn = home.drawn();
    assert!(
        drawn.contains("What you pasted has several lines"),
        "{drawn}"
    );
    assert!(
        !drawn.contains("first") && !drawn.contains("second"),
        "{drawn}"
    );
    keys::paste(" work\r\n", &mut home.model, &mut home.cursor);
    let drawn = home.drawn();
    assert!(
        drawn.contains("work") && !drawn.contains("several lines"),
        "{drawn}"
    );
}

#[test]
fn control_with_alt_types_what_a_german_keyboard_has_under_altgr() {
    let mut home = Home::with_providers("loader-altgr");
    home.send(Message::Show(Page::Add));
    home.choose("Add an endpoint");
    for character in "@\\[]{}|~\u{20ac}cos".chars() {
        let typed = KeyEvent::new(
            KeyCode::Char(character),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        );
        let outcome = keys::handle(typed, &home.model, &mut home.cursor);
        assert_eq!(outcome, Outcome::Nothing);
    }
    let typed = home
        .cursor
        .editing
        .as_ref()
        .map(|field| field.buffer.clone());
    assert_eq!(typed.as_deref(), Some("@\\[]{}|~\u{20ac}cos"));
}

#[test]
fn a_model_gets_a_target_and_the_next_one_and_both_are_stored() {
    let mut home = Home::with_providers("loader-models");
    home.choose("Models");
    home.assert_snapshot("models-none");
    home.choose("Deep");
    home.choose("+ Choose a model");
    home.assert_snapshot("pick");
    home.choose("work large");
    home.choose("+ Add one behind it");
    home.choose("home small");
    home.assert_snapshot("slot");
    home.press(KeyCode::Esc);
    home.assert_snapshot("models");
    let session = home.model.session().clone();
    let again = Model::open(&home.client, session).expect("the model opens");
    let chain = again
        .mapping
        .expect("the stored map reads")
        .chain("deep")
        .to_vec();
    assert_eq!(
        chain
            .iter()
            .map(|target| match target {
                Target::Model {
                    provider, model, ..
                } => (provider.as_str(), model.as_str()),
                Target::OwnLogin => panic!("no login was chosen"),
            })
            .collect::<Vec<_>>(),
        [("custom", "work/large"), ("custom", "home/small")]
    );
    home.choose("Deep");
    home.choose("First");
    home.choose("Take it out");
    assert_eq!(home.model.mapping.as_ref().unwrap().chain("deep").len(), 1);
}

#[test]
fn the_own_login_can_answer_first_and_shows_its_limit_where_it_is_known() {
    let mut home = Home::with_providers("loader-own-login");
    home.choose("Models");
    home.choose("Deep");
    home.choose("+ Choose a model");
    home.assert_snapshot("pick-own-login");
    home.choose("Your example login");
    home.choose("+ Add one behind it");
    home.choose("work large");
    home.assert_snapshot("slot-own-login");
    home.press(KeyCode::Esc);
    let drawn = home.drawn();
    assert!(
        drawn.contains("Your example login, then work large"),
        "{drawn}"
    );
    assert!(
        drawn.contains("not chosen: Your example login answers"),
        "{drawn}"
    );
    let mut session = home.model.session().clone();
    let front_door = session
        .plugins
        .iter_mut()
        .find(|plugin| plugin.config.plugin == PLUGIN)
        .expect("the front door is on");
    let mut manifest = fixture_home::manifest();
    manifest["actions"]["logins"] =
        json!({"label": "Logins", "answers": "items", "call": {"service": "a", "method": "b"}});
    front_door.description = tree(&manifest);
    home.model = Model::open(&home.client, session).expect("the model opens");
    home.model.clock = Clock::Fixed {
        now: NOON,
        offset_minutes: 60,
    };
    home.cursor = Cursor::default();
    let models = json!({"provider": "custom", "items": [], "models": endpoints()["models"]});
    home.listed(PROVIDER, ActionResult::Answered(tree(&models)));
    home.listed(SIGN_IN, ActionResult::Answered(tree(&json!({"items": []}))));
    home.listed(
        PLUGIN,
        ActionResult::Answered(tree(&json!({"items": [
            {"id": "own-login", "state": "limited", "until": NOON + HOUR}
        ]}))),
    );
    home.choose("Accounts");
    home.assert_snapshot("accounts-own-login");
    home.press(KeyCode::Esc);
    home.choose("Models");
    home.assert_snapshot("models-own-login");
}

#[test]
fn two_models_of_one_key_are_said_to_be_limited_together() {
    let mut home = Home::with_providers("loader-shared-key");
    home.choose("Models");
    home.choose("Deep");
    home.choose("+ Choose a model");
    home.choose("work large");
    home.choose("+ Add one behind it");
    home.choose("home small");
    assert!(!home.drawn().contains("share one key"), "{}", home.drawn());
    home.choose("+ Add one behind it");
    home.choose("work fast");
    home.assert_snapshot("slot-shared-key");
}

#[test]
fn a_provider_is_switched_off_only_after_saying_who_answers_then() {
    let mut home = Home::with_providers("loader-switch-off");
    home.choose("Models");
    home.choose("Deep");
    home.choose("+ Choose a model");
    home.choose("work large");
    home.choose("+ Add one behind it");
    home.choose("Your example login");
    home.press(KeyCode::Esc);
    home.choose("Quick");
    home.choose("+ Choose a model");
    home.choose("home small");
    home.press(KeyCode::Esc);
    home.press(KeyCode::Esc);
    home.choose("Providers");
    home.choose("Custom endpoints");
    home.choose("Switch off");
    home.assert_snapshot("switch-off");
    home.enter();
    assert!(
        home.drawn().contains("Switch off"),
        "no is the first answer"
    );
}

#[test]
fn a_provider_that_is_off_says_what_open_windows_get_once_it_is_on() {
    let mut home = Home::with_providers("loader-switched-off");
    let mut session = home.model.session().clone();
    session.plugin_groups.detected.push(tree(&json!({
        "id": "far-provider",
        "displayName": "Far away",
        "provides": [CAPABILITY],
        "switchedOff": true
    })));
    home.model = Model::open(&home.client, session).expect("the model opens");
    home.cursor = Cursor::default();
    home.choose("Providers");
    home.choose("Far away");
    home.assert_snapshot("switched-off");
}

#[test]
fn a_model_that_is_gone_is_said_to_be_so_before_the_application_starts() {
    let mut home = Home::with_providers("loader-gone");
    home.choose("Models");
    home.choose("Deep");
    home.choose("+ Choose a model");
    home.choose("work large");
    home.press(KeyCode::Esc);
    let mut left = endpoints();
    left["models"] = json!([]);
    home.listed(PROVIDER, ActionResult::Answered(tree(&left)));
    let drawn = home.drawn();
    assert!(
        drawn.contains("work large (not there any more)") || drawn.contains("work/large"),
        "{drawn}"
    );
    home.press(KeyCode::Esc);
    home.assert_snapshot("home-gone");
}

#[test]
fn leaving_a_form_that_is_filled_in_asks_once() {
    let mut home = Home::with_providers("loader-form-left");
    home.send(Message::Show(Page::Add));
    home.choose("Add an endpoint");
    let page = home.model.depth();
    home.type_text("work");
    home.press(KeyCode::Esc);
    assert_eq!(home.model.depth(), page);
    assert!(home.drawn().contains("NOT SENT YET"), "{}", home.drawn());
    home.type_text("s");
    home.press(KeyCode::Esc);
    assert_eq!(home.model.depth(), page, "typing on takes the warning back");
    home.press(KeyCode::Esc);
    assert_eq!(home.model.depth(), page - 1);
    home.choose("Add an endpoint");
    home.press(KeyCode::Esc);
    assert_eq!(
        home.model.depth(),
        page - 1,
        "an empty form is left at once"
    );
}

#[test]
fn control_and_a_letter_types_nothing_and_a_paste_leaves_control_characters_out() {
    let mut home = Home::with_providers("loader-control");
    home.send(Message::Show(Page::Add));
    home.choose("Add an endpoint");
    for character in "axv".chars() {
        let typed = KeyEvent::new(KeyCode::Char(character), KeyModifiers::CONTROL);
        keys::handle(typed, &home.model, &mut home.cursor);
    }
    keys::paste("wo\u{1b}\u{7}rk", &mut home.model, &mut home.cursor);
    let typed = home
        .cursor
        .editing
        .as_ref()
        .map(|field| field.buffer.clone());
    assert_eq!(typed.as_deref(), Some("work"));
}

#[test]
fn a_long_list_is_gone_through_by_pages_and_to_its_ends() {
    let mut home = Home::with_providers("loader-pages");
    let mut answer = endpoints();
    answer["models"] = (0..60)
        .map(|number| json!({"id": format!("m{number}"), "name": format!("model {number}")}))
        .collect();
    home.listed(PROVIDER, ActionResult::Answered(tree(&answer)));
    home.choose("Models");
    home.choose("Deep");
    home.choose("+ Choose a model");
    let on = |home: &mut Home, key: KeyCode, label: &str| {
        home.press(key);
        let drawn = home.drawn();
        assert!(
            drawn.contains(&format!("\u{203a} {label} ")),
            "{key:?}: {drawn}"
        );
    };
    on(&mut home, KeyCode::End, "model 59");
    on(&mut home, KeyCode::PageUp, "model 49");
    on(&mut home, KeyCode::Home, "Your example login");
    on(&mut home, KeyCode::PageDown, "model 9");
}

#[test]
fn an_application_whose_models_are_not_mapped_has_no_page_for_them() {
    let mut home = Home::with_providers("loader-no-map");
    assert_eq!(home.model.refusal_of(&Page::Models), None);
    let mut session = home.model.session().clone();
    session.loader.as_mut().expect("it is a loader").model_map = None;
    home.model = Model::open(&home.client, session).expect("the model opens");
    let why = home.model.refusal_of(&Page::Models).expect("it says why");
    assert!(
        why.contains("Example Code") && !home.drawn().contains("Models"),
        "{why}"
    );
}

#[test]
fn a_refused_choice_is_said_without_a_word_of_the_setting() {
    let mut home = Home::with_providers("loader-refused");
    let mut session = home.model.session().clone();
    let front_door = &mut session.plugins[0].config;
    for setting in &mut front_door.settings {
        if setting.key == "routes" {
            setting.shape = Some(tree(
                &json!({"record": {"list": {"fields": {"provider": "text"}, "required": ["provider"]}}}),
            ));
        }
    }
    home.model = Model::open(&home.client, session).expect("the model opens");
    home.choose("Models");
    home.choose("Deep");
    home.choose("+ Choose a model");
    home.choose("Your example login");
    let failure = home.model.failure.clone().expect("it is refused");
    assert!(
        failure.starts_with("Your choice was not saved: "),
        "{failure}"
    );
    assert!(
        !failure.contains("config.set") && !failure.contains("routes"),
        "{failure}"
    );
}

#[test]
fn a_plugin_is_switched_off_and_on_for_its_loader_and_stays_known_meanwhile() {
    let home = Home::with_providers("loader-switch");
    let beside = home.model.session().plugins[0].config.clone();
    let is_off = |home: &Home| {
        let environment = &home.model.session().install.environment.0;
        let session = Session::read(&home.client, environment, None).expect("the session is read");
        let listed = session
            .plugins
            .iter()
            .any(|plugin| plugin.config.plugin == PLUGIN);
        let off = session.plugin_groups.detected.iter().any(|row| {
            spisor_interface::model::declared::text(row, "id") == Some(PLUGIN)
                && spisor_interface::model::declared::is_switched_off(row)
        });
        assert_ne!(listed, off, "it is on or known to be off");
        off
    };
    assert!(!is_off(&home));
    home.client
        .switch_plugin(&beside, PLUGIN, false)
        .expect("it is switched off");
    assert!(is_off(&home));
    home.client
        .switch_plugin(&beside, PLUGIN, true)
        .expect("it is switched on");
    assert!(!is_off(&home));
}

const PLACE: &str = "https://a.example/v1";

/// A loader's home whose native plugin really holds one place it may reach, its two models chosen for Deep and Quick.
fn home_with_a_place(name: &str) -> Home {
    let fixture = FixtureHome::lay_out_with_actions(name);
    let client = client();
    let environment = fixture.session(&client).install.environment;
    let mut session =
        Session::read(&client, &environment.0, Some(LOADER)).expect("the session is read");
    let native = session.plugins[0].config.clone();
    let place = tree(&json!([{"id": "work", "url": PLACE}]));
    client
        .config_set(&native, "places", &place)
        .expect("the place is stored");
    let front_door = fixture_home::manifest();
    session.plugins.push(SessionPlugin {
        config: fixture.session(&client).plugins[0].config.clone(),
        description: tree(&front_door),
    });
    session.plugins[0].description = tree(&{
        let mut manifest = fixture_home::native_manifest();
        manifest["displayName"] = json!("Places");
        manifest["capabilities"] = json!({"provides": [CAPABILITY]});
        manifest["actions"]["list"] =
            json!({"label": "List", "answers": "items", "call": {"service": "a", "method": "b"}});
        manifest
    });
    session.loader = Some(loader_facts());
    let mut home = Home::over(fixture, client, session);
    home.listed(NATIVE_PLUGIN, places("ready"));
    for (slot, model) in [("Deep", "work large"), ("Quick", "work fast")] {
        home.choose("Models");
        home.choose(slot);
        home.choose("+ Choose a model");
        home.choose(model);
        home.press(KeyCode::Esc);
        home.press(KeyCode::Esc);
    }
    home
}

fn places(state: &str) -> ActionResult {
    let models = if state == "ready" {
        json!([
            {"id": "work/large", "name": "work large", "item": "work"},
            {"id": "work/fast", "name": "work fast", "item": "work"}
        ])
    } else {
        json!([])
    };
    ActionResult::Answered(tree(&json!({
        "items": [{"id": "work", "label": "work", "state": state}],
        "models": models
    })))
}

/// Answers the listing `command` asks for.
fn answer_listing(home: &mut Home, command: Command, result: ActionResult) {
    let Command::List(requests) = command else {
        panic!("the plugin is not asked again: {command:?}");
    };
    home.send(Message::Listed {
        plugin: requests[0].run.plugin.clone(),
        round: requests[0].round,
        result,
    });
}

#[test]
fn a_removal_names_the_address_and_who_answers_then_and_runs_only_agreed_to() {
    let mut home = home_with_a_place("loader-remove-asks");
    home.choose("Accounts");
    home.choose("work");
    assert_eq!(home.choose("Remove place"), Command::None, "it asks first");
    home.assert_snapshot("remove-asks");
    let request = action_of(home.choose("Yes: Remove place"));
    assert_eq!(request.approved_reach.as_deref(), Some(PLACE));
}

#[test]
fn a_removal_says_that_the_own_login_left_alone_in_a_chain_answers_for_all() {
    let mut home = home_with_a_place("loader-remove-login-left");
    home.choose("Models");
    home.choose("Deep");
    home.choose("+ Add one behind it");
    home.choose("Your example login");
    home.press(KeyCode::Esc);
    home.press(KeyCode::Esc);
    home.choose("Accounts");
    home.choose("work");
    home.choose("Remove place");
    let drawn = home.drawn();
    assert!(
        drawn.contains("Deep and Quick: Your example login answers then."),
        "{drawn}"
    );
}

#[test]
fn the_settings_few_need_stand_below_the_others_under_a_heading() {
    let mut home = Home::with_providers("loader-advanced");
    let mut session = home.model.session().clone();
    let front_door = session
        .plugins
        .iter_mut()
        .find(|plugin| plugin.config.plugin == PLUGIN)
        .expect("the front door is on");
    let mut manifest = fixture_home::manifest();
    manifest["settings"]["greeting"]["advanced"] = json!(true);
    front_door.description = tree(&manifest);
    home.model = Model::open(&home.client, session).expect("the model opens");
    home.cursor = Cursor::default();
    home.choose("Settings");
    home.choose("fixture-plugin");
    let drawn = home.drawn();
    let at = |part: &str| {
        drawn
            .find(part)
            .unwrap_or_else(|| panic!("no {part}: {drawn}"))
    };
    assert!(at("Loud") < at("Advanced"), "{drawn}");
    assert!(at("Advanced") < at("Greeting"), "{drawn}");
}

#[test]
fn an_address_that_is_none_stays_in_the_form_and_nobody_is_asked_to_allow_it() {
    let mut home = home_with_a_place("loader-wrong-address");
    home.send(Message::Show(Page::Add));
    home.choose("Add place");
    home.type_text("far");
    home.enter();
    home.type_text("htp://wrong");
    home.enter();
    assert_eq!(home.enter(), Command::None);
    assert!(matches!(
        home.model.screen,
        spisor_interface::model::Screen::Form(_)
    ));
    let failure = home.model.failure.clone().expect("it says why");
    assert!(failure.starts_with("the address is neither"), "{failure}");
    assert!(home.drawn().contains("htp://wrong"), "{}", home.drawn());
}

#[test]
fn a_removal_that_was_stopped_says_what_it_did_all_the_same() {
    let mut home = home_with_a_place("loader-remove-stopped");
    home.choose("Accounts");
    home.choose("work");
    home.choose("Remove place");
    action_of(home.choose("Yes: Remove place"));
    let again = home.send(Message::Finished(ActionResult::Cancelled(String::new())));
    assert_eq!(
        home.model.notice.as_deref(),
        Some("Stopped before it finished.")
    );
    answer_listing(&mut home, again, places("unused"));
    let notice = home.model.notice.clone();
    assert_eq!(
        notice.as_deref(),
        Some("work was removed all the same, before the stop.")
    );
    let mapping = home.model.mapping.clone().expect("the map is read");
    assert!(mapping.is_empty(), "its models went with it: {mapping:?}");
}

#[test]
fn a_removal_that_changed_nothing_leaves_its_models_chosen() {
    let mut home = home_with_a_place("loader-remove-none");
    home.choose("Accounts");
    home.choose("work");
    home.choose("Remove place");
    action_of(home.choose("Yes: Remove place"));
    let again = home.send(Message::Finished(ActionResult::Failed(
        "it is held".to_owned(),
    )));
    answer_listing(&mut home, again, places("ready"));
    assert!(
        !home
            .model
            .mapping
            .clone()
            .expect("the map is read")
            .is_empty()
    );
    assert_eq!(home.model.failure.as_deref(), Some("it is held"));
}

#[test]
fn no_model_answers_because_it_is_called_like_what_is_asked_for() {
    let mut home = Home::with_providers("loader-called-like-it");
    let mut answer = endpoints();
    answer["models"] = json!([
        {"id": "work/large", "name": "work large"},
        {"id": "home/my-deep", "name": "home my-deep"},
        {"id": "home/my-quick", "name": "home my-quick"},
    ]);
    home.listed(PROVIDER, ActionResult::Answered(tree(&answer)));
    home.choose("Models");
    home.choose("Deep");
    home.choose("+ Choose a model");
    home.choose("work large");
    home.press(KeyCode::Esc);
    let chosen = home.drawn();
    assert!(
        chosen.contains("not chosen: work large answers"),
        "{chosen}"
    );
    answer["models"].as_array_mut().unwrap().remove(0);
    home.listed(PROVIDER, ActionResult::Answered(tree(&answer)));
    let gone = home.drawn();
    assert!(gone.contains("(not there any more)"), "{gone}");
    assert!(
        gone.contains("not chosen: its requests are refused"),
        "{gone}"
    );
}

#[test]
fn settings_are_listed_by_the_plugins_name_and_leaving_unsaved_ones_is_said_once() {
    let mut home = Home::with_providers("loader-settings");
    home.choose("Settings");
    home.assert_snapshot("settings");
    home.choose("fixture-plugin");
    home.press(KeyCode::Down);
    home.enter();
    home.type_text("x");
    home.enter();
    assert_eq!(home.press(KeyCode::Esc), Command::None);
    let drawn = home.drawn();
    assert!(drawn.contains("NOT SAVED YET"), "{drawn}");
    home.press(KeyCode::Esc);
    assert!(home.drawn().contains("Example Code / Settings"));
}

/// A stored secret is never shown, so its field opens empty, and an Enter too many must not empty the secret.
#[test]
fn a_secrets_field_left_empty_keeps_what_is_stored() {
    let mut home = Home::with_providers("loader-secret-kept");
    let config = home.model.session().plugins[0].config.clone();
    let stored = Tree::Text(SECRET_TEXT.to_owned());
    home.client
        .config_set(&config, "token", &stored)
        .expect("the secret is stored");
    home.choose("Settings");
    home.choose("fixture-plugin");
    for typed in ["", "   "] {
        home.choose("Token");
        home.type_text(typed);
        home.enter();
        home.press(KeyCode::Char('s'));
        assert_eq!(home.model.failure, None);
        assert_eq!(
            home.client.config_get(&config, "token"),
            Ok(Some(stored.clone())),
            "typed {typed:?}"
        );
    }
}

#[test]
fn a_stored_secret_is_removed_only_when_asked_for_by_its_own_key() {
    let mut home = Home::with_providers("loader-secret-removed");
    let config = home.model.session().plugins[0].config.clone();
    let stored = Tree::Text(SECRET_TEXT.to_owned());
    home.client
        .config_set(&config, "token", &stored)
        .expect("the secret is stored");
    home.choose("Settings");
    home.choose("fixture-plugin");
    assert!(!home.drawn().contains("x remove"), "{}", home.drawn());
    home.press(KeyCode::Char('x'));
    home.choose("Token");
    home.press(KeyCode::Esc);
    assert!(home.drawn().contains("x remove"), "{}", home.drawn());
    home.press(KeyCode::Char('x'));
    assert!(
        home.drawn().contains("(removed once saved)"),
        "{}",
        home.drawn()
    );
    assert_eq!(home.client.config_get(&config, "token"), Ok(Some(stored)));
    home.press(KeyCode::Char('s'));
    assert_eq!(home.model.failure, None);
    assert!(home.drawn().contains("(removed)"), "{}", home.drawn());
    assert_eq!(home.client.config_get(&config, "token"), Ok(None));
}

/// A form that needs a key hands on no empty one, however the field came to be empty.
#[test]
fn a_forms_key_field_left_empty_is_asked_for_again() {
    let mut home = Home::with_providers("loader-key-empty");
    home.choose("Providers");
    home.choose("+ Add a provider");
    home.choose("Add an endpoint");
    home.type_text("quark");
    home.enter();
    home.type_text("http://127.0.0.1:1/v1");
    home.enter();
    home.enter();
    home.enter();
    home.type_text("k");
    home.press(KeyCode::Backspace);
    home.enter();
    assert_eq!(home.enter(), Command::None);
    assert_eq!(home.model.failure.as_deref(), Some("Key is still empty"));
}

#[test]
fn what_is_typed_into_a_setting_and_not_handed_over_is_forgotten_with_its_page() {
    let mut home = Home::with_providers("loader-left-typing");
    home.choose("Settings");
    home.choose("fixture-plugin");
    home.choose("Greeting");
    home.type_text("left unsaved");
    assert!(home.drawn().contains("left unsaved"));
    home.send(Message::Back);
    assert_eq!(home.cursor.editing, None);
    home.choose("fixture-plugin");
    let drawn = home.drawn();
    assert!(!drawn.contains("left unsaved"), "{drawn}");
    assert!(!drawn.contains("NOT SAVED YET"), "{drawn}");
}

#[test]
fn ctrl_c_leaves_from_every_page() {
    let mut home = Home::with_providers("loader-ctrl-c");
    let interrupt = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    let pages = [
        Page::Providers,
        Page::Add,
        Page::Accounts,
        Page::Models,
        Page::Settings,
    ];
    for page in pages {
        home.send(Message::Show(page));
        assert_eq!(
            keys::handle(interrupt, &home.model, &mut home.cursor),
            Outcome::Quit
        );
    }
    home.send(Message::Show(Page::Add));
    home.choose("Add an endpoint");
    assert_eq!(
        keys::handle(interrupt, &home.model, &mut home.cursor),
        Outcome::Quit
    );
}

#[test]
fn a_page_sets_no_colour_where_the_terminal_shows_none_and_still_marks_its_row() {
    let mut home = Home::with_providers("loader-no-colour");
    let buffer = home.buffer(80, 24, ColourDepth::None);
    for cell in buffer.content() {
        assert_eq!((cell.fg, cell.bg), (Color::Reset, Color::Reset));
    }
    assert!(text_of(&buffer).contains("\u{203a} Start Example Code"));
}

#[test]
fn every_window_size_draws_and_a_low_one_keeps_the_chosen_row_in_sight() {
    let mut home = Home::with_providers("loader-sizes");
    for page in [Page::Home, Page::Accounts, Page::Models, Page::Add] {
        home.send(Message::Show(page));
        for width in 0..64 {
            for height in 0..12 {
                home.buffer(width, height, ColourDepth::Ansi16);
            }
        }
    }
    home.send(Message::Show(Page::Accounts));
    for _ in 0..10 {
        home.press(KeyCode::Down);
    }
    let drawn = text_of(&home.buffer(80, 6, ColourDepth::Ansi16));
    assert!(drawn.contains("\u{203a} + Add an account"), "{drawn}");
}

/// The provider's manifest with two entries ready to pick for `add`, one of which needs no key.
fn ready_manifest() -> Value {
    let mut manifest = provider_manifest();
    let add = &mut manifest["actions"]["add"];
    add["inputs"]["d-models"]["asked"] = json!(true);
    add["inputs"]["f-service"] = json!({"type": "text", "asked": true});
    add["setting"] = json!({"key": "endpoints", "add": {"id": "a-name"}});
    add["ready"] = json!({"file": "services.json", "input": "f-service", "entries": [
        {
            "id": "quark", "label": "Quark", "said": "some models free",
            "notes": ["50 requests a day are free.", "Quark's terms allow one account a person."],
            "link": {"label": "Get a key", "url": "https://quark.example/keys"},
            "input": {"a-name": "quark", "b-address": "https://quark.example/v1", "c-format": "packed"}
        },
        {
            "id": "local", "label": "Models on this PC", "said": "free, on your own hardware",
            "notes": ["Nothing leaves this PC."],
            "input": {"a-name": "local", "b-address": "http://localhost:1/v1", "c-format": "packed"},
            "withoutInputs": ["e-key"]
        }
    ]});
    manifest
}

/// The home over `ready_manifest`, its `add` without the setting it changes, since runtime holds no such plugin.
fn home_with_ready(name: &str) -> Home {
    let mut manifest = ready_manifest();
    manifest["actions"]["add"]
        .as_object_mut()
        .expect("an action")
        .remove("setting");
    let mut home = Home::lay_out(name, &[manifest]);
    home.listed(
        PROVIDER,
        ActionResult::Answered(tree(&json!({"items": []}))),
    );
    home
}

fn asks_for_models(count: usize) -> ActionResult {
    let mut choices = vec![
        json!({"value": "good", "label": "good", "marked": true}),
        json!({"value": {"id": "large", "context": 64000}, "label": "large", "said": "Large One"}),
    ];
    choices.extend((2..count).map(|index| {
        let name = format!("model-{index}");
        json!({"value": name, "label": name})
    }));
    ActionResult::Answered(tree(&json!({"ask": {
        "input": "d-models",
        "say": "Which models of Quark do you want to use?",
        "choices": choices
    }})))
}

fn input_of<'a>(request: &'a RunActionRequest, name: &str) -> Option<&'a Tree> {
    match &request.input {
        Tree::Record(members) => members
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value),
        _ => None,
    }
}

#[test]
fn a_service_is_picked_and_asks_for_its_key_alone_and_then_which_models() {
    let mut home = home_with_ready("loader-ready");
    home.choose("Providers");
    home.choose("+ Add a provider");
    home.assert_snapshot("add-ready");
    assert_eq!(home.choose("Quark"), Command::None);
    home.assert_snapshot("ready-form");
    let opened = keys::handle(
        KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL),
        &home.model,
        &mut home.cursor,
    );
    assert_eq!(
        opened,
        Outcome::Browse("https://quark.example/keys".to_owned())
    );
    home.enter();
    assert_eq!(home.enter(), Command::None);
    assert_eq!(home.model.failure.as_deref(), Some("Key is still empty"));
    home.press(KeyCode::Up);
    home.type_text(SECRET_TEXT);
    home.enter();
    let first = action_of(home.enter());
    assert_eq!(input_text(&first, "f-service").as_deref(), Some("quark"));
    assert_eq!(input_text(&first, "e-key").as_deref(), Some(SECRET_TEXT));
    assert_eq!(input_of(&first, "b-address"), None, "C fills it in");
    home.send(Message::Finished(asks_for_models(2)));
    home.assert_snapshot("ready-models");
    home.choose("large");
    home.choose("good");
    let second = action_of(home.choose("Go on with the 1 chosen"));
    assert_eq!(input_text(&second, "e-key").as_deref(), Some(SECRET_TEXT));
    assert_eq!(
        input_of(&second, "d-models"),
        Some(&tree(&json!([{"id": "large", "context": 64000}])))
    );
    home.send(Message::Finished(ActionResult::Answered(tree(&json!({
        "endpoint": "quark",
        "said": "The key is not checked yet."
    })))));
    assert_eq!(
        home.model.notice.as_deref(),
        Some("Quark: done. The key is not checked yet.")
    );
    assert!(home.drawn().contains("What do you want to add?"));
    assert!(!format!("{:?}", home.model).contains(SECRET_TEXT));
}

#[test]
fn a_service_that_needs_no_key_is_told_of_before_anything_runs() {
    let mut home = home_with_ready("loader-ready-local");
    home.send(Message::Show(Page::Add));
    assert_eq!(home.choose("Models on this PC"), Command::None);
    let drawn = home.drawn();
    assert!(drawn.contains("Nothing leaves this PC."), "{drawn}");
    assert!(!drawn.contains("Key"), "{drawn}");
    let request = action_of(home.enter());
    assert_eq!(input_text(&request, "f-service").as_deref(), Some("local"));
}

#[test]
fn many_choices_are_narrowed_by_what_is_typed() {
    let mut home = home_with_ready("loader-ready-many");
    home.send(Message::Show(Page::Add));
    home.choose("Models on this PC");
    action_of(home.enter());
    home.send(Message::Finished(asks_for_models(400)));
    let drawn = home.drawn();
    assert!(drawn.contains("There are 400."), "{drawn}");
    home.type_text("L-39");
    let drawn = home.drawn();
    assert!(drawn.contains("11 of 400 have \"L-39\""), "{drawn}");
    home.choose("model-395");
    home.press(KeyCode::Backspace);
    assert!(home.drawn().contains("\"L-3\""), "{}", home.drawn());
    home.press(KeyCode::Esc);
    assert!(home.drawn().contains("There are 400."), "esc shows all");
    let request = action_of(home.choose("Go on with the 2 chosen"));
    assert_eq!(
        input_of(&request, "d-models"),
        Some(&tree(&json!(["good", "model-395"])))
    );
}

#[test]
fn models_that_are_not_offered_are_typed() {
    let mut home = home_with_ready("loader-ready-typed");
    home.send(Message::Show(Page::Add));
    home.choose("Models on this PC");
    action_of(home.enter());
    home.send(Message::Finished(asks_for_models(2)));
    home.choose("Type them instead");
    home.type_text("one, two");
    home.enter();
    let request = action_of(home.enter());
    assert_eq!(
        input_of(&request, "d-models"),
        Some(&tree(&json!(["one", "two"])))
    );
    home.send(Message::Finished(ActionResult::Answered(Tree::Null)));
    assert!(
        home.drawn().contains("What do you want to add?"),
        "every screen of it is left:\n{}",
        home.drawn()
    );
}

#[test]
fn nothing_goes_on_while_no_choice_is_taken() {
    let mut home = home_with_ready("loader-ready-none");
    home.send(Message::Show(Page::Add));
    home.choose("Models on this PC");
    action_of(home.enter());
    home.send(Message::Finished(asks_for_models(2)));
    home.choose("good");
    let drawn = home.drawn();
    assert!(drawn.contains("Choose at least one"), "{drawn}");
    assert_eq!(home.send(Message::GoOn), Command::None);
    assert_eq!(home.model.failure.as_deref(), Some("choose at least one"));
}

#[test]
fn a_service_that_was_added_leads_to_its_own_page() {
    let mut home = Home::lay_out("loader-ready-added", &[ready_manifest()]);
    home.listed(
        PROVIDER,
        ActionResult::Answered(tree(&json!({
            "items": [{"id": "quark", "label": "Quark", "state": "ready", "said": "key saved"}]
        }))),
    );
    home.send(Message::Show(Page::Add));
    assert!(home.drawn().contains("added already"), "{}", home.drawn());
    home.choose("Quark");
    assert!(home.drawn().contains("Key saved"), "{}", home.drawn());
}

#[test]
fn a_picked_service_that_needs_its_key_is_not_said_to_do_without() {
    let mut manifest = ready_manifest();
    let key = &mut manifest["actions"]["add"]["inputs"]["e-key"];
    key["optional"] = json!(true);
    key["help"] = json!("left empty where none is checked");
    let mut home = Home::lay_out("loader-ready-key", &[manifest]);
    home.listed(
        PROVIDER,
        ActionResult::Answered(tree(&json!({"items": []}))),
    );
    home.send(Message::Show(Page::Add));
    home.choose("Quark");
    let drawn = home.drawn();
    assert!(drawn.contains("Key"), "{drawn}");
    assert!(!drawn.contains("left empty"), "{drawn}");
}

#[test]
fn a_list_of_services_that_cannot_be_read_is_said_where_one_is_picked() {
    let mut manifest = ready_manifest();
    manifest["actions"]["add"]["ready"] = json!({
        "file": "services.json", "input": "f-service",
        "problem": "the file services.json cannot be read"
    });
    let mut home = Home::lay_out("loader-ready-broken", &[manifest]);
    home.listed(
        PROVIDER,
        ActionResult::Answered(tree(&json!({"items": []}))),
    );
    home.send(Message::Show(Page::Add));
    let drawn = home.drawn();
    assert!(
        drawn.contains("the file services.json cannot be read"),
        "{drawn}"
    );
    assert!(drawn.contains("Add an endpoint"), "{drawn}");
}

/// What a catalog says of the provider while it is not on.
fn ready_row() -> Value {
    json!({
        "id": PROVIDER,
        "displayName": "Custom endpoints",
        "provides": [CAPABILITY],
        "ready": [{"action": "add", "id": "quark", "label": "Quark", "said": "some models free"}]
    })
}

#[test]
fn a_service_whose_plugin_is_not_installed_gets_it_first_and_goes_on() {
    let mut home = Home::lay_out("loader-ready-install", &[]);
    let mut session = home.model.session().clone();
    let after = home_with_ready("loader-ready-installed")
        .model
        .session()
        .clone();
    session.plugin_groups.available = vec![tree(&ready_row())];
    home.model = Model::open(&home.client, session).expect("the model opens");
    home.cursor = Cursor::default();
    home.send(Message::Show(Page::Add));
    assert_eq!(home.choose("Quark"), Command::None, "it asks first");
    home.assert_snapshot("ready-install");
    let Command::Install(request) = home.choose("Yes: Install it") else {
        panic!("nothing is installed");
    };
    assert_eq!(request.requested, [PROVIDER]);
    home.send(Message::Installed {
        result: Ok(Installed {
            installed: vec![(PROVIDER.to_owned(), "1.0.0".to_owned())],
            enabled: vec![PROVIDER.to_owned()],
            unavailable: Vec::new(),
        }),
        session: after,
    });
    let drawn = home.drawn();
    assert!(drawn.contains("50 requests a day are free."), "{drawn}");
}

#[test]
fn an_install_that_fails_leaves_the_pick_and_says_why() {
    let mut home = Home::lay_out("loader-ready-failed", &[]);
    let mut session = home.model.session().clone();
    session.plugin_groups.available = vec![tree(&ready_row())];
    home.model = Model::open(&home.client, session.clone()).expect("the model opens");
    home.cursor = Cursor::default();
    home.send(Message::Show(Page::Add));
    home.choose("Quark");
    home.choose("Yes: Install it");
    home.send(Message::Installed {
        result: Err("the catalog cannot be reached".to_owned()),
        session,
    });
    assert_eq!(
        home.model.failure.as_deref(),
        Some("the catalog cannot be reached")
    );
    assert!(home.drawn().contains("Quark"), "{}", home.drawn());
}

/// The address is agreed to once for the runs one question parts, and anew for the next thing that is added.
#[test]
fn an_address_is_agreed_to_once_however_often_the_action_asks() {
    let mut home = home_with_a_place("loader-agreed-once");
    let add = |home: &mut Home| {
        home.send(Message::Show(Page::Add));
        home.choose("Add place");
        home.type_text("far");
        home.enter();
        home.type_text("https://far.example/v1");
        home.enter();
        assert_eq!(home.enter(), Command::None, "it asks first");
        action_of(home.choose("Yes: Add place"))
    };
    add(&mut home);
    home.send(Message::Finished(ActionResult::Answered(tree(&json!({
        "ask": {"input": "url", "say": "Which one?", "choices": [
            {"value": "https://far.example/v1", "label": "The far one"},
            {"value": "https://other.example/v1", "label": "Another one"}
        ]}
    })))));
    let again = action_of(home.choose("The far one"));
    assert_eq!(
        again.approved_reach.as_deref(),
        Some("https://far.example/v1")
    );
    home.send(Message::Finished(ActionResult::Failed(
        "it failed".to_owned(),
    )));
    assert_eq!(
        home.choose("Another one"),
        Command::None,
        "another address is asked for anew"
    );
    assert!(
        home.drawn().contains("https://other.example/v1"),
        "{}",
        home.drawn()
    );
}
