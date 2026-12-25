//! What a program in another language calls: the table `library.contracts` describes, and that text itself.

mod given;
mod guard;
mod opened;
mod sized;
pub mod table;

use std::ffi::{c_char, c_void};
use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::Arc;

use guard::{Answer, Why, answering, catching, meet_a_forced_fault, release_refusal};
use opened::Opened;
use table::{Pages, Refusal, Status};

use crate::paint::Painter;
use crate::refused::Refused;
use crate::stage;
use crate::theme::{ColourDepth, terminal_scheme};
use crate::walk::{Ending, Move};

const CONTRACTS: &str = concat!(include_str!("../../library.contracts"), "\0");

unsafe extern "C" fn open(
    _: *mut c_void,
    options: *const table::Options,
    program: *const table::Program,
    terminal: *mut *mut table::Opened,
    refusal: *mut Refusal,
) -> Status {
    unsafe {
        answering(refusal, || {
            meet_a_forced_fault("open");
            if terminal.is_null() {
                return Err(Why::Malformed);
            }
            terminal.write(null_mut());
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
            if let Some(refused) = opened.refusal_of_a_broken_one() {
                return Err(refused.into());
            }
            catching(|| {
                meet_a_forced_fault(operation);
                work(&opened)
            })
            .unwrap_or_else(|refused| {
                opened.break_with(&refused);
                Err(refused.into())
            })
        })
    }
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

unsafe extern "C" fn changed(_: *mut c_void, terminal: *mut table::Opened) -> Status {
    unsafe {
        on_opened("changed", terminal, null_mut(), |opened| {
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

unsafe extern "C" fn go(
    _: *mut c_void,
    terminal: *mut table::Opened,
    page: *const c_char,
) -> Status {
    unsafe {
        on_opened("go", terminal, null_mut(), |opened| {
            opened.send(Move::Go(given::page(page)?))
        })
    }
}

unsafe extern "C" fn back(_: *mut c_void, terminal: *mut table::Opened) -> Status {
    unsafe {
        on_opened("back", terminal, null_mut(), |opened| {
            opened.send(Move::Back)
        })
    }
}

unsafe extern "C" fn hand_over(_: *mut c_void, terminal: *mut table::Opened) -> Status {
    unsafe {
        on_opened("hand_over", terminal, null_mut(), |opened| {
            opened.hand_over()
        })
    }
}

unsafe extern "C" fn area(
    _: *mut c_void,
    terminal: *mut table::Opened,
    area: *const table::Area,
) -> Status {
    unsafe {
        on_opened("area", terminal, null_mut(), |opened| {
            opened.say(|sheet| given::area(sheet, area))
        })
    }
}

unsafe extern "C" fn put(
    _: *mut c_void,
    terminal: *mut table::Opened,
    put: *const table::Put,
) -> Status {
    unsafe {
        on_opened("put", terminal, null_mut(), |opened| {
            opened.put(|canvas| given::put(canvas, put))
        })
    }
}

unsafe extern "C" fn title(
    _: *mut c_void,
    terminal: *mut table::Opened,
    title: *const c_char,
    beside: *const c_char,
) -> Status {
    unsafe {
        on_opened("title", terminal, null_mut(), |opened| {
            opened.say(|sheet| {
                given::title(sheet, title, beside);
                Ok(())
            })
        })
    }
}

unsafe extern "C" fn text(
    _: *mut c_void,
    terminal: *mut table::Opened,
    text: *const c_char,
    role: u32,
) -> Status {
    unsafe {
        on_opened("text", terminal, null_mut(), |opened| {
            opened.say(|sheet| given::told(sheet, text, role))
        })
    }
}

unsafe extern "C" fn heading(
    _: *mut c_void,
    terminal: *mut table::Opened,
    heading: *const c_char,
) -> Status {
    unsafe {
        on_opened("heading", terminal, null_mut(), |opened| {
            opened.say(|sheet| {
                given::heading(sheet, heading);
                Ok(())
            })
        })
    }
}

unsafe extern "C" fn column(
    _: *mut c_void,
    terminal: *mut table::Opened,
    column: *const table::Column,
) -> Status {
    unsafe {
        on_opened("column", terminal, null_mut(), |opened| {
            opened.say(|sheet| given::column(sheet, column))
        })
    }
}

unsafe extern "C" fn row(
    _: *mut c_void,
    terminal: *mut table::Opened,
    row: *const table::Row,
) -> Status {
    unsafe {
        on_opened("row", terminal, null_mut(), |opened| {
            opened.say(|sheet| given::row(sheet, row))
        })
    }
}

unsafe extern "C" fn bar(
    _: *mut c_void,
    terminal: *mut table::Opened,
    bar: *const table::Bar,
) -> Status {
    unsafe {
        on_opened("bar", terminal, null_mut(), |opened| {
            opened.say(|sheet| given::bar(sheet, bar))
        })
    }
}

unsafe extern "C" fn field(
    _: *mut c_void,
    terminal: *mut table::Opened,
    field: *const table::Field,
) -> Status {
    unsafe {
        on_opened("field", terminal, null_mut(), |opened| {
            opened.say(|sheet| given::field(sheet, field))
        })
    }
}

unsafe extern "C" fn tab(
    _: *mut c_void,
    terminal: *mut table::Opened,
    id: *const c_char,
    label: *const c_char,
    is_shown: u32,
) -> Status {
    unsafe {
        on_opened("tab", terminal, null_mut(), |opened| {
            opened.say(|sheet| given::tab(sheet, id, label, is_shown))
        })
    }
}

unsafe extern "C" fn search(
    _: *mut c_void,
    terminal: *mut table::Opened,
    label: *const c_char,
) -> Status {
    unsafe {
        on_opened("search", terminal, null_mut(), |opened| {
            opened.say(|sheet| given::search(sheet, label))
        })
    }
}

unsafe extern "C" fn status(
    _: *mut c_void,
    terminal: *mut table::Opened,
    status: *const c_char,
    role: u32,
) -> Status {
    unsafe {
        on_opened("status", terminal, null_mut(), |opened| {
            opened.say(|sheet| given::status(sheet, status, role))
        })
    }
}

unsafe extern "C" fn key(
    _: *mut c_void,
    terminal: *mut table::Opened,
    key: *const c_char,
    label: *const c_char,
) -> Status {
    unsafe {
        on_opened("key", terminal, null_mut(), |opened| {
            opened.say(|sheet| given::key(sheet, key, label))
        })
    }
}

unsafe extern "C" fn stand(
    _: *mut c_void,
    terminal: *mut table::Opened,
    id: *const c_char,
) -> Status {
    unsafe {
        on_opened("stand", terminal, null_mut(), |opened| {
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
    changed,
    leave,
    go,
    back,
    hand_over,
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
    close,
    release_refusal,
};

#[unsafe(no_mangle)]
pub extern "C" fn terminal_pages_contracts() -> *const c_char {
    CONTRACTS.as_ptr().cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn terminal_pages_table() -> *const c_void {
    (&raw const PAGES).cast()
}
