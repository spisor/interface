//! The terminal taken for drawing, and put back as it was: once by whoever took it, or at once from any thread when a
//! signal or a panic comes first.

use std::io::{IsTerminal, Stdout, stdout};
use std::sync::{Mutex, MutexGuard, PoisonError};

use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor::Show;
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};

pub const NO_TERMINAL: &str =
    "the terminal interface needs a terminal, and standard output is not one";

pub type Drawing = Terminal<CrosstermBackend<Stdout>>;

/// How the terminal was before it was taken, none while it is not.
static BEFORE: Mutex<Option<modes::Modes>> = Mutex::new(None);

fn before() -> MutexGuard<'static, Option<modes::Modes>> {
    BEFORE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The terminal as long as it is taken; dropped, it is put back.
#[must_use = "dropped, it puts the terminal back"]
pub struct Stage {
    pub drawing: Drawing,
}

pub fn is_there() -> bool {
    stdout().is_terminal()
}

impl Stage {
    pub fn take() -> Result<Stage, String> {
        if !is_there() {
            return Err(NO_TERMINAL.to_owned());
        }
        {
            let mut before = before();
            if before.is_some() {
                return Err("the terminal is taken already".to_owned());
            }
            *before = Some(modes::Modes::now());
        }
        let refused = |error: std::io::Error| {
            put_back();
            format!("the terminal could not be set up: {error}")
        };
        enable_raw_mode().map_err(refused)?;
        execute!(stdout(), EnterAlternateScreen, EnableBracketedPaste).map_err(refused)?;
        let drawing = Terminal::new(CrosstermBackend::new(stdout())).map_err(refused)?;
        Ok(Stage { drawing })
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        put_back();
    }
}

/// Puts the terminal back as it was; nothing when it is not taken.
pub fn put_back() {
    let mut before = before();
    let Some(modes) = before.take() else {
        return;
    };
    let _ = execute!(stdout(), DisableBracketedPaste, LeaveAlternateScreen, Show);
    let _ = disable_raw_mode();
    modes.put_back();
}

/// Puts the terminal back for a program that hangs, perhaps while it writes to the terminal, and gives up when that
/// does not come to an end.
#[cfg(unix)]
pub fn put_back_or_give_up() {
    const PATIENCE: std::time::Duration = std::time::Duration::from_millis(500);
    let (done, is_done) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        put_back();
        let _ = done.send(());
    });
    let _ = is_done.recv_timeout(PATIENCE);
}

/// Makes a panic put the terminal back before its message is printed, for a program that is all Rust.
pub fn put_back_on_panic() {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        put_back();
        hook(panic);
    }));
}

/// crossterm sets a console's flags on leaving instead of putting back those that were there.
#[cfg(windows)]
mod modes {
    use windows_sys::Win32::System::Console::{
        GetConsoleMode, GetStdHandle, STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        SetConsoleMode,
    };

    pub struct Modes([(STD_HANDLE, Option<u32>); 2]);

    impl Modes {
        pub fn now() -> Modes {
            Modes([STD_INPUT_HANDLE, STD_OUTPUT_HANDLE].map(|which| {
                let mut mode = 0;
                // SAFETY: a handle that is no console is refused, and the mode is written into the local.
                let is_read = unsafe { GetConsoleMode(GetStdHandle(which), &raw mut mode) } != 0;
                (which, is_read.then_some(mode))
            }))
        }

        pub fn put_back(self) {
            for (which, mode) in self.0 {
                if let Some(mode) = mode {
                    // SAFETY: as in `now`.
                    unsafe { SetConsoleMode(GetStdHandle(which), mode) };
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod modes {
    pub struct Modes;

    impl Modes {
        pub fn now() -> Modes {
            Modes
        }

        pub fn put_back(self) {}
    }
}
