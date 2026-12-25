//! The finished library in a pseudo terminal: a program with pages of its own calls every operation through the
//! description, while the test types and reads the screen.

mod support;

use std::cell::Cell;
use std::ffi::{CStr, CString, c_char};
use std::time::Duration;

use support::described::{Described, OK, REFUSED, Struct};
use support::pseudo::{MODE, Pseudo, note};

const PROGRAM: &str = "the_program_in_the_terminal";
const DOWN: &str = "\u{1b}[B";
const LEFT: usize = 1;
const ASKED: usize = 2;
const SIGNAL: usize = 3;

/// An invented application: an orchard whose pump is watched.
struct Orchard {
    described: Described,
    mode: String,
    terminal: Cell<usize>,
    told: Cell<usize>,
}

impl Orchard {
    fn text(&self, text: &str, role: usize) -> u32 {
        let text = CString::new(text).unwrap();
        self.described.call(
            "text",
            &[
                ("terminal", self.terminal.get()),
                ("text", text.as_ptr() as usize),
                ("role", role),
            ],
        )
    }

    fn two_texts(&self, operation: &str, names: [&str; 2], texts: [&str; 2]) -> u32 {
        let texts = texts.map(|text| CString::new(text).unwrap());
        self.described.call(
            operation,
            &[
                ("terminal", self.terminal.get()),
                (names[0], texts[0].as_ptr() as usize),
                (names[1], texts[1].as_ptr() as usize),
            ],
        )
    }

    fn row(&self, id: Option<&str>, label: &str, detail: &str, role: usize) -> u32 {
        let mut row = self.described.new_struct("terminal_row");
        if let Some(id) = id {
            row.set_text("id", id);
        }
        row.set_text("label", label);
        row.set_text("detail", detail);
        row.set("role", role);
        self.described.call(
            "row",
            &[("terminal", self.terminal.get()), ("row", row.address())],
        )
    }

    fn key(&self, key: &str, label: &str) -> u32 {
        self.two_texts("key", ["key", "label"], [key, label])
    }

    fn only(&self, operation: &str) -> u32 {
        self.described
            .call(operation, &[("terminal", self.terminal.get())])
    }

    fn leave(&self, code: usize) -> u32 {
        self.described.call(
            "leave",
            &[("terminal", self.terminal.get()), ("code", code)],
        )
    }

    fn say_the_page(&self) -> [u32; 7] {
        let told = self.told.get();
        [
            self.two_texts("title", ["title", "beside"], ["2.1", "~/orchard"]),
            self.text("The pump runs.\u{1b}[2J It was looked at 2 min ago.", 1),
            self.row(Some("start"), "Start", "the pump, at once", 0),
            self.row(Some("trees"), "Trees", &format!("told {told} times"), 0),
            self.row(None, "Water", "low", 4),
            self.key("enter", "open"),
            self.key("s", "start"),
        ]
    }

    fn open(&self, page: &mut Struct) -> (u32, String) {
        let mut options = self.described.new_struct("terminal_options");
        options.set_text("name", "Orchard");
        let mut refusal = self.described.new_struct("terminal_refusal");
        let mut terminal = 0usize;
        let status = self.described.call(
            "open",
            &[
                ("options", options.address()),
                ("page", page.address()),
                ("terminal", &raw mut terminal as usize),
                ("refusal", refusal.address()),
            ],
        );
        self.terminal.set(terminal);
        (status, self.detail(status, &mut refusal))
    }

    fn detail(&self, status: u32, refusal: &mut Struct) -> String {
        let detail = if status == REFUSED {
            refusal.text("detail")
        } else {
            String::new()
        };
        self.described
            .call("release_refusal", &[("refusal", refusal.address())]);
        detail
    }

    /// Runs with an ending of the first shape and one of a caller that knows more.
    fn run(&self) -> (u32, [usize; 3], String) {
        let first = self.described.first_shape("terminal_ending", "signal");
        let size = if self.told.get() == 0 {
            first
        } else {
            first + 16
        };
        let mut ending = self.described.struct_of("terminal_ending", size);
        let mut refusal = self.described.new_struct("terminal_refusal");
        let status = self.described.call(
            "run",
            &[
                ("terminal", self.terminal.get()),
                ("ending", ending.address()),
                ("refusal", refusal.address()),
            ],
        );
        assert!(ending.is_untouched_behind(size));
        assert_eq!(ending.get("size"), size);
        let ended = ["reason", "code", "signal"].map(|member| ending.get(member));
        (status, ended, self.detail(status, &mut refusal))
    }
}

