//! The walk through a program's pages: draws what stands on them, hears the keys, and tells the program what was chosen.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ratatui::Terminal;
use ratatui::backend::Backend;

use crate::canvas::Canvas;
use crate::draw::draw;
use crate::keys::{Outcome, handle};
use crate::open::{Filled, Open};
use crate::paint::{AROUND_THE_LINES, Painter};
use crate::paste::{Arrivals, Arrived, Source};
use crate::refused::Refused;
use crate::sheet::{Area, Sheet};
use crate::stage::has_pastes_as_keys;
use crate::typing::wipe;

/// How long nothing may happen before what another thread asked for is looked at.
const LOOK_AGAIN: Duration = Duration::from_millis(50);
/// How often pages may send each other on before the user did anything.
const MOST_MOVES: usize = 100;

/// A program with pages, each known by a name of the program's own. It is called only from the thread the walk is on.
pub trait Program {
    /// What stands on the page now, or why that cannot be said.
    fn tell(&self, page: &str) -> Result<Sheet, Refused>;
    /// `key` was pressed with the cursor on `row`.
    fn chosen(&self, page: &str, row: &str, key: &str) -> Result<(), Refused>;
    /// The user gave `field` a value.
    fn filled(&self, page: &str, field: &str, value: &str) -> Result<(), Refused>;
    /// The program fills `area`, which has the size of `canvas`.
    fn draw(&self, page: &str, area: &str, canvas: &mut Canvas) -> Result<(), Refused>;
    /// The page is open no more.
    fn left(&self, page: &str) -> Result<(), Refused>;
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

/// Where the program sends the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Move {
    /// To a page over the present one, or back to it where it is open already.
    Go(String),
    Back,
}

/// What a program asks of a walk, from any thread.
#[derive(Debug, Default)]
pub struct Asked {
    changed: AtomicBool,
    is_drawn_over: AtomicBool,
    ending: Mutex<Option<Ending>>,
    moves: Mutex<VecDeque<Move>>,
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Asked {
    /// The page is told anew.
    pub fn change(&self) {
        self.changed.store(true, Ordering::Release);
    }

    /// Another program drew on the terminal, so nothing of what is drawn stands there any more.
    pub fn was_drawn_over(&self) {
        self.is_drawn_over.store(true, Ordering::Release);
    }

    /// The walk ends. A signal says why whatever else was asked, since it ends the program; else the first to ask does.
    pub fn end(&self, ending: Ending) {
        let mut asked = held(&self.ending);
        if asked.is_none() || matches!(ending, Ending::Signal(_)) {
            *asked = Some(ending);
        }
    }

    /// The signal that came, whatever else was asked.
    pub fn a_signal(&self) -> Option<Ending> {
        self.ending()
            .filter(|ending| matches!(ending, Ending::Signal(_)))
    }

    pub fn is_ending(&self) -> bool {
        held(&self.ending).is_some()
    }

    /// Why the walk is to end, none while it is not.
    pub fn ending(&self) -> Option<Ending> {
        held(&self.ending).take()
    }

    /// The user is sent there once the page that asks for it was heard.
    pub fn send(&self, to: Move) {
        held(&self.moves).push_back(to);
    }

    fn next_move(&self) -> Option<Move> {
        held(&self.moves).pop_front()
    }
}

struct Walk<'a> {
    name: &'a str,
    program: &'a dyn Program,
    asked: &'a Asked,
    /// The pages that are open, the one seen last.
    open: Vec<Open>,
    /// How often the program sent the user on since a key was pressed.
    moves: usize,
}

