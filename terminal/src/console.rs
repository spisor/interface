//! A Windows console read by its own records, since only so what was pasted is told from what was typed for certain.

use std::fs::File;
use std::io::{self, stdout};
use std::os::windows::io::AsRawHandle;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ratatui::crossterm::event::Event;
use ratatui::crossterm::execute;
use ratatui::crossterm::style::Print;
use windows_sys::Win32::Foundation::{HANDLE, WAIT_FAILED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Console::{
    ENABLE_VIRTUAL_TERMINAL_INPUT, FlushConsoleInputBuffer, GetConsoleMode, INPUT_RECORD,
    INPUT_RECORD_0, KEY_EVENT, KEY_EVENT_RECORD, KEY_EVENT_RECORD_0, ReadConsoleInputW,
    SetConsoleMode, WINDOW_BUFFER_SIZE_EVENT, WriteConsoleInputW,
};
use windows_sys::Win32::System::Threading::WaitForSingleObject;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, MAPVK_VK_TO_CHAR, MapVirtualKeyExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::paste::pause_within;
use crate::records::{Known, Record, Records};

/// How long a console is waited for that is asked for the first time what it can do.
const LONGEST_ANSWER: Duration = Duration::from_millis(500);
/// How long nothing may come before a paste counts as over whose end the console spoiled.
const END_IS_LOST: Duration = Duration::from_secs(2);
/// How long nothing came before a key that a hand presses and no paste brings.
const PAUSE_OF_A_HAND: Duration = Duration::from_millis(300);
/// How long after such a paste keys may be the rest of it.
const REST_MAY_COME: Duration = Duration::from_secs(7);
/// Asks for marks around a paste and for whole records.
const QUESTIONS: &str = "\u{1b}[?2004$p\u{1b}[?9001$p";
const RECORDS_AT_ONCE: usize = 128;
const WRITE_WHOLE_RECORDS: &str = "\u{1b}[?9001h";
const WRITE_RECORDS_NO_MORE: &str = "\u{1b}[?9001l";

/// The console's input, open as long as the terminal is taken.
struct Reading {
    input: File,
    records: Records,
    last_came: Instant,
    /// Since when keys may be the rest of a paste whose end was lost, or that began before the console marked any.
    unsure_since: Option<Instant>,
    /// Whether the console marks its pastes as soon as it says that it can.
    is_to_mark: bool,
}

static KNOWN: Mutex<Known> = Mutex::new(Known::Nothing);

static READING: Mutex<Option<Reading>> = Mutex::new(None);

/// The input's mode before pastes were marked, none while they are not. It is apart from what is read, for a panic in
/// the midst of reading puts the terminal back.
static MODE_BEFORE: Mutex<Option<u32>> = Mutex::new(None);

fn held<T>(held: &'static Mutex<T>) -> MutexGuard<'static, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What stands on a key in the layout of the window the user types in.
fn written_on(key: u16) -> Option<char> {
    /// Set for a key that waits for the next one, as an accent does.
    const WAITS: u32 = 0x8000_0000;
    // SAFETY: they take numbers and handles alone, and one of nothing is allowed.
    let written = unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
        MapVirtualKeyExW(key.into(), MAPVK_VK_TO_CHAR, GetKeyboardLayout(thread))
    };
    char::from_u32(written).filter(|_| written != 0 && written & WAITS == 0)
}

fn open_input() -> io::Result<File> {
    File::options().read(true).write(true).open("CONIN$")
}

impl Reading {
    fn begin() -> io::Result<Reading> {
        Ok(Reading {
            input: open_input()?,
            records: Records::new(written_on),
            last_came: Instant::now(),
            unsure_since: None,
            is_to_mark: false,
        })
    }

    fn handle(&self) -> HANDLE {
        self.input.as_raw_handle()
    }

    /// Takes what comes within `wait`; whether something did.
    fn take(&mut self, wait: Duration) -> io::Result<bool> {
        let wait = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: the handle is open.
        match unsafe { WaitForSingleObject(self.handle(), wait) } {
            WAIT_OBJECT_0 => {}
            WAIT_FAILED => return Err(io::Error::last_os_error()),
            _ => return Ok(false),
        }
        // SAFETY: a record is plain numbers, for which nothing is a value.
        let mut came: [INPUT_RECORD; RECORDS_AT_ONCE] = unsafe { std::mem::zeroed() };
        let mut count = 0;
        // SAFETY: at most as many are written as there is room for.
        let is_read = unsafe {
            ReadConsoleInputW(
                self.handle(),
                came.as_mut_ptr(),
                RECORDS_AT_ONCE as u32,
                &raw mut count,
            )
        };
        if is_read == 0 {
            return Err(io::Error::last_os_error());
        }
        for record in &came[..count as usize] {
            self.take_record(record);
        }
        Ok(true)
    }

    fn take_record(&mut self, record: &INPUT_RECORD) {
        match u32::from(record.EventType) {
            KEY_EVENT => {
                // SAFETY: its type says which of them it is.
                let key = unsafe { record.Event.KeyEvent };
                self.look_at_the_time();
                self.records.take(&Record {
                    is_down: key.bKeyDown != 0,
                    key: key.wVirtualKeyCode,
                    scan_code: key.wVirtualScanCode,
                    // SAFETY: the console is read by its wide function.
                    unit: unsafe { key.uChar.UnicodeChar },
                    state: key.dwControlKeyState,
                    repeats: key.wRepeatCount,
                });
                self.note_whether_it_is_unsure();
            }
            WINDOW_BUFFER_SIZE_EVENT => {
                // SAFETY: as above.
                let size = unsafe { record.Event.WindowBufferSizeEvent.dwSize };
                let [columns, lines] = [size.X, size.Y].map(|one| one.try_into().unwrap_or(0));
                self.records.push(Event::Resize(columns, lines), Vec::new());
            }
            _ => {}
        }
    }

    /// Asks the console whether it can tell a paste, and keeps what the user types meanwhile. One that said nothing once is
    /// asked again and not waited for.
    fn ask(&mut self) -> io::Result<()> {
        let known = *held(&KNOWN);
        if known.is_settled() {
            return Ok(());
        }
        execute!(stdout(), Print(QUESTIONS))?;
        let began = Instant::now();
        while known == Known::Nothing
            && !self.records.answered.is_whole()
            && began.elapsed() < LONGEST_ANSWER
        {
            self.take(LONGEST_ANSWER.saturating_sub(began.elapsed()))?;
        }
        Ok(())
    }

    /// Has the console mark its pastes once it is known to be able to, which it may say late.
    fn hear_the_answer(&mut self, is_late: bool) -> io::Result<()> {
        if !self.is_to_mark || self.records.are_pastes_marked {
            return Ok(());
        }
        let known = {
            let mut known = held(&KNOWN);
            *known = known.after(&self.records.answered);
            *known
        };
        if known == Known::CanTellAPaste {
            self.mark_pastes(is_late)?;
        }
        Ok(())
    }

    /// Has the console mark its pastes from now on, and write every key as its whole record.
    fn mark_pastes(&mut self, is_late: bool) -> io::Result<()> {
        let mut mode = 0;
        // SAFETY: the handle is open, and the mode is written into the local.
        if unsafe { GetConsoleMode(self.handle(), &raw mut mode) } == 0 {
            return Err(io::Error::last_os_error());
        }
        *held(&MODE_BEFORE) = Some(mode);
        execute!(stdout(), Print(WRITE_WHOLE_RECORDS))?;
        // SAFETY: as above.
        if unsafe { SetConsoleMode(self.handle(), mode | ENABLE_VIRTUAL_TERMINAL_INPUT) } == 0 {
            let refused = io::Error::last_os_error();
            stop_marking();
            return Err(refused);
        }
        if is_late {
            while self.take(Duration::ZERO)? {}
            self.records.mark_from_now_on();
            self.note_whether_it_is_unsure();
        } else {
            self.records.are_pastes_marked = true;
        }
        Ok(())
    }

    /// What the time says of the key that comes now.
    fn look_at_the_time(&mut self) {
        if self.last_came.elapsed() >= PAUSE_OF_A_HAND {
            self.records.is_after_a_pause = true;
        }
        self.last_came = Instant::now();
        if self
            .unsure_since
            .is_some_and(|since| since.elapsed() >= REST_MAY_COME)
        {
            self.records.trust_the_keys_again();
        }
    }

    fn note_whether_it_is_unsure(&mut self) {
        self.unsure_since = self
            .records
            .is_unsure()
            .then(|| self.unsure_since.unwrap_or_else(Instant::now));
    }

    /// After how long a silence something is over, none when nothing is begun.
    fn longest_silence(&self) -> Option<Duration> {
        let within = self.records.held_back().map(pause_within);
        within.or_else(|| self.records.is_half_told().then_some(END_IS_LOST))
    }

    /// Looks at how long nothing came, once nothing waits to be read.
    fn hear_the_silence(&mut self) {
        let silence = self.last_came.elapsed();
        if self
            .longest_silence()
            .is_none_or(|longest| silence < longest)
        {
            return;
        }
        if self.records.held_back().is_some() {
            self.records.hand_over_what_came_at_once();
        } else {
            self.records.end_what_was_begun();
        }
        self.note_whether_it_is_unsure();
    }

    /// How long to wait at most, as something begun may be over before.
    fn patience(&self, left: Duration) -> Duration {
        let longest = self.longest_silence();
        longest.map_or(left, |longest| {
            left.min(longest.saturating_sub(self.last_came.elapsed()))
        })
    }

    /// Puts keys back into the input for whoever reads next.
    fn put_in(&self, keys: &[Record]) {
        let records: Vec<INPUT_RECORD> = keys.iter().map(input_record).collect();
        let count = u32::try_from(records.len()).unwrap_or(u32::MAX);
        let mut written = 0;
        // SAFETY: the handle is open, and as many are read as there are.
        unsafe { WriteConsoleInputW(self.handle(), records.as_ptr(), count, &raw mut written) };
    }
}

fn input_record(key: &Record) -> INPUT_RECORD {
    INPUT_RECORD {
        EventType: KEY_EVENT as u16,
        Event: INPUT_RECORD_0 {
            KeyEvent: KEY_EVENT_RECORD {
                bKeyDown: key.is_down.into(),
                wRepeatCount: key.repeats,
                wVirtualKeyCode: key.key,
                wVirtualScanCode: key.scan_code,
                uChar: KEY_EVENT_RECORD_0 {
                    UnicodeChar: key.unit,
                },
                dwControlKeyState: key.state,
            },
        },
    }
}

/// Begins to read the console, which is raw and was asked for marks around a paste. One that cannot mark a paste is
/// read as it is.
pub fn begin() -> io::Result<()> {
    let mut reading = Reading::begin()?;
    reading.is_to_mark = true;
    reading.ask()?;
    reading.hear_the_answer(false)?;
    *held(&READING) = Some(reading);
    Ok(())
}

pub fn are_pastes_marked() -> bool {
    held(&MODE_BEFORE).is_some()
}

/// Has the console tell its keys as before; whether it had been asked for more.
fn unmark(input: HANDLE) -> bool {
    let Some(mode) = held(&MODE_BEFORE).take() else {
        return false;
    };
    let _ = execute!(stdout(), Print(WRITE_RECORDS_NO_MORE));
    // SAFETY: the handle is open.
    unsafe { SetConsoleMode(input, mode) };
    true
}

/// Puts the input back as it was. A key that came since the last look would be text for whoever reads next, so it is
/// dropped.
pub fn stop_marking() {
    if let Ok(input) = open_input()
        && unmark(input.as_raw_handle())
    {
        // SAFETY: the handle is open.
        unsafe { FlushConsoleInputBuffer(input.as_raw_handle()) };
    }
}

/// Puts the input back as it was for another program, with the keys that were typed ahead for it.
pub fn hand_over() {
    let Some(mut reading) = held(&READING).take() else {
        return;
    };
    unmark(reading.handle());
    while matches!(reading.take(Duration::ZERO), Ok(true)) {}
    let keys = reading.records.take_unread_keys();
    if !keys.is_empty() {
        reading.put_in(&keys);
    }
}

/// The next thing the user did, none when nothing came within `wait`. While a paste comes in it waits on.
pub fn next_event(wait: Duration) -> io::Result<Option<Event>> {
    let mut held = held(&READING);
    // The terminal was put back since, so what was half read belongs to nobody.
    held.take_if(|reading| reading.records.are_pastes_marked != are_pastes_marked());
    if held.is_none() {
        *held = Some(Reading::begin()?);
    }
    let Some(reading) = held.as_mut() else {
        return Ok(None);
    };
    let mut began = Instant::now();
    loop {
        if let Some(came) = reading.records.came.pop_front() {
            return Ok(Some(came.event));
        }
        let left = wait.saturating_sub(began.elapsed());
        if reading.take(reading.patience(left))? {
            reading.hear_the_answer(true)?;
            if reading.records.is_in_a_paste() {
                began = Instant::now();
            }
            continue;
        }
        reading.hear_the_silence();
        if reading.records.came.is_empty() && began.elapsed() >= wait {
            return Ok(None);
        }
    }
}
