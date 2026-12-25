//! The signals that end a program in a terminal, taken so that the terminal is put back first: SIGHUP, SIGINT, SIGQUIT
//! and SIGTERM; a console's Ctrl+C, Ctrl+Break and close. Given back, each does again what it did before.

use std::sync::atomic::{AtomicBool, Ordering};

/// The signals as long as they are taken; dropped, it gives them back.
#[must_use = "dropped, it gives the signals back"]
pub struct Taken {
    _system: system::Taken,
}

/// Calls `then` with a signal that comes, whose job is to end the program in order, on a thread that is not the
/// program's. A second signal other than a hangup puts the terminal back and ends the program at once. On Windows the console ends the program as soon as `then`
/// returns.
///
/// `heard` is called first and before anything else can happen, so that no signal is lost while `then` starts.
pub fn take(
    heard: impl Fn(i32) + Send + Sync + 'static,
    then: impl Fn(i32) + Send + Sync + 'static,
) -> Result<Taken, String> {
    system::take(Box::new(heard), Box::new(then)).map(|taken| Taken { _system: taken })
}

/// Ends the process as the signal's own handling would have, so a parent sees it killed by that signal: on POSIX by the
/// signal's default action; on Windows by the console's own handling once the handler returns.
pub fn end_after(signal: i32) {
    #[cfg(unix)]
    {
        let _ = signal_hook::low_level::emulate_default_handler(signal);
        std::process::exit(128 + signal);
    }
    #[cfg(not(unix))]
    let _ = signal;
}

/// While another program has the terminal, the user's Ctrl+C and Ctrl+\\ are for that one.
static IS_ANOTHERS: AtomicBool = AtomicBool::new(false);

pub fn leave_the_keyboard_to_another(is_anothers: bool) {
    IS_ANOTHERS.store(is_anothers, Ordering::Release);
}

type Then = Box<dyn Fn(i32) + Send + Sync>;

#[cfg(unix)]
mod system {
    use std::io;
    use std::mem::{MaybeUninit, zeroed};
    use std::ptr::{null, null_mut};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
    use std::thread::JoinHandle;

    use libc::{SIG_IGN, SIGHUP, SIGINT, SIGQUIT, SIGTERM, c_int, sigaction};

    use super::Then;
    use crate::stage;

    const SIGNALS: [c_int; 4] = [SIGHUP, SIGINT, SIGQUIT, SIGTERM];
    /// What the listening thread reads when the signals are given back; no signal has this number.
    const GIVEN_BACK: u8 = 0;

    static IS_TAKEN: AtomicBool = AtomicBool::new(false);
    /// The pipe's writing end. The pipe is made once and never closed, since a handler may still write to it.
    static WRITING: AtomicI32 = AtomicI32::new(-1);
    static READING: AtomicI32 = AtomicI32::new(-1);

    /// Only what a signal handler may do: one write, and errno as it was.
    extern "C" fn on_signal(signal: c_int) {
        // Asked here, since the other program may be gone and the terminal taken back when the listener gets to it.
        if [SIGINT, SIGQUIT].contains(&signal) && super::IS_ANOTHERS.load(Ordering::Acquire) {
            return;
        }
        let kept = io::Error::last_os_error().raw_os_error();
        tell(signal as u8);
        if let Some(kept) = kept {
            // SAFETY: errno is this thread's own.
            unsafe { *errno() = kept };
        }
    }

    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    unsafe fn errno() -> *mut c_int {
        unsafe { libc::__error() }
    }

    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd")))]
    unsafe fn errno() -> *mut c_int {
        unsafe { libc::__errno_location() }
    }

    fn tell(byte: u8) {
        // SAFETY: the pipe stays open for the life of the process, and one byte is read from the local.
        unsafe { libc::write(WRITING.load(Ordering::Acquire), (&raw const byte).cast(), 1) };
    }

