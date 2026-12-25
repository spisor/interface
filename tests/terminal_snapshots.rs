//! Each screen drawn at 80x24 on ratatui's test backend equals its committed snapshot, the text of every cell; and
//! what the colours are at each depth. `SPISOR_WRITE_SNAPSHOTS=1` writes the snapshots from the run instead.

mod fixture_home;

use std::path::PathBuf;

use fixture_home::{ACTION, FAILING_ACTION, FAILURE, FixtureHome, PLUGIN, client, support};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Color, Modifier};
use spisor_interface::model::{ActionResult, Command, Message, Model, Pending, Redacted, Screen};
use spisor_interface::presentation::navigation_rows;
use spisor_interface::runtime_client::{
    EntryKind, FieldKind, NavigationEntry, Problem, RuntimeClient,
};
use spisor_interface::terminal::keys::{Outcome, handle};
use spisor_interface::terminal::{Cursor, draw};
use spisor_interface::theme::themed;
use terminal_pages::theme::{ColourDepth, Role, Scheme};
use terminal_pages::typing::Editing;
use weivel_rust::host::Tree;

const WIDTH: u16 = 80;
const HEIGHT: u16 = 24;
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

fn buffer_of(model: &Model, cursor: &Cursor, depth: ColourDepth) -> Buffer {
    let mut terminal =
        Terminal::new(TestBackend::new(WIDTH, HEIGHT)).expect("the test terminal is made");
    let theme = themed(Scheme::Dark, None);
    terminal
        .draw(|frame| draw(frame, model, cursor, &theme, depth))
        .expect("the frame draws");
    terminal.backend().buffer().clone()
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

fn snapshot_path(name: &str) -> PathBuf {
    support::repository_root()
        .join("tests")
        .join("snapshots")
        .join("terminal")
        .join(format!("{name}.txt"))
}

fn assert_snapshot(name: &str, buffer: &Buffer) {
    let drawn = text_of(buffer);
    let path = snapshot_path(name);
    if std::env::var_os("SPISOR_WRITE_SNAPSHOTS").is_some_and(|value| value == "1") {
        std::fs::create_dir_all(path.parent().unwrap()).expect("the snapshot folder is made");
        std::fs::write(&path, &drawn).expect("the snapshot is written");
        return;
    }
    let committed = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} could not be read ({error})", path.display()))
        .replace("\r\n", "\n");
    assert!(
        drawn == committed,
        "{name} differs from {}:\n--- drawn\n{drawn}--- committed\n{committed}",
        path.display()
    );
}

