//! What a Windows console records of its keyboard, made into keys and pastes.
//!
//! A pasted key's record is the same as a typed one's, and no record says when it came. Only the marks a console puts
//! around a paste tell the two apart. It puts them there for a program that takes its input as text, and since typed
//! keys then come as text too, it is asked to write each of them as its whole record: `ESC [ Vk ; Sc ; Uc ; Kd ; Cs ; Rc _`.
//! What a terminal without such records sends for an arrow or a key with Alt passes the console as it is, and is read too.

use std::collections::VecDeque;

use crate::typing::{make_room, wipe};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// Longer than anything a console says of itself or of a key.
const LONGEST_SEQUENCE: usize = 96;

const ALT_PRESSED: u32 = 0x0001 | 0x0002;
const CONTROL_PRESSED: u32 = 0x0004 | 0x0008;
const SHIFT_PRESSED: u32 = 0x0010;
const CAPS_LOCK_ON: u32 = 0x0080;
const STATES: [(u32, KeyModifiers); 3] = [
    (SHIFT_PRESSED, KeyModifiers::SHIFT),
    (CONTROL_PRESSED, KeyModifiers::CONTROL),
    (ALT_PRESSED, KeyModifiers::ALT),
];

const PASTE_ENDS: &str = "\u{1b}[201~";

const ESCAPE: u16 = 0x1b;
const SHIFT_KEY: u16 = 0x10;
const CONTROL_KEY: u16 = 0x11;
const ALT_KEY: u16 = 0x12;

/// A key pressed or let go. One without a key is a character of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Record {
    pub is_down: bool,
    pub key: u16,
    pub scan_code: u16,
    /// The UTF-16 unit it gives, 0 for none.
    pub unit: u16,
    pub state: u32,
    pub repeats: u16,
}

impl Record {
    /// Reads the record a console wrote as text; a number left out is 0, but once for the repeats.
    fn of_text(parameters: &str) -> Record {
        let mut numbers = parameters.split(';').map(|one| one.parse::<u32>().ok());
        let mut next = || numbers.next().flatten();
        let key = next().unwrap_or(0) as u16;
        let scan_code = next().unwrap_or(0) as u16;
        Record {
            key,
            scan_code,
            unit: next().unwrap_or(0) as u16,
            is_down: next().unwrap_or(0) != 0,
            state: next().unwrap_or(0),
            repeats: next().unwrap_or(1) as u16,
        }
    }

    /// One that is read as `key`, which came without a record.
    fn of_key(key: &KeyEvent) -> Record {
        let mut unit = [0; 2];
        let character = match key.code {
            KeyCode::Char(character) => character,
            KeyCode::Enter => '\r',
            KeyCode::Tab => '\t',
            KeyCode::Backspace => '\u{8}',
            KeyCode::Esc => '\u{1b}',
            _ => '\0',
        };
        character.encode_utf16(&mut unit);
        let state = STATES
            .iter()
            .filter(|(_, held)| key.modifiers.contains(*held))
            .fold(0, |state, (keys, _)| state | (keys & keys.wrapping_neg()));
        let mut record = Record {
            is_down: true,
            unit: unit[0],
            state,
            repeats: 1,
            ..Record::default()
        };
        let is_it = |number: &u16| {
            let named = Record {
                key: *number,
                ..record
            };
            named.named() == Some(key.code)
        };
        record.key = (1..=0xff).find(is_it).unwrap_or(0);
        record
    }

    /// Whether it ends a character typed by its number while Alt was held.
    fn is_typed_by_number(&self) -> bool {
        self.key == ALT_KEY && !self.is_down && self.unit != 0
    }

    fn gives_its_unit(&self) -> bool {
        self.unit != 0 && (self.is_down || self.is_typed_by_number())
    }

    fn modifiers(&self) -> KeyModifiers {
        let is_held = |(keys, _): &(u32, KeyModifiers)| self.state & keys != 0;
        STATES
            .into_iter()
            .filter(is_held)
            .map(|(_, modifier)| modifier)
            .collect()
    }

