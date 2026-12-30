//! What the terminal hands over, with a paste taken as one text also where it comes as keys, as an older Windows
//! console gives it. Nothing tells the two apart there, so keys that queued up are taken for a paste.

use std::collections::VecDeque;
use std::io;
use std::time::{Duration, Instant};

use crate::typing::{make_room, wipe};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// How soon after a key the next one follows in a paste, which is sooner than a hand types it.
const NEXT_PASTED: Duration = Duration::from_millis(20);
/// How long what is pasted may pause and still belong to one paste.
const PASTE_PAUSE: Duration = Duration::from_millis(300);
/// From how many characters that came at once they are pasted for sure.
const SURELY_PASTED: usize = 4;
/// How long nothing may come before what was typed or pasted counts as over when the terminal is given back.
const LEAVING_PAUSE: Duration = Duration::from_millis(50);
const LONGEST_LEAVING: Duration = Duration::from_secs(2);
/// What a terminal puts around a paste once it was asked to, and a Windows console hands over as keys like the rest.
const PASTE_BEGINS: &str = "\u{1b}[200~";
const PASTE_ENDS: &str = "\u{1b}[201~";

/// Whether `key` types its character: Control with Alt is how a Windows console tells of AltGr, which types @ or \ on
/// many keyboards.
pub fn types_a_character(key: &KeyEvent) -> bool {
    !key.modifiers.contains(KeyModifiers::CONTROL) || key.modifiers.contains(KeyModifiers::ALT)
}

/// Where events come from: the next one within the time given, none when none came.
pub type Source<'a> = dyn FnMut(Duration) -> io::Result<Option<Event>> + 'a;

/// What the user did.
#[derive(Debug, Clone, PartialEq)]
pub enum Arrived {
    Key(KeyEvent),
    Paste(String),
    /// Something no page has a use for, as a key let go.
    Other,
}

/// A character of what may be a paste, and the key that gave it.
struct Pasted {
    character: char,
    key: KeyEvent,
}

impl Pasted {
    fn is_let_go(&self) -> bool {
        self.key.kind == KeyEventKind::Release
    }
}

/// The terminal's events in their order.
#[derive(Debug)]
pub struct Arrivals {
    /// Asked for every key, since a console may say late that it marks its pastes.
    has_pastes_as_keys: fn() -> bool,
    left_over: VecDeque<Event>,
    pressed: Vec<char>,
}

fn lowercase(character: char) -> char {
    character.to_lowercase().next().unwrap_or(character)
}

/// The character `key` gives where it is part of a paste.
pub(crate) fn typed(key: &KeyEvent) -> Option<char> {
    match key.code {
        KeyCode::Char('j') if key.modifiers == KeyModifiers::CONTROL => Some('\n'),
        KeyCode::Char(character) if types_a_character(key) => Some(character),
        KeyCode::Enter => Some('\n'),
        KeyCode::Tab => Some('\t'),
        KeyCode::Esc => Some('\u{1b}'),
        _ => None,
    }
}

/// What came at once so far. The first keys are kept as they came, since a few are no paste. It is wiped when it goes,
/// for a secret may be in it.
struct Gathered {
    first: Vec<Pasted>,
    count: usize,
    text: String,
}

impl Gathered {
    fn new(pasted: Pasted) -> Gathered {
        let mut gathered = Gathered {
            first: Vec::with_capacity(SURELY_PASTED),
            count: 0,
            text: String::new(),
        };
        gathered.push(pasted);
        gathered
    }

    fn push(&mut self, pasted: Pasted) {
        make_room(&mut self.text, pasted.character.len_utf8());
        self.text.push(pasted.character);
        self.count += 1;
        if self.first.len() < SURELY_PASTED {
            self.first.push(pasted);
        }
    }

    fn arrived(&self) -> Arrived {
        if self.count >= SURELY_PASTED {
            return Arrived::Paste(without_marks(&self.text).to_owned());
        }
        let pressed = || self.first.iter().filter(|pasted| !pasted.is_let_go());
        match pressed().count() {
            0 => Arrived::Other,
            1 => pressed()
                .next()
                .map_or(Arrived::Other, |only| Arrived::Key(only.key)),
            _ => Arrived::Paste(pressed().map(|pasted| pasted.character).collect()),
        }
    }
}

impl Drop for Gathered {
    fn drop(&mut self) {
        wipe(&mut self.text);
        for pasted in &mut self.first {
            let nothing = Pasted {
                character: '\0',
                key: KeyEvent::new(KeyCode::Null, KeyModifiers::NONE),
            };
            // SAFETY: a key of the vector's own, which needs no drop.
            unsafe { std::ptr::write_volatile(pasted, nothing) };
        }
    }
}

/// How long to wait for more of what may be a paste, of which `count` characters came.
pub(crate) fn pause_within(count: usize) -> Duration {
    if count < SURELY_PASTED {
        NEXT_PASTED
    } else {
        PASTE_PAUSE
    }
}

/// How long to wait for more of `text`, none once its end was marked.
fn patience(text: &str) -> Option<Duration> {
    let is_marked = text.starts_with(PASTE_BEGINS) && text.ends_with(PASTE_ENDS);
    (!is_marked).then(|| pause_within(text.chars().count()))
}

