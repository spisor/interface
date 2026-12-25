//! Ctrl+Z while another program has the terminal. The shell gives its prompt only once the whole job stopped, and a
//! program that stops itself alone leaves the one that waits for it running: nobody would have the keyboard.

use std::mem::MaybeUninit;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

/// How often it is looked whether the other program stopped.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Watched {
    is_over: Mutex<bool>,
    over: Condvar,
}

fn held(mutex: &Mutex<bool>) -> MutexGuard<'_, bool> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Stops this process with the program that has the terminal, and lets that go on when the user comes back.
pub struct Watch {
    watched: Arc<Watched>,
    looking: Option<JoinHandle<()>>,
}

impl Watch {
    pub fn begin() -> Watch {
        let watched = Arc::new(Watched::default());
        let looked = Arc::clone(&watched);
        Watch {
            watched,
            looking: Some(std::thread::spawn(move || look(&looked))),
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        *held(&self.watched.is_over) = true;
        self.watched.over.notify_all();
        if let Some(looking) = self.looking.take() {
            let _ = looking.join();
        }
    }
}

fn look(watched: &Watched) {
    let mut was_stopped = None;
    loop {
        let is_over = held(&watched.is_over);
        let waited = watched
            .over
            .wait_timeout_while(is_over, LOOK_AGAIN, |is_over| !*is_over);
        if *waited.unwrap_or_else(PoisonError::into_inner).0 {
            return;
        }
        // Seen twice, since a job that stops as a whole does so one after the other, and this process with it.
        let stopped = stopped_in_the_foreground();
        if let Some(stopped) = stopped.filter(|_| stopped == was_stopped) {
            stop_with(stopped);
            was_stopped = None;
        } else {
            was_stopped = stopped;
        }
    }
}

/// A program of this process's that stopped, and the group it is in.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stopped {
    process: libc::pid_t,
    group: libc::pid_t,
}

/// Looked at without taking the news from whoever waits for the program.
fn stopped_in_the_foreground() -> Option<Stopped> {
    crate::stage::on_the_terminal(|terminal| {
        let mut told = MaybeUninit::<libc::siginfo_t>::zeroed();
        // SAFETY: what is told is written into the local, all zero where nothing is.
        let (group, process) = unsafe {
            let group = libc::tcgetpgrp(terminal);
            if group <= 0 {
                return None;
            }
            let how = libc::WSTOPPED | libc::WNOHANG | libc::WNOWAIT;
            let who = libc::id_t::try_from(group).ok()?;
            if libc::waitid(libc::P_PGID, who, told.as_mut_ptr(), how) != 0 {
                return None;
            }
            (group, told.assume_init().si_pid())
        };
        (process > 0).then_some(Stopped { process, group })
    })
    .flatten()
}

/// Stops this process's group, so that the shell takes the keyboard. Where no shell waits the system does not stop it,
/// and the program goes on at once: nobody could ever bring it back.
fn stop_with(stopped: Stopped) {
    // SAFETY: they take numbers alone.
    unsafe {
        libc::kill(0, libc::SIGTSTP);
        if stopped.group == libc::getpgrp() {
            libc::kill(stopped.process, libc::SIGCONT);
        } else {
            crate::stage::from_the_background(|| {
                crate::stage::on_the_terminal(|terminal| {
                    if libc::tcgetpgrp(terminal) == libc::getpgrp() {
                        libc::tcsetpgrp(terminal, stopped.group);
                    }
                });
            });
            libc::killpg(stopped.group, libc::SIGCONT);
        }
    }
}