    /// The key it is by its name, none for one that gives a character or nothing.
    fn named(&self) -> Option<KeyCode> {
        Some(match self.key {
            0x08 => KeyCode::Backspace,
            0x09 if self.state & SHIFT_PRESSED != 0 => KeyCode::BackTab,
            0x09 => KeyCode::Tab,
            0x0d => KeyCode::Enter,
            0x1b => KeyCode::Esc,
            0x21 => KeyCode::PageUp,
            0x22 => KeyCode::PageDown,
            0x23 => KeyCode::End,
            0x24 => KeyCode::Home,
            0x25 => KeyCode::Left,
            0x26 => KeyCode::Up,
            0x27 => KeyCode::Right,
            0x28 => KeyCode::Down,
            0x2d => KeyCode::Insert,
            0x2e => KeyCode::Delete,
            key @ 0x70..=0x87 => KeyCode::F((key - 0x6f) as u8),
            _ => return None,
        })
    }

    /// Whether it is a digit of a character being typed by its number.
    fn is_of_a_number(&self) -> bool {
        (0x60..=0x69).contains(&self.key) && self.modifiers() == KeyModifiers::ALT
    }

    /// `written` is what stands on the key, for one that gives a control character with Control held.
    fn with_control(&self, written: char) -> char {
        let is_large = (self.state & SHIFT_PRESSED != 0) != (self.state & CAPS_LOCK_ON != 0);
        if is_large {
            written.to_ascii_uppercase()
        } else {
            written.to_ascii_lowercase()
        }
    }
}

enum Said {
    Nothing,
    Unit(u16),
    /// What came right behind an escape, as a key with Alt held does.
    Escaped(u16),
    /// What stands between `ESC [` or `ESC O` and the character that ends it, and that character.
    Sequence(String, char),
}

/// The key a terminal sends as a sequence.
fn key_of_sequence(parameters: &str, last: char) -> Option<KeyEvent> {
    let (first, held) = parameters.split_once(';').unwrap_or((parameters, "1"));
    let code = match last {
        'A' => KeyCode::Up,
        'B' => KeyCode::Down,
        'C' => KeyCode::Right,
        'D' => KeyCode::Left,
        'F' => KeyCode::End,
        'H' => KeyCode::Home,
        'P'..='S' => KeyCode::F(last as u8 - b'P' + 1),
        'Z' => KeyCode::BackTab,
        '~' => match first.parse().ok()? {
            1 | 7 => KeyCode::Home,
            2 => KeyCode::Insert,
            3 => KeyCode::Delete,
            4 | 8 => KeyCode::End,
            5 => KeyCode::PageUp,
            6 => KeyCode::PageDown,
            number @ 11..=15 => KeyCode::F(number - 10),
            number @ 17..=21 => KeyCode::F(number - 11),
            number @ 23..=24 => KeyCode::F(number - 12),
            _ => return None,
        },
        _ => return None,
    };
    let bits = held.parse::<u8>().ok()?.checked_sub(1)?;
    let modifiers = [
        KeyModifiers::SHIFT,
        KeyModifiers::ALT,
        KeyModifiers::CONTROL,
    ];
    let is_held = |(place, _): &(usize, KeyModifiers)| bits & (1 << place) != 0;
    let modifiers = modifiers.into_iter().enumerate().filter(is_held);
    let mut modifiers: KeyModifiers = modifiers.map(|(_, one)| one).collect();
    if code == KeyCode::BackTab {
        modifiers |= KeyModifiers::SHIFT;
    }
    Some(KeyEvent::new(code, modifiers))
}

