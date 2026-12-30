//! What a terminal sends, as the keys and pastes it stands for: the keys of xterm and those like it, and a paste between
//! its marks. An answer that begins with `ESC [`, and the mouse, are taken out and dropped. One of another form, as `ESC ]`
//! (OSC) or `ESC P` (DCS), is not known here, and its characters are keys: nothing here asks for one.

use std::collections::VecDeque;

use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::paste::wipe_a_paste;
use crate::sequence::{LONGEST_SEQUENCE, key_of_sequence, modifiers_of};
use crate::typing::{make_room, make_room_for_bytes, overwrite, wipe_bytes};

/// How many bytes are read at once.
pub const AT_ONCE: usize = 1024;
const ESCAPE: u8 = 0x1b;
const CONTROL_C: u8 = 0x03;
const PASTE_ENDS: &[u8] = b"\x1b[201~";

/// What was sent so far and not taken yet. It is wiped as it goes, for a secret may be in it.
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
    pub fn new() -> Sent {
        Sent {
            rest: Vec::new(),
            looked_through: None,
            // As many as one read can bring, since one that grows leaves what it held behind.
            came: VecDeque::with_capacity(AT_ONCE + LONGEST_SEQUENCE),
        }
    }

    /// Whether something can be told at once, an escape too once it is known that nothing follows it.
    pub fn has_something(&self) -> bool {
        !self.came.is_empty() || self.is_an_escape()
    }

    fn is_an_escape(&self) -> bool {
        self.looked_through.is_none() && self.rest == [ESCAPE]
    }

    pub fn next(&mut self) -> Option<Event> {
        let place: *mut Event = self.came.front_mut()?;
        let nothing = Event::Key(KeyCode::Null.into());
        // SAFETY: the event is moved out, and what takes its place needs no drop.
        let event = unsafe {
            let event = place.read();
            place.write_volatile(nothing);
            event
        };
        self.came.pop_front();
        Some(event)
    }

    pub fn take(&mut self, bytes: &[u8]) {
        make_room_for_bytes(&mut self.rest, bytes.len());
        self.rest.extend_from_slice(bytes);
        while self.take_one() {}
    }

    /// An escape nothing followed is a key of its own.
    pub fn hear_the_quiet(&mut self) {
        if self.is_an_escape() {
            self.take_out(1);
            self.came.push_back(Event::Key(KeyCode::Esc.into()));
        }
    }

    /// Whether a key has begun whose rest a silence shows to be lost. A paste is none: over a line that stalls its rest
    /// still comes, and would be typed.
    pub fn is_half_told(&self) -> bool {
        self.looked_through.is_none() && !self.rest.is_empty()
    }

    /// Whether `bytes` are the user's way out of a paste that does not end.
    pub fn is_the_way_out(&self, bytes: &[u8]) -> bool {
        self.looked_through.is_some() && bytes == [CONTROL_C]
    }

    /// Ends what was begun, since its end is lost. A paste is handed over as far as it came.
    pub fn end_what_was_begun(&mut self) {
        if self.looked_through.take().is_some() {
            let is_spoiled = |length: &usize| self.rest.ends_with(&PASTE_ENDS[..*length]);
            let spoiled = (1..PASTE_ENDS.len()).rev().find(is_spoiled).unwrap_or(0);
            self.tell_the_paste(self.rest.len() - spoiled);
        }
        wipe_bytes(&mut self.rest);
    }

    /// Drops all that was read, since the terminal goes to somebody else or comes back.
    pub fn forget(&mut self) {
        wipe_bytes(&mut self.rest);
        self.looked_through = None;
        while let Some(event) = self.next() {
            wipe_a_paste(event);
        }
    }

    fn take_out(&mut self, length: usize) {
        let left = self.rest.len() - length;
        self.rest.copy_within(length.., 0);
        overwrite(&mut self.rest[left..]);
        self.rest.truncate(left);
    }

    /// Whether something whole was there to take.
    fn take_one(&mut self) -> bool {
        if let Some(looked_through) = self.looked_through {
            return self.take_a_paste(looked_through);
        }
        let Some((length, said)) = first_of(&self.rest) else {
            return false;
        };
        self.take_out(length);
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
        self.tell_the_paste(length);
        self.take_out(length + PASTE_ENDS.len());
        self.looked_through = None;
        true
    }

    fn tell_the_paste(&mut self, length: usize) {
        let mut text = String::new();
        for part in self.rest[..length].utf8_chunks() {
            let unknown = if part.invalid().is_empty() {
                ""
            } else {
                "\u{fffd}"
            };
            make_room(&mut text, part.valid().len() + unknown.len());
            text.push_str(part.valid());
            text.push_str(unknown);
        }
        self.came.push_back(Event::Paste(text));
    }
}