fn open(model: &mut Model, client: &RuntimeClient, kind: EntryKind) {
    let entry = model
        .navigation
        .iter()
        .find(|entry| entry.kind == kind && entry.plugin.as_deref() == Some(PLUGIN))
        .cloned()
        .unwrap_or_else(|| panic!("no {kind:?} entry: {:?}", model.navigation));
    model.update(Message::Open(entry), client);
    assert_eq!(model.failure, None);
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

#[test]
fn the_navigation_screen_equals_its_snapshot() {
    let home = FixtureHome::lay_out("snapshot-navigation");
    let client = client();
    let model = model_in(&home, &client);
    assert_snapshot(
        "navigation",
        &buffer_of(&model, &Cursor::default(), ColourDepth::TrueColour),
    );
}

#[test]
fn the_settings_screen_equals_its_snapshot_and_never_shows_a_secret() {
    let home = FixtureHome::lay_out("snapshot-settings");
    let client = client();
    let mut model = model_in(&home, &client);
    open(&mut model, &client, EntryKind::Settings);
    model.update(
        Message::Edit {
            field: "greeting".to_owned(),
            value: Redacted(Tree::Text("hi".to_owned())),
        },
        &client,
    );
    model.update(
        Message::Edit {
            field: "token".to_owned(),
            value: Redacted(Tree::Text(SECRET_TEXT.to_owned())),
        },
        &client,
    );
    let routes = model
        .read_json(r#"{"deep": [{"provider": "alpha", "model": "large-model"}]}"#)
        .expect("the text is JSON");
    model.update(
        Message::Edit {
            field: "routes".to_owned(),
            value: Redacted(routes),
        },
        &client,
    );
    let cursor = Cursor {
        selected: 3,
        editing: None,
        ..Cursor::default()
    };
    let buffer = buffer_of(&model, &cursor, ColourDepth::TrueColour);
    assert_snapshot("settings", &buffer);
    assert!(!text_of(&buffer).contains(SECRET_TEXT));
    let typing = Cursor {
        selected: 2,
        editing: Some(Editing::new("token".to_owned(), SECRET_TEXT.to_owned())),
        ..Cursor::default()
    };
    let typed = text_of(&buffer_of(&model, &typing, ColourDepth::TrueColour));
    assert!(!typed.contains(SECRET_TEXT), "{typed}");
    assert!(
        typed.contains(&format!("{}_", "\u{2022}".repeat(8))),
        "{typed}"
    );
    let typing_less = Cursor {
        selected: 2,
        editing: Some(Editing::new("token".to_owned(), "ab".to_owned())),
        ..Cursor::default()
    };
    assert_eq!(
        text_of(&buffer_of(&model, &typing_less, ColourDepth::TrueColour)),
        typed,
        "the mask tells nothing of how much was typed"
    );
}

#[test]
fn enter_on_a_number_that_is_not_one_keeps_the_field_open_and_says_why() {
    let home = FixtureHome::lay_out("snapshot-not-a-number");
    let client = client();
    let mut model = model_in(&home, &client);
    open(&mut model, &client, EntryKind::Settings);
    if let Screen::Settings { fields, .. } = &mut model.screen {
        fields[0].declaration.kind = FieldKind::Number;
    }
    let mut cursor = Cursor::default();
    assert_eq!(
        handle(key(KeyCode::Enter), &model, &mut cursor),
        Outcome::Nothing
    );
    assert_eq!(
        handle(key(KeyCode::Enter), &model, &mut cursor),
        Outcome::Nothing
    );
    assert!(
        cursor.editing.is_some(),
        "the field closed on a value it could not take"
    );
    let drawn = text_of(&buffer_of(&model, &cursor, ColourDepth::TrueColour));
    assert!(drawn.contains("hello is not a number"), "{drawn}");
    handle(key(KeyCode::Backspace), &model, &mut cursor);
    let drawn = text_of(&buffer_of(&model, &cursor, ColourDepth::TrueColour));
    assert!(
        !drawn.contains("is not a number"),
        "a changed buffer keeps an old reason: {drawn}"
    );
}

#[test]
fn an_install_in_flight_never_shows_an_action_as_running() {
    let home = FixtureHome::lay_out("snapshot-install-pending");
    let client = client();
    let mut model = model_in(&home, &client);
    let entry = model
        .navigation
        .iter()
        .find(|entry| entry.kind == EntryKind::Action && entry.id == ACTION)
        .cloned()
        .expect("the action is listed");
    model.update(Message::Open(entry), &client);
    model.pending = Some(Pending::Install {
        plugin: "fixture-available".to_owned(),
    });
    let drawn = text_of(&buffer_of(
        &model,
        &Cursor::default(),
        ColourDepth::TrueColour,
    ));
    assert!(!drawn.contains("Running"), "{drawn}");
    assert!(drawn.contains("Not run yet."), "{drawn}");
}

#[test]
fn the_action_screen_equals_its_snapshot() {
    let home = FixtureHome::lay_out("snapshot-action");
    let client = client();
    let mut model = model_in(&home, &client);
    let entry = model
        .navigation
        .iter()
        .find(|entry| entry.kind == EntryKind::Action && entry.id == ACTION)
        .cloned()
        .expect("the action is listed");
    model.update(Message::Open(entry), &client);
    assert!(matches!(
        model.update(Message::Run, &client),
        Command::RunAction(_)
    ));
    model.update(
        Message::Finished(ActionResult::Answered(Tree::Text("hello".to_owned()))),
        &client,
    );
    assert_snapshot(
        "action",
        &buffer_of(&model, &Cursor::default(), ColourDepth::TrueColour),
    );
}

#[test]
fn a_failure_of_several_lines_is_drawn_one_line_beneath_another() {
    let home = FixtureHome::lay_out("snapshot-action-failure");
    let client = client();
    let mut model = model_in(&home, &client);
    let entry = model
        .navigation
        .iter()
        .find(|entry| entry.kind == EntryKind::Action && entry.id == ACTION)
        .cloned()
        .expect("the action is listed");
    model.update(Message::Open(entry), &client);
    assert!(matches!(
        model.update(Message::Run, &client),
        Command::RunAction(_)
    ));
    model.update(
        Message::Finished(ActionResult::Failed(
            "the run failed\nits second line\r\nits third line".to_owned(),
        )),
        &client,
    );
    model.failure = Some("a toast's first line\nits second line".to_owned());
    assert_snapshot(
        "action-failure-lines",
        &buffer_of(&model, &Cursor::default(), ColourDepth::TrueColour),
    );
}

/// A failure longer than half the section's rows is cut to that half, so the screen it reports on stays in view.
#[test]
fn a_long_failure_toast_takes_at_most_half_the_section_and_counts_the_lines_it_cut() {
    let home = FixtureHome::lay_out("snapshot-long-toast");
    let client = client();
    let mut model = model_in(&home, &client);
    let without = text_of(&buffer_of(
        &model,
        &Cursor::default(),
        ColourDepth::TrueColour,
    ));
    model.failure = Some(
        (1..=40)
            .map(|number| format!("line {number}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let with = text_of(&buffer_of(
        &model,
        &Cursor::default(),
        ColourDepth::TrueColour,
    ));
    let rows_without: Vec<&str> = without.lines().collect();
    let rows_with: Vec<&str> = with.lines().collect();
    let inner = usize::from(HEIGHT) - 3;
    let kept = inner - inner / 2;
    assert_eq!(rows_with[1..=kept], rows_without[1..=kept]);
    assert!(rows_with[kept + 1].starts_with("│ line 1 "), "{with}");
    assert!(rows_with[inner - 1].starts_with("│ line 9 "), "{with}");
    assert!(rows_with[inner].starts_with("│ 31 more lines "), "{with}");
}

#[test]
fn the_plugins_screen_equals_its_snapshot() {
    let home = FixtureHome::lay_out("snapshot-plugins");
    let client = client();
    let mut model = model_in(&home, &client);
    model.update(Message::Open(NavigationEntry::plugins_screen()), &client);
    assert!(matches!(model.screen, Screen::Plugins { .. }));
    assert_snapshot(
        "plugins",
        &buffer_of(
            &model,
            &Cursor {
                selected: 1,
                editing: None,
                ..Cursor::default()
            },
            ColourDepth::TrueColour,
        ),
    );
}

#[test]
fn with_no_colour_the_buffer_carries_no_colour_and_the_selected_row_still_reads() {
    let home = FixtureHome::lay_out("snapshot-no-colour");
    let client = client();
    let model = model_in(&home, &client);
    let buffer = buffer_of(&model, &Cursor::default(), ColourDepth::None);
    for cell in buffer.content() {
        assert_eq!((cell.fg, cell.bg), (Color::Reset, Color::Reset), "{cell:?}");
    }
    assert!(text_of(&buffer).contains("\u{203a} "));
    assert_selected_row_reversed_and_bold(&buffer, SELECTED_NAVIGATION_ROW);
}

/// The buffer row the navigation's first entry is drawn on, below the section's frame.
const SELECTED_NAVIGATION_ROW: u16 = 1;

fn assert_selected_row_reversed_and_bold(buffer: &Buffer, row: u16) {
    for column in 1..20 {
        let cell = &buffer[(column, row)];
        assert!(
            cell.modifier.contains(Modifier::REVERSED) && cell.modifier.contains(Modifier::BOLD),
            "column {column}: {cell:?}"
        );
    }
}

#[test]
fn at_16_colours_every_cell_is_one_of_the_16() {
    let home = FixtureHome::lay_out("snapshot-16");
    let client = client();
    let model = model_in(&home, &client);
    let buffer = buffer_of(&model, &Cursor::default(), ColourDepth::Ansi16);
    for cell in buffer.content() {
        for colour in [cell.fg, cell.bg] {
            assert!(
                !matches!(colour, Color::Rgb(..) | Color::Indexed(_)),
                "{cell:?}"
            );
        }
    }
    assert_selected_row_reversed_and_bold(&buffer, SELECTED_NAVIGATION_ROW);
    let background =
        themed(Scheme::Dark, None).terminal_colour(Role::Background, ColourDepth::Ansi16);
    for column in 1..WIDTH - 1 {
        assert_eq!(
            Some(buffer[(column, SELECTED_NAVIGATION_ROW)].bg),
            background,
            "column {column}: at 16 colours the selection is reversed, never painted"
        );
    }
}

#[test]
fn keys_open_a_screen_type_into_a_field_and_come_back() {
    let home = FixtureHome::lay_out("snapshot-keys");
    let client = client();
    let mut model = model_in(&home, &client);
    let mut cursor = Cursor::default();
    let settings_row = navigation_rows(&model)
        .iter()
        .position(|entry| entry.kind == EntryKind::Settings)
        .expect("a settings row");
    for _ in 0..settings_row {
        assert_eq!(
            handle(key(KeyCode::Down), &model, &mut cursor),
            Outcome::Nothing
        );
    }
    let Outcome::Send(open) = handle(key(KeyCode::Enter), &model, &mut cursor) else {
        panic!("enter opens nothing");
    };
    model.update(open, &client);
    cursor = Cursor::default();
    assert!(matches!(model.screen, Screen::Settings { .. }));
    assert_eq!(
        handle(key(KeyCode::Enter), &model, &mut cursor),
        Outcome::Nothing
    );
    assert_eq!(
        cursor
            .editing
            .as_ref()
            .map(|editing| editing.buffer.as_str()),
        Some("hello")
    );
    handle(key(KeyCode::Char('!')), &model, &mut cursor);
    let Outcome::Send(edit) = handle(key(KeyCode::Enter), &model, &mut cursor) else {
        panic!("enter keeps nothing");
    };
    assert_eq!(
        edit,
        Message::Edit {
            field: "greeting".to_owned(),
            value: Redacted(Tree::Text("hello!".to_owned()))
        }
    );
    assert_eq!(
        handle(key(KeyCode::Char('s')), &model, &mut cursor),
        Outcome::Send(Message::Save)
    );
    assert_eq!(
        handle(key(KeyCode::Esc), &model, &mut cursor),
        Outcome::Send(Message::Back)
    );
}

#[test]
fn in_truecolour_the_selected_row_lies_on_the_selection_role_and_the_rest_on_the_background() {
    let home = FixtureHome::lay_out("snapshot-truecolour");
    let client = client();
    let model = model_in(&home, &client);
    let buffer = buffer_of(
        &model,
        &Cursor {
            selected: 1,
            editing: None,
            ..Cursor::default()
        },
        ColourDepth::TrueColour,
    );
    let theme = themed(Scheme::Dark, None);
    let colour = |role: Role| {
        theme
            .terminal_colour(role, ColourDepth::TrueColour)
            .unwrap()
    };
    let selected_row = 2;
    for column in 1..WIDTH - 1 {
        assert_eq!(
            buffer[(column, selected_row)].bg,
            colour(Role::Selection),
            "column {column}"
        );
        assert_eq!(
            buffer[(column, selected_row + 1)].bg,
            colour(Role::Background),
            "column {column}"
        );
    }
    assert_eq!(buffer[(0, 0)].fg, colour(Role::Border));
}

#[test]
fn the_debug_output_of_the_terminal_s_state_never_shows_what_was_typed() {
    let cursor = Cursor {
        selected: 2,
        editing: Some(Editing::new("token".to_owned(), SECRET_TEXT.to_owned())),
        ..Cursor::default()
    };
    let printed = format!("{cursor:?} {:?}", cursor.editing);
    assert!(!printed.contains(SECRET_TEXT), "{printed}");
    assert!(printed.contains("token"), "{printed}");
}

#[test]
fn an_empty_home_equals_its_snapshot_and_the_selection_lies_on_its_one_row() {
    let home = FixtureHome::lay_out("snapshot-empty");
    let client = client();
    let mut session = home.session(&client);
    session.plugins.clear();
    let model = Model::open(&client, session).expect("the model opens");
    let buffer = buffer_of(&model, &Cursor::default(), ColourDepth::TrueColour);
    assert_snapshot("empty-home", &buffer);
    let selection = themed(Scheme::Dark, None)
        .terminal_colour(Role::Selection, ColourDepth::TrueColour)
        .unwrap();
    let selected_rows: Vec<u16> = (0..HEIGHT)
        .filter(|row| buffer[(1, *row)].bg == selection)
        .collect();
    let plugins_row = (0..HEIGHT)
        .find(|row| {
            (0..WIDTH)
                .map(|column| buffer[(column, *row)].symbol())
                .collect::<String>()
                .contains("Plugins")
        })
        .expect("the Plugins row is drawn");
    assert_eq!(selected_rows, vec![plugins_row]);
}

#[test]
fn an_action_c_ran_shows_its_result_and_a_failing_one_its_failure() {
    let home = FixtureHome::lay_out_with_actions("terminal-ran");
    let client = client();
    let drawn = |action: &str| {
        text_of(&buffer_of(
            &home.ran(&client, action),
            &Cursor::default(),
            ColourDepth::TrueColour,
        ))
    };
    let answered = drawn(ACTION);
    assert!(
        answered.contains("Result") && answered.contains("hello"),
        "{answered}"
    );
    let failed = drawn(FAILING_ACTION);
    assert!(
        failed.contains("Failed") && failed.contains(FAILURE),
        "{failed}"
    );
}

#[test]
fn a_running_action_is_cancelled_with_c_and_its_cancel_equals_its_snapshot() {
    let home = FixtureHome::lay_out("snapshot-action-cancelled");
    let client = client();
    let mut model = model_in(&home, &client);
    let entry = model
        .navigation
        .iter()
        .find(|entry| entry.kind == EntryKind::Action && entry.id == ACTION)
        .cloned()
        .expect("the action is listed");
    model.update(Message::Open(entry), &client);
    let mut cursor = Cursor::default();
    assert_eq!(
        handle(key(KeyCode::Char('c')), &model, &mut cursor),
        Outcome::Nothing
    );
    assert!(matches!(
        model.update(Message::Run, &client),
        Command::RunAction(_)
    ));
    assert_snapshot(
        "action-running",
        &buffer_of(&model, &cursor, ColourDepth::TrueColour),
    );
    assert_eq!(
        handle(key(KeyCode::Char('c')), &model, &mut cursor),
        Outcome::Send(Message::Cancel)
    );
    model.update(
        Message::Finished(ActionResult::Cancelled(
            "the action was cancelled".to_owned(),
        )),
        &client,
    );
    assert_snapshot(
        "action-cancelled",
        &buffer_of(&model, &cursor, ColourDepth::TrueColour),
    );
}
