//! The walk through a program's pages: draws what stands on them, hears the keys, and tells the program what was chosen.

use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ratatui::Terminal;
use ratatui::backend::Backend;

use crate::draw::draw;
use crate::keys::{Outcome, handle};
use crate::paint::Painter;
use crate::paste::{Arrivals, Arrived, Source};
use crate::refused::Refused;
use crate::sheet::{Cursor, Sheet};

/// How long nothing may happen before what another thread asked for is looked at.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// A page of a program, called only from the thread the walk runs on.
pub trait Page {
    /// What stands on the page now, or why that cannot be said.
    fn tell(&self) -> Result<Sheet, Refused>;
    /// `key` was pressed with the cursor on `row`.
    fn chosen(&self, row: &str, key: &str) -> Result<(), Refused>;
}

/// Why a walk ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// The user left.
    Left,
    /// The program asked for it, with a number of its own.
    Asked(u32),
    /// A signal came that ends the program.
    Signal(u32),
}

/// What any thread may ask of a walk.
#[derive(Debug, Default)]
pub struct Asked {
    changed: AtomicBool,
    ending: Mutex<Option<Ending>>,
}

impl Asked {
    /// The page is told anew.
    pub fn change(&self) {
        self.changed.store(true, Ordering::Release);
    }

    /// The walk ends; the first to ask says why.
    pub fn end(&self, ending: Ending) {
        self.ending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(ending);
    }

    fn ending(&self) -> Option<Ending> {
        self.ending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

/// Walks through `page` until the user leaves or somebody asks for the end. The frame is drawn before the page is asked
/// for the first time, so a page that takes long to say what stands on it is seen to be there.
pub fn walk<B: Backend>(
    terminal: &mut Terminal<B>,
    source: &mut Source,
    painter: &Painter,
    name: &str,
    page: &dyn Page,
    asked: &Asked,
) -> Result<Ending, Refused> {
    let mut sheet = Sheet::default();
    let mut cursor = Cursor::default();
    let mut arrivals = Arrivals::new(cfg!(windows));
    asked.change();
    loop {
        terminal
            .draw(|frame| draw(frame, painter, name, &sheet, &mut cursor))
            .map_err(|error| {
                Refused::of_the_terminal(format!("the terminal could not be drawn: {error}"))
            })?;
        if let Some(ending) = asked.ending() {
            return Ok(ending);
        }
        if asked.changed.swap(false, Ordering::AcqRel) {
            sheet = page.tell()?;
            cursor.follow(&sheet);
            continue;
        }
        let arrived = arrivals.next(LOOK_AGAIN, source).map_err(|error| {
            Refused::of_the_terminal(format!("the terminal's events could not be read: {error}"))
        })?;
        let Some(Arrived::Key(key)) = arrived else {
            continue;
        };
        match handle(&key, &sheet, &mut cursor) {
            Outcome::Nothing => {}
            Outcome::Back | Outcome::Leave => return Ok(Ending::Left),
            Outcome::Chosen { row, key } => {
                page.chosen(&row, &key)?;
                asked.change();
            }
        }
    }
}
