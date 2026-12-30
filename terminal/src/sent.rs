//! What a terminal sends, as the keys and pastes it stands for: the keys of xterm and those like it, and a paste between
//! its marks. Whatever else a terminal tells, as an answer or the mouse, is taken out and dropped.

use std::collections::VecDeque;

use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

const ESCAPE: u8 = 0x1b;
const PASTE_ENDS: &[u8] = b"\x1b[201~";

/// What was sent so far and not taken yet.
#[derive(Default)]
pub struct Sent {
    /// The beginning of something whose rest is still to come.
    rest: Vec<u8>,
    /// How much of a paste was looked through for its end, none outside a paste.
    looked_through: Option<usize>,
    came: VecDeque<Event>,
}

/// What stands first in the bytes.
enum Said {
    Key(KeyEvent),
    PasteBegins,
    Nothing,
}

impl From<Option<KeyEvent>> for Said {
    fn from(key: Option<KeyEvent>) -> Said {
        key.map_or(Said::Nothing, Said::Key)
    }
}

impl Sent {
    pub fn is_empty(&self) -> bool {
        self.came.is_empty()
    }

    pub fn next(&mut self) -> Option<Event> {
        self.came.pop_front()
    }

    /// Takes `bytes`, after which more were sent already when `has_more`. Only then an escape at their end may begin
    /// something, and is no key of its own.
    pub fn take(&mut self, bytes: &[u8], has_more: bool) {
        self.rest.extend_from_slice(bytes);
        while self.take_one() {}
        if self.rest == [ESCAPE] && self.looked_through.is_none() && !has_more {
            self.rest.clear();
            self.came.push_back(Event::Key(KeyCode::Esc.into()));
        }
    }

    /// Whether something whole was there to take.
    fn take_one(&mut self) -> bool {
        if let Some(looked_through) = self.looked_through {
            return self.take_a_paste(looked_through);
        }
        let Some((length, said)) = first_of(&self.rest) else {
            return false;
        };
        self.rest.drain(..length);
        match said {
            Said::Key(key) => self.came.push_back(Event::Key(key)),
            Said::PasteBegins => self.looked_through = Some(0),
            Said::Nothing => {}
        }
        true
    }

    fn take_a_paste(&mut self, looked_through: usize) -> bool {
        let mut places = self.rest[looked_through..].windows(PASTE_ENDS.len());
        let Some(place) = places.position(|part| part == PASTE_ENDS) else {
            let may_be_an_end = PASTE_ENDS.len() - 1;
            self.looked_through = Some(self.rest.len().saturating_sub(may_be_an_end));
            return false;
        };
        let length = looked_through + place;
        let text = String::from_utf8_lossy(&self.rest[..length]).into_owned();
        self.came.push_back(Event::Paste(text));
        self.rest.drain(..length + PASTE_ENDS.len());
        self.looked_through = None;
        true
    }
}

/// What stands first in `bytes` and how long it is, none while its rest is still to come.
fn first_of(bytes: &[u8]) -> Option<(usize, Said)> {
    match bytes {
        [] | [ESCAPE] | [ESCAPE, b'O'] => None,
        [ESCAPE, ESCAPE, ..] => Some((2, Said::Key(KeyCode::Esc.into()))),
        [ESCAPE, b'O', last, ..] => Some((3, key_of(b"", *last).into())),
        [ESCAPE, b'[', sequence @ ..] => {
            let (length, said) = control_sequence(sequence)?;
            Some((2 + length, said))
        }
        [ESCAPE, with_alt @ ..] => {
            let (length, key) = typed(with_alt)?;
            let with_alt = key.map(|key| KeyEvent {
                modifiers: key.modifiers | KeyModifiers::ALT,
                ..key
            });
            Some((1 + length, with_alt.into()))
        }
        _ => typed(bytes).map(|(length, key)| (length, key.into())),
    }
}

/// The key that sends its own character, none for bytes that are no text.
fn typed(bytes: &[u8]) -> Option<(usize, Option<KeyEvent>)> {
    const LONGEST_CHARACTER: usize = 4;
    let control = |first: char, place: u8| {
        let character = char::from(first as u8 + place);
        KeyEvent::new(KeyCode::Char(character), KeyModifiers::CONTROL)
    };
    let key = match *bytes.first()? {
        b'\r' => KeyCode::Enter.into(),
        b'\t' => KeyCode::Tab.into(),
        0x7f => KeyCode::Backspace.into(),
        0 => control(' ', 0),
        byte @ 0x01..=0x1a => control('a', byte - 0x01),
        byte @ 0x1c..=0x1f => control('4', byte - 0x1c),
        _ => {
            let begun = &bytes[..bytes.len().min(LONGEST_CHARACTER)];
            let text = begun.utf8_chunks().next()?;
            let Some(character) = text.valid().chars().next() else {
                let is_whole =
                    std::str::from_utf8(begun).is_err_and(|error| error.error_len().is_some());
                return is_whole.then_some((text.invalid().len(), None));
            };
            let modifiers = if character.is_uppercase() {
                KeyModifiers::SHIFT
            } else {
                KeyModifiers::NONE
            };
            let key = KeyEvent::new(KeyCode::Char(character), modifiers);
            return Some((character.len_utf8(), Some(key)));
        }
    };
    Some((1, Some(key)))
}

