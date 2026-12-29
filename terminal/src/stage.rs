//! The terminal taken for drawing, and put back as it was: once by whoever took it, or at once from any thread when a
//! signal or a panic comes first.

use std::io::{self, IsTerminal, Stdout, stdout};
use std::mem::ManuallyDrop;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor::{MoveUp, Show};
#[cfg(unix)]
use ratatui::crossterm::event;
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste, Event};
use ratatui::crossterm::execute;
use ratatui::crossterm::style::Print;
use ratatui::crossterm::terminal::{
    self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode,
    enable_raw_mode,
};

use crate::paste::drop_the_rest;
use crate::wrap::wrapped;

pub const NO_TERMINAL: &str =
    "the terminal interface needs a terminal, and standard output is not one";

use modes::Modes;
#[cfg(unix)]
pub(crate) use modes::{from_the_background, on_the_terminal};

pub type Drawing = Terminal<CrosstermBackend<Stdout>>;

const LOOKED_FOR_AN_END_EVERY: Duration = Duration::from_millis(100);

/// How the terminal was before it was taken, none while it is not.
static BEFORE: Mutex<Option<Modes>> = Mutex::new(None);

/// How it was before, while another program has it.
static HANDED_OVER: Mutex<Option<Modes>> = Mutex::new(None);

/// What a program may leave behind that did not put the terminal back, each undone: the second screen, the part of the
/// window that scrolls, colours, keys for programs, the mouse, what is told of the window and its colours, how keys are
/// told, lines that do not wrap, and a frame that is held back. The cursor is kept, since the first two move it.
const UNDONE: &str = concat!(
    "\u{1b}[?2026l",
    "\u{1b}7\u{1b}[?1049l",
    "\u{1b}7\u{1b}[r\u{1b}8",
    "\u{1b}[0m\u{1b}[?1l\u{1b}>",
    "\u{1b}[?1000l\u{1b}[?1002l\u{1b}[?1003l\u{1b}[?1006l\u{1b}[?1016l",
    "\u{1b}[?1004l\u{1b}[?2031l\u{1b}[?2004l\u{1b}[?9001l",
    "\u{1b}[<u\u{1b}[>4m\u{1b}[?7h\u{1b}[?25h",
);

fn before() -> MutexGuard<'static, Option<Modes>> {
    BEFORE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The terminal as long as it is taken; dropped, it is put back.
#[must_use = "dropped, it puts the terminal back"]
pub struct Stage {
    pub drawing: ManuallyDrop<Drawing>,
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
            *before = Some(Modes::now());
        }
        enter()?;
        let drawing = Terminal::new(CrosstermBackend::new(stdout())).map_err(refused)?;
        Ok(Stage {
            drawing: ManuallyDrop::new(drawing),
        })
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        put_back();
        *handed_over() = None;
        // ratatui's own drop shows the cursor once more and prints where it cannot, which panics when the terminal that
        // is printed to is gone. Its memory is left then, for the program is about to end.
        if self.drawing.show_cursor().is_ok() {
            // SAFETY: it is dropped here alone, and nothing uses it afterwards.
            unsafe { ManuallyDrop::drop(&mut self.drawing) };
        }
    }
}

fn handed_over() -> MutexGuard<'static, Option<Modes>> {
    HANDED_OVER.lock().unwrap_or_else(PoisonError::into_inner)
}

fn refused(error: std::io::Error) -> String {
    put_back();
    format!("the terminal could not be set up: {error}")
}

fn enter() -> Result<(), String> {
    enable_raw_mode().map_err(refused)?;
    execute!(stdout(), EnterAlternateScreen, EnableBracketedPaste).map_err(refused)?;
    #[cfg(windows)]
    crate::console::begin().map_err(refused)?;
    Ok(())
}

/// Whether the key handed over last may be pasted: every key of a Windows console that marks no paste, and what comes
/// behind a paste whose end was lost.
pub fn has_pastes_as_keys() -> bool {
    #[cfg(windows)]
    return crate::console::may_be_pasted();
    #[cfg(unix)]
    false
}

/// The next thing the user did, none when nothing came within `wait`.
#[cfg(windows)]
pub fn next_event(wait: Duration) -> io::Result<Option<Event>> {
    crate::console::next_event(wait)
}

