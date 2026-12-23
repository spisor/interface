//! A loader's home walked through by its keys: what each page says and does over runtime's own answers, each page equal
//! to its committed snapshot. `SPISOR_WRITE_SNAPSHOTS=1` writes the snapshots from the run instead.

mod fixture_home;

use std::path::PathBuf;

use fixture_home::{FixtureHome, PLUGIN, client, support, tree};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Color;
use serde_json::{Value, json};
use spisor_interface::clock::Clock;
use spisor_interface::model::mapping::Target;
use spisor_interface::model::{ActionResult, Command, Left, Message, Model, Page, SessionPlugin};
use spisor_interface::runtime_client::{
    LoaderFacts, ModelMapPlace, Problem, RunActionRequest, RuntimeClient,
};
use spisor_interface::terminal::keys::{self, Outcome};
use spisor_interface::terminal::{Cursor, draw};
use spisor_interface::theme::{ColourDepth, Scheme, Theme};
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
                    "c-format": {"type": "choice", "label": "Format", "choices": ["openai", "gemini"]},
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
            {"id": "work/large", "name": "work large"},
            {"id": "home/small", "name": "home small"}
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
        session.loader = Some(LoaderFacts {
            application: "Example Code".to_owned(),
            provider_capability: Some(CAPABILITY.to_owned()),
            model_map: Some(ModelMapPlace {
                front_door: PLUGIN.to_owned(),
                setting: "routes".to_owned(),
            }),
            slots: vec!["opus".to_owned(), "haiku".to_owned()],
            own_login: Some("Your example login".to_owned()),
        });
        let mut model = Model::open(&client, session).expect("the model opens");
        model.can_start = true;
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
        let theme = Theme::new(Scheme::Dark, None);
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

#[test]
fn a_home_without_providers_says_whose_login_the_application_uses() {
    let mut home = Home::lay_out("loader-home-empty", &[]);
    home.assert_snapshot("home-empty");
    home.choose("Leave");
    assert_eq!(home.model.left, Some(Left::Quit));
}

#[test]
fn a_renderer_that_cannot_hand_its_terminal_over_offers_no_start() {
    let mut home = Home::lay_out("loader-home-no-start", &[]);
    home.model.can_start = false;
    assert!(!home.drawn().contains("Start"));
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
    keys::paste(&format!("{SECRET_TEXT}\r\n"), &mut home.cursor);
    let drawn = home.drawn();
    assert!(!drawn.contains(SECRET_TEXT), "{drawn}");
    home.enter();
    home.assert_snapshot("form-filled");
    assert!(!format!("{:?}{:?}", home.model, home.cursor).contains(SECRET_TEXT));
    let request = action_of(home.enter());
    assert_eq!(request.action, "add");
    assert_eq!(input_text(&request, "a-name").as_deref(), Some("quark"));
    assert_eq!(input_text(&request, "c-format").as_deref(), Some("gemini"));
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
    keys::paste(" pasted-code\n", &mut home.cursor);
    home.enter();
    let second = action_of(home.enter());
    assert_eq!(second.action, "sign-in");
    assert_eq!(input_text(&second, "code").as_deref(), Some("pasted-code"));
}

#[test]
fn a_model_gets_a_target_and_the_next_one_and_both_are_stored() {
    let mut home = Home::with_providers("loader-models");
    home.choose("Models");
    home.assert_snapshot("models-none");
    home.choose("Opus");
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
        .chain("opus")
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
    home.choose("Opus");
    home.choose("First");
    home.choose("Take it out");
    assert_eq!(home.model.mapping.as_ref().unwrap().chain("opus").len(), 1);
}

#[test]
fn the_own_login_can_answer_first_and_shows_its_limit_where_it_is_known() {
    let mut home = Home::with_providers("loader-own-login");
    home.choose("Models");
    home.choose("Opus");
    home.choose("+ Choose a model");
    home.assert_snapshot("pick-own-login");
    home.choose("Your example login");
    home.choose("+ Add one behind it");
    home.choose("work large");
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
    for plugin in [PROVIDER, SIGN_IN] {
        home.listed(plugin, ActionResult::Answered(tree(&json!({"items": []}))));
    }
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
fn an_unset_model_names_the_one_that_is_called_like_it() {
    let mut home = Home::with_providers("loader-alike");
    let mut answer = endpoints();
    answer["models"] = json!([{"id": "work/large", "name": "work large"}, {"id": "home/my-haiku", "name": "home my-haiku"}]);
    home.listed(PROVIDER, ActionResult::Answered(tree(&answer)));
    home.choose("Models");
    let drawn = home.drawn();
    assert!(
        drawn.contains("not chosen: home my-haiku answers"),
        "{drawn}"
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