/// What `sequence` says, which stands behind `ESC [`.
fn control_sequence(sequence: &[u8]) -> Option<(usize, Said)> {
    match sequence {
        // The mouse as the oldest terminals tell it, in three bytes that may be any.
        [b'M', ..] => return (sequence.len() >= 4).then_some((4, Said::Nothing)),
        // F1 to F5 of the Linux console.
        [b'[', rest @ ..] => {
            let last = *rest.first()?;
            let key = (b'A'..=b'E').contains(&last).then(|| last - b'A' + 1);
            return Some((2, key.map(|number| KeyCode::F(number).into()).into()));
        }
        _ => {}
    }
    let length = sequence
        .iter()
        .position(|byte| !(b' '..=b'?').contains(byte))?;
    let (parameters, last) = (&sequence[..length], sequence[length]);
    if !(b'@'..=b'~').contains(&last) {
        // Something else begins before this one ended.
        return Some((length, Said::Nothing));
    }
    let said = match (parameters, last) {
        (b"200", b'~') => Said::PasteBegins,
        _ => key_of(parameters, last).into(),
    };
    Some((length + 1, said))
}

/// The key a sequence of `parameters` that ends in `last` stands for: `number ; modifiers : kind`, each of which may be
/// missing.
fn key_of(parameters: &[u8], last: u8) -> Option<KeyEvent> {
    let mut parameters = std::str::from_utf8(parameters).ok()?.split(';');
    let first = parameters.next().filter(|first| !first.is_empty());
    let number: u32 = first.unwrap_or("1").parse().ok()?;
    // An arrow with a single number has its modifiers there.
    let alone = first.filter(|_| last.is_ascii_uppercase());
    let held = parameters.next().or(alone).unwrap_or("1");
    let (held, kind) = held.split_once(':').unwrap_or((held, "1"));
    let mut modifiers = modifiers_of(held.parse().ok()?);
    let code = match last {
        b'A' => KeyCode::Up,
        b'B' => KeyCode::Down,
        b'C' => KeyCode::Right,
        b'D' => KeyCode::Left,
        b'F' => KeyCode::End,
        b'H' => KeyCode::Home,
        b'P' | b'Q' | b'S' => KeyCode::F(last - b'P' + 1),
        // Behind `ESC [` it tells where the cursor is.
        b'R' if first.is_none() => KeyCode::F(3),
        b'Z' => KeyCode::BackTab,
        b'~' => numbered(number)?,
        b'u' => by_its_character(number, modifiers)?,
        _ => return None,
    };
    if code == KeyCode::BackTab {
        modifiers |= KeyModifiers::SHIFT;
    }
    let kind = match kind {
        "2" => KeyEventKind::Repeat,
        "3" => KeyEventKind::Release,
        _ => KeyEventKind::Press,
    };
    Some(KeyEvent::new_with_kind(code, modifiers, kind))
}

fn modifiers_of(held: u8) -> KeyModifiers {
    const IN_THEIR_ORDER: [KeyModifiers; 6] = [
        KeyModifiers::SHIFT,
        KeyModifiers::ALT,
        KeyModifiers::CONTROL,
        KeyModifiers::SUPER,
        KeyModifiers::HYPER,
        KeyModifiers::META,
    ];
    let held = held.saturating_sub(1);
    let is_held = |(place, _): &(usize, KeyModifiers)| held & (1 << place) != 0;
    let held = IN_THEIR_ORDER.into_iter().enumerate().filter(is_held);
    held.fold(KeyModifiers::NONE, |all, (_, one)| all | one)
}

fn numbered(number: u32) -> Option<KeyCode> {
    let function = |before: u32| u8::try_from(number - before).ok().map(KeyCode::F);
    match number {
        1 | 7 => Some(KeyCode::Home),
        2 => Some(KeyCode::Insert),
        3 => Some(KeyCode::Delete),
        4 | 8 => Some(KeyCode::End),
        5 => Some(KeyCode::PageUp),
        6 => Some(KeyCode::PageDown),
        11..=15 => function(10),
        17..=21 => function(11),
        23..=26 => function(12),
        28..=29 => function(15),
        31..=34 => function(17),
        _ => None,
    }
}

