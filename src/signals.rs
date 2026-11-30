//! The terminal's signals stop every running action before the interface ends: a POSIX action leads a process group
//! of its own, so the signal that ends the interface never reaches it, and a Windows action runs in a job of its own
//! that the interface's end leaves running.

use crate::work::Actions;

/// Ends the process as the signal's own handling would have, once its actions are stopped, so a parent sees it killed
/// by that signal: on POSIX by the signal's default action; on Windows by the console's own handling once the handler
/// returns.
pub fn end_after(signal: i32) {
    #[cfg(unix)]
    {
        let _ = signal_hook::low_level::emulate_default_handler(signal);
        std::process::exit(128 + signal);
    }
    #[cfg(not(unix))]
    let _ = signal;
}

#[cfg(unix)]
mod system {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};
    use signal_hook::iterator::Signals;

    use crate::work::Actions;

    pub fn take(
        actions: Actions,
        then: impl Fn(i32) + Send + Sync + 'static,
    ) -> Result<(), String> {
        let mut signals = Signals::new([SIGHUP, SIGINT, SIGQUIT, SIGTERM])
            .map_err(|error| format!("the terminal's signals could not be taken: {error}"))?;
        std::thread::spawn(move || {
            let mut signalled = signals.forever();
            let Some(first) = signalled.next() else {
                return;
            };
            std::thread::spawn(move || {
                actions.stop_all();
                then(first);
            });
            if let Some(again) = signalled.next() {
                super::end_after(again);
            }
        });
        Ok(())
    }
}

#[cfg(windows)]
mod system {
    use std::sync::OnceLock;

    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
    use windows_sys::core::BOOL;

    use crate::work::Actions;

    type Then = Box<dyn Fn(i32) + Send + Sync>;

    static TAKEN: OnceLock<(Actions, Then)> = OnceLock::new();

    /// The routine the console calls on its own thread for each of its events. The stop happens before it returns,
    /// since the console ends the process as soon as it does for a closed window.
    pub extern "system" fn console_event(event: u32) -> BOOL {
        if let Some((actions, then)) = TAKEN.get() {
            actions.stop_all();
            then(event as i32);
        }
        0
    }

    pub fn take(
        actions: Actions,
        then: impl Fn(i32) + Send + Sync + 'static,
    ) -> Result<(), String> {
        TAKEN
            .set((actions, Box::new(then)))
            .map_err(|_| "the console's events are taken already".to_owned())?;
        // SAFETY: console_event is a routine of the signature the console calls, living as long as the program.
        if unsafe { SetConsoleCtrlHandler(Some(console_event), 1) } == 0 {
            return Err(format!(
                "the console's events could not be taken: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use system::console_event;

/// On a terminal's signal (SIGHUP, SIGINT, SIGQUIT or SIGTERM; a console's Ctrl+C, Ctrl+Break or close), stops every
/// action `actions` holds and then calls `then` with the signal, whose job is to end the interface.
pub fn stop_actions_on_signal(
    actions: Actions,
    then: impl Fn(i32) + Send + Sync + 'static,
) -> Result<(), String> {
    system::take(actions, then)
}
