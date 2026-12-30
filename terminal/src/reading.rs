//! A terminal read here and not by crossterm, whose version 0.29 never returns from reading one that is gone, nor from
//! half a key. Looking whether it is there before crossterm reads does not help, since it may go in between.

use std::io::{self, ErrorKind, Read};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use ratatui::crossterm::event::Event;
use ratatui::crossterm::terminal::window_size;

use crate::sent::Sent;
use crate::stage::on_the_terminal;

struct Reading {
    sent: Sent,
    /// Has something to read once the window has another size.
    resized: UnixStream,
}

static READING: Mutex<Option<Reading>> = Mutex::new(None);

enum Looked {
    Something,
    Resized,
    Quiet,
    Gone,
    /// macOS answers nothing of a terminal that was opened by its general name.
    CannotSay,
}

fn gone() -> io::Error {
    io::Error::new(ErrorKind::NotConnected, "the terminal is gone")
}

fn look_at(terminal: RawFd, resized: Option<RawFd>, wait: Duration) -> Looked {
    // A descriptor below zero is passed over.
    let mut asked = [terminal, resized.unwrap_or(-1)].map(|fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    });
    let wait = libc::c_int::try_from(wait.as_millis()).unwrap_or(libc::c_int::MAX);
    // SAFETY: as many are asked about as there are, and those named are open.
    let count = unsafe { libc::poll(asked.as_mut_ptr(), asked.len() as libc::nfds_t, wait) };
    match asked.map(|one| one.revents) {
        _ if count <= 0 => Looked::Quiet,
        [what, _] if what & libc::POLLNVAL != 0 => Looked::CannotSay,
        [what, _] if what & (libc::POLLHUP | libc::POLLERR) != 0 => Looked::Gone,
        [0, _] => Looked::Resized,
        _ => Looked::Something,
    }
}

/// Whether the window was closed.
pub fn is_gone() -> bool {
    let looked = on_the_terminal(|terminal| look_at(terminal, None, Duration::ZERO));
    matches!(looked, None | Some(Looked::Gone))
}

impl Reading {
    /// The signal stays taken for the life of the process, since what it does otherwise is nothing.
    fn begin() -> io::Result<Reading> {
        let (resized, told) = UnixStream::pair()?;
        resized.set_nonblocking(true)?;
        signal_hook::low_level::pipe::register(libc::SIGWINCH, told)?;
        Ok(Reading {
            sent: Sent::default(),
            resized,
        })
    }

    /// Reads once what `terminal` has, so that it never waits for the rest of a key.
    fn read(&mut self, terminal: RawFd) -> io::Result<()> {
        let mut bytes = [0u8; 1024];
        // SAFETY: at most as many bytes are written as there is room for.
        let count = unsafe { libc::read(terminal, bytes.as_mut_ptr().cast(), bytes.len()) };
        match usize::try_from(count) {
            Ok(0) => Err(gone()),
            Ok(count) => {
                self.sent.take(&bytes[..count], count == bytes.len());
                Ok(())
            }
            Err(_) => match io::Error::last_os_error() {
                error if error.kind() == ErrorKind::Interrupted => Ok(()),
                error => Err(error),
            },
        }
    }

    fn new_size(&mut self) -> io::Result<Event> {
        let mut told = [0; 64];
        while self.resized.read(&mut told).is_ok_and(|count| count > 0) {}
        let size = window_size()?;
        Ok(Event::Resize(size.columns, size.rows))
    }

    fn next_event(&mut self, terminal: RawFd, wait: Duration) -> io::Result<Option<Event>> {
        let began = Instant::now();
        loop {
            let left = if self.sent.is_empty() {
                wait.saturating_sub(began.elapsed())
            } else {
                Duration::ZERO
            };
            match look_at(terminal, Some(self.resized.as_raw_fd()), left) {
                Looked::Something => self.read(terminal)?,
                Looked::Resized => return self.new_size().map(Some),
                Looked::Quiet => {}
                Looked::Gone => return Err(gone()),
                Looked::CannotSay => {
                    return Err(io::Error::new(
                        ErrorKind::Unsupported,
                        "standard input is not the terminal, and this system cannot wait for another one",
                    ));
                }
            }
            let event = self.sent.next();
            if event.is_some() || began.elapsed() >= wait {
                return Ok(event);
            }
        }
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
