//! What a program in another language calls: the table the pinned library's `terminal/pages.contracts`
//! describes, and that text itself.

mod given;
mod guard;
mod opened;
mod sized;
pub mod table;

use std::ffi::{c_char, c_void};
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Weak};

use guard::{Answer, Why, answering, catching, meet_a_forced_fault, release_refusal};
use opened::Opened;
use table::{Pages, Refusal, Status, Writer};

use crate::paint::Painter;
use crate::refused::Refused;
use crate::stage;
use crate::theme::{ColourDepth, terminal_scheme};
use crate::walk::{Ending, Move};

const CONTRACTS: &str = concat!(
    include_str!("../../../siblings/library/include/terminal/pages.contracts"),
    "\0"
);

unsafe extern "C" fn open(
    _: *mut c_void,
    options: *const table::Options,
    program: *const table::Program,
    terminal: *mut *mut table::Opened,
    writer: *mut *const Writer,
    refusal: *mut Refusal,
) -> Status {
    unsafe {
        answering(refusal, || {
            meet_a_forced_fault("open");
            if terminal.is_null() || writer.is_null() {
                return Err(Why::Malformed);
            }
            terminal.write(null_mut());
            writer.write(null());
            let variable = |name: &str| std::env::var_os(name);
            let options = given::options(options, terminal_scheme(variable))?;
            let program = sized::read(program).ok_or(Why::Malformed)?;
            if [program.tell, program.left].contains(&None)
                || [program.chosen, program.filled].contains(&None)
                || program.draw.is_none()
            {
                return Err(Why::Malformed);
            }
            if !stage::is_there() {
                return Err(Refused::new(stage::NO_TERMINAL, "start it in a terminal").into());
            }
            let no_color = variable("NO_COLOR").is_some_and(|value| !value.is_empty());
            let painter = Painter {
                theme: options.theme,
                depth: ColourDepth::of_terminal(no_color, variable),
            };
            opened::stay_loaded();
            let opened = Arc::new(Opened::new(options, painter, program));
            writer.write(writer_of(&opened));
            terminal.write(Arc::into_raw(opened).cast_mut().cast());
            Ok(())
        })
    }
}

/// Runs an operation on what `open` answered. After a panic the terminal is put back, and nothing but `close` does
/// anything with it any more.
unsafe fn on_opened(
    operation: &str,
    terminal: *mut table::Opened,
    refusal: *mut Refusal,
    work: impl FnOnce(&Opened) -> Answer,
) -> Status {
    unsafe {
        answering(refusal, || {
            if terminal.is_null() {
                return Err(Why::Malformed);
            }
            let terminal = terminal.cast_const().cast::<Opened>();
            Arc::increment_strong_count(terminal);
            let opened = Arc::from_raw(terminal);
            on_a_whole_one(operation, &opened, work)
        })
    }
}

/// Runs an operation of a writer on the terminal it is bound to, as long as that is open.
unsafe fn through_the_writer(
    operation: &str,
    context: *mut c_void,
    work: impl FnOnce(&Opened) -> Answer,
) -> Status {
    unsafe {
        answering(null_mut(), || {
            let bound = context.cast_const().cast::<Bound>();
            let bound = bound.as_ref().ok_or(Why::Malformed)?;
            let is_open = |opened: &Arc<Opened>| !opened.is_closed();
            let opened = bound.opened.upgrade().filter(is_open).ok_or_else(|| {
                Refused::new(
                    "the terminal was closed",
                    "end the work that writes to it before `close`",
                )
            })?;
            on_a_whole_one(operation, &opened, work)
        })
    }
}

fn on_a_whole_one(
    operation: &str,
    opened: &Opened,
    work: impl FnOnce(&Opened) -> Answer,
) -> Answer {
    if let Some(refused) = opened.refusal_of_a_broken_one() {
        return Err(refused.into());
    }
    catching(|| {
        meet_a_forced_fault(operation);
        work(opened)
    })
    .unwrap_or_else(|refused| {
        opened.break_with(&refused);
        Err(refused.into())
    })
}

unsafe extern "C" fn run(
    _: *mut c_void,
    terminal: *mut table::Opened,
    ending: *mut table::Ending,
    refusal: *mut Refusal,
) -> Status {
    unsafe {
        on_opened("run", terminal, refusal, |opened| {
            sized::read(ending).ok_or(Why::Malformed)?;
            let (reason, code, signal) = match opened.run()? {
                Ending::Left => (1, 0, 0),
                Ending::Asked(code) => (2, code, 0),
                Ending::Signal(signal) => (3, 0, signal),
            };
            let own = table::Ending {
                size: 0,
                reason,
                code,
                signal,
            };
            sized::write(ending, &own);
            Ok(())
        })
    }
}

unsafe extern "C" fn changed(context: *mut c_void) -> Status {
    unsafe {
        through_the_writer("changed", context, |opened| {
            opened.change();
            Ok(())
        })
    }
}

unsafe extern "C" fn leave(_: *mut c_void, terminal: *mut table::Opened, code: u32) -> Status {
    unsafe {
        on_opened("leave", terminal, null_mut(), |opened| {
            opened.leave(code);
            Ok(())
        })
    }
}

unsafe extern "C" fn go(context: *mut c_void, page: *const c_char) -> Status {
    unsafe {
        through_the_writer("go", context, |opened| {
            opened.send(Move::Go(given::page(page)?))
        })
    }
}

unsafe extern "C" fn back(context: *mut c_void) -> Status {
    unsafe { through_the_writer("back", context, |opened| opened.send(Move::Back)) }
}

