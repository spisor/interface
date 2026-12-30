//! What a caller holds once it opened its pages.

use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::ThreadId;
use std::time::Duration;

use super::given::Options;
use super::guard::{OK, Why};
use super::table;
use crate::canvas::Canvas;
#[cfg(unix)]
use crate::jobs::Watch;
use crate::paint::Painter;
use crate::paste::drop_the_rest;
use crate::refused::Refused;
use crate::sheet::Sheet;
use crate::walk::{Asked, Ending, Move, Program, walk};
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

    /// A terminal that is gone is noticed by reading it too, which may be sooner than the signal that says so.
    fn wait_for_the_hangup(&self) {
        const SOON: Duration = Duration::from_millis(20);
        for _ in 0..25 {
            if self.asked.is_ending() {
                return;
            }
            std::thread::sleep(SOON);
        }
    }

    /// Gives the program its time to end in order, since a console ends it as soon as its event was answered.
    #[cfg(windows)]
    fn wait_for_the_close(&self) {
        drop(self.closed.wait_timeout_while(
            held(&self.is_closed),
            ENDS_IN_ORDER_WITHIN,
            |is_closed| !*is_closed,
        ));
        stage::put_back();
    }

    #[cfg(unix)]
    fn wait_for_the_close(&self) {}
}

pub struct Opened {
    owner: ThreadId,
    options: Options,
    painter: Painter,
    program: table::Program,
    shared: Arc<Shared>,
    /// What the page has said so far, while it is asked.
    sheet: Mutex<Option<Sheet>>,
    /// What the program has drawn so far, while it is asked to.
    canvas: Mutex<Option<Canvas>>,
    /// The first thing that went wrong while the page was asked.
    fault: Mutex<Option<Refused>>,
    /// The panic after which nothing is done any more.
    broken: Mutex<Option<Refused>>,
    /// Whether the program is being called and may send the user to another page.
    is_heard: AtomicBool,
    /// Whether it is being told what was chosen, and may hand the terminal over.
    is_told_a_choice: AtomicBool,
    /// The signals, kept after a run that one of them ended, so that no other ends the program before it ended its work.
    signals: Mutex<Option<signals::Taken>>,
    /// What stands beneath the other program's last words until the user pressed a key, none to go on at once.
    awaited: Mutex<Option<String>>,
    /// While another program has the terminal.
    #[cfg(unix)]
    watch: Mutex<Option<Watch>>,
    /// Whether a page closed the pages while they are walked through, from that moment on for good.
    is_closed_inside: AtomicBool,
    is_running: Mutex<bool>,
    ran: Condvar,
}

// SAFETY: the program, the one part a thread may not share, is called on the thread that opened it alone.
unsafe impl Send for Opened {}
unsafe impl Sync for Opened {}

/// While it lives the pages are walked through.
struct Running<'a>(&'a Opened);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        // A page closed the pages; until now the terminal was taken, and a signal had to find it put back.
        if self.0.is_closed_inside.load(Ordering::Acquire) {
            self.0.close_for_good();
        }
        *held(&self.0.is_running) = false;
        self.0.ran.notify_all();
    }
}