/// What stands first in `bytes` and how long it is, none while its rest is still to come.
fn first_of(bytes: &[u8]) -> Option<(usize, Said)> {
    match bytes {
        [] | [ESCAPE] | [ESCAPE, b'O'] => None,
        [ESCAPE, ESCAPE, ..] => Some((2, Said::Key(KeyCode::Esc.into()))),
        [ESCAPE, b'O', last, ..] => Some((3, key_of("", char::from(*last)).into())),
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
        // F1 to F5 of the Linux console, which no page has a use for.
        [b'[', ..] => return (sequence.len() >= 2).then_some((2, Said::Nothing)),
        _ => {}
    }
    let is_inside = |byte: &&u8| (b' '..=b'?').contains(byte);
    let length = sequence
        .iter()
        .take(LONGEST_SEQUENCE)
        .take_while(is_inside)
        .count();
    if length == LONGEST_SEQUENCE {
        return Some((length, Said::Nothing));
    }
    let last = *sequence.get(length)?;
    if !(b'@'..=b'~').contains(&last) {
        // Something else begins before this one ended.
        return Some((length, Said::Nothing));
    }
    let parameters = std::str::from_utf8(&sequence[..length]).unwrap_or_default();
    let said = match (parameters, last) {
        ("200", b'~') => Said::PasteBegins,
        _ => key_of(parameters, char::from(last)).into(),
    };
    Some((length + 1, said))
}

/// The key a sequence of `parameters` that ends in `last` stands for: `number ; modifiers : kind`, each of which may be
/// missing.
fn key_of(parameters: &str, last: char) -> Option<KeyEvent> {
    // An arrow with a single number has its modifiers there.
    let alone = match parameters {
        "" => ("1", "1"),
        modifiers if last.is_ascii_uppercase() => ("1", modifiers),
        number => (number, "1"),
    };
    let (first, held) = parameters.split_once(';').unwrap_or(alone);
    let (held, kind) = held.split_once(':').unwrap_or((held, "1"));
    let number: u32 = first.parse().ok()?;
    let key = match last {
        // With numbers it tells where the cursor is.
        'R' if !parameters.is_empty() => return None,
        'u' => by_its_character(number, modifiers_of(held)?)?,
        _ => key_of_sequence(first, held, last)?,
    };
    let kind = match kind {
        "2" => KeyEventKind::Repeat,
        "3" => KeyEventKind::Release,
        _ => KeyEventKind::Press,
    };
    Some(KeyEvent { kind, ..key })
}

