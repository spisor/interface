//! What a caller holds once it opened its pages.

use std::ffi::{CString, c_void};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::ThreadId;
use std::time::Duration;

use ratatui::crossterm::event;

use super::guard::{OK, Why};
use super::table;
use crate::paint::Painter;
use crate::paste::drop_the_rest;
use crate::refused::Refused;
use crate::sheet::Sheet;
use crate::walk::{Asked, Ending, Page, walk};
use crate::{signals, stage};

/// How long a console's event waits for the program to end in order. A console that is closed waits five seconds.
#[cfg(windows)]
const ENDS_IN_ORDER_WITHIN: Duration = Duration::from_millis(4500);

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the thread that hears signals shares with the pages.
#[derive(Default)]
struct Shared {
    asked: Asked,
    is_closed: Mutex<bool>,
    closed: Condvar,
}

impl Shared {
    fn close(&self) {
        self.asked.end(Ending::Left);
        *held(&self.is_closed) = true;
        self.closed.notify_all();
    }

    fn end_on(&self, signal: i32) {
        self.asked.end(Ending::Signal(signal.unsigned_abs()));
        #[cfg(windows)]
        {
            drop(self.closed.wait_timeout_while(
                held(&self.is_closed),
                ENDS_IN_ORDER_WITHIN,
                |is_closed| !*is_closed,
            ));
            stage::put_back();
        }
    }
}

pub struct Opened {
    owner: ThreadId,
    name: String,
    painter: Painter,
    page: table::Page,
    shared: Arc<Shared>,
    /// What the page has said so far, while it is asked.
    sheet: Mutex<Option<Sheet>>,
    /// The first thing that went wrong while the page was asked.
    fault: Mutex<Option<Refused>>,
    /// The panic after which nothing is done any more.
    broken: Mutex<Option<Refused>>,
    is_running: Mutex<bool>,
    ran: Condvar,
}

// SAFETY: the page, the one part a thread may not share, is called on the thread that opened it alone.
unsafe impl Send for Opened {}
unsafe impl Sync for Opened {}

/// While it lives the pages are walked through.
struct Running<'a>(&'a Opened);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        *held(&self.0.is_running) = false;
        self.0.ran.notify_all();
    }
}

fn next_event(wait: Duration) -> std::io::Result<Option<event::Event>> {
    event::poll(wait)?.then(event::read).transpose()
}

impl Opened {
    pub fn new(name: String, painter: Painter, page: table::Page) -> Opened {
        Opened {
            owner: std::thread::current().id(),
            name,
            painter,
            page,
            shared: Arc::default(),
            sheet: Mutex::default(),
            fault: Mutex::default(),
            broken: Mutex::default(),
            is_running: Mutex::default(),
            ran: Condvar::new(),
        }
    }

    fn is_on_its_thread(&self) -> bool {
        std::thread::current().id() == self.owner
    }

    pub fn change(&self) {
        self.shared.asked.change();
    }

    pub fn leave(&self, code: u32) {
        self.shared.asked.end(Ending::Asked(code));
    }

    /// Nothing is done with the pages any more, and whoever waits for the walk is told why.
    pub fn break_with(&self, refused: &Refused) {
        held(&self.broken).get_or_insert_with(|| refused.clone());
        self.shared.asked.end(Ending::Left);
        stage::put_back();
    }

    pub fn refusal_of_a_broken_one(&self) -> Option<Refused> {
        held(&self.broken).clone()
    }

    /// Lets the page say something more while it is asked. What it says wrongly ends the walk, whether or not the page
    /// looks at the answer.
    pub fn say(&self, more: impl FnOnce(&mut Sheet) -> Result<(), Why>) -> Result<(), Why> {
        let not_now = || {
            Why::from(Refused::new(
                "the page is not being asked what stands on it",
                "say what stands on a page inside its `tell`, and call `changed` to be asked again",
            ))
        };
        if !self.is_on_its_thread() {
            return Err(not_now());
        }
        let said = more(held(&self.sheet).as_mut().ok_or_else(not_now)?);
        let fault = match &said {
            Ok(()) => return said,
            Err(Why::Refused(refused)) => refused.clone(),
            Err(Why::Malformed) => Refused::new(
                "the page handed in something without what it needs, or a struct below its first shape",
                "set each struct's `size`, and hand in every text that is needed",
            ),
        };
        held(&self.fault).get_or_insert(fault);
        said
    }