unsafe extern "C" fn tell(orchard: *const Orchard) -> u32 {
    let orchard = unsafe { &*orchard };
    orchard.told.set(orchard.told.get() + 1);
    match orchard.mode.as_str() {
        "slow" => {
            std::thread::sleep(Duration::from_secs(3));
            note("told");
        }
        "stuck" => std::thread::sleep(Duration::from_secs(25)),
        "id-of-other-bytes" => {
            let mut row = orchard.described.new_struct("terminal_row");
            row.set_text("label", "Pump");
            row.set("id", c"\xff".as_ptr() as usize);
            let arguments = [("terminal", orchard.terminal.get()), ("row", row.address())];
            note(format!("row {}", orchard.described.call("row", &arguments)));
            return OK;
        }
        "wrong-row" => {
            let status = orchard.row(Some("start"), "Start", "", 99);
            note(format!("row {status}"));
            return OK;
        }
        "answers-7" => return 7,
        "runs-again" => {
            let (status, _, detail) = orchard.run();
            note(format!("run inside {status} {detail}"));
        }
        "closes-inside" => {
            orchard.only("close");
            return OK;
        }
        _ => {}
    }
    let said = orchard.say_the_page();
    if orchard.told.get() == 1 {
        note(format!("said {said:?}"));
    }
    OK
}

unsafe extern "C" fn chosen(
    orchard: *const Orchard,
    row: *const c_char,
    key: *const c_char,
) -> u32 {
    let orchard = unsafe { &*orchard };
    let [row, key] = [row, key].map(|text| unsafe { CStr::from_ptr(text) }.to_str().unwrap());
    note(format!("chosen {row} {key}"));
    if key == "s" {
        let status = orchard.leave(7);
        note(format!("leave {status}"));
    }
    OK
}

/// Not a test of its own: the program the tests below start in a pseudo terminal.
#[test]
fn the_program_in_the_terminal() {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    let orchard = Orchard {
        described: Described::load(),
        mode,
        terminal: Cell::new(0),
        told: Cell::new(0),
    };
    let mut page = orchard.described.new_struct("terminal_page");
    page.set("context", &raw const orchard as usize);
    orchard
        .described
        .set_function(&mut page, "tell", tell as *const _);
    orchard
        .described
        .set_function(&mut page, "chosen", chosen as *const _);
    let (status, detail) = orchard.open(&mut page);
    note(format!("open {status} {detail}"));
    if status == OK {
        walk_through(&orchard);
    }
    drop(page);
    orchard.described.unload();
    println!("the shell again");
    std::thread::sleep(Duration::from_millis(300));
}

/// Ctrl+Break, as the console tells every program in it.
#[cfg(windows)]
fn break_later() {
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(1));
        // SAFETY: it takes two numbers; 0 is every program of this console.
        unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0) };
    });
}

fn walk_through(orchard: &Orchard) {
    #[cfg(windows)]
    if orchard.mode == "signal" {
        break_later();
    }
    match orchard.mode.as_str() {
        "changes" => {
            let terminal = orchard.terminal.get();
            let described = &raw const orchard.described as usize;
            let other = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(1));
                let described = unsafe { &*(described as *const Described) };
                let mut ending = described.new_struct("terminal_ending");
                let run = described.call(
                    "run",
                    &[
                        ("terminal", terminal),
                        ("ending", ending.address()),
                        ("refusal", 0),
                    ],
                );
                note(format!("run on another thread {run}"));
                described.call("changed", &[("terminal", terminal)])
            });
            note(format!("run {:?}", orchard.run()));
            note(format!("changed {}", other.join().unwrap()));
        }
        "forced-changed" => {
            note(format!("changed {}", orchard.only("changed")));
            note(format!("run {:?}", orchard.run()));
        }
        "leaves-outside" => {
            note(format!("leave {}", orchard.leave(5)));
            note(format!("run {:?}", orchard.run()));
        }
        "leaves-twice" => {
            note(format!("run {:?}", orchard.run()));
            note(format!("run {:?}", orchard.run()));
        }
        _ => note(format!("run {:?}", orchard.run())),
    }
    if orchard.mode == "closes-inside" {
        return;
    }
    let outside = orchard.text("too late", 0);
    note(format!("text outside {outside}"));
    orchard.only("close");
    note("closed");
    if orchard.mode == "signal" {
        std::thread::sleep(Duration::from_secs(20));
        note("the signal did nothing after the end");
    }
}

