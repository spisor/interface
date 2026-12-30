//! A terminal read here and not by crossterm, whose version 0.29 never returns from reading one that is gone, nor from
//! half a key. Looking whether it is there before crossterm reads does not help, since it may go in between.

use std::io::{self, ErrorKind, Read};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use ratatui::crossterm::event::Event;
use ratatui::crossterm::terminal::window_size;

use crate::sent::{AT_ONCE, Sent};
use crate::stage::{modes_of, on_the_terminal};
use crate::typing::overwrite;

/// After how long a silence the rest of a key is lost.
const REST_IS_LOST: Duration = Duration::from_secs(2);
/// What comes after this pause was typed by a hand, also in the midst of a paste.
const PAUSE_OF_A_HAND: Duration = Duration::from_millis(300);
const PAUSE_AFTER_AN_END: Duration = Duration::from_millis(10);

struct Reading {
    sent: Sent,
    last_came: Instant,
    /// Has something to read once the window has another size.
    resized: UnixStream,
}

static READING: Mutex<Option<Reading>> = Mutex::new(None);

enum Looked {
    Something,
    Resized,
    Quiet,
    Interrupted,
    Gone,
    /// macOS answers nothing of a terminal that was opened by its general name.
    CannotSay,
}

fn gone() -> io::Error {
    io::Error::new(ErrorKind::NotConnected, "the terminal is gone")
}

/// Whether the same can be asked again: a signal came, or another reader was faster.
fn is_passing(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock)
}

/// Whether reading nothing says no more than that Ctrl+D was typed or nothing was there, as in the modes another program
/// may have left. In raw mode it says that the terminal is gone.
fn may_read_nothing(terminal: RawFd) -> bool {
    modes_of(terminal)
        .is_some_and(|modes| modes.c_lflag & libc::ICANON != 0 || modes.c_cc[libc::VMIN] == 0)
}

fn look_at(terminal: RawFd, resized: Option<RawFd>, wait: Duration) -> io::Result<Looked> {
    // A descriptor below zero is passed over.
    let mut asked = [terminal, resized.unwrap_or(-1)].map(|fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    });
    let wait = libc::c_int::try_from(wait.as_millis()).unwrap_or(libc::c_int::MAX);
    // SAFETY: as many are asked about as there are, and those named are open.
    let count = unsafe { libc::poll(asked.as_mut_ptr(), asked.len() as libc::nfds_t, wait) };
    if count < 0 {
        let error = io::Error::last_os_error();
        return is_passing(&error)
            .then_some(Looked::Interrupted)
            .ok_or(error);
    }
    Ok(match asked.map(|one| one.revents) {
        [0, 0] => Looked::Quiet,
        [what, _] if what & libc::POLLNVAL != 0 => Looked::CannotSay,
        [what, _] if what & (libc::POLLHUP | libc::POLLERR) != 0 => Looked::Gone,
        [0, _] => Looked::Resized,
        _ => Looked::Something,
    })
}

/// Whether the window was closed.
pub fn is_gone() -> bool {
    let looked = on_the_terminal(|terminal| look_at(terminal, None, Duration::ZERO));
    matches!(looked, None | Some(Ok(Looked::Gone)))
}

impl Reading {
    /// The signal stays taken for the life of the process, since what it does otherwise is nothing.
    fn begin() -> io::Result<Reading> {
        let (reading, told) = Reading::with_its_resizes()?;
        signal_hook::low_level::pipe::register(libc::SIGWINCH, told)?;
        Ok(reading)
    }

    /// And where a resize is told to it.
    fn with_its_resizes() -> io::Result<(Reading, UnixStream)> {
        let (resized, told) = UnixStream::pair()?;
        resized.set_nonblocking(true)?;
        let reading = Reading {
            sent: Sent::new(),
            last_came: Instant::now(),
            resized,
        };
        Ok((reading, told))
    }

    /// Reads once what `terminal` has, so that it never waits for the rest of a key.
    fn read(&mut self, terminal: RawFd) -> io::Result<()> {
        let mut bytes = [0u8; AT_ONCE];
        // SAFETY: at most as many bytes are written as there is room for.
        let count = unsafe { libc::read(terminal, bytes.as_mut_ptr().cast(), bytes.len()) };
        match usize::try_from(count) {
            Ok(0) if may_read_nothing(terminal) => std::thread::sleep(PAUSE_AFTER_AN_END),
            Ok(0) => return Err(gone()),
            Ok(count) => {
                self.take(&bytes[..count]);
                overwrite(&mut bytes[..count]);
            }
            Err(_) => {
                let error = io::Error::last_os_error();
                return is_passing(&error).then_some(()).ok_or(error);
            }
        }
        Ok(())
    }

