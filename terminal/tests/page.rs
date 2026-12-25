//! Pages as they are drawn, and what the keys do on them, without a terminal.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::Path;
use std::time::Duration;

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Color, Modifier};
use terminal_pages::paint::Painter;
use terminal_pages::refused::Refused;
use terminal_pages::sheet::{Key, Part, Row, Sheet};
use terminal_pages::theme::{ColourDepth, Role, Scheme, Theme};
use terminal_pages::walk::{Asked, Ending, Page, walk};

const WIDE: u16 = 80;
const NARROW: u16 = 50;

fn row(id: Option<&str>, label: &str, detail: &str, role: Role) -> Part {
    Part::Row(Row {
        id: id.map(str::to_owned),
        label: label.to_owned(),
        detail: detail.to_owned(),
        role,
    })
}

fn key(name: &str, label: &str) -> Key {
    Key {
        name: name.to_owned(),
        label: label.to_owned(),
    }
}

/// An invented application's first page.
fn orchard() -> Sheet {
    Sheet {
        title: "2.1".to_owned(),
        beside: "~/projects/orchard   main".to_owned(),
        parts: vec![
            Part::Text {
                text: "Water for the trees until 14 February. The pump was looked at two minutes ago and runs."
                    .to_owned(),
                role: Role::TextMuted,
            },
            row(Some("start"), "Start", "the pump, at once", Role::TextMuted),
            row(Some("trees"), "Trees", "3 open, 1 waits for you", Role::WarningText),
            row(None, "Water", "low", Role::DangerText),
            row(
                Some("harvest"),
                "Harvest",
                "14 baskets, one of them with an error that takes more than one line to be told whole",
                Role::Text,
            ),
        ],
        keys: vec![key("enter", "open"), key("s", "start"), key("?", "help")],
    }
}

/// Pages that say what they are given and write down what was chosen.
struct Told {
    sheets: RefCell<VecDeque<Sheet>>,
    heard: RefCell<Vec<String>>,
}

impl Told {
    fn new(sheets: impl IntoIterator<Item = Sheet>) -> Told {
        Told {
            sheets: RefCell::new(sheets.into_iter().collect()),
            heard: RefCell::default(),
        }
    }
}

impl Page for Told {
    fn tell(&self) -> Result<Sheet, Refused> {
        let mut sheets = self.sheets.borrow_mut();
        if sheets.len() > 1 {
            return Ok(sheets.pop_front().expect("one is there"));
        }
        Ok(sheets.front().expect("one is there").clone())
    }

    fn chosen(&self, row: &str, key: &str) -> Result<(), Refused> {
        self.heard.borrow_mut().push(format!("{row}:{key}"));
        Ok(())
    }
}

fn painter(depth: ColourDepth) -> Painter {
    Painter {
        theme: Theme::of_the_terminal(Scheme::Dark),
        depth,
    }
}