impl Opened {
    pub fn new(options: Options, painter: Painter, program: table::Program) -> Opened {
        Opened {
            owner: std::thread::current().id(),
            options,
            painter,
            program,
            shared: Arc::default(),
            sheet: Mutex::default(),
            canvas: Mutex::default(),
            fault: Mutex::default(),
            broken: Mutex::default(),
            is_heard: AtomicBool::new(false),
            is_told_a_choice: AtomicBool::new(false),
            signals: Mutex::default(),
            awaited: Mutex::default(),
            #[cfg(unix)]
            watch: Mutex::default(),
            is_closed_inside: AtomicBool::new(false),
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
        // The thread that draws puts the terminal back itself, or it could draw once more afterwards.
        if self.is_on_its_thread() || !*held(&self.is_running) {
            stage::put_back();
        }
    }

    pub fn refusal_of_a_broken_one(&self) -> Option<Refused> {
        held(&self.broken).clone()
    }

    /// Sends the user to another page once the program returned.
    pub fn send(&self, to: Move) -> Result<(), Why> {
        if !self.is_on_its_thread() || !self.is_heard.load(Ordering::Acquire) {
            return Err(Refused::new(
                "the program is not being asked or told anything",
                "send the user to a page inside `tell`, `chosen` or `filled`",
            )
            .into());
        }
        self.shared.asked.send(to);
        Ok(())
    }

    /// Lets the page say something more while it is asked. What it says wrongly ends the walk, whether or not the page
    /// looks at the answer.
    pub fn say(&self, more: impl FnOnce(&mut Sheet) -> Result<(), Why>) -> Result<(), Why> {
        let not_now = || {
            Why::from(Refused::new(
                "the program is not being asked what stands on a page",
                "say what stands on a page inside its `tell`, and call `changed` to be asked again",
            ))
        };
        if !self.is_on_its_thread() {
            return Err(not_now());
        }
        let said = more(held(&self.sheet).as_mut().ok_or_else(not_now)?);
        self.remember_the_fault_of(said)
    }

    /// Lets the program draw something more while it is asked to.
    pub fn put(&self, more: impl FnOnce(&mut Canvas) -> Result<(), Why>) -> Result<(), Why> {
        let not_now = || {
            Why::from(Refused::new(
                "the program is not being asked to draw an area",
                "draw inside `draw`, and call `changed` to be asked again",
            ))
        };
        if !self.is_on_its_thread() {
            return Err(not_now());
        }
        let said = more(held(&self.canvas).as_mut().ok_or_else(not_now)?);
        self.remember_the_fault_of(said)
    }

    fn remember_the_fault_of(&self, said: Result<(), Why>) -> Result<(), Why> {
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

    /// Puts the terminal back until the program returned, so that it can start another one in it.
    pub fn hand_over(&self) -> Result<(), Why> {
        if !self.is_on_its_thread() || !self.is_told_a_choice.load(Ordering::Acquire) {
            // A program that does not look at the answer would start another one inside its page.
            return self.refuse_for_good(Refused::new(
                "the program is not being told what was chosen",
                "hand the terminal over inside `chosen`, and return once the other program ended",
            ));
        }
        signals::leave_the_keyboard_to_another(true);
        stage::hand_over();
        #[cfg(unix)]
        held(&self.watch).get_or_insert_with(Watch::begin);
        Ok(())
    }

    /// Refuses, and ends the walk with it when the program asked on its own thread.
    fn refuse_for_good(&self, refused: Refused) -> Result<(), Why> {
        let refused = Err(refused.into());
        if self.is_on_its_thread() {
            self.remember_the_fault_of(refused)
        } else {
            refused
        }
    }

    /// Has the page stay away until the user pressed a key, with `words` beneath what the other program said last.
    pub fn await_key(&self, words: String) -> Result<(), Why> {
        if !self.is_on_its_thread() || !stage::is_handed_over() {
            return self.refuse_for_good(Refused::new(
                "no other program had the terminal",
                "call `await_key` inside `chosen`, after `hand_over`",
            ));
        }
        *held(&self.awaited) = Some(words);
        Ok(())
    }

    #[cfg(unix)]
    fn watch_no_more(&self) {
        drop(held(&self.watch).take());
    }

    #[cfg(windows)]
    fn watch_no_more(&self) {}

    fn take_back(&self) -> Result<(), Refused> {
        self.watch_no_more();
        let awaited = held(&self.awaited).take();
        let was_handed_over = stage::take_back(|| {
            let is_ending = || self.shared.asked.is_ending();
            if let Some(words) = awaited.filter(|_| !is_ending()) {
                signals::leave_the_keyboard_to_another(false);
                stage::await_key(&words, &is_ending);
            }
        })
        .map_err(Refused::of_the_terminal);
        signals::leave_the_keyboard_to_another(false);
        if was_handed_over? {
            // What was typed for the other program is not for the page.
            drop_the_rest(&mut stage::next_event);
            self.shared.asked.was_drawn_over();
        }
        Ok(())
    }

    /// Ends a walk another thread is on, and returns once it called the program for the last time.
    pub fn close(&self) {
        self.shared.asked.end(Ending::Left);
        if !self.is_on_its_thread() {
            let running = held(&self.is_running);
            drop(self.ran.wait_while(running, |is_running| *is_running));
        }
        if self.is_on_its_thread() && *held(&self.is_running) {
            self.is_closed_inside.store(true, Ordering::Release);
        } else {
            self.close_for_good();
        }
    }

    fn close_for_good(&self) {
        self.shared.close();
        drop(held(&self.signals).take());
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
        drop(held(&self.signals).take());
        *held(&self.fault) = None;
        // What was asked for outside a walk ends none.
        let _ = self.shared.asked.ending();
        let (heard, waiting) = (Arc::clone(&self.shared), Arc::clone(&self.shared));
        let signals = signals::take(
            move |signal| heard.asked.end(Ending::Signal(signal.unsigned_abs())),
            move |_| waiting.wait_for_the_close(),
        )
        .map_err(Refused::of_the_terminal)?;
        // They are held here and not in this call, so that a panic does not give them back either.
        *held(&self.signals) = Some(signals);
        let ended = self.walk_through();
        if ended.is_err() && stage::is_gone() {
            self.shared.wait_for_the_hangup();
        }
        if let Some(refused) = self.refusal_of_a_broken_one() {
            return Err(refused);
        }
        // Looked for before the signals are given back and after it, since one may end the walk by taking the terminal
        // from under it.
        let mut ended = self.shared.asked.a_signal().map_or(ended, Ok);
        if !matches!(ended, Ok(Ending::Signal(_))) {
            drop(held(&self.signals).take());
            ended = self.shared.asked.a_signal().map_or(ended, Ok);
        }
        ended
    }

    fn walk_through(&self) -> Result<Ending, Refused> {
        let mut stage = stage::Stage::take().map_err(Refused::of_the_terminal)?;
        let ended = walk(
            &mut stage.drawing,
            &mut stage::next_event,
            &self.painter,
            &self.options.name,
            &self.options.page,
            self,
            &self.shared.asked,
        );
        if let Some(refused) = self.refusal_of_a_broken_one() {
            return Err(refused);
        }
        drop_the_rest(&mut stage::next_event);
        ended
    }

    /// Calls the program with `texts`, in which it may send the user on when `is_heard`.
    fn call<const COUNT: usize>(
        &self,
        what: &str,
        is_heard: bool,
        texts: [&str; COUNT],
        call: impl FnOnce([*const c_char; COUNT]) -> Option<table::Status>,
    ) -> Result<(), Refused> {
        let texts = texts.map(Handed::new);
        self.is_heard.store(is_heard, Ordering::Release);
        let status = call(texts.each_ref().map(|text| text.0.as_ptr().cast()));
        self.is_heard.store(false, Ordering::Release);
        if let Some(fault) = held(&self.fault).take() {
            return Err(fault);
        }
        // Whoever made the page may pass on what the writer answered, which is a refusal from then on.
        if self.is_closed() {
            return Ok(());
        }
        match status {
            Some(OK) => Ok(()),
            _ => Err(Refused::new(
                format!("the program answered {} to `{what}`", status.unwrap_or(2)),
                "answer 0, and say on the page itself what went wrong",
            )),
        }
    }

    /// Whether the program may still be called: not once it closed its pages, or after a panic of the library's own.
    fn may_be_called(&self) -> bool {
        !self.is_closed() && held(&self.broken).is_none()
    }

    /// Whether the program closed its pages, also inside one, where the walk goes on for a moment.
    pub fn is_closed(&self) -> bool {
        self.is_closed_inside.load(Ordering::Acquire) || *held(&self.shared.is_closed)
    }
}

/// A text handed to the program, ended by a NUL, and wiped when it goes since it may be a secret.
struct Handed(Vec<u8>);

impl Handed {
    fn new(text: &str) -> Handed {
        let mut bytes = Vec::with_capacity(text.len() + 1);
        bytes.extend(text.bytes().filter(|byte| *byte != 0));
        bytes.push(0);
        Handed(bytes)
    }
}

impl Drop for Handed {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            // SAFETY: a byte of the text's own.
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
    }
}

/// The caller keeps its table until it closed what it opened, and each text lives until the call returned.
impl Program for Opened {
    fn tell(&self, page: &str) -> Result<Sheet, Refused> {
        *held(&self.sheet) = Some(Sheet::default());
        let context = self.program.context;
        let told = self.call("tell", true, [page], |[page]| {
            self.program.tell.map(|tell| unsafe { tell(context, page) })
        });
        let sheet = held(&self.sheet).take().unwrap_or_default();
        told.map(|()| sheet)
    }