fn key_of(character: char) -> KeyEvent {
    let code = match character {
        '\r' => KeyCode::Enter,
        '\t' => KeyCode::Tab,
        '\u{8}' | '\u{7f}' => KeyCode::Backspace,
        '\u{1b}' => KeyCode::Esc,
        other => KeyCode::Char(other),
    };
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn key_with_alt(character: char) -> KeyEvent {
    KeyEvent {
        modifiers: KeyModifiers::ALT,
        ..key_of(character)
    }
}

/// Takes the sequences out of a text that comes one unit at a time.
#[derive(Debug, Default)]
struct Sequences {
    is_begun: bool,
    held: String,
}

impl Sequences {
    fn next(&mut self, unit: u16) -> Said {
        if !self.is_begun {
            self.is_begun = unit == ESCAPE;
            return if self.is_begun {
                Said::Nothing
            } else {
                Said::Unit(unit)
            };
        }
        let character = char::from_u32(unit.into()).filter(char::is_ascii);
        match (self.held.as_str(), character) {
            ("", Some(kind @ ('[' | 'O'))) => self.held.push(kind),
            // The first was a key of its own, and the second may begin the mark of a paste.
            ("", Some('\u{1b}')) => return Said::Unit(unit),
            ("", _) => {
                self.is_begun = false;
                return Said::Escaped(unit);
            }
            (held, Some(more @ ' '..='?')) if held.len() < LONGEST_SEQUENCE => {
                self.held.push(more);
            }
            (_, Some(last @ '@'..='~')) => {
                self.is_begun = false;
                let parameters = self.held.split_off(1);
                self.held.clear();
                return Said::Sequence(parameters, last);
            }
            _ => {
                self.is_begun = unit == ESCAPE;
                self.held.clear();
            }
        }
        Said::Nothing
    }
}

/// What a console said when it was asked what it can do, each none until it answered.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Answered {
    marks_pastes: Option<bool>,
    writes_records: Option<bool>,
}

impl Answered {
    pub fn is_whole(&self) -> bool {
        self.marks_pastes.is_some() && self.writes_records.is_some()
    }

    pub fn can_tell_a_paste(&self) -> bool {
        self.marks_pastes == Some(true) && self.writes_records == Some(true)
    }

    /// Hears one answer. What another program asked and left unread may stand before it.
    fn hear(&mut self, parameters: &str, last: char) {
        let known = |mode: &str| {
            let state = parameters.strip_prefix(mode).filter(|_| last == 'y')?;
            Some([";1$", ";2$", ";3$"].contains(&state))
        };
        self.marks_pastes = known("?2004").or(self.marks_pastes);
        self.writes_records = known("?9001").or(self.writes_records);
    }
}

/// What stands on a key by its number, none for one that gives no character.
pub type Written = fn(u16) -> Option<char>;

/// What the user did, in its order.
#[derive(Debug)]
pub struct Came {
    pub event: Event,
    /// The record a key came as, none for one a terminal wrote as text.
    record: Option<Record>,
    /// Whether it came behind a paste whose end was never marked, so that it may be the rest of it.
    pub may_be_pasted: bool,
}

/// Makes events of a console's records, in their order.
#[derive(Debug)]
pub struct Records {
    written: Written,
    pub answered: Answered,
    /// Whether pastes are marked from now on, so that every other key was typed.
    pub are_pastes_marked: bool,
    outer: Sequences,
    /// Of the characters that come as records of their own, as the marks do.
    inner: Sequences,
    pasted: Option<String>,
    half: Option<u16>,
    may_be_pasted: bool,
    pub came: VecDeque<Came>,
}

impl Records {
    pub fn new(written: Written) -> Records {
        Records {
            written,
            answered: Answered::default(),
            are_pastes_marked: false,
            outer: Sequences::default(),
            inner: Sequences::default(),
            pasted: None,
            half: None,
            may_be_pasted: false,
            came: VecDeque::new(),
        }
    }

    /// Whether a paste has begun whose end did not come yet.
    pub fn is_in_a_paste(&self) -> bool {
        self.pasted.is_some()
    }

    /// Whether a paste or a sequence has begun and is not at its end.
    pub fn is_half_told(&self) -> bool {
        self.is_in_a_paste() || self.outer.is_begun || self.inner.is_begun
    }