fn press(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

/// Walks through `page` while `keys` are pressed, then leaves, and answers the last thing drawn.
fn walked(page: &Told, width: u16, keys: Vec<Event>, painter: &Painter) -> Terminal<TestBackend> {
    let mut terminal = Terminal::new(TestBackend::new(width, 16)).expect("a terminal");
    let asked = Asked::default();
    let mut keys: VecDeque<Event> = keys.into();
    // Each key is followed by a pause, as one typed by hand is.
    let mut is_pause = true;
    let ending = walk(
        &mut terminal,
        &mut |_: Duration| {
            is_pause = !is_pause;
            if is_pause {
                return Ok(None);
            }
            let next = keys.pop_front();
            if next.is_none() {
                asked.end(Ending::Asked(5));
            }
            Ok(next)
        },
        painter,
        "Orchard",
        page,
        &asked,
    );
    assert_eq!(ending, Ok(Ending::Asked(5)));
    terminal
}

fn drawn(terminal: &Terminal<TestBackend>) -> String {
    let buffer = terminal.backend().buffer();
    let width = usize::from(buffer.area.width);
    buffer
        .content
        .chunks(width)
        .map(|line| {
            let line: String = line.iter().map(|cell| cell.symbol()).collect();
            line.trim_end().to_owned() + "\n"
        })
        .collect()
}

fn assert_snapshot(name: &str, drawn: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("snapshots")
        .join(name);
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(&path, drawn).expect("the snapshot is written");
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(drawn, expected.replace('\r', ""), "{}", path.display());
}

#[test]
fn a_page_in_a_wide_and_in_a_narrow_window() {
    let page = Told::new([orchard()]);
    let painter = painter(ColourDepth::None);
    for (name, width) in [("page.txt", WIDE), ("page-narrow.txt", NARROW)] {
        let terminal = walked(&page, width, vec![press(KeyCode::Down)], &painter);
        assert_snapshot(name, &drawn(&terminal));
    }
}

#[test]
fn a_row_is_chosen_with_enter_or_a_key_of_the_page_s_and_what_only_tells_is_passed_over() {
    let page = Told::new([orchard()]);
    let keys = [
        KeyCode::Down,
        KeyCode::Down,
        KeyCode::Enter,
        KeyCode::Char('s'),
        KeyCode::Char('S'),
        KeyCode::Up,
        KeyCode::Char('?'),
        KeyCode::Home,
        KeyCode::Enter,
        KeyCode::End,
        KeyCode::Down,
        KeyCode::Enter,
    ];
    walked(
        &page,
        WIDE,
        keys.map(press).into(),
        &painter(ColourDepth::None),
    );
    assert_eq!(
        *page.heard.borrow(),
        [
            "harvest:enter",
            "harvest:s",
            "trees:?",
            "start:enter",
            "harvest:enter"
        ]
    );
}

#[test]
fn the_cursor_stays_on_its_row_when_the_page_changes() {
    let mut without_start = orchard();
    without_start.parts.remove(1);
    let mut without_trees = without_start.clone();
    without_trees.parts.remove(1);
    let page = Told::new([orchard(), without_start, without_trees]);
    let keys = [
        KeyCode::Down,
        KeyCode::Enter,
        KeyCode::Enter,
        KeyCode::Enter,
    ];
    walked(
        &page,
        WIDE,
        keys.map(press).into(),
        &painter(ColourDepth::None),
    );
    assert_eq!(
        *page.heard.borrow(),
        ["trees:enter", "trees:enter", "harvest:enter"]
    );
}

#[test]
fn a_page_without_a_row_to_choose_hears_its_own_keys_and_no_enter() {
    let mut told_only = orchard();
    told_only.parts.truncate(1);
    told_only.keys.remove(0);
    let page = Told::new([told_only]);
    let keys = [KeyCode::Enter, KeyCode::Down, KeyCode::Char('s')];
    walked(
        &page,
        WIDE,
        keys.map(press).into(),
        &painter(ColourDepth::None),
    );
    assert_eq!(*page.heard.borrow(), [":s"]);
}

#[test]
fn esc_and_control_c_leave_and_a_page_may_take_esc_for_itself() {
    let ended = |sheet: Sheet, event: Event| {
        let page = Told::new([sheet]);
        let mut events = VecDeque::from([Some(event), None]);
        let asked = Asked::default();
        let mut terminal = Terminal::new(TestBackend::new(WIDE, 16)).expect("a terminal");
        let ending = walk(
            &mut terminal,
            &mut |_: Duration| {
                let next = events.pop_front();
                if next.is_none() {
                    asked.end(Ending::Asked(5));
                }
                Ok(next.flatten())
            },
            &painter(ColourDepth::None),
            "Orchard",
            &page,
            &asked,
        );
        (ending, page.heard.into_inner())
    };
    let control_c = Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert_eq!(
        ended(orchard(), press(KeyCode::Esc)),
        (Ok(Ending::Left), vec![])
    );
    let mut takes_esc = orchard();
    takes_esc.keys.push(key("esc", "back"));
    takes_esc.keys.push(key("c", "continue"));
    let (ending, heard) = ended(takes_esc.clone(), press(KeyCode::Esc));
    assert_eq!(
        (ending, heard),
        (Ok(Ending::Asked(5)), vec!["start:esc".to_owned()])
    );
    assert_eq!(ended(takes_esc, control_c), (Ok(Ending::Left), vec![]));
}

#[test]
fn a_page_drawn_without_a_theme_takes_the_terminal_s_own_colours_and_none_without_colour() {
    let page = Told::new([orchard()]);
    let terminal = walked(&page, WIDE, Vec::new(), &painter(ColourDepth::TrueColour));
    let cells = &terminal.backend().buffer().content;
    let start = cells
        .iter()
        .find(|cell| cell.symbol() == "S")
        .expect("the first row is drawn");
    assert!(start.modifier.contains(Modifier::BOLD | Modifier::REVERSED));
    assert!(cells.iter().any(|cell| cell.fg == Color::Yellow));
    assert!(cells.iter().all(|cell| cell.bg == Color::Reset));
    let terminal = walked(&page, WIDE, Vec::new(), &painter(ColourDepth::None));
    let cells = &terminal.backend().buffer().content;
    assert!(cells.iter().all(|cell| cell.fg == Color::Reset));
}

fn long_text(what: &str) -> Part {
    let lines: Vec<String> = (1..=40).map(|line| format!("{what} {line}.")).collect();
    Part::Text {
        text: lines.join("\n"),
        role: Role::Text,
    }
}

fn seen_after(page: &Told, keys: &[KeyCode]) -> String {
    let keys = keys.iter().copied().map(press).collect();
    drawn(&walked(page, WIDE, keys, &painter(ColourDepth::None)))
}

#[test]
fn a_page_without_rows_scrolls_and_never_past_its_ends() {
    let page = Told::new([Sheet {
        parts: vec![long_text("line")],
        ..Sheet::default()
    }]);
    let first = seen_after(&page, &[]);
    assert!(first.contains("line 1.") && !first.contains("line 14."));
    let down = seen_after(&page, &[KeyCode::Down]);
    assert!(down.contains("line 13."), "{down}");
    let last = seen_after(&page, &[KeyCode::End]);
    assert!(
        last.contains("line 40.") && last.contains("line 28."),
        "{last}"
    );
    let past = [KeyCode::PageDown; 9];
    assert_eq!(seen_after(&page, &past), last);
    let back = seen_after(&page, &[&past[..], &[KeyCode::Up]].concat());
    assert!(
        !back.contains("line 40.") && back.contains("line 27."),
        "{back}"
    );
    assert_eq!(seen_after(&page, &[KeyCode::End, KeyCode::Home]), first);
}

#[test]
fn text_around_the_rows_is_reached_and_no_row_out_of_sight_is_chosen() {
    let mut keys = vec![key("d", "take out")];
    keys.push(key("enter", "open"));
    let page = Told::new([Sheet {
        parts: vec![
            long_text("before"),
            row(Some("no"), "No", "", Role::Text),
            row(Some("yes"), "Yes", "", Role::Text),
            long_text("after"),
        ],
        keys,
        ..Sheet::default()
    }]);
    assert!(seen_after(&page, &[]).contains("\u{203a} No"));
    let top = seen_after(&page, &[KeyCode::Home]);
    assert!(top.contains("before 1.") && !top.contains("No"), "{top}");
    let end = seen_after(&page, &[KeyCode::End, KeyCode::End]);
    assert!(end.contains("after 40."), "{end}");
    assert_eq!(*page.heard.borrow(), Vec::<String>::new());
    let returned = seen_after(
        &page,
        &[
            KeyCode::Home,
            KeyCode::Char('d'),
            KeyCode::Enter,
            KeyCode::Enter,
        ],
    );
    assert!(returned.contains("\u{203a} No"), "{returned}");
    assert_eq!(*page.heard.borrow(), [":d", "no:enter"]);
}

#[test]
fn every_window_size_draws() {
    let page = Told::new([orchard()]);
    let painter = painter(ColourDepth::None);
    for height in 1..=8 {
        for width in [1, 3, 10, 60] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a terminal");
            let sheet = page.tell().expect("it says what stands on it");
            let mut cursor = terminal_pages::sheet::Cursor::default();
            cursor.follow(&sheet);
            terminal
                .draw(|frame| {
                    terminal_pages::draw::draw(frame, &painter, "Orchard", &sheet, &mut cursor);
                })
                .expect("it draws");
        }
    }
}