fn without_marks(text: &str) -> &str {
    let inner = text.strip_prefix(PASTE_BEGINS).unwrap_or(text);
    inner.strip_suffix(PASTE_ENDS).unwrap_or(inner)
}

impl Arrivals {
    pub fn new(has_pastes_as_keys: fn() -> bool) -> Arrivals {
        Arrivals {
            has_pastes_as_keys,
            left_over: VecDeque::new(),
            pressed: Vec::new(),
        }
    }

    /// What arrives next within `wait`, none when nothing did.
    pub fn next(&mut self, wait: Duration, source: &mut Source) -> io::Result<Option<Arrived>> {
        let arrived = match self.left_over.pop_front() {
            Some(event) => Some(event),
            None => source(wait)?,
        };
        Ok(Some(match arrived {
            None => return Ok(None),
            Some(Event::Paste(text)) => Arrived::Paste(text),
            Some(Event::Key(key)) if (self.has_pastes_as_keys)() => {
                self.pasted_or_typed(key, source)?
            }
            Some(Event::Key(key)) if key.kind == KeyEventKind::Press => Arrived::Key(key),
            Some(_) => Arrived::Other,
        }))
    }

    /// The character `key` gives a paste, none for one that gives none.
    ///
    /// A Windows console pastes what the keyboard has no key for as an Alt key let go, so a character let go that was
    /// never pressed counts; [`Arrivals::pasted_or_typed`] takes it back where only a hand let go of Shift or AltGr first.
    fn pasted_by(&mut self, key: &KeyEvent) -> Option<Pasted> {
        let is_let_go = key.kind == KeyEventKind::Release;
        if let KeyCode::Char(character) = key.code {
            let pressed = lowercase(character);
            let place = self.pressed.iter().position(|one| *one == pressed);
            match (is_let_go, place) {
                (true, Some(place)) => {
                    self.pressed.swap_remove(place);
                    return None;
                }
                (false, None) => self.pressed.push(pressed),
                _ => {}
            }
        } else if is_let_go {
            return None;
        }
        typed(key).map(|character| Pasted {
            character,
            key: *key,
        })
    }

    /// `first` alone when no other character comes with it, else all that came as one paste.
    fn pasted_or_typed(&mut self, first: KeyEvent, source: &mut Source) -> io::Result<Arrived> {
        let Some(pasted) = self.pasted_by(&first) else {
            return Ok(if first.kind == KeyEventKind::Press {
                Arrived::Key(first)
            } else {
                Arrived::Other
            });
        };
        let mut gathered = Gathered::new(pasted);
        while let Some(pasted) = self.more(&gathered.text, source)? {
            gathered.push(pasted);
        }
        Ok(gathered.arrived())
    }

    /// The next character of the paste that holds `text` so far, none once it is over.
    fn more(&mut self, text: &str, source: &mut Source) -> io::Result<Option<Pasted>> {
        let Some(patience) = patience(text) else {
            return Ok(None);
        };
        let began = Instant::now();
        loop {
            let left = patience.saturating_sub(began.elapsed());
            match source(left)? {
                None => return Ok(None),
                Some(Event::Key(key)) => match self.pasted_by(&key) {
                    Some(pasted) => return Ok(Some(pasted)),
                    None if key.kind == KeyEventKind::Press => {
                        self.left_over.push_back(Event::Key(key));
                        return Ok(None);
                    }
                    None => {}
                },
                Some(paste @ Event::Paste(_)) => {
                    self.left_over.push_back(paste);
                    return Ok(None);
                }
                Some(_) => {}
            }
        }
    }
}

/// Drops what still comes, so that no part of a paste reaches the program the terminal goes back to.
pub fn drop_the_rest(source: &mut Source) {
    let began = Instant::now();
    while began.elapsed() < LONGEST_LEAVING
        && let Ok(Some(event)) = source(LEAVING_PAUSE)
    {
        wipe_a_paste(event);
    }
}

