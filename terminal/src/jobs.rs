//! Ctrl+Z while another program has the terminal. The shell gives its prompt only once the whole job stopped, and a
//! program that stops itself alone leaves the one that waits for it running: nobody would have the keyboard.

use std::mem::MaybeUninit;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use libc::pid_t;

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

impl Watched {
    /// Waits a moment; whether the hand over ended meanwhile.
    fn is_over_soon(&self) -> bool {
        let is_over = held(&self.is_over);
        let waited = self
            .over
            .wait_timeout_while(is_over, LOOK_AGAIN, |is_over| !*is_over);
        *waited.unwrap_or_else(PoisonError::into_inner).0
    }
}

fn look(watched: &Watched) {
    let mut was_stopped = None;
    let mut behind = None;
    while !watched.is_over_soon() {
        let Some(front) = in_front() else {
            continue;
        };
        if front == own_group() {
            // The user came back to this program, or whoever started the other one left it in the background.
            if let Some(group) = behind.take().or_else(group_that_asks_for_the_keyboard) {
                bring_to_the_front(group);
                continue;
            }
        }
        if behind == Some(front) {
            behind = None;
        }
        // Seen twice, since a job that stops as a whole does so one after the other, and this process with it.
        let stopped = stopped_in(front);
        if let Some(process) = stopped.filter(|_| stopped == was_stopped) {
            stop_until_brought_back();
            go_on(process, front);
            behind = (front != own_group()).then_some(front);
            was_stopped = None;
        } else {
            was_stopped = stopped;
        }
    }
}

fn own_group() -> pid_t {
    // SAFETY: it takes nothing and cannot fail.
    unsafe { libc::getpgrp() }
}

/// The group that has the keyboard.
fn in_front() -> Option<pid_t> {
    // SAFETY: it takes a number.
    let front = crate::stage::on_the_terminal(|terminal| unsafe { libc::tcgetpgrp(terminal) });
    front.filter(|group| *group > 0)
}

/// The news of a stopped program this process started, without taking it from whoever waits for that program.
fn news_of_a_stop(kind: libc::idtype_t, who: pid_t) -> Option<libc::siginfo_t> {
    let mut told = MaybeUninit::<libc::siginfo_t>::zeroed();
    let how = libc::WSTOPPED | libc::WNOHANG | libc::WNOWAIT;
    let who = libc::id_t::try_from(who).ok()?;
    // SAFETY: what is told is written into the local, all zero where nothing is.
    let told = unsafe {
        if libc::waitid(kind, who, told.as_mut_ptr(), how) != 0 {
            return None;
        }
        told.assume_init()
    };
    // SAFETY: the system filled it in for a program, or it is zero.
    (unsafe { told.si_pid() } > 0).then_some(told)
}

fn stopped_in(group: pid_t) -> Option<pid_t> {
    // SAFETY: as in `news_of_a_stop`.
    news_of_a_stop(libc::P_PGID, group).map(|told| unsafe { told.si_pid() })
}

/// The group of a program the system stopped because it used the terminal from the background.
fn group_that_asks_for_the_keyboard() -> Option<pid_t> {
    let told = news_of_a_stop(libc::P_ALL, 0)?;
    // SAFETY: as in `news_of_a_stop`, and the last one takes a number.
    let (signal, group) = unsafe { (told.si_status(), libc::getpgid(told.si_pid())) };
    let is_asking = [libc::SIGTTIN, libc::SIGTTOU].contains(&signal);
    (is_asking && group > 0 && group != own_group()).then_some(group)
}

/// Stops this process and what was started with it, and returns once the user brought it back. Where no shell waits the
/// system does not stop it, and it returns at once: nobody could ever bring it back.
fn stop_until_brought_back() {
    // A signal to the process may reach another thread, while this one runs on and wakes the other program too early. One
    // to this thread is acted on before the call returns. The one to the group is ignored here, or it would stop this
    // process a second time; a program another thread starts in these microseconds would never hear Ctrl+Z.
    // SAFETY: the sets and the dispositions are the locals, and the disposition before is put back.
    unsafe {
        let mut stops = MaybeUninit::<libc::sigset_t>::zeroed();
        libc::sigemptyset(stops.as_mut_ptr());
        libc::sigaddset(stops.as_mut_ptr(), libc::SIGTSTP);
        libc::pthread_sigmask(libc::SIG_UNBLOCK, stops.as_ptr(), std::ptr::null_mut());
        let mut ignored = MaybeUninit::<libc::sigaction>::zeroed().assume_init();
        ignored.sa_sigaction = libc::SIG_IGN;
        let mut before = MaybeUninit::<libc::sigaction>::zeroed();
        if libc::sigaction(libc::SIGTSTP, &raw const ignored, before.as_mut_ptr()) == 0 {
            libc::kill(0, libc::SIGTSTP);
            libc::sigaction(libc::SIGTSTP, before.as_ptr(), std::ptr::null_mut());
        }
        libc::pthread_kill(libc::pthread_self(), libc::SIGTSTP);
    }
}

/// Lets the other program go on, in the background too where the user sent this one there.
fn go_on(process: pid_t, group: pid_t) {
    if group == own_group() {
        // SAFETY: it takes numbers alone.
        unsafe { libc::kill(process, libc::SIGCONT) };
    } else if in_front() == Some(own_group()) {
        bring_to_the_front(group);
    } else {
        // SAFETY: as above.
        unsafe { libc::killpg(group, libc::SIGCONT) };
    }
}

fn bring_to_the_front(group: pid_t) {
    crate::stage::from_the_background(|| {
        crate::stage::on_the_terminal(|terminal| {
            // SAFETY: it takes numbers alone, and refuses a group that is gone.
            unsafe { libc::tcsetpgrp(terminal, group) };
        });
    });
    // SAFETY: as above.
    unsafe { libc::killpg(group, libc::SIGCONT) };
}