/// The key a terminal tells by the number of its character, as one does that tells Ctrl+I from Tab.
fn by_its_character(number: u32, modifiers: KeyModifiers) -> Option<KeyEvent> {
    /// Keys without a character have numbers of a terminal's own here.
    const NO_CHARACTERS: std::ops::RangeInclusive<char> = '\u{e000}'..='\u{f8ff}';
    let character = char::from_u32(number).filter(|one| !NO_CHARACTERS.contains(one))?;
    let code = match character {
        '\u{1b}' => KeyCode::Esc,
        '\r' => KeyCode::Enter,
        '\t' if modifiers.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
        '\t' => KeyCode::Tab,
        '\u{7f}' => KeyCode::Backspace,
        _ => KeyCode::Char(character),
    };
    Some(KeyEvent::new(code, modifiers))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(sent: &mut Sent) -> Vec<Event> {
        std::iter::from_fn(|| sent.next()).collect()
    }

    fn told(bytes: &[u8]) -> Vec<Event> {
        let mut sent = Sent::new();
        sent.take(bytes);
        sent.hear_the_quiet();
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
        let of_kind = |kind| {
            Event::Key(KeyEvent::new_with_kind(
                KeyCode::Up,
                KeyModifiers::NONE,
                kind,
            ))
        };
        let expected: [(&[u8], Event); 35] = [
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
            (b"\x1b[17~", plain(KeyCode::F(6))),
            (b"\x1b[21~", plain(KeyCode::F(10))),
            (b"\x1b[24~", plain(KeyCode::F(12))),
            (b"\x1b[2~", plain(KeyCode::Insert)),
            (b"\x1b[5~", plain(KeyCode::PageUp)),
            (b"\x1b\x1b", plain(KeyCode::Esc)),
            (b"\x1b[1;1:2A", of_kind(KeyEventKind::Repeat)),
            (b"\x1b[1;1:3A", of_kind(KeyEventKind::Release)),
            (b"\x1b[105;5u", key(KeyCode::Char('i'), control)),
            (b"\x1b[9;2u", key(KeyCode::BackTab, shift)),
            (b"\x1b[127u", plain(KeyCode::Backspace)),
        ];
        for (bytes, event) in expected {
            assert_eq!(told(bytes), [event], "{}", bytes.escape_ascii());
        }
    }

    #[test]
    fn what_is_no_key_is_dropped_and_what_follows_it_is_not() {
        let dropped: [&[u8]; 10] = [
            b"\x1b[12;40R",
            b"\x1b[?62;22c",
            b"\x1b[<0;10;5M",
            b"\x1b[M !\x1b",
            b"\x1b[I",
            b"\x1b[[E",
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
            let mut sent = Sent::new();
            for part in whole.chunks(length) {
                sent.take(part);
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
            b"\x1b[M !",
            b"\xe2\x82",
            b"\x1b[200~\x1b",
        ] {
            assert_eq!(told(half), [], "{}", half.escape_ascii());
        }
    }

    #[test]
    fn a_paste_keeps_what_is_no_text_as_a_mark() {
        let sent = b"\x1b[200~a\xffb\xe2\x82\x1b[201~";
        let expected = Event::Paste("a\u{fffd}b\u{fffd}".to_owned());
        assert_eq!(told(sent), [expected]);
    }

    #[test]
    fn a_sequence_without_an_end_is_given_up() {
        let mut sent = Sent::new();
        sent.take(b"\x1b[");
        for _ in 0..LONGEST_SEQUENCE {
            assert_eq!(all(&mut sent), []);
            sent.take(b"1");
        }
        assert!(!sent.is_half_told());
        sent.take(b"q");
        assert_eq!(all(&mut sent), [plain(KeyCode::Char('q'))]);
    }

    #[test]
    fn an_escape_waits_until_it_is_quiet() {
        let mut sent = Sent::new();
        sent.take(b"\x1b");
        assert_eq!(all(&mut sent), []);
        assert!(sent.has_something());
        sent.hear_the_quiet();
        assert_eq!(all(&mut sent), [plain(KeyCode::Esc)]);
        sent.take(b"q");
        assert_eq!(all(&mut sent), [plain(KeyCode::Char('q'))]);
    }

    #[test]
    fn what_was_begun_is_ended_without_its_end_and_nothing_of_it_stays() {
        let mut sent = Sent::new();
        sent.take(b"\x1b[200~half\x1b[20");
        assert!(!sent.is_half_told(), "a silence ends no paste");
        sent.end_what_was_begun();
        sent.take(b"q");
        let expected = [Event::Paste("half".to_owned()), plain(KeyCode::Char('q'))];
        assert_eq!(all(&mut sent), expected);
        sent.take(b"q\x1b[200~half");
        sent.forget();
        assert_eq!(all(&mut sent), []);
        sent.take(b"q");
        assert_eq!(all(&mut sent), [plain(KeyCode::Char('q'))]);
    }

    fn with_wiped_memory() -> Sent {
        let mut sent = Sent::new();
        make_room_for_bytes(&mut sent.rest, 64);
        wipe_bytes(&mut sent.rest);
        sent
    }

    /// What stands in the memory behind what is kept.
    fn memory_behind(sent: &Sent) -> &[u8] {
        let kept = sent.rest.len();
        // SAFETY: that much memory is there, and wiping wrote all of it.
        unsafe {
            std::slice::from_raw_parts(sent.rest.as_ptr().add(kept), sent.rest.capacity() - kept)
        }
    }

    #[test]
    fn nothing_of_a_paste_stays_where_it_was_read() {
        let mut sent = with_wiped_memory();
        let place = sent.rest.as_ptr();
        sent.take(b"\x1b[200~a secret\x1b[201~\x1b[");
        assert_eq!(sent.rest, b"\x1b[");
        assert!(memory_behind(&sent).iter().all(|byte| *byte == 0));
        sent.forget();
        sent.take(b"\x1b[200~a secret");
        sent.forget();
        assert_eq!(sent.rest.as_ptr(), place, "the memory it had");
        assert_eq!(sent.rest, b"");
        assert!(memory_behind(&sent).iter().all(|byte| *byte == 0));
    }
}