unsafe extern "C" fn hand_over(context: *mut c_void) -> Status {
    unsafe { through_the_writer("hand_over", context, |opened| opened.hand_over()) }
}

unsafe extern "C" fn await_key(context: *mut c_void, words: *const c_char) -> Status {
    unsafe {
        through_the_writer("await_key", context, |opened| {
            opened.await_key(given::line(words))
        })
    }
}

unsafe extern "C" fn area(context: *mut c_void, area: *const table::Area) -> Status {
    unsafe {
        through_the_writer("area", context, |opened| {
            opened.say(|sheet| given::area(sheet, area))
        })
    }
}

unsafe extern "C" fn put(context: *mut c_void, put: *const table::Put) -> Status {
    unsafe {
        through_the_writer("put", context, |opened| {
            opened.put(|canvas| given::put(canvas, put))
        })
    }
}

unsafe extern "C" fn title(
    context: *mut c_void,
    title: *const c_char,
    beside: *const c_char,
) -> Status {
    unsafe {
        through_the_writer("title", context, |opened| {
            opened.say(|sheet| {
                given::title(sheet, title, beside);
                Ok(())
            })
        })
    }
}

unsafe extern "C" fn text(context: *mut c_void, text: *const c_char, role: u32) -> Status {
    unsafe {
        through_the_writer("text", context, |opened| {
            opened.say(|sheet| given::told(sheet, text, role))
        })
    }
}

unsafe extern "C" fn heading(context: *mut c_void, heading: *const c_char) -> Status {
    unsafe {
        through_the_writer("heading", context, |opened| {
            opened.say(|sheet| {
                given::heading(sheet, heading);
                Ok(())
            })
        })
    }
}

unsafe extern "C" fn column(context: *mut c_void, column: *const table::Column) -> Status {
    unsafe {
        through_the_writer("column", context, |opened| {
            opened.say(|sheet| given::column(sheet, column))
        })
    }
}

unsafe extern "C" fn row(context: *mut c_void, row: *const table::Row) -> Status {
    unsafe {
        through_the_writer("row", context, |opened| {
            opened.say(|sheet| given::row(sheet, row))
        })
    }
}

unsafe extern "C" fn bar(context: *mut c_void, bar: *const table::Bar) -> Status {
    unsafe {
        through_the_writer("bar", context, |opened| {
            opened.say(|sheet| given::bar(sheet, bar))
        })
    }
}

unsafe extern "C" fn field(context: *mut c_void, field: *const table::Field) -> Status {
    unsafe {
        through_the_writer("field", context, |opened| {
            opened.say(|sheet| given::field(sheet, field))
        })
    }
}

unsafe extern "C" fn tab(
    context: *mut c_void,
    id: *const c_char,
    label: *const c_char,
    is_shown: u32,
) -> Status {
    unsafe {
        through_the_writer("tab", context, |opened| {
            opened.say(|sheet| given::tab(sheet, id, label, is_shown))
        })
    }
}

unsafe extern "C" fn search(context: *mut c_void, label: *const c_char) -> Status {
    unsafe {
        through_the_writer("search", context, |opened| {
            opened.say(|sheet| given::search(sheet, label))
        })
    }
}

unsafe extern "C" fn status(context: *mut c_void, status: *const c_char, role: u32) -> Status {
    unsafe {
        through_the_writer("status", context, |opened| {
            opened.say(|sheet| given::status(sheet, status, role))
        })
    }
}

unsafe extern "C" fn key(context: *mut c_void, key: *const c_char, label: *const c_char) -> Status {
    unsafe {
        through_the_writer("key", context, |opened| {
            opened.say(|sheet| given::key(sheet, key, label))
        })
    }
}

unsafe extern "C" fn stand(context: *mut c_void, id: *const c_char) -> Status {
    unsafe {
        through_the_writer("stand", context, |opened| {
            opened.say(|sheet| given::stand(sheet, id))
        })
    }
}

unsafe extern "C" fn close(_: *mut c_void, terminal: *mut table::Opened) {
    if terminal.is_null() {
        return;
    }
    let _ = catching(|| {
        let opened = unsafe { Arc::from_raw(terminal.cast_const().cast::<Opened>()) };
        opened.close();
        meet_a_forced_fault("close");
    });
}

static PAGES: Pages = Pages {
    size: size_of::<Pages>() as u32,
    context: null_mut(),
    open,
    run,
    leave,
    close,
    release_refusal,
};

/// What the context of a writer points at.
struct Bound {
    writer: Writer,
    opened: Weak<Opened>,
}

/// A writer for one terminal. It is never freed, about 1 KiB for each terminal opened: other libraries hold it,
/// and one that calls after `close` is refused instead of reading what is gone.
fn writer_of(opened: &Arc<Opened>) -> *const Writer {
    let bound = Box::into_raw(Box::new(Bound {
        writer: Writer {
            size: size_of::<Writer>() as u32,
            context: null_mut(),
            changed,
            go,
            back,
            hand_over,
            await_key,
            title,
            text,
            heading,
            column,
            row,
            bar,
            field,
            area,
            put,
            tab,
            search,
            status,
            key,
            stand,
        },
        opened: Arc::downgrade(opened),
    }));
    // SAFETY: it was just made, nobody else has it yet, and it is never freed.
    unsafe {
        (*bound).writer.context = bound.cast();
        &raw const (*bound).writer
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn terminal_pages_contracts() -> *const c_char {
    CONTRACTS.as_ptr().cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn terminal_pages_table() -> *const c_void {
    (&raw const PAGES).cast()
}