    /// Ends what was begun, since nothing came for so long that its end is lost. A paste is handed over as far as it
    /// came, and what comes next may be the rest of it.
    pub fn end_what_was_begun(&mut self) {
        self.outer = Sequences::default();
        self.inner = Sequences::default();
        self.half = None;
        if let Some(mut text) = self.pasted.take() {
            let tail = PASTE_ENDS
                .char_indices()
                .map(|(place, _)| &PASTE_ENDS[place..]);
            let spoiled = tail
                .map(str::len)
                .find(|length| text.ends_with(&PASTE_ENDS[PASTE_ENDS.len() - length..]));
            text.truncate(text.len() - spoiled.unwrap_or(0));
            self.push(Event::Paste(text), None);
            self.may_be_pasted = true;
        }
    }

    pub fn trust_the_keys_again(&mut self) {
        self.may_be_pasted = false;
    }

    pub fn push(&mut self, event: Event, record: Option<Record>) {
        self.came.push_back(Came {
            event,
            record,
            may_be_pasted: self.may_be_pasted,
        });
    }

    /// The keys nobody read, as a program without marks reads them. A paste is not among them: it was meant for what
    /// was on the screen then, and would act as keys.
    pub fn take_unread_keys(&mut self) -> Vec<Record> {
        let mut keys = Vec::new();
        for came in self.came.drain(..) {
            match came.event {
                Event::Key(key) if !came.may_be_pasted => {
                    keys.push(came.record.unwrap_or_else(|| Record::of_key(&key)));
                }
                Event::Paste(mut text) => wipe(&mut text),
                _ => {}
            }
        }
        keys
    }

    pub fn take(&mut self, record: &Record) {
        if record.key != 0 {
            self.take_key(record);
        } else if record.is_down {
            let said = self.outer.next(record.unit);
            self.take_said(said);
        }
    }

    fn take_said(&mut self, said: Said) {
        match said {
            Said::Nothing => {}
            Said::Unit(unit) => self.take_character(unit, key_of),
            Said::Escaped(unit) => self.take_character(unit, key_with_alt),
            Said::Sequence(parameters, '_') => {
                let record = Record::of_text(&parameters);
                if record.key != 0 {
                    self.take_key(&record);
                } else if record.is_down {
                    let said = self.inner.next(record.unit);
                    self.take_said(said);
                }
            }
            Said::Sequence(parameters, '~') if parameters == "200" => {
                self.may_be_pasted = false;
                self.pasted.get_or_insert_default();
            }
            Said::Sequence(parameters, '~') if parameters == "201" => {
                self.may_be_pasted = false;
                if let Some(text) = self.pasted.take() {
                    self.push(Event::Paste(text), None);
                }
            }
            Said::Sequence(parameters, last) if parameters.starts_with('?') => {
                self.answered.hear(&parameters, last);
            }
            Said::Sequence(parameters, last) if self.pasted.is_none() => {
                if let Some(key) = key_of_sequence(&parameters, last) {
                    self.push(Event::Key(key), None);
                }
            }
            Said::Sequence(..) => {}
        }
    }

    /// Puts the character that ends with `unit` into the paste, or takes it for the key that `typed` makes of it.
    fn take_character(&mut self, unit: u16, typed: fn(char) -> KeyEvent) {
        let Some(character) = self.whole(unit) else {
            return;
        };
        if self.pasted.is_some() {
            self.paste(character);
        } else {
            self.push(Event::Key(typed(character)), None);
        }
    }

    fn take_key(&mut self, record: &Record) {
        if self.pasted.is_some() {
            if record.gives_its_unit()
                && let Some(character) = self.whole(record.unit)
            {
                self.paste(character);
            }
            return;
        }
        let Some(code) = self.code_of(record) else {
            return;
        };
        let is_typed_by_number = self.are_pastes_marked && record.is_typed_by_number();
        let kind = if record.is_down || is_typed_by_number {
            KeyEventKind::Press
        } else {
            KeyEventKind::Release
        };
        let key = KeyEvent::new_with_kind(code, record.modifiers(), kind);
        // Where it is guessed what a paste is, a key held down would look like one.
        let count = if self.are_pastes_marked && !self.may_be_pasted && record.is_down {
            record.repeats.max(1)
        } else {
            1
        };
        for _ in 0..count {
            self.push(
                Event::Key(key),
                Some(Record {
                    repeats: 1,
                    ..*record
                }),
            );
        }
    }