/// The next thing the user did, none when nothing came within `wait`.
///
/// crossterm 0.29 reads a terminal that is gone for ever, so the wait is done here, and it is only let read one that is
/// there.
#[cfg(unix)]
pub fn next_event(wait: Duration) -> io::Result<Option<Event>> {
    let gone = || io::Error::new(io::ErrorKind::NotConnected, "the terminal is gone");
    let mut left = wait;
    if is_gone() {
        return Err(gone());
    }
    if !event::poll(Duration::ZERO)? {
        match looked_at(wait) {
            Looked::Gone => return Err(gone()),
            Looked::Quiet => return Ok(None),
            Looked::Something => left = Duration::ZERO,
            Looked::CannotSay => {}
        }
    }
    event::poll(left)?.then(event::read).transpose()
}

#[cfg(unix)]
enum Looked {
    Something,
    Quiet,
    Gone,
    /// macOS answers nothing of a terminal that was opened by its general name.
    CannotSay,
}

#[cfg(unix)]
fn looked_at(wait: Duration) -> Looked {
    let looked = on_the_terminal(|terminal| {
        let mut asked = libc::pollfd {
            fd: terminal,
            events: libc::POLLIN,
            revents: 0,
        };
        let wait = libc::c_int::try_from(wait.as_millis()).unwrap_or(libc::c_int::MAX);
        // SAFETY: one descriptor is asked about, which is open.
        let count = unsafe { libc::poll(&raw mut asked, 1, wait) };
        match asked.revents {
            _ if count <= 0 => Looked::Quiet,
            what if what & libc::POLLNVAL != 0 => Looked::CannotSay,
            what if what & (libc::POLLHUP | libc::POLLERR) != 0 => Looked::Gone,
            _ => Looked::Something,
        }
    });
    looked.unwrap_or(Looked::Gone)
}

/// Whether the window was closed.
#[cfg(unix)]
pub fn is_gone() -> bool {
    matches!(looked_at(Duration::ZERO), Looked::Gone)
}

/// Whether the window was closed, which a console tells by its event alone.
#[cfg(windows)]
pub fn is_gone() -> bool {
    false
}

/// Puts the terminal back for another program, until [`take_back`].
pub fn hand_over() {
    let modes = before().clone();
    #[cfg(windows)]
    if modes.is_some() {
        crate::console::hand_over();
    }
    put_back();
    if modes.is_some() {
        *handed_over() = modes;
    }
}

/// Undoes what another program left behind, for whoever has the terminal next; none when it was not handed over.
pub fn undo() -> Option<Modes> {
    let modes = handed_over().take()?;
    modes.take_back();
    let _ = execute!(stdout(), Print(UNDONE));
    Some(modes)
}

pub fn is_handed_over() -> bool {
    handed_over().is_some()
}

fn columns_of(size: std::io::Result<(u16, u16)>) -> usize {
    let known = size.ok().filter(|(columns, _)| *columns > 0);
    known.map_or(80, |(columns, _)| usize::from(columns))
}

/// Says `words` beneath what stands on the terminal and waits until the user pressed a key or `is_ending`. The words are
/// taken away again, since they are no part of what the other program said.
pub fn await_key(words: &str, is_ending: &dyn Fn() -> bool) {
    if enable_raw_mode().is_err() {
        return;
    }
    let lines = wrapped(words, columns_of(terminal::size()) - 1);
    let _ = execute!(stdout(), Print("\r\n"), Print(lines.join("\r\n")));
    drop_the_rest(&mut next_event);
    while !is_ending() {
        match next_event(LOOKED_FOR_AN_END_EVERY) {
            Ok(Some(Event::Key(key))) if key.is_press() => break,
            Ok(_) => {}
            Err(_) => break,
        }
    }
    // The other program may have left its cursor above words of its own, so only these lines are cleared.
    let _ = execute!(stdout(), Print("\r"), Clear(ClearType::CurrentLine));
    for _ in 1..lines.len() {
        let _ = execute!(stdout(), MoveUp(1), Clear(ClearType::CurrentLine));
    }
}

/// Takes the terminal again after another program had it, however that one left it, once `before_it` was done where its
/// words still stand; whether it had been handed over.
pub fn take_back(before_it: impl FnOnce()) -> Result<bool, String> {
    let Some(modes) = undo() else {
        return Ok(false);
    };
    *before() = Some(modes);
    before_it();
    enter().map(|()| true)
}