    fn take(&mut self, bytes: &[u8]) {
        if self.last_came.elapsed() >= PAUSE_OF_A_HAND && self.sent.is_the_way_out(bytes) {
            self.sent.end_what_was_begun();
        }
        self.sent.take(bytes);
        self.last_came = Instant::now();
    }

    fn new_size(&mut self) -> io::Result<Event> {
        self.hear_every_resize();
        let size = window_size()?;
        Ok(Event::Resize(size.columns, size.rows))
    }

    fn hear_every_resize(&mut self) {
        let mut told = [0; 64];
        while self.resized.read(&mut told).is_ok_and(|count| count > 0) {}
    }

    /// How long to wait at most, as something can be told at once or be over before.
    fn patience(&self, left: Duration) -> Duration {
        if self.sent.has_something() {
            Duration::ZERO
        } else if self.sent.is_half_told() {
            left.min(REST_IS_LOST.saturating_sub(self.last_came.elapsed()))
        } else {
            left
        }
    }

    fn hear_the_quiet(&mut self) {
        self.sent.hear_the_quiet();
        if self.sent.is_half_told() && self.last_came.elapsed() >= REST_IS_LOST {
            self.sent.end_what_was_begun();
        }
    }

    fn next_event(&mut self, terminal: RawFd, wait: Duration) -> io::Result<Option<Event>> {
        let began = Instant::now();
        loop {
            if let Some(event) = self.sent.next() {
                return Ok(Some(event));
            }
            let is_over = began.elapsed() >= wait;
            let patience = self.patience(wait.saturating_sub(began.elapsed()));
            match look_at(terminal, Some(self.resized.as_raw_fd()), patience)? {
                Looked::Something => self.read(terminal)?,
                Looked::Resized => return self.new_size().map(Some),
                Looked::Quiet => self.hear_the_quiet(),
                Looked::Interrupted => {}
                Looked::Gone => return Err(gone()),
                Looked::CannotSay => {
                    return Err(io::Error::new(
                        ErrorKind::Unsupported,
                        "standard input is not the terminal, and this system cannot wait for another one",
                    ));
                }
            }
            if is_over && !self.sent.has_something() {
                return Ok(None);
            }
        }
    }
}

/// Drops what was read and nobody took, since the terminal goes to another program or comes back from one.
pub fn forget() {
    let mut held = READING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(reading) = held.as_mut() {
        reading.sent.forget();
    }
}

/// The next thing the user did, none when nothing came within `wait`.
pub fn next_event(wait: Duration) -> io::Result<Option<Event>> {
    let mut held = READING.lock().unwrap_or_else(PoisonError::into_inner);
    if held.is_none() {
        *held = Some(Reading::begin()?);
    }
    let Some(reading) = held.as_mut() else {
        return Ok(None);
    };
    on_the_terminal(|terminal| reading.next_event(terminal, wait)).unwrap_or_else(|| Err(gone()))
}

#[cfg(all(test, not(miri)))]
mod tests {
    use std::fs::File;
    use std::io::Write;
    use std::os::fd::FromRawFd;
    use std::ptr::null_mut;

    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::*;

    const AT_ONCE_OR_NEVER: Duration = Duration::from_millis(200);

    /// A window, and the terminal in it.
    struct Window {
        window: File,
        terminal: File,
    }

    impl Window {
        fn open(change: impl FnOnce(&mut libc::termios)) -> Window {
            let mut ends = [0; 2];
            let [window, terminal] = &mut ends;
            // SAFETY: the two ends are written into the locals, which own them from then on.
            let opened = unsafe {
                assert_eq!(
                    libc::openpty(window, terminal, null_mut(), null_mut(), null_mut()),
                    0
                );
                Window {
                    window: File::from_raw_fd(*window),
                    terminal: File::from_raw_fd(*terminal),
                }
            };
            let mut modes = modes_of(opened.fd()).expect("it has modes");
            // SAFETY: the modes are the terminal's own.
            unsafe {
                libc::cfmakeraw(&raw mut modes);
                change(&mut modes);
                assert_eq!(
                    libc::tcsetattr(opened.fd(), libc::TCSANOW, &raw const modes),
                    0
                );
            }
            opened
        }

        fn raw() -> Window {
            Window::open(|_| {})
        }

        fn fd(&self) -> RawFd {
            self.terminal.as_raw_fd()
        }

        fn types(&mut self, keys: &[u8]) {
            self.window.write_all(keys).expect("it is typed");
            std::thread::sleep(Duration::from_millis(20));
        }

