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
    KEY_EVENT, ReadConsoleInputW, SetConsoleMode, WINDOW_BUFFER_SIZE_EVENT,
};
use windows_sys::Win32::System::Threading::WaitForSingleObject;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, MAPVK_VK_TO_CHAR, MapVirtualKeyExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::records::{Answered, Record, Records};

/// How long a console may take to say what it can do. Every console says something, and mostly at once.
const LONGEST_ANSWER: Duration = Duration::from_millis(500);
/// Asks for marks around a paste, for whole records, and for the answer every console gives.
const QUESTIONS: &str = "\u{1b}[?2004$p\u{1b}[?9001$p\u{1b}[c";
const RECORDS_AT_ONCE: usize = 128;
const WRITE_WHOLE_RECORDS: &str = "\u{1b}[?9001h";
const WRITE_RECORDS_NO_MORE: &str = "\u{1b}[?9001l";

/// The console's input, open as long as the terminal is taken.
struct Reading {
    input: File,
    records: Records,
}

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
                self.records.take(&Record {
                    is_down: key.bKeyDown != 0,
                    key: key.wVirtualKeyCode,
                    // SAFETY: the console is read by its wide function.
                    unit: unsafe { key.uChar.UnicodeChar },
                    state: key.dwControlKeyState,
                    repeats: key.wRepeatCount,
                });
            }
            WINDOW_BUFFER_SIZE_EVENT => {
                // SAFETY: as above.
                let size = unsafe { record.Event.WindowBufferSizeEvent.dwSize };
                let [columns, lines] = [size.X, size.Y].map(|one| one.try_into().unwrap_or(0));
                self.records.events.push_back(Event::Resize(columns, lines));
            }
            _ => {}
        }
    }

    /// Asks the console whether it can tell a paste, and keeps what the user types meanwhile.
    fn ask(&mut self) -> io::Result<Answered> {
        execute!(stdout(), Print(QUESTIONS))?;
        let began = Instant::now();
        while !self.records.answered.is_whole && began.elapsed() < LONGEST_ANSWER {
            self.take(LONGEST_ANSWER.saturating_sub(began.elapsed()))?;
        }
        Ok(self.records.answered)
    }

    /// Has the console mark its pastes from now on, and write every key as its whole record.
    fn mark_pastes(&mut self) -> io::Result<()> {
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
        self.records.are_pastes_marked = true;
        Ok(())
    }
}

/// Begins to read the console, which is raw and was asked for marks around a paste. One that cannot mark a paste is
/// read as it is.
pub fn begin() -> io::Result<()> {
    let mut reading = Reading::begin()?;
    if reading.ask()?.can_tell_a_paste() {
        reading.mark_pastes()?;
    }
    *held(&READING) = Some(reading);
    Ok(())
}

pub fn are_pastes_marked() -> bool {
    held(&MODE_BEFORE).is_some()
}

/// Puts the input back as it was. A key that came since the last look would be text for whoever reads next, so it is
/// dropped.
pub fn stop_marking() {
    let Some(mode) = held(&MODE_BEFORE).take() else {
        return;
    };
    let _ = execute!(stdout(), Print(WRITE_RECORDS_NO_MORE));
    if let Ok(input) = open_input() {
        // SAFETY: the handle is open.
        unsafe {
            SetConsoleMode(input.as_raw_handle(), mode);
            FlushConsoleInputBuffer(input.as_raw_handle());
        }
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
        if let Some(event) = reading.records.events.pop_front() {
            return Ok(Some(event));
        }
        if !reading.take(wait.saturating_sub(began.elapsed()))? {
            return Ok(None);
        }
        if reading.records.is_in_a_paste() {
            began = Instant::now();
        }
    }
}