    fn code_of(&mut self, record: &Record) -> Option<KeyCode> {
        if record.is_typed_by_number() {
            return self.whole(record.unit).map(KeyCode::Char);
        }
        if [SHIFT_KEY, CONTROL_KEY, ALT_KEY].contains(&record.key) || record.is_of_a_number() {
            return None;
        }
        if let Some(named) = record.named() {
            return Some(named);
        }
        if record.unit < ' ' as u16 {
            let written = (self.written)(record.key)?;
            return Some(KeyCode::Char(record.with_control(written)));
        }
        // A character of two units comes as two keys pressed and let go.
        let is_half = (0xd800..0xe000).contains(&record.unit);
        if is_half && !record.is_down {
            return None;
        }
        self.whole(record.unit).map(KeyCode::Char)
    }

    /// The character that ends with `unit`, none when only its first half came.
    fn whole(&mut self, unit: u16) -> Option<char> {
        let first = self.half.take();
        if (0xd800..0xdc00).contains(&unit) {
            self.half = Some(unit);
            return None;
        }
        let units = first.into_iter().chain([unit]);
        char::decode_utf16(units).last()?.ok()
    }

    fn paste(&mut self, character: char) {
        let Some(text) = self.pasted.as_mut() else {
            return;
        };
        make_room(text, character.len_utf8());
        text.push(if character == '\r' { '\n' } else { character });
    }
}

