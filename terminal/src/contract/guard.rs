//! No panic leaves the library: each function exported runs in here, and a panic becomes a refusal.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::ffi::CString;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::null;
use std::sync::Once;

use super::sized;
use super::table::{Refusal, Status};
use crate::refused::Refused;

pub const OK: Status = 0;
const MALFORMED: Status = 2;
pub const REFUSED: Status = 3;

/// Why an operation did not do what it was asked.
pub enum Why {
    /// It was called wrongly: without something it needs, or with a struct below its first shape.
    Malformed,
    Refused(Refused),
}

impl From<Refused> for Why {
    fn from(refused: Refused) -> Why {
        Why::Refused(refused)
    }
}

pub type Answer = Result<(), Why>;

thread_local! {
    static IS_GUARDED: Cell<bool> = const { Cell::new(false) };
    static SAID: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Keeps a guarded panic's message for its refusal, instead of printing it over the page.
fn listen_to_panics() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let otherwise = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            if IS_GUARDED.get() {
                SAID.set(Some(panic.to_string().replace('\n', " ")));
            } else {
                otherwise(panic);
            }
        }));
    });
}

/// What `work` answers, or the refusal its panic becomes.
pub fn catching<T>(work: impl FnOnce() -> T) -> Result<T, Refused> {
    listen_to_panics();
    let was_guarded = IS_GUARDED.replace(true);
    let done = catch_unwind(AssertUnwindSafe(work));
    IS_GUARDED.set(was_guarded);
    done.map_err(|_: Box<dyn Any + Send>| {
        let said = SAID.take().unwrap_or_else(|| "a panic".to_owned());
        Refused::new(
            format!("the library met a fault of its own: {said}"),
            "report it to the library's author",
        )
    })
}

/// Panics in the operation `TERMINAL_PAGES_FAULT` names, so that a test sees what a panic becomes.
#[cfg(feature = "faults")]
pub fn meet_a_forced_fault(operation: &str) {
    assert!(
        std::env::var("TERMINAL_PAGES_FAULT").as_deref() != Ok(operation),
        "a fault forced in {operation}"
    );
}

#[cfg(not(feature = "faults"))]
pub fn meet_a_forced_fault(_: &str) {}

/// What a filled refusal points into, freed by its release.
struct Said {
    detail: CString,
    fix: CString,
}

fn c_text(text: &str) -> CString {
    CString::new(text.replace('\0', " ")).unwrap_or_default()
}

unsafe fn fill(refusal: *mut Refusal, refused: &Refused) {
    let said = Box::new(Said {
        detail: c_text(&refused.detail),
        fix: c_text(&refused.fix),
    });
    let own = Refusal {
        size: 0,
        detail: said.detail.as_ptr(),
        fix: said.fix.as_ptr(),
        storage: Box::into_raw(said).cast(),
    };
    unsafe { sized::write(refusal, &own) };
}

/// Runs an operation that may refuse. A refusal handed in below its first shape, or still holding one, is left alone.
pub unsafe fn answering(refusal: *mut Refusal, work: impl FnOnce() -> Answer) -> Status {
    let answered = catching(|| {
        let is_usable = refusal.is_null()
            || unsafe { sized::read(refusal) }.is_some_and(|held| held.storage.is_null());
        if !is_usable {
            return MALFORMED;
        }
        let refused = match catching(work) {
            Ok(Ok(())) => return OK,
            Ok(Err(Why::Malformed)) => return MALFORMED,
            Ok(Err(Why::Refused(refused))) | Err(refused) => refused,
        };
        if !refusal.is_null() {
            unsafe { fill(refusal, &refused) };
        }
        REFUSED
    });
    answered.unwrap_or(REFUSED)
}

pub unsafe extern "C" fn release_refusal(_: *mut std::ffi::c_void, refusal: *mut Refusal) {
    let _ = catching(|| {
        meet_a_forced_fault("release_refusal");
        let Some(held) = (unsafe { sized::read(refusal) }) else {
            return;
        };
        if held.storage.is_null() {
            return;
        }
        drop(unsafe { Box::from_raw(held.storage.cast::<Said>()) });
        let empty = Refusal {
            size: 0,
            detail: null(),
            fix: null(),
            storage: std::ptr::null_mut(),
        };
        unsafe { sized::write(refusal, &empty) };
    });
}