        /// Types beside the reader: macOS lets a write to a terminal wait once about 1,024 bytes are unread.
        fn types_more_than_a_mac_holds(&self, keys: Vec<u8>) -> std::thread::JoinHandle<()> {
            let mut window = self.window.try_clone().expect("the same window");
            let typing = std::thread::spawn(move || window.write_all(&keys).expect("it is typed"));
            std::thread::sleep(Duration::from_millis(20));
            typing
        }
    }

    fn key(code: KeyCode) -> Option<Event> {
        Some(Event::Key(code.into()))
    }

    fn reading() -> Reading {
        let (reading, told) = Reading::with_its_resizes().expect("it begins");
        // Closed, it would tell of a resize without end.
        std::mem::forget(told);
        reading
    }

    #[test]
    fn another_reader_that_was_faster_ends_nothing() {
        let mut window = Window::raw();
        // SAFETY: it takes numbers alone.
        assert_eq!(
            unsafe { libc::fcntl(window.fd(), libc::F_SETFL, libc::O_NONBLOCK) },
            0
        );
        let mut reading = reading();
        reading.read(window.fd()).expect("there is nothing to read");
        window.types(b"q");
        assert_eq!(
            reading.next_event(window.fd(), AT_ONCE_OR_NEVER).unwrap(),
            key(KeyCode::Char('q'))
        );
    }

    #[test]
    fn a_window_that_was_closed_is_gone_whatever_came_last() {
        for last in [&b""[..], b"\x1b[", b"\x1b[200~half", b"\xe2\x82"] {
            let mut window = Window::raw();
            let mut reading = reading();
            window.types(last);
            assert_eq!(
                reading.next_event(window.fd(), Duration::ZERO).unwrap(),
                None
            );
            let Window { window, terminal } = window;
            drop(window);
            for _ in 0..2 {
                let error = reading.next_event(terminal.as_raw_fd(), AT_ONCE_OR_NEVER);
                assert_eq!(error.unwrap_err().kind(), ErrorKind::NotConnected);
            }
            assert!(reading.read(terminal.as_raw_fd()).is_err());
        }
    }

    #[test]
    fn control_d_in_line_mode_closes_no_window() {
        let mut window = Window::open(|modes| {
            modes.c_lflag |= libc::ICANON;
            modes.c_cc[libc::VEOF] = 4;
        });
        let mut reading = reading();
        window.types(b"\x04");
        assert_eq!(
            reading.next_event(window.fd(), AT_ONCE_OR_NEVER).unwrap(),
            None
        );
        window.types(b"q\n");
        assert_eq!(
            reading.next_event(window.fd(), AT_ONCE_OR_NEVER).unwrap(),
            key(KeyCode::Char('q'))
        );
    }

    #[test]
    fn a_terminal_that_answers_without_anything_typed_is_there() {
        let window = Window::open(|modes| modes.c_cc[libc::VMIN] = 0);
        reading().read(window.fd()).expect("nothing was typed");
    }

    #[test]
    fn a_signal_shortens_no_wait_and_is_no_event() {
        extern "C" fn nothing(_: libc::c_int) {}
        let window = Window::raw();
        let handler: extern "C" fn(libc::c_int) = nothing;
        // SAFETY: the handler does nothing, and this thread waits for the one that signals it.
        let waiting = unsafe {
            libc::signal(libc::SIGUSR1, handler as libc::sighandler_t);
            libc::pthread_self() as usize
        };
        let signals = std::thread::spawn(move || {
            std::thread::sleep(AT_ONCE_OR_NEVER / 4);
            // SAFETY: as above.
            unsafe { libc::pthread_kill(waiting as libc::pthread_t, libc::SIGUSR1) }
        });
        let began = Instant::now();
        let event = reading().next_event(window.fd(), AT_ONCE_OR_NEVER).unwrap();
        assert_eq!(event, None);
        assert!(began.elapsed() >= AT_ONCE_OR_NEVER);
        assert_eq!(signals.join().unwrap(), 0);
        assert!(is_passing(&ErrorKind::Interrupted.into()));
    }

    #[test]
    fn every_resize_so_far_is_heard_at_once() {
        let window = Window::raw();
        let (mut reading, mut told) = Reading::with_its_resizes().expect("it begins");
        told.write_all(&[0; 100]).expect("it is told");
        let resized = reading.resized.as_raw_fd();
        let looked = look_at(window.fd(), Some(resized), Duration::ZERO);
        assert!(matches!(looked, Ok(Looked::Resized)));
        let _ = reading.new_size();
        let looked = look_at(window.fd(), Some(resized), Duration::ZERO);
        assert!(matches!(looked, Ok(Looked::Quiet)));
    }