impl Walk<'_> {
    fn seen(&mut self) -> &mut Open {
        self.open.last_mut().expect("the first page stays open")
    }

    /// The title of the page seen: the program's name with the first page's own title behind it, or with those of the
    /// pages above the first.
    fn path(&self) -> String {
        let title = |open: &Open| open.sheet.title.clone();
        if let [first] = self.open.as_slice() {
            return [self.name.to_owned(), title(first)]
                .join(" ")
                .trim()
                .to_owned();
        }
        let above = self.open[1..].iter().map(title);
        std::iter::once(self.name.to_owned())
            .chain(above)
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" / ")
    }

    /// Closes the page seen; whether one is left.
    fn leave(&mut self) -> Result<bool, Refused> {
        if self.open.len() == 1 {
            return Ok(false);
        }
        if let Some(left) = self.open.pop() {
            self.program.left(&left.name)?;
        }
        self.asked.change();
        Ok(true)
    }

    fn go(&mut self, name: String) -> Result<(), Refused> {
        self.seen().is_the_users();
        self.seen().all_keys = None;
        if let Some(place) = self.open.iter().position(|open| open.name == name) {
            while self.open.len() > place + 1 {
                self.leave()?;
            }
        } else {
            self.open.push(Open::new(name));
        }
        self.asked.change();
        Ok(())
    }

    /// Goes where the program sent the user; whether a page is left open.
    fn follow(&mut self) -> Result<bool, Refused> {
        if held(&self.asked.moves).is_empty() {
            self.moves = 0;
        }
        while let Some(to) = self.asked.next_move() {
            let from = self.seen().name.clone();
            let is_open = match to {
                Move::Go(name) => self.go(name).map(|()| true)?,
                Move::Back => self.leave()?,
            };
            if !is_open {
                return Ok(false);
            }
            self.seen().was_told(false);
            self.moves += 1;
            if self.moves > MOST_MOVES {
                let to = &self.seen().name;
                return Err(Refused::new(
                    format!("the pages \"{from}\" and \"{to}\" send the user back and forth"),
                    "send the user on only where the other page does not send them back",
                ));
            }
        }
        Ok(true)
    }

    /// Has the program fill the areas of the page seen, where it was told anew or the window has another width.
    fn draw_areas(&mut self, width: usize) -> Result<(), Refused> {
        let columns = width.saturating_sub(AROUND_THE_LINES);
        let (program, asked) = (self.program, self.asked);
        let seen = self.seen();
        if seen.drawn_for == Some(columns) {
            return Ok(());
        }
        let areas: Vec<Area> = seen.sheet.areas().cloned().collect();
        seen.canvases.clear();
        seen.drawn_for = Some(columns);
        if columns == 0 {
            return Ok(());
        }
        for Area { id, lines } in areas {
            let mut canvas = Canvas::new(columns, lines);
            program.draw(&seen.name, &id, &mut canvas)?;
            seen.canvases.push((id, canvas));
            if asked.is_ending() {
                break;
            }
        }
        Ok(())
    }

    fn tell(&mut self) -> Result<bool, Refused> {
        let name = self.seen().name.clone();
        let sheet = self.program.tell(&name)?;
        self.seen().tell(sheet);
        self.follow()
    }

    /// Hands the program what the user did; whether a page is left open.
    fn hand_over(&mut self, filled: Option<Filled>, outcome: Outcome) -> Result<bool, Refused> {
        let page = self.seen().name.clone();
        if let Some(filled) = filled {
            self.program.filled(&page, &filled.field, &filled.value)?;
            self.seen().was_told(false);
            self.asked.change();
            if self.asked.is_ending() {
                return Ok(true);
            }
        }
        match outcome {
            Outcome::Nothing => {}
            Outcome::Leave => return Ok(false),
            Outcome::Back => {
                if !self.leave()? {
                    return Ok(false);
                }
            }
            Outcome::Chosen { row, key } => {
                self.program.chosen(&page, &row, &key)?;
                self.seen().was_told(true);
                self.asked.change();
            }
        }
        self.follow()
    }

    /// Walks until the user leaves or somebody asks for the end. The frame is drawn before a page is asked for the first
    /// time, so one that takes long to say what stands on it is seen to be there.
    fn go_on<B: Backend>(
        &mut self,
        terminal: &mut Terminal<B>,
        source: &mut Source,
        painter: &Painter,
    ) -> Result<Ending, Refused> {
        let mut arrivals = Arrivals::new(has_pastes_as_keys());
        self.asked.change();
        let mut was_told = false;
        let mut drawn_at = None;
        loop {
            if let Some(ending) = self.asked.ending() {
                return Ok(ending);
            }
            // A page is seen to be there before it is asked for the first time. Later it is asked first, or what the
            // user changed would be seen as it was once more. A key is looked for between two tellings, or a page that
            // always changes would never hear one.
            if !was_told
                && self.seen().was_drawn
                && self.asked.changed.swap(false, Ordering::AcqRel)
            {
                if !self.tell()? {
                    return Ok(Ending::Left);
                }
                was_told = true;
                continue;
            }
            let not_drawn = |error: B::Error| {
                Refused::of_the_terminal(format!("the terminal could not be drawn: {error}"))
            };
            let size = terminal.size().map_err(not_drawn)?;
            if self.asked.is_drawn_over.swap(false, Ordering::AcqRel) {
                terminal.resize(size.into()).map_err(not_drawn)?;
                drawn_at = None;
            }
            // Nothing is drawn while nothing happens.
            if was_told || drawn_at != Some(size) {
                self.draw_areas(size.width.into())?;
                if self.asked.is_ending() {
                    continue;
                }
                let (path, is_first) = (self.path(), self.open.len() == 1);
                let seen = self.seen();
                let is_new = !std::mem::replace(&mut seen.was_drawn, true);
                terminal
                    .draw(|frame| draw(frame, painter, &path, is_first, seen))
                    .map_err(not_drawn)?;
                drawn_at = Some(size);
                if is_new && !was_told {
                    continue;
                }
            }
            was_told = false;
            let wait = if self.asked.changed.load(Ordering::Acquire) {
                Duration::ZERO
            } else {
                LOOK_AGAIN
            };
            let arrived = arrivals.next(wait, source).map_err(|error| {
                Refused::of_the_terminal(format!(
                    "the terminal's events could not be read: {error}"
                ))
            })?;
            if arrived.is_some() {
                drawn_at = None;
            }
            match arrived {
                Some(Arrived::Key(key)) => {
                    self.seen().is_the_users();
                    let (filled, outcome) = handle(&key, self.seen());
                    if !self.hand_over(filled, outcome)? {
                        return Ok(Ending::Left);
                    }
                }
                Some(Arrived::Paste(mut text)) => {
                    self.seen().is_the_users();
                    self.seen().paste(&text);
                    wipe(&mut text);
                }
                Some(Arrived::Other) | None => {}
            }
        }
    }
}

/// Walks through the program's pages, `first` the first of them. Each page that was open is left in the end, the one
/// seen first.
pub fn walk<B: Backend>(
    terminal: &mut Terminal<B>,
    source: &mut Source,
    painter: &Painter,
    name: &str,
    first: &str,
    program: &dyn Program,
    asked: &Asked,
) -> Result<Ending, Refused> {
    held(&asked.moves).clear();
    let mut walk = Walk {
        name,
        program,
        asked,
        open: vec![Open::new(first.to_owned())],
        moves: 0,
    };
    let mut ended = walk.go_on(terminal, source, painter);
    while let Some(open) = walk.open.pop() {
        let left = program.left(&open.name);
        ended = ended.and_then(|ending| left.map(|()| ending));
    }
    ended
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
