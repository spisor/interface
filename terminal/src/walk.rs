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

    /// The walk ends. A signal says why whatever else was asked, since it ends the program; else the first to ask does.
    pub fn end(&self, ending: Ending) {
        let mut asked = self.ending.lock().unwrap_or_else(PoisonError::into_inner);
        if asked.is_none() || matches!(ending, Ending::Signal(_)) {
            *asked = Some(ending);
        }
    }

    /// Why the walk is to end, none while it is not.
    pub fn ending(&self) -> Option<Ending> {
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
        if let Some(ending) = asked.ending() {
            return Ok(ending);
        }
        terminal
            .draw(|frame| draw(frame, painter, name, &sheet, &mut cursor))
            .map_err(|error| {
                Refused::of_the_terminal(format!("the terminal could not be drawn: {error}"))
            })?;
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

#[cfg(test)]
mod tests {
    use super::{Asked, Ending};

    #[test]
    fn a_signal_is_told_whatever_else_was_asked_and_the_first_of_the_rest() {
        let asked = Asked::default();
        asked.end(Ending::Asked(5));
        asked.end(Ending::Left);
        assert_eq!(asked.ending(), Some(Ending::Asked(5)));
        asked.end(Ending::Asked(5));
        asked.end(Ending::Signal(15));
        asked.end(Ending::Left);
        assert_eq!(asked.ending(), Some(Ending::Signal(15)));
    }
}