    /// Ends a walk another thread is on, and returns once it called the program for the last time.
    pub fn close(&self) {
        self.shared.asked.end(Ending::Left);
        if !self.is_on_its_thread() {
            let running = held(&self.is_running);
            drop(self.ran.wait_while(running, |is_running| *is_running));
        }
        self.shared.close();
    }

    fn start(&self) -> Result<Running<'_>, Refused> {
        if !self.is_on_its_thread() {
            return Err(Refused::new(
                "the pages were opened on another thread",
                "run them on the thread that opened them, which is the one the page is called on",
            ));
        }
        let mut is_running = held(&self.is_running);
        if *is_running {
            return Err(Refused::new(
                "the pages are being walked through already",
                "call `run` once, and not from inside a page",
            ));
        }
        *is_running = true;
        Ok(Running(self))
    }

    pub fn run(&self) -> Result<Ending, Refused> {
        let _running = self.start()?;
        // What was asked for outside a walk ends none.
        let _ = self.shared.asked.ending();
        let shared = Arc::clone(&self.shared);
        let signals =
            signals::take(move |signal| shared.end_on(signal)).map_err(Refused::of_the_terminal)?;
        let ended = self.walk_through()?;
        drop(signals);
        Ok(match self.shared.asked.ending() {
            Some(signal @ Ending::Signal(_)) => signal,
            _ => ended,
        })
    }

    fn walk_through(&self) -> Result<Ending, Refused> {
        let mut stage = stage::Stage::take().map_err(Refused::of_the_terminal)?;
        let ended = walk(
            &mut stage.drawing,
            &mut next_event,
            &self.painter,
            &self.name,
            self,
            &self.shared.asked,
        );
        if let Some(refused) = self.refusal_of_a_broken_one() {
            return Err(refused);
        }
        drop_the_rest(&mut next_event);
        ended
    }

    fn called(&self, what: &str, status: Option<table::Status>) -> Result<(), Refused> {
        if let Some(fault) = held(&self.fault).take() {
            return Err(fault);
        }
        match status {
            Some(OK) => Ok(()),
            _ => Err(Refused::new(
                format!("the page answered {} to `{what}`", status.unwrap_or(2)),
                "answer 0, and say on the page itself what went wrong",
            )),
        }
    }
}

impl Page for Opened {
    fn tell(&self) -> Result<Sheet, Refused> {
        *held(&self.sheet) = Some(Sheet::default());
        // SAFETY: the caller keeps its page until it closed what it opened.
        let status = self
            .page
            .tell
            .map(|tell| unsafe { tell(self.page.context) });
        let sheet = held(&self.sheet).take().unwrap_or_default();
        self.called("tell", status).map(|()| sheet)
    }

    fn chosen(&self, row: &str, key: &str) -> Result<(), Refused> {
        let texts = CString::new(row).and_then(|row| Ok((row, CString::new(key)?)));
        let (row, key) = texts.unwrap_or_default();
        // SAFETY: as in `tell`; both texts live until the call returned.
        let status = self
            .page
            .chosen
            .map(|chosen| unsafe { chosen(self.page.context, row.as_ptr(), key.as_ptr()) });
        self.called("chosen", status)
    }
}

/// The library stays loaded once it was used: the terminal's own signal, that its size changed, is answered in here for
/// as long as the process runs.
pub fn stay_loaded() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe { pin(stay_loaded as *const c_void) });
}

#[cfg(windows)]
unsafe fn pin(inside: *const c_void) {
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleHandleExW,
    };
    let mut module = std::ptr::null_mut();
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            inside.cast(),
            &raw mut module,
        )
    };
}

#[cfg(unix)]
unsafe fn pin(inside: *const c_void) {
    unsafe {
        let mut found: libc::Dl_info = std::mem::zeroed();
        if libc::dladdr(inside, &raw mut found) != 0 && !found.dli_fname.is_null() {
            libc::dlopen(
                found.dli_fname,
                libc::RTLD_NOW | libc::RTLD_NOLOAD | libc::RTLD_NODELETE,
            );
        }
    }
}