/// Puts the terminal back as it was; nothing when it is not taken.
pub fn put_back() {
    let mut before = before();
    let Some(modes) = before.take() else {
        return;
    };
    let _ = execute!(stdout(), DisableBracketedPaste, LeaveAlternateScreen, Show);
    #[cfg(windows)]
    crate::console::stop_marking();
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

    #[derive(Clone)]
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

        /// Another program may have left any mode behind.
        pub fn take_back(&self) {
            self.put_back();
        }

        pub fn put_back(&self) {
            for (which, mode) in self.0 {
                if let Some(mode) = mode {
                    // SAFETY: as in `now`.
                    unsafe { SetConsoleMode(GetStdHandle(which), mode) };
                }
            }
        }
    }
}

/// crossterm remembers what it finds when it is asked for a raw terminal, and that is what a program that was killed left.
#[cfg(unix)]
mod modes {
    use std::fs::File;
    use std::mem::MaybeUninit;
    use std::os::fd::{AsRawFd, RawFd};

    #[derive(Clone)]
    pub struct Modes(Option<libc::termios>);

    /// The terminal as crossterm finds it: standard input, or the process's own where that is none.
    pub fn on_the_terminal<T>(work: impl FnOnce(RawFd) -> T) -> Option<T> {
        // SAFETY: it only looks at the descriptor.
        if unsafe { libc::isatty(libc::STDIN_FILENO) } == 1 {
            return Some(work(libc::STDIN_FILENO));
        }
        let terminal = File::options().read(true).write(true).open("/dev/tty");
        terminal.ok().map(|terminal| work(terminal.as_raw_fd()))
    }

    /// Runs `work` with SIGTTOU held back, which stops a program in the background that changes its terminal.
    pub fn from_the_background(work: impl FnOnce()) {
        // SAFETY: the sets are the locals, and the one before is put back.
        unsafe {
            let mut held = MaybeUninit::<libc::sigset_t>::zeroed();
            let mut before = MaybeUninit::<libc::sigset_t>::zeroed();
            libc::sigemptyset(held.as_mut_ptr());
            libc::sigaddset(held.as_mut_ptr(), libc::SIGTTOU);
            libc::pthread_sigmask(libc::SIG_BLOCK, held.as_ptr(), before.as_mut_ptr());
            work();
            libc::pthread_sigmask(libc::SIG_SETMASK, before.as_ptr(), std::ptr::null_mut());
        }
    }

    impl Modes {
        pub fn now() -> Modes {
            let read = |terminal| {
                let mut modes = MaybeUninit::<libc::termios>::zeroed();
                // SAFETY: the modes are written into the local, which is read only then.
                unsafe {
                    (libc::tcgetattr(terminal, modes.as_mut_ptr()) == 0)
                        .then(|| modes.assume_init())
                }
            };
            Modes(on_the_terminal(read).flatten())
        }

        /// A program with jobs of its own puts itself in the terminal's foreground, and killed it stays there. The shell's
        /// is never taken, nor that of a shell inside another one: where that has the keyboard this process is in the background, and the system stops it until
        /// the user brings it back.
        pub fn take_back(&self) {
            on_the_terminal(|terminal| {
                // SAFETY: they take numbers alone.
                let is_left_behind = unsafe {
                    let now = libc::tcgetpgrp(terminal);
                    let shells = [libc::getsid(0), libc::getppid()];
                    now != libc::getpgrp()
                        && !shells.map(|shell| libc::getpgid(shell)).contains(&now)
                };
                if is_left_behind {
                    // SAFETY: as above, and the group is this process's own.
                    from_the_background(|| unsafe {
                        libc::tcsetpgrp(terminal, libc::getpgrp());
                    });
                }
            });
            self.put_back();
        }

        pub fn put_back(&self) {
            if let Some(modes) = &self.0 {
                on_the_terminal(|terminal| {
                    // SAFETY: the modes are those the system answered.
                    unsafe { libc::tcsetattr(terminal, libc::TCSADRAIN, modes) }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::columns_of;

    #[test]
    fn a_terminal_that_does_not_know_its_width_is_taken_for_one_of_80_columns() {
        assert_eq!(columns_of(Ok((120, 30))), 120);
        assert_eq!(columns_of(Ok((0, 0))), 80);
        assert_eq!(columns_of(Err(std::io::ErrorKind::Other.into())), 80);
    }
}