/// The key a terminal tells by the number of its character, as one does that tells Ctrl+I from Tab.
fn by_its_character(number: u32, modifiers: KeyModifiers) -> Option<KeyCode> {
    /// Keys without a character have numbers of a terminal's own here.
    const NO_CHARACTERS: std::ops::RangeInclusive<char> = '\u{e000}'..='\u{f8ff}';
    let character = char::from_u32(number).filter(|one| !NO_CHARACTERS.contains(one))?;
    Some(match character {
        '\u{1b}' => KeyCode::Esc,
        '\r' => KeyCode::Enter,
        '\t' if modifiers.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
        '\t' => KeyCode::Tab,
        '\u{7f}' => KeyCode::Backspace,
        _ => KeyCode::Char(character),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(sent: &mut Sent) -> Vec<Event> {
        std::iter::from_fn(|| sent.next()).collect()
    }

    fn told(bytes: &[u8]) -> Vec<Event> {
        let mut sent = Sent::default();
        sent.take(bytes, false);
        all(&mut sent)
    }

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(code, modifiers))
    }

    fn plain(code: KeyCode) -> Event {
        key(code, KeyModifiers::NONE)
    }

    #[test]
    fn keys_are_told_as_terminals_send_them() {
        let (alt, control, shift) = (
            KeyModifiers::ALT,
            KeyModifiers::CONTROL,
            KeyModifiers::SHIFT,
        );
        let expected: [(&[u8], Event); 28] = [
            (b"q", plain(KeyCode::Char('q'))),
            (b"Q", key(KeyCode::Char('Q'), shift)),
            ("\u{e9}".as_bytes(), plain(KeyCode::Char('\u{e9}'))),
            ("\u{1f33b}".as_bytes(), plain(KeyCode::Char('\u{1f33b}'))),
            (b"\r", plain(KeyCode::Enter)),
            (b"\t", plain(KeyCode::Tab)),
            (b"\x7f", plain(KeyCode::Backspace)),
            (b"\x03", key(KeyCode::Char('c'), control)),
            (b"\x00", key(KeyCode::Char(' '), control)),
            (b"\x1c", key(KeyCode::Char('4'), control)),
            (b"\x1b", plain(KeyCode::Esc)),
            (b"\x1bq", key(KeyCode::Char('q'), alt)),
            (b"\x1b\x03", key(KeyCode::Char('c'), alt | control)),
            (b"\x1b[A", plain(KeyCode::Up)),
            (b"\x1bOB", plain(KeyCode::Down)),
            (b"\x1b[1;5C", key(KeyCode::Right, control)),
            (b"\x1b[5D", key(KeyCode::Left, control)),
            (b"\x1b[H", plain(KeyCode::Home)),
            (b"\x1b[4~", plain(KeyCode::End)),
            (b"\x1b[3;2~", key(KeyCode::Delete, shift)),
            (b"\x1b[6~", plain(KeyCode::PageDown)),
            (b"\x1b[Z", key(KeyCode::BackTab, shift)),
            (b"\x1bOR", plain(KeyCode::F(3))),
            (b"\x1b[15~", plain(KeyCode::F(5))),
            (b"\x1b[24~", plain(KeyCode::F(12))),
            (b"\x1b[[E", plain(KeyCode::F(5))),
            (b"\x1b[105;5u", key(KeyCode::Char('i'), control)),
            (b"\x1b[9;2u", key(KeyCode::BackTab, shift)),
        ];
        for (bytes, event) in expected {
            assert_eq!(told(bytes), [event], "{}", bytes.escape_ascii());
        }
    }

    #[test]
    fn what_is_no_key_is_dropped_and_what_follows_it_is_not() {
        let dropped: [&[u8]; 9] = [
            b"\x1b[12;40R",
            b"\x1b[?62;22c",
            b"\x1b[<0;10;5M",
            b"\x1b[M !\x1b",
            b"\x1b[I",
            b"\x1b[57441;2u",
            b"\x1b[",
            b"\x1bOx",
            b"\xff",
        ];
        for bytes in dropped {
            let followed = [bytes, b"\x1b[B"].concat();
            assert_eq!(
                told(&followed),
                [plain(KeyCode::Down)],
                "{}",
                bytes.escape_ascii()
            );
        }
    }

    #[test]
    fn what_comes_in_parts_is_told_once_it_is_whole() {
        let whole = "\u{1b}[1;5A\u{20ac}\u{1b}[200~a\u{1b}[20\u{e9}\n\u{1b}[201~q".as_bytes();
        let expected = [
            key(KeyCode::Up, KeyModifiers::CONTROL),
            plain(KeyCode::Char('\u{20ac}')),
            Event::Paste("a\u{1b}[20\u{e9}\n".to_owned()),
            plain(KeyCode::Char('q')),
        ];
        assert_eq!(told(whole), expected);
        for length in 1..whole.len() {
            let mut sent = Sent::default();
            for part in whole.chunks(length) {
                sent.take(part, true);
            }
            assert_eq!(all(&mut sent), expected, "in parts of {length}");
        }
    }

    #[test]
    fn half_a_key_is_nothing_yet() {
        for half in [
            &b"\x1b["[..],
            b"\x1bO",
            b"\x1b[1;5",
            b"\xe2\x82",
            b"\x1b[200~\x1b",
        ] {
            assert_eq!(told(half), [], "{}", half.escape_ascii());
        }
    }
}