    fn chosen(&self, page: &str, row: &str, key: &str) -> Result<(), Refused> {
        let context = self.program.context;
        self.is_told_a_choice.store(true, Ordering::Release);
        let told = self.call("chosen", true, [page, row, key], |[page, row, key]| {
            let chosen = self.program.chosen;
            chosen.map(|chosen| unsafe { chosen(context, page, row, key) })
        });
        self.is_told_a_choice.store(false, Ordering::Release);
        if !self.may_be_called() {
            self.watch_no_more();
            stage::undo();
            signals::leave_the_keyboard_to_another(false);
            return told;
        }
        self.take_back()?;
        told
    }

    fn draw(&self, page: &str, area: &str, canvas: &mut Canvas) -> Result<(), Refused> {
        let context = self.program.context;
        let count = |length: usize| u32::try_from(length).unwrap_or(u32::MAX);
        let (columns, lines) = (count(canvas.columns()), count(canvas.lines()));
        *held(&self.canvas) = Some(std::mem::take(canvas));
        let drawn = self.call("draw", false, [page, area], |[page, area]| {
            let draw = self.program.draw;
            draw.map(|draw| unsafe { draw(context, page, area, columns, lines) })
        });
        *canvas = held(&self.canvas).take().unwrap_or_default();
        drawn
    }