    fn heard() -> Option<u8> {
        let mut byte = 0u8;
        loop {
            // SAFETY: as in `tell`; one byte is written into the local.
            let read =
                unsafe { libc::read(READING.load(Ordering::Acquire), (&raw mut byte).cast(), 1) };
            if read == 1 {
                return Some(byte);
            }
            if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return None;
            }
        }
    }

    fn open_the_pipe() -> io::Result<()> {
        if WRITING.load(Ordering::Acquire) >= 0 {
            return Ok(());
        }
        let mut ends = [0; 2];
        // SAFETY: `ends` has room for the two ends, which are then this module's.
        unsafe {
            if libc::pipe(ends.as_mut_ptr()) != 0 {
                return Err(io::Error::last_os_error());
            }
            for end in ends {
                libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC);
            }
            libc::fcntl(ends[1], libc::F_SETFL, libc::O_NONBLOCK);
        }
        READING.store(ends[0], Ordering::Release);
        WRITING.store(ends[1], Ordering::Release);
        Ok(())
    }

    pub struct Taken {
        before: Vec<(c_int, sigaction)>,
        listening: Option<JoinHandle<()>>,
    }

    /// Takes `signal` unless the program ignores it, as one started with nohup does, and answers what it did before.
    fn take_one(signal: c_int) -> io::Result<Option<sigaction>> {
        let mut before = MaybeUninit::<sigaction>::zeroed();
        // SAFETY: both structs are whole, and the handler does only what one may.
        unsafe {
            if libc::sigaction(signal, null(), before.as_mut_ptr()) != 0 {
                return Err(io::Error::last_os_error());
            }
            let before = before.assume_init();
            if before.sa_sigaction == SIG_IGN {
                return Ok(None);
            }
            let mut ours: sigaction = zeroed();
            ours.sa_sigaction = on_signal as *const () as usize;
            ours.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&raw mut ours.sa_mask);
            if libc::sigaction(signal, &raw const ours, null_mut()) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Some(before))
        }
    }

    fn listen(first: Then, then: Then) {
        let then = Arc::new(then);
        let mut was_signalled = false;
        while let Some(signal) = heard().filter(|byte| *byte != GIVEN_BACK) {
            // A closed window is told twice under a shell with jobs, by the system and by the shell, so a hangup is never
            // taken for impatience.
            if was_signalled && c_int::from(signal) == SIGHUP {
                continue;
            }
            if was_signalled {
                stage::put_back_or_give_up();
                super::end_after(signal.into());
            }
            was_signalled = true;
            first(signal.into());
            let then = Arc::clone(&then);
            std::thread::spawn(move || then(signal.into()));
        }
    }

    pub fn take(first: Then, then: Then) -> Result<Taken, String> {
        let refused =
            |error: io::Error| format!("the terminal's signals could not be taken: {error}");
        if IS_TAKEN.swap(true, Ordering::AcqRel) {
            return Err("the terminal's signals are taken already".to_owned());
        }
        let mut taken = Taken {
            before: Vec::new(),
            listening: None,
        };
        open_the_pipe().map_err(refused)?;
        taken.listening = Some(std::thread::spawn(move || listen(first, then)));
        for signal in SIGNALS {
            if let Some(before) = take_one(signal).map_err(refused)? {
                taken.before.push((signal, before));
            }
        }
        Ok(taken)
    }

    impl Drop for Taken {
        fn drop(&mut self) {
            for (signal, before) in &self.before {
                // SAFETY: what the signal did before, as the system answered it.
                unsafe { libc::sigaction(*signal, before, null_mut()) };
            }
            if let Some(listening) = self.listening.take() {
                tell(GIVEN_BACK);
                let _ = listening.join();
            }
            IS_TAKEN.store(false, Ordering::Release);
        }
    }
}

#[cfg(windows)]
mod system {
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    use std::sync::atomic::Ordering;
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };
    use windows_sys::core::BOOL;

    use super::Then;

    static THEN: Mutex<Option<Arc<Then>>> = Mutex::new(None);

    fn then() -> MutexGuard<'static, Option<Arc<Then>>> {
        THEN.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The routine the console calls on its own thread for each of its events. All is done before it returns, since
    /// the console ends the process as soon as it does.
    pub extern "system" fn console_event(event: u32) -> BOOL {
        let is_a_key = [CTRL_C_EVENT, CTRL_BREAK_EVENT].contains(&event);
        if is_a_key && super::IS_ANOTHERS.load(Ordering::Acquire) {
            return 1;
        }
        let then = then().clone();
        if let Some(then) = then {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| then(event as i32)));
        }
        0
    }

    pub struct Taken;

    /// Hands the console the routine once and leaves it there: taking it back waits for an event being answered, which
    /// itself waits for the program. Without a `then` it answers as if it were not there.
    fn stand_ready() -> Result<(), String> {
        static IS_READY: Mutex<bool> = Mutex::new(false);
        let mut is_ready = IS_READY.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: console_event is a routine of the signature the console calls, living as long as the program.
        if !*is_ready && unsafe { SetConsoleCtrlHandler(Some(console_event), 1) } == 0 {
            return Err(format!(
                "the console's events could not be taken: {}",
                std::io::Error::last_os_error()
            ));
        }
        *is_ready = true;
        Ok(())
    }

    pub fn take(first: Then, new: Then) -> Result<Taken, String> {
        stand_ready()?;
        let mut then = then();
        if then.is_some() {
            return Err("the console's events are taken already".to_owned());
        }
        *then = Some(Arc::new(Box::new(move |event| {
            first(event);
            new(event);
        })));
        Ok(Taken)
    }

    impl Drop for Taken {
        fn drop(&mut self) {
            *then() = None;
        }
    }
}

#[cfg(windows)]
pub use system::console_event;