fn line<'a>(report: &'a [String], beginning: &str) -> &'a str {
    report
        .iter()
        .find(|line| line.starts_with(beginning))
        .unwrap_or_else(|| panic!("no `{beginning}` in {report:?}"))
}

fn assert_put_back(pseudo: &Pseudo) {
    assert!(!pseudo.is_drawn_on(), "the terminal was not put back");
    let is_there = |part: &str| pseudo.screen().contains(part);
    assert!(
        !["\u{250c}", "Orchard", "The pump", "Trees"]
            .into_iter()
            .any(is_there),
        "a page stands in the shell:\n{}",
        pseudo.screen()
    );
    assert!(
        pseudo.screen().contains("the shell again"),
        "{}",
        pseudo.screen()
    );
}

#[test]
fn every_operation_does_what_the_text_says() {
    let mut pseudo = Pseudo::start(PROGRAM, "leaves-twice", 80, &[]);
    pseudo.wait_for("Orchard 2.1");
    pseudo.wait_for("The pump runs. [2J It was looked at 2 min ago.");
    pseudo.wait_for("~/orchard");
    pseudo.wait_for("\u{203a} Start");
    pseudo.wait_for("enter open   s start   esc leave");
    pseudo.press(&[DOWN, DOWN, "\r"]);
    pseudo.wait_for("told 2 times");
    pseudo.press(&["s"]);
    pseudo.wait_for("told 3 times");
    pseudo.press(&["\u{1b}"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    assert_eq!(
        report,
        [
            "open 0 ".to_owned(),
            "said [0, 0, 0, 0, 0, 0, 0]".to_owned(),
            "chosen trees enter".to_owned(),
            "chosen trees s".to_owned(),
            "leave 0".to_owned(),
            format!("run {:?}", (OK, [ASKED, 7, 0], "")),
            format!("run {:?}", (OK, [LEFT, 0, 0], "")),
            format!("text outside {REFUSED}"),
            "closed".to_owned(),
        ]
    );
    assert_put_back(&pseudo);
}

#[test]
fn a_page_is_told_anew_when_another_thread_says_it_changed() {
    let mut pseudo = Pseudo::start(PROGRAM, "changes", 50, &[]);
    pseudo.wait_for("told 1 times");
    pseudo.wait_for("told 2 times");
    pseudo.press(&["\u{1b}"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?}");
    assert_eq!(line(&report, "changed"), "changed 0");
    assert_eq!(line(&report, "run on"), "run on another thread 3");
}

#[test]
fn the_frame_is_drawn_before_a_slow_page_says_anything() {
    let mut pseudo = Pseudo::start(PROGRAM, "slow", 80, &[]);
    pseudo.wait_for("Orchard");
    assert!(!pseudo.screen().contains("Trees"));
    pseudo.wait_for("Trees");
    pseudo.press(&["\u{1b}"]);
    let (_, report) = pseudo.ended();
    assert_eq!(line(&report, "told"), "told");
}

#[test]
fn a_panic_in_any_operation_becomes_a_refusal_and_the_terminal_is_put_back() {
    let forced = |operation: &str| [("TERMINAL_PAGES_FAULT", operation.to_owned())];
    for operation in ["title", "text", "row", "key", "run", "changed"] {
        let mode = if operation == "changed" {
            "forced-changed"
        } else {
            "forced"
        };
        let variables = forced(operation);
        let variables = variables
            .each_ref()
            .map(|(name, value)| (*name, value.as_str()));
        let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &variables);
        let (status, report) = pseudo.ended();
        assert!(status.success(), "{operation}: {status:?} {report:?}");
        let run = line(&report, "run (3, [0, 0, 0]");
        assert!(
            run.contains(&format!("a fault forced in {operation}")),
            "{run}"
        );
        assert_eq!(line(&report, "text outside"), "text outside 3");
        assert_eq!(line(&report, "closed"), "closed");
        assert_put_back(&pseudo);
    }
    for operation in ["open", "close", "release_refusal"] {
        let variables = forced(operation);
        let variables = variables
            .each_ref()
            .map(|(name, value)| (*name, value.as_str()));
        let mut pseudo = Pseudo::start(PROGRAM, "forced", 80, &variables);
        if operation != "open" {
            pseudo.wait_for("Trees");
            pseudo.press(&["\u{1b}"]);
        }
        let (status, report) = pseudo.ended();
        assert!(status.success(), "{operation}: {status:?} {report:?}");
        if operation == "open" {
            assert!(line(&report, "open 3").contains("a fault forced in open"));
        }
        assert_put_back(&pseudo);
    }
}

#[test]
fn leave_forced_to_fail_ends_the_walk_with_why() {
    let mut pseudo = Pseudo::start(PROGRAM, "forced", 80, &[("TERMINAL_PAGES_FAULT", "leave")]);
    pseudo.wait_for("Trees");
    pseudo.press(&["s"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?}");
    assert_eq!(line(&report, "leave"), "leave 3");
    assert!(line(&report, "run").contains("a fault forced in leave"));
    assert_put_back(&pseudo);
}

#[test]
fn a_page_that_says_something_wrong_ends_the_walk_with_why() {
    for (mode, why) in [
        ("wrong-row", "the role 99 is none a text is drawn in"),
        ("answers-7", "the page answered 7 to `tell`"),
        ("id-of-other-bytes", "is no UTF-8"),
    ] {
        let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &[]);
        let (status, report) = pseudo.ended();
        assert!(status.success(), "{status:?}");
        assert!(line(&report, "run (3").contains(why), "{report:?}");
        assert_put_back(&pseudo);
    }
}

#[test]
fn a_page_may_neither_run_the_pages_again_nor_lose_them_by_closing_them() {
    let mut pseudo = Pseudo::start(PROGRAM, "runs-again", 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["\u{1b}"]);
    let (_, report) = pseudo.ended();
    assert!(line(&report, "run inside 3").contains("walked through already"));
    let mut pseudo = Pseudo::start(PROGRAM, "closes-inside", 80, &[]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    assert_eq!(
        line(&report, "run (0"),
        format!("run {:?}", (OK, [LEFT, 0, 0], ""))
    );
}

#[test]
fn leave_outside_a_run_ends_none() {
    let mut pseudo = Pseudo::start(PROGRAM, "leaves-outside", 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["\u{1b}"]);
    let (_, report) = pseudo.ended();
    assert_eq!(line(&report, "leave"), "leave 0");
    assert_eq!(
        line(&report, "run"),
        format!("run {:?}", (OK, [LEFT, 0, 0], ""))
    );
}

#[test]
#[cfg(unix)]
fn a_second_signal_ends_a_program_that_hangs_and_leaves_no_raw_terminal() {
    let mut pseudo = Pseudo::start(PROGRAM, "stuck", 80, &[]);
    pseudo.wait_for("Orchard");
    assert!(pseudo.is_raw());
    for _ in 0..2 {
        let sent = std::process::Command::new("kill")
            .args(["-TERM", &pseudo.process_id().to_string()])
            .status();
        assert!(sent.expect("kill runs").success());
        std::thread::sleep(Duration::from_millis(500));
    }
    let (status, _) = pseudo.ended();
    assert!(status.signal().is_some(), "{status:?}");
    assert!(!pseudo.is_raw(), "the terminal was left raw");
    assert!(!pseudo.is_drawn_on(), "the terminal was not put back");
}

#[test]
#[cfg(unix)]
fn a_signal_ends_the_walk_and_is_given_back() {
    const SIGTERM: usize = 15;
    let mut pseudo = Pseudo::start(PROGRAM, "signal", 80, &[]);
    pseudo.wait_for("Trees");
    let terminate = || {
        let sent = std::process::Command::new("kill")
            .args(["-TERM", &pseudo.process_id().to_string()])
            .status();
        assert!(sent.expect("kill runs").success());
    };
    terminate();
    std::thread::sleep(Duration::from_secs(1));
    assert!(!pseudo.is_drawn_on(), "the terminal was not put back");
    terminate();
    let (status, report) = pseudo.ended();
    assert!(status.signal().is_some(), "{status:?} {report:?}");
    assert_eq!(
        line(&report, "run"),
        format!("run {:?}", (OK, [SIGNAL, 0, SIGTERM], ""))
    );
}

/// The console ends the program once its event was answered, which is when the pages are closed.
#[test]
#[cfg(windows)]
fn a_console_s_event_ends_the_walk_before_the_console_ends_the_program() {
    let mut pseudo = Pseudo::start(PROGRAM, "signal", 80, &[]);
    pseudo.wait_for("Trees");
    let (status, report) = pseudo.ended();
    assert!(!status.success(), "the console did not end it");
    assert_eq!(
        line(&report, "run"),
        format!("run {:?}", (OK, [SIGNAL, 0, 1], ""))
    );
    assert!(!pseudo.is_drawn_on(), "the terminal was not put back");
}