    fn filled(&self, page: &str, field: &str, value: &str) -> Result<(), Refused> {
        let context = self.program.context;
        self.call(
            "filled",
            true,
            [page, field, value],
            |[page, field, value]| {
                let filled = self.program.filled;
                filled.map(|filled| unsafe { filled(context, page, field, value) })
            },
        )
    }

    fn left(&self, page: &str) -> Result<(), Refused> {
        if !self.may_be_called() {
            return Ok(());
        }
        let context = self.program.context;
        self.call("left", false, [page], |[page]| {
            self.program.left.map(|left| unsafe { left(context, page) })
        })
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::super::guard::REFUSED;
    use super::super::table::Writer;
    use super::super::{Bound, writer_of};
    use super::*;
    use crate::theme::{ColourDepth, Scheme, Theme};

    fn opened_without_a_terminal() -> Arc<Opened> {
        let theme = || Theme::of_the_terminal(Scheme::Dark);
        let options = Options {
            name: "Orchard".to_owned(),
            page: "home".to_owned(),
            theme: theme(),
        };
        let painter = Painter {
            theme: theme(),
            depth: ColourDepth::None,
        };
        let program = table::Program {
            size: 0,
            context: std::ptr::null_mut(),
            tell: None,
            chosen: None,
            filled: None,
            left: None,
            draw: None,
        };
        Arc::new(Opened::new(options, painter, program))
    }

    /// A writer as another library holds it, called from any thread.
    #[derive(Clone, Copy)]
    struct Handed(*const Writer);

    unsafe impl Send for Handed {}

    impl Handed {
        fn changed(self) -> table::Status {
            // SAFETY: a test gives it back only when nobody calls it any more.
            unsafe { ((*self.0).changed)((*self.0).context) }
        }

        /// Miri takes what stays for the whole process for a leak, and is to find those nobody meant.
        fn give_back(self) {
            // SAFETY: the context is the box the writer was made in, and nobody calls it any more.
            drop(unsafe { Box::from_raw((*self.0).context.cast::<Bound>()) });
        }
    }

    #[test]
    fn a_writer_reaches_its_terminal_and_is_refused_once_that_is_gone() {
        let opened = opened_without_a_terminal();
        let writer = Handed(writer_of(&opened));
        assert_eq!(writer.changed(), OK);
        drop(opened);
        assert_eq!(writer.changed(), REFUSED);
        assert_eq!(
            std::thread::spawn(move || writer.changed()).join().unwrap(),
            REFUSED
        );
        writer.give_back();
    }

    #[test]
    fn a_writer_is_refused_while_the_run_a_page_closed_is_still_ending() {
        let opened = opened_without_a_terminal();
        let writer = Handed(writer_of(&opened));
        let running = opened.start().ok().unwrap();
        opened.close();
        let (say, said) = channel();
        std::thread::scope(|scope| {
            // Held, it stops the end of the run at the moment before everybody sees that the pages are closed.
            let not_yet = held(&opened.shared.is_closed);
            scope.spawn(move || drop(running));
            std::thread::sleep(Duration::from_millis(100));
            scope.spawn(move || say.send(writer.changed()));
            let answered = said.recv_timeout(Duration::from_secs(2));
            drop(not_yet);
            assert_eq!(answered, Ok(REFUSED));
        });
        writer.give_back();
    }
}