impl Drop for Records {
    fn drop(&mut self) {
        if let Some(text) = self.pasted.as_mut() {
            wipe(text);
        }
        for came in &mut self.came {
            if let Event::Paste(text) = &mut came.event {
                wipe(text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTER: u16 = 0x0d;
    const DOWN: u16 = 0x28;

    fn records() -> Records {
        let mut records = Records::new(|key| char::from_u32(key.into()));
        records.are_pastes_marked = true;
        records
    }

    fn character_records(text: &str) -> Vec<Record> {
        let record = |unit| Record {
            is_down: true,
            unit,
            repeats: 1,
            ..Record::default()
        };
        text.encode_utf16().map(record).collect()
    }

    fn written_out(record: &Record) -> String {
        format!(
            "\u{1b}[{};7;{};{};{};{}_",
            record.key,
            record.unit,
            u8::from(record.is_down),
            record.state,
            record.repeats
        )
    }

    /// A key pressed and let go, as the console writes it out.
    fn typed_with(key: u16, unit: u16, state: u32) -> String {
        [true, false]
            .map(|is_down| {
                written_out(&Record {
                    is_down,
                    key,
                    unit,
                    state,
                    repeats: 1,
                    ..Record::default()
                })
            })
            .concat()
    }

    fn typed(key: u16, unit: u16) -> String {
        typed_with(key, unit, 0)
    }

    /// `text` as a console writes out what no key stands for.
    fn without_a_key(text: &str) -> String {
        character_records(text).iter().map(written_out).collect()
    }

    fn events_of(records: &mut Records, text: &str) -> Vec<Event> {
        for record in character_records(text) {
            records.take(&record);
        }
        let is_let_go = |event: &Event| matches!(event, Event::Key(key) if key.is_release());
        records
            .came
            .drain(..)
            .map(|came| came.event)
            .filter(|event| !is_let_go(event))
            .collect()
    }

    fn pressed(code: KeyCode, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(code, modifiers))
    }

    fn plain(code: KeyCode) -> Event {
        pressed(code, KeyModifiers::NONE)
    }

    #[test]
    fn keys_that_come_at_once_stay_keys_and_only_what_is_marked_is_a_paste() {
        let pasted = [typed(0x41, 'a' as u16), typed(ENTER, 13)].concat();
        let text = [
            typed(ENTER, 13),
            typed(0x41, 'a' as u16),
            without_a_key("\u{1b}[200~"),
            pasted,
            without_a_key("\u{1b}[201~"),
            typed(0x1b, 0x1b),
            typed(DOWN, 0),
        ]
        .concat();
        assert_eq!(
            events_of(&mut records(), &text),
            [
                plain(KeyCode::Enter),
                plain(KeyCode::Char('a')),
                Event::Paste("a\n".to_owned()),
                plain(KeyCode::Esc),
                plain(KeyCode::Down),
            ]
        );
    }

    #[test]
    fn a_paste_may_come_as_text_and_in_parts() {
        let mut records = records();
        assert!(events_of(&mut records, "\u{1b}[200~x\u{1f600}").is_empty());
        assert!(records.is_in_a_paste());
        let more = [typed(ENTER, 13), "\u{e9}\u{1b}[201~".to_owned()].concat();
        let expected = Event::Paste("x\u{1f600}\n\u{e9}".to_owned());
        assert_eq!(events_of(&mut records, &more), [expected]);
        assert!(!records.is_in_a_paste());
    }

    #[test]
    fn a_paste_right_behind_an_escape_is_still_marked() {
        let sent = "\u{1b}\u{1b}[200~\r\u{1b}[201~";
        let expected = [plain(KeyCode::Esc), Event::Paste("\n".to_owned())];
        assert_eq!(events_of(&mut records(), sent), expected);
    }

    #[test]
    fn a_begin_inside_a_paste_takes_nothing_of_it() {
        let sent = "\u{1b}[200~first\u{1b}[200~second\u{1b}[201~";
        let expected = [Event::Paste("firstsecond".to_owned())];
        assert_eq!(events_of(&mut records(), sent), expected);
    }

    #[test]
    fn a_typed_escape_never_begins_a_mark() {
        let keys = [(0x1b, '\u{1b}'), (0xdb, '['), (0x32, '2'), (0x30, '0')];
        let text = keys.map(|(key, character)| typed(key, character as u16));
        let expected = [
            KeyCode::Esc,
            KeyCode::Char('['),
            KeyCode::Char('2'),
            KeyCode::Char('0'),
        ];
        assert_eq!(
            events_of(&mut records(), &text.concat()),
            expected.map(plain)
        );
    }

    #[test]
    fn a_key_is_told_with_what_was_held() {
        let control_c = typed_with(0x43, 3, 0x0008);
        let large_control_c = typed_with(0x43, 3, 0x0008 | SHIFT_PRESSED);
        let at = typed_with(0x51, '@' as u16, 0x0001 | 0x0008);
        let back = typed_with(0x09, 9, SHIFT_PRESSED);
        let both = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
        assert_eq!(
            events_of(
                &mut records(),
                &[control_c, large_control_c, at, back].concat()
            ),
            [
                pressed(KeyCode::Char('c'), KeyModifiers::CONTROL),
                pressed(KeyCode::Char('C'), both),
                pressed(
                    KeyCode::Char('@'),
                    KeyModifiers::CONTROL | KeyModifiers::ALT
                ),
                pressed(KeyCode::BackTab, KeyModifiers::SHIFT),
            ]
        );
    }

    #[test]
    fn keys_of_a_terminal_that_writes_no_records_are_read_too() {
        let sent = "\u{1b}[B\u{1b}OA\u{1b}[1;5C\u{1b}[3~\u{1b}[Z\u{1b}[15~\u{1b}OP\u{1b}x";
        let expected = [
            plain(KeyCode::Down),
            plain(KeyCode::Up),
            pressed(KeyCode::Right, KeyModifiers::CONTROL),
            plain(KeyCode::Delete),
            pressed(KeyCode::BackTab, KeyModifiers::SHIFT),
            plain(KeyCode::F(5)),
            plain(KeyCode::F(1)),
            pressed(KeyCode::Char('x'), KeyModifiers::ALT),
        ];
        assert_eq!(events_of(&mut records(), sent), expected);
        assert_eq!(events_of(&mut records(), &without_a_key(sent)), expected);
    }

    #[test]
    fn a_key_held_down_and_a_character_typed_by_its_number_are_not_lost() {
        let held = Record {
            is_down: true,
            key: DOWN,
            repeats: 3,
            ..Record::default()
        };
        let digit = typed_with(0x61, 0, 0x0002);
        let by_number = Record {
            key: ALT_KEY,
            unit: 0xe9,
            repeats: 1,
            ..Record::default()
        };
        let text = [written_out(&held), digit, written_out(&by_number)].concat();
        let mut expected = vec![plain(KeyCode::Down); 3];
        expected.push(plain(KeyCode::Char('\u{e9}')));
        assert_eq!(events_of(&mut records(), &text), expected);
    }

    #[test]
    fn a_console_is_believed_only_what_it_answers() {
        let answered = |text: &str| {
            let mut records = records();
            assert!(events_of(&mut records, text).is_empty());
            records.answered
        };
        let knows_both = answered("\u{1b}[?2004;2$y\u{1b}[?9001;1$y");
        assert!(knows_both.is_whole() && knows_both.can_tell_a_paste());
        let knows_one = answered("\u{1b}[?2004;0$y\u{1b}[?9001;2$y");
        assert!(knows_one.is_whole() && !knows_one.can_tell_a_paste());
        let anothers = answered("\u{1b}[?61;6c\u{1b}[?25;1$y\u{1b}[?2004;2$y\u{1b}[?61;6c");
        assert!(!anothers.is_whole() && !anothers.can_tell_a_paste());
    }

    #[test]
    fn a_paste_without_its_end_is_handed_over_and_its_rest_is_no_key_for_certain() {
        let mut records = records();
        assert!(events_of(&mut records, "\u{1b}[200~ab").is_empty());
        assert!(events_of(&mut records, "1~").is_empty());
        records.end_what_was_begun();
        for record in character_records("c") {
            records.take(&record);
        }
        let came: Vec<_> = records.came.drain(..).collect();
        assert_eq!(came[0].event, Event::Paste("ab".to_owned()));
        assert_eq!(came[1].event, plain(KeyCode::Char('c')));
        assert!(came[1].may_be_pasted);
        records.trust_the_keys_again();
        records.take(&character_records("t")[0]);
        assert!(!records.came.pop_front().expect("a key").may_be_pasted);
        assert!(events_of(&mut records, "\u{1b}[201~").is_empty());
        for record in character_records("d") {
            records.take(&record);
        }
        assert!(!records.came[0].may_be_pasted);
    }

    #[test]
    fn a_mark_that_was_cut_off_takes_no_later_key_with_it() {
        let mut records = records();
        assert!(events_of(&mut records, "\u{1b}[20").is_empty());
        assert!(records.is_half_told());
        records.end_what_was_begun();
        assert_eq!(events_of(&mut records, "k"), [plain(KeyCode::Char('k'))]);
    }

    #[test]
    fn unread_keys_are_told_as_their_records_and_a_paste_is_not() {
        let mut records = records();
        let sent = [
            typed_with(0x43, 3, 0x0008),
            "\u{1b}[200~q\u{1b}[201~\u{1b}[1;5B".to_owned(),
        ];
        for record in character_records(&sent.concat()) {
            records.take(&record);
        }
        let expected = [
            (0x43, true, 3, 0x0008),
            (0x43, false, 3, 0x0008),
            (DOWN, true, 0, 0x0004),
        ];
        let keys = records.take_unread_keys();
        let told = keys
            .iter()
            .map(|one| (one.key, one.is_down, one.unit, one.state));
        assert_eq!(told.collect::<Vec<_>>(), expected);
        assert_eq!(keys[0].scan_code, 7);
    }

    #[test]
    fn records_of_a_console_that_marks_nothing_are_handed_over_as_they_come() {
        let mut records = Records::new(|_| None);
        for is_down in [true, false] {
            records.take(&Record {
                is_down,
                key: 0x41,
                unit: 'a' as u16,
                repeats: 2,
                ..Record::default()
            });
        }
        let code = KeyCode::Char('a');
        let let_go = KeyEvent::new_with_kind(code, KeyModifiers::NONE, KeyEventKind::Release);
        let came = records.came.drain(..).map(|came| came.event);
        assert_eq!(came.collect::<Vec<_>>(), [plain(code), Event::Key(let_go)]);
    }
}