    #[test]
    fn nothing_is_read_while_something_can_be_told() {
        let mut window = Window::raw();
        let mut reading = reading();
        window.types(b"ab");
        let first = reading.next_event(window.fd(), AT_ONCE_OR_NEVER).unwrap();
        assert_eq!(first, key(KeyCode::Char('a')));
        window.types(b"c");
        let second = reading.next_event(window.fd(), AT_ONCE_OR_NEVER).unwrap();
        assert_eq!(second, key(KeyCode::Char('b')));
        assert!(!reading.sent.has_something());
    }

    #[test]
    fn an_escape_that_ends_a_full_read_is_a_key_once_nothing_follows() {
        let mut window = Window::raw();
        let mut reading = reading();
        let typing =
            window.types_more_than_a_mac_holds([&[b'k'; AT_ONCE - 1][..], b"\x1b"].concat());
        for _ in 1..AT_ONCE {
            let event = reading.next_event(window.fd(), AT_ONCE_OR_NEVER).unwrap();
            assert_eq!(event, key(KeyCode::Char('k')));
        }
        typing.join().expect("it was typed");
        let began = Instant::now();
        let escape = reading.next_event(window.fd(), REST_IS_LOST).unwrap();
        assert_eq!(escape, key(KeyCode::Esc));
        assert!(began.elapsed() < REST_IS_LOST, "nothing is waited for");
        window.types(b"q");
        let after = reading.next_event(window.fd(), AT_ONCE_OR_NEVER).unwrap();
        assert_eq!(after, key(KeyCode::Char('q')));
    }

    #[test]
    fn a_key_whose_rest_is_lost_takes_no_later_one_with_it() {
        let mut window = Window::raw();
        let terminal = window.terminal.try_clone().expect("the same terminal");
        let mut reading = reading();
        window.types(b"\x1b[");
        let later = std::thread::spawn(move || {
            std::thread::sleep(REST_IS_LOST * 3 / 2);
            window.types(b"q");
            window
        });
        let event = reading.next_event(terminal.as_raw_fd(), REST_IS_LOST * 3);
        assert_eq!(event.unwrap(), key(KeyCode::Char('q')));
        later.join().expect("it was typed");
    }

    #[test]
    fn a_paste_over_a_line_that_stalls_is_one() {
        let mut window = Window::raw();
        let mut reading = reading();
        window.types(b"\x1b[200~abc");
        let stall = REST_IS_LOST + AT_ONCE_OR_NEVER;
        assert_eq!(reading.next_event(window.fd(), stall).unwrap(), None);
        window.types(b"def\rd\r\x1b[201~");
        let event = reading.next_event(window.fd(), AT_ONCE_OR_NEVER).unwrap();
        assert_eq!(event, Some(Event::Paste("abcdef\rd\r".to_owned())));
    }

    #[test]
    fn control_c_ends_a_paste_whose_end_is_lost_and_is_told() {
        let mut window = Window::raw();
        let mut reading = reading();
        window.types(b"\x1b[200~half");
        let event = reading.next_event(window.fd(), PAUSE_OF_A_HAND).unwrap();
        assert_eq!(event, None);
        std::thread::sleep(AT_ONCE_OR_NEVER);
        window.types(b"\x03");
        let paste = reading.next_event(window.fd(), AT_ONCE_OR_NEVER).unwrap();
        assert_eq!(paste, Some(Event::Paste("half".to_owned())));
        let way_out = reading.next_event(window.fd(), AT_ONCE_OR_NEVER).unwrap();
        let control_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(way_out, Some(Event::Key(control_c)));
    }

    #[test]
    fn control_c_right_behind_a_part_of_a_paste_belongs_to_it() {
        let mut reading = reading();
        reading.take(b"\x1b[200~");
        std::thread::sleep(PAUSE_OF_A_HAND);
        for part in [&b"half"[..], b"\x03", b"\x1b[201~"] {
            reading.take(part);
        }
        let expected = Event::Paste("half\u{3}".to_owned());
        assert_eq!(reading.sent.next(), Some(expected));
    }

    #[test]
    fn control_c_among_what_comes_after_a_pause_belongs_to_the_paste() {
        let mut reading = reading();
        reading.take(b"\x1b[200~");
        std::thread::sleep(PAUSE_OF_A_HAND);
        for part in [&b"x\x03y"[..], b"\x1b[201~"] {
            reading.take(part);
        }
        let expected = Event::Paste("x\u{3}y".to_owned());
        assert_eq!(reading.sent.next(), Some(expected));
    }
}