/// Drops an event nobody takes, whose text may be a secret.
pub fn wipe_a_paste(event: Event) {
    if let Event::Paste(mut text) = event {
        wipe(&mut text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers, kind: KeyEventKind) -> Event {
        Event::Key(KeyEvent::new_with_kind(code, modifiers, kind))
    }

    fn code_of(character: char) -> KeyCode {
        match character {
            '\n' => KeyCode::Enter,
            '\t' => KeyCode::Tab,
            '\u{1b}' => KeyCode::Esc,
            other => KeyCode::Char(other),
        }
    }

    /// The records a console gives for `text`, each key pressed and let go.
    fn as_keys(text: &str) -> Vec<Event> {
        text.chars()
            .flat_map(|character| {
                let modifiers = if "@{}[]\\|~\u{20ac}".contains(character) {
                    KeyModifiers::CONTROL | KeyModifiers::ALT
                } else {
                    KeyModifiers::NONE
                };
                [KeyEventKind::Press, KeyEventKind::Release]
                    .map(|kind| key(code_of(character), modifiers, kind))
            })
            .collect()
    }

    /// What arrives of `came`, whose empty lists stand for a pause.
    fn arrived(came: Vec<Vec<Event>>) -> Vec<Arrived> {
        let mut waiting: VecDeque<Option<Event>> = VecDeque::new();
        for part in came {
            waiting.extend(part.into_iter().map(Some));
            waiting.push_back(None);
        }
        let mut arrivals = Arrivals::new(|| true);
        let mut all = Vec::new();
        while !waiting.is_empty() || !arrivals.left_over.is_empty() {
            let mut source = |_: Duration| Ok(waiting.pop_front().flatten());
            let next = arrivals
                .next(Duration::ZERO, &mut source)
                .expect("it reads");
            all.extend(next.filter(|one| *one != Arrived::Other));
        }
        all
    }

    fn pasted(text: &str) -> Arrived {
        Arrived::Paste(text.to_owned())
    }

    fn pressed(code: KeyCode) -> Arrived {
        Arrived::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn what_comes_at_once_is_one_paste_with_its_line_breaks() {
        assert_eq!(
            arrived(vec![as_keys("sk-@{a}\nb\n")]),
            [pasted("sk-@{a}\nb\n")]
        );
        assert_eq!(arrived(vec![as_keys("q\n")]), [pasted("q\n")]);
    }

    #[test]
    fn the_marks_around_a_paste_are_no_part_of_it() {
        let marked = format!("{PASTE_BEGINS}quit now\n{PASTE_ENDS}");
        let mut came = as_keys(&marked);
        came.extend(as_keys("x"));
        assert_eq!(
            arrived(vec![came]),
            [pasted("quit now\n"), pressed(KeyCode::Char('x'))]
        );
    }

    #[test]
    fn keys_typed_by_hand_stay_keys() {
        let typed = arrived(vec![as_keys("q"), as_keys("\n"), as_keys("\u{1b}")]);
        let expected = [KeyCode::Char('q'), KeyCode::Enter, KeyCode::Esc].map(pressed);
        assert_eq!(typed, expected);
        let down = || key(KeyCode::Down, KeyModifiers::NONE, KeyEventKind::Press);
        let moved = arrived(vec![vec![down(), down()], as_keys("\n")]);
        assert_eq!(
            moved,
            [KeyCode::Down, KeyCode::Down, KeyCode::Enter].map(pressed)
        );
    }

    #[test]
    fn a_character_the_keyboard_has_no_key_for_is_pasted_and_none_is_made_up() {
        let let_go = |character| {
            key(
                KeyCode::Char(character),
                KeyModifiers::NONE,
                KeyEventKind::Release,
            )
        };
        let mut came = vec![let_go('\u{e9}')];
        came.extend(as_keys("abc"));
        came.push(let_go('\u{f1}'));
        assert_eq!(arrived(vec![came]), [pasted("\u{e9}abc\u{f1}")]);
        let at = key(
            KeyCode::Char('@'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
            KeyEventKind::Press,
        );
        let typed = arrived(vec![vec![at], [vec![let_go('q')], as_keys("x")].concat()]);
        assert_eq!(typed.len(), 2);
        assert_eq!(typed[1], pressed(KeyCode::Char('x')));
    }

    #[test]
    fn a_terminal_that_marks_its_pastes_hands_its_keys_over_as_they_come() {
        let mut waiting: VecDeque<Event> = as_keys("jq").into();
        let mut arrivals = Arrivals::new(|| false);
        let mut source = |_: Duration| Ok(waiting.pop_front());
        let first = arrivals
            .next(Duration::ZERO, &mut source)
            .expect("it reads");
        assert_eq!(first, Some(pressed(KeyCode::Char('j'))));
    }

    #[test]
    fn a_marked_paste_behind_what_may_be_pasted_is_not_lost() {
        let mut came = as_keys("ab");
        came.push(Event::Paste("c\n".to_owned()));
        assert_eq!(arrived(vec![came]), [pasted("ab"), pasted("c\n")]);
    }

    #[test]
    fn whether_a_paste_comes_as_keys_is_asked_for_every_key() {
        thread_local!(static IS_SO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
        let mut arrivals = Arrivals::new(|| IS_SO.get());
        let mut waiting: VecDeque<Event> = as_keys("s\n").into();
        let mut source = |_: Duration| Ok(waiting.pop_front());
        let mut next = || {
            arrivals
                .next(Duration::ZERO, &mut source)
                .expect("it reads")
        };
        assert_eq!(next(), Some(pressed(KeyCode::Char('s'))));
        assert_eq!(next(), Some(Arrived::Other));
        IS_SO.set(true);
        waiting.extend(as_keys("s\n"));
        let mut source = |_: Duration| Ok(waiting.pop_front());
        let all = arrivals
            .next(Duration::ZERO, &mut source)
            .expect("it reads");
        assert_eq!(all, Some(pasted("\ns\n")));
    }

    #[test]
    fn leaving_drops_all_that_still_comes() {
        let mut waiting: VecDeque<Event> = as_keys("rm -rf\n").into();
        drop_the_rest(&mut |_| Ok(waiting.pop_front()));
        assert!(waiting.is_empty());
    }
}
