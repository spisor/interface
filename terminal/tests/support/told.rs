//! A program in memory: it says of each page what it was given, writes down what it hears, and is walked through on a
//! drawn screen without a terminal.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::time::Duration;

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use terminal_pages::canvas::{Canvas, Put};
use terminal_pages::paint::Painter;
use terminal_pages::refused::Refused;
use terminal_pages::sheet::Sheet;
use terminal_pages::theme::{ColourDepth, Scheme, Theme};
use terminal_pages::walk::{Asked, Ending, Program, walk};

/// What the program does when it hears something, beside writing it down.
type Then = Box<dyn Fn(&str, &Asked)>;

pub struct Told {
    sheets: RefCell<HashMap<String, VecDeque<Sheet>>>,
    /// `row:key` for each choice and `field=value` for each value, with `page/` before it on a page with a name.
    pub heard: RefCell<Vec<String>>,
    pub left: RefCell<Vec<String>>,
    then: Then,
    /// What the program draws into its areas.
    drawing: RefCell<Vec<Put>>,
    /// Each area it was asked to draw, with its size.
    pub drew: RefCell<Vec<String>>,
    asked: Asked,
}

impl Told {
    /// A program of one page, which says each sheet in turn and the last one from then on.
    pub fn new(sheets: impl IntoIterator<Item = Sheet>) -> Told {
        Told {
            sheets: RefCell::default(),
            heard: RefCell::default(),
            left: RefCell::default(),
            then: Box::new(|_, _| {}),
            drawing: RefCell::default(),
            drew: RefCell::default(),
            asked: Asked::default(),
        }
        .with("", sheets)
    }

    pub fn with(self, page: &str, sheets: impl IntoIterator<Item = Sheet>) -> Told {
        let sheets = sheets.into_iter().collect();
        self.sheets.borrow_mut().insert(page.to_owned(), sheets);
        self
    }

    pub fn then(self, then: impl Fn(&str, &Asked) + 'static) -> Told {
        Told {
            then: Box::new(then),
            ..self
        }
    }

    pub fn drawing(self, drawing: Vec<Put>) -> Told {
        self.drawing.replace(drawing);
        self
    }

    pub fn say(&self, page: &str, sheet: Sheet) {
        let sheets = VecDeque::from([sheet]);
        self.sheets.borrow_mut().insert(page.to_owned(), sheets);
    }

    fn hear(&self, page: &str, what: String) {
        let heard = if page.is_empty() {
            what
        } else {
            format!("{page}/{what}")
        };
        (self.then)(&heard, &self.asked);
        self.heard.borrow_mut().push(heard);
    }

    /// Walks through the pages while `events` come, each followed by a pause as one of a hand's is, then ends the walk.
    pub fn walk(
        &self,
        size: (u16, u16),
        events: Vec<Event>,
        painter: &Painter,
    ) -> (Terminal<TestBackend>, Result<Ending, Refused>) {
        let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).expect("a terminal");
        let mut events: VecDeque<Event> = events.into();
        let mut is_pause = true;
        let ending = walk(
            &mut terminal,
            &mut |_: Duration| {
                is_pause = !is_pause;
                if is_pause {
                    return Ok(None);
                }
                let next = events.pop_front();
                if next.is_none() {
                    self.asked.end(Ending::Asked(5));
                }
                Ok(next)
            },
            painter,
            "Orchard",
            "",
            self,
            &self.asked,
        );
        (terminal, ending)
    }

    /// What is drawn once `keys` were pressed, in no colour.
    pub fn after(&self, size: (u16, u16), keys: &[KeyCode]) -> String {
        let events = keys.iter().copied().map(press).collect();
        let (terminal, ending) = self.walk(size, events, &painter(ColourDepth::None));
        assert_eq!(ending, Ok(Ending::Asked(5)));
        drawn(&terminal)
    }
}

impl Program for Told {
    fn tell(&self, page: &str) -> Result<Sheet, Refused> {
        (self.then)(&format!("tell {page}"), &self.asked);
        let mut sheets = self.sheets.borrow_mut();
        let sheets = sheets
            .get_mut(page)
            .unwrap_or_else(|| panic!("no page is called `{page}`"));
        if sheets.len() > 1 {
            return Ok(sheets.pop_front().expect("one is there"));
        }
        Ok(sheets.front().expect("one is there").clone())
    }

    fn chosen(&self, page: &str, row: &str, key: &str) -> Result<(), Refused> {
        self.hear(page, format!("{row}:{key}"));
        Ok(())
    }

    fn filled(&self, page: &str, field: &str, value: &str) -> Result<(), Refused> {
        self.hear(page, format!("{field}={value}"));
        Ok(())
    }

    fn draw(&self, _: &str, area: &str, canvas: &mut Canvas) -> Result<(), Refused> {
        let size = format!("{area} {}x{}", canvas.columns(), canvas.lines());
        self.drew.borrow_mut().push(size);
        for put in self.drawing.borrow().iter() {
            canvas.put(put.clone());
        }
        Ok(())
    }

    fn left(&self, page: &str) -> Result<(), Refused> {
        self.left.borrow_mut().push(page.to_owned());
        Ok(())
    }
}

pub fn painter(depth: ColourDepth) -> Painter {
    Painter {
        theme: Theme::of_the_terminal(Scheme::Dark),
        depth,
    }
}

pub fn press(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

pub fn typed(text: &str) -> Vec<KeyCode> {
    text.chars().map(KeyCode::Char).collect()
}

pub fn drawn(terminal: &Terminal<TestBackend>) -> String {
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

pub fn assert_snapshot(name: &str, drawn: &str) {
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
