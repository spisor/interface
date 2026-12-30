//! The finished library in a pseudo terminal: a program with pages of its own calls every operation through the
//! description, while the test types and reads the screen.

mod support;

use std::cell::{Cell, OnceCell};
use std::ffi::{CStr, CString, c_char};
use std::time::Duration;

use support::beehive::Beehive;
use support::described::{Described, OK, REFUSED, Struct};
use support::pseudo::{MODE, Pseudo, note};

const PROGRAM: &str = "the_program_in_the_terminal";
const OTHER: &str = "another_program";
const DOWN: &str = "\u{1b}[B";
const LEFT: usize = 1;
const ASKED: usize = 2;
const SIGNAL: usize = 3;

/// An invented application: an orchard with a pump, trees and a form for a new one.
struct Orchard {
    described: Described,
    mode: String,
    terminal: Cell<usize>,
    told: Cell<usize>,
    /// What the program's pages are made of, none once it freed that.
    data: Cell<Option<&'static str>>,
    /// The library that makes some of the pages, in one mode.
    beehive: OnceCell<Beehive>,
}

impl Orchard {
    fn text(&self, text: &str, role: usize) -> u32 {
        let text = CString::new(text).unwrap();
        self.described
            .call("text", &[("text", text.as_ptr() as usize), ("role", role)])
    }

    fn two_texts(&self, operation: &str, names: [&str; 2], texts: [&str; 2]) -> u32 {
        let texts = texts.map(|text| CString::new(text).unwrap());
        self.described.call(
            operation,
            &[
                (names[0], texts[0].as_ptr() as usize),
                (names[1], texts[1].as_ptr() as usize),
            ],
        )
    }

    fn row(&self, id: Option<&str>, label: &str, detail: &str, role: usize) -> u32 {
        let mut cell = self.described.new_struct("terminal_cell");
        cell.set_text("text", detail);
        cell.set("role", role);
        let mut row = self.described.new_struct("terminal_row");
        if let Some(id) = id {
            row.set_text("id", id);
        }
        row.set_text("label", label);
        row.set("cells", cell.address());
        row.set("cell_count", 1);
        row.set_text("about", "it is watched");
        self.given("row", &mut row)
    }

    /// A row that brings keys, their names alone.
    fn row_with_keys(&self, id: Option<&str>, keys: &[&CStr]) -> u32 {
        let pairs: Vec<[usize; 2]> = keys
            .iter()
            .map(|key| [key.as_ptr() as usize, c"shut".as_ptr() as usize])
            .collect();
        let mut row = self.described.new_struct("terminal_row");
        if let Some(id) = id {
            row.set_text("id", id);
        }
        row.set_text("label", "Tap");
        row.set("keys", pairs.as_ptr() as usize);
        row.set("key_count", pairs.len());
        self.given("row", &mut row)
    }

    fn given(&self, operation: &str, given: &mut Struct) -> u32 {
        self.described
            .call(operation, &[(operation, given.address())])
    }

    fn one_text(&self, operation: &str, name: &str, text: &str) -> u32 {
        let text = CString::new(text).unwrap();
        self.described
            .call(operation, &[(name, text.as_ptr() as usize)])
    }

    fn column(&self, label: &str) -> u32 {
        let mut column = self.described.new_struct("terminal_column");
        column.set_text("label", label);
        self.given("column", &mut column)
    }

    fn bar(&self) -> u32 {
        let mut bar = self.described.new_struct("terminal_bar");
        bar.set_text("label", "Well");
        bar.set("is_known", 1);
        bar.set("thousandths", 500);
        bar.set_text("detail", "half full");
        self.given("bar", &mut bar)
    }

    fn secret(&self) -> u32 {
        let mut field = self.described.new_struct("terminal_field");
        field.set_text("id", "code");
        field.set_text("label", "Code");
        field.set("kind", 1);
        field.set("is_held", 1);
        self.given("field", &mut field)
    }

    fn tab(&self, id: &str, is_shown: usize) -> u32 {
        let text = CString::new(id).unwrap();
        self.described.call(
            "tab",
            &[
                ("id", text.as_ptr() as usize),
                ("label", text.as_ptr() as usize),
                ("is_shown", is_shown),
            ],
        )
    }

    fn status(&self, status: &str) -> u32 {
        let status = CString::new(status).unwrap();
        self.described.call(
            "status",
            &[("status", status.as_ptr() as usize), ("role", 3)],
        )
    }

    /// Every part once.
    fn say_the_table(&self) -> Vec<u32> {
        vec![
            self.two_texts("title", ["title", "beside"], ["Trees", ""]),
            self.tab("here", 1),
            self.tab("all", 0),
            self.one_text("heading", "heading", "Open now"),
            self.column("tree"),
            self.column("state"),
            self.row(Some("pear"), "Pear", "grows", 3),
            self.row(Some("plum"), "Plum", "sleeps", 4),
            self.one_text("heading", "heading", ""),
            self.bar(),
            self.one_text("search", "label", "search"),
            self.one_text("stand", "id", "plum"),
            self.status("The ladder is on its way."),
            self.key("n", "new"),
        ]
    }

    /// The library that makes this page, by the prefix it was given.
    fn beehive_of(&self, page: &str) -> Option<&Beehive> {
        self.beehive.get().filter(|_| page.starts_with("hive/"))
    }

    fn needs_its_data(&self) {
        assert!(
            self.data.get().is_some(),
            "it is called after it freed its data"
        );
    }

    /// Hands the terminal to this very test binary in another mode, and waits for its end.
    fn run_another(&self) -> u32 {
        let status = self.only("hand_over");
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args([OTHER, "--exact", "--nocapture", "--test-threads=1"])
            .env(MODE, format!("other-{}", self.mode));
        #[cfg(unix)]
        if self.mode.contains("in-a-group-of-its-own") {
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
        }
        let mut other = command.spawn().expect("the other program starts");
        #[cfg(unix)]
        if self.mode.contains("stops-in-a-group-of-its-own") {
            let group = i32::try_from(other.id()).unwrap();
            // SAFETY: it takes two numbers.
            assert_eq!(unsafe { libc::tcsetpgrp(libc::STDIN_FILENO, group) }, 0);
        }
        if self.mode == "hands-over-to-one-that-is-killed" {
            while !support::pseudo::noted().contains("other is raw") {
                std::thread::sleep(Duration::from_millis(20));
            }
            other.kill().expect("it is killed");
        }
        let ended = other.wait().expect("it ends");
        note(format!("the other ended well: {}", ended.success()));
        status
    }

    fn say_the_map(&self) -> Vec<u32> {
        let mut area = self.described.new_struct("terminal_area");
        area.set_text("id", "map");
        area.set("lines", 3);
        let map = self.given("area", &mut area);
        area.set_text("id", "second");
        vec![
            map,
            self.given("area", &mut area),
            self.two_texts("title", ["title", "beside"], ["Map", ""]),
            self.text("The pump is on it.", 0),
        ]
    }

    fn say_the_form(&self) -> Vec<u32> {
        vec![
            self.two_texts("title", ["title", "beside"], ["New", ""]),
            self.secret(),
            self.row(Some("plant"), "Plant it", "", 0),
        ]
    }

    fn key(&self, key: &str, label: &str) -> u32 {
        self.two_texts("key", ["key", "label"], [key, label])
    }

    fn only(&self, operation: &str) -> u32 {
        if operation == "close" {
            let terminal = [("terminal", self.terminal.get())];
            return self.described.call(operation, &terminal);
        }
        self.described.call(operation, &[])
    }

    fn leave(&self, code: usize) -> u32 {
        self.described.call(
            "leave",
            &[("terminal", self.terminal.get()), ("code", code)],
        )
    }

    fn say_the_home(&self) -> Vec<u32> {
        let told = self.told.get();
        vec![
            self.two_texts("title", ["title", "beside"], ["2.1", "~/orchard"]),
            self.text("The pump runs.\u{1b}[2J It was looked at 2 min ago.", 1),
            self.row(Some("start"), "Start", "the pump, at once", 0),
            self.row(Some("trees"), "Trees", &format!("told {told} times"), 0),
            self.row(None, "Water", "low", 4),
            self.key("enter", "open"),
            self.key("s", "start"),
        ]
    }

    fn first_page(&self) -> &str {
        match self.mode.as_str() {
            "closes-in-draw" => "map",
            mode => mode.strip_prefix("first-").unwrap_or("home"),
        }
    }

    fn open(&self, program: &mut Struct) -> (u32, String) {
        let mut options = self.described.new_struct("terminal_options");
        options.set_text("name", "Orchard");
        options.set_text("page", self.first_page());
        let mut refusal = self.described.new_struct("spisor_refusal");
        let (mut terminal, mut writer) = (0usize, 0usize);
        let status = self.described.call(
            "open",
            &[
                ("options", options.address()),
                ("program", program.address()),
                ("terminal", &raw mut terminal as usize),
                ("writer", &raw mut writer as usize),
                ("refusal", refusal.address()),
            ],
        );
        self.terminal.set(terminal);
        self.described.take_the_writer(writer);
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

    /// Every operation of the writer once.
    fn write_everything(&self) -> Vec<u32> {
        let mut said = self.say_the_table();
        said.extend(self.say_the_map());
        said.push(self.secret());
        let mut put = self.described.new_struct("terminal_put");
        put.set_text("text", "a tree");
        said.push(self.given("put", &mut put));
        said.push(self.text("too late", 0));
        said.push(self.one_text("go", "page", "trees"));
        said.push(self.one_text("await_key", "words", "Press a key"));
        said.extend(["changed", "back", "hand_over"].map(|operation| self.only(operation)));
        said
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
        let mut refusal = self.described.new_struct("spisor_refusal");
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

unsafe fn texts<const COUNT: usize>(texts: [*const c_char; COUNT]) -> [&'static str; COUNT] {
    texts.map(|text| unsafe { CStr::from_ptr(text) }.to_str().unwrap())
}

unsafe extern "C" fn tell(orchard: *const Orchard, page: *const c_char) -> u32 {
    let (orchard, [page]) = unsafe { (&*orchard, texts([page])) };
    orchard.needs_its_data();
    if let Some(beehive) = orchard.beehive_of(page) {
        return beehive.tell(page);
    }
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
            note(format!("row {}", orchard.given("row", &mut row)));
            return OK;
        }
        "wrong-row" => {
            let status = orchard.row(Some("start"), "Start", "", 99);
            note(format!("row {status}"));
            return OK;
        }
        "a-shown-secret" => {
            let mut field = orchard.described.new_struct("terminal_field");
            field.set_text("id", "code");
            field.set_text("label", "Code");
            field.set("kind", 1);
            field.set_text("value", "s3cret");
            note(format!("field {}", orchard.given("field", &mut field)));
            return OK;
        }
        "fields-and-tabs" => {
            note(format!("{} {}", orchard.secret(), orchard.tab("all", 1)));
            return OK;
        }
        "too-many-cells" => {
            let column = orchard.column("tree");
            let row = orchard.row(Some("pear"), "Pear", "grows", 0);
            note(format!("{column} {row}"));
            return OK;
        }
        "keys-on-a-row-without-an-id" => {
            note(format!("{}", orchard.row_with_keys(None, &[c"d"])));
            return OK;
        }
        "a-key-twice-on-a-row" => {
            let status = orchard.row_with_keys(Some("tap"), &[c"d", c"d"]);
            note(format!("{status}"));
            return OK;
        }
        "a-row-takes-the-key-of-the-search" => {
            let row = orchard.row_with_keys(Some("tap"), &[c"/"]);
            note(format!(
                "{row} {}",
                orchard.one_text("search", "label", "search")
            ));
            return OK;
        }
        "a-row-takes-the-way-out" => {
            note(orchard.row_with_keys(Some("tap"), &[c"esc"]).to_string());
            return OK;
        }
        "a-page-takes-the-key-for-all-keys" => {
            note(
                orchard
                    .two_texts("key", ["key", "label"], ["?", "help"])
                    .to_string(),
            );
            return OK;
        }
        "a-row-takes-the-key-for-all-keys" => {
            note(orchard.row_with_keys(Some("tap"), &[c"?"]).to_string());
            return OK;
        }
        "a-row-takes-the-key-of-the-tabs" => {
            let row = orchard.row_with_keys(Some("tap"), &[c"tab"]);
            note(format!("{row} {}", orchard.tab("all", 1)));
            return OK;
        }
        "a-row-beside-tabs-takes-that-key" => {
            let tab = orchard.tab("all", 1);
            let row = orchard.row_with_keys(Some("tap"), &[c"tab"]);
            note(format!("{tab} {row}"));
            return OK;
        }
        "a-page-takes-the-key-of-the-tabs" => {
            let key = orchard.two_texts("key", ["key", "label"], ["tab", "next"]);
            note(format!("{key} {}", orchard.tab("all", 1)));
            return OK;
        }
        "a-page-with-tabs-takes-that-key" => {
            let tab = orchard.tab("all", 1);
            let key = orchard.two_texts("key", ["key", "label"], ["tab", "next"]);
            note(format!("{tab} {key}"));
            return OK;
        }
        "a-searched-row-takes-that-key" => {
            let search = orchard.one_text("search", "label", "search");
            let row = orchard.row_with_keys(Some("tap"), &[c"/"]);
            note(format!("{search} {row}"));
            return OK;
        }
        "answers-7" => return 7,
        "signalled-and-answers-7" => {
            break_now();
            std::thread::sleep(Duration::from_millis(500));
            return 7;
        }
        "hands-over-at-the-wrong-time" => {
            note(format!("hand_over {}", orchard.only("hand_over")));
        }
        "runs-again" => {
            let (status, _, detail) = orchard.run();
            note(format!("run inside {status} {detail}"));
        }
        "closes-inside" => {
            orchard.only("close");
            let status = orchard.only("changed");
            note(format!("a change after it {status}"));
            return status;
        }
        "closes-inside-and-is-signalled" => {
            orchard.only("close");
            break_now();
            std::thread::sleep(Duration::from_millis(300));
            return OK;
        }
        _ => {}
    }
    let said = match page {
        "home" => orchard.say_the_home(),
        "trees" => orchard.say_the_table(),
        "form" => orchard.say_the_form(),
        "map" => orchard.say_the_map(),
        other => panic!("no page is called {other}"),
    };
    if said.iter().any(|status| *status != OK) {
        note(format!("said of {page} {said:?}"));
    }
    OK
}

unsafe extern "C" fn chosen(
    orchard: *const Orchard,
    page: *const c_char,
    row: *const c_char,
    key: *const c_char,
) -> u32 {
    let (orchard, [page, row, key]) = unsafe { (&*orchard, texts([page, row, key])) };
    orchard.needs_its_data();
    if let Some(beehive) = orchard.beehive_of(page) {
        return beehive.chosen(page, row, key);
    }
    note(format!("chosen {page} {row} {key}"));
    let status = match (page, row, key) {
        ("trees", _, "enter") if orchard.mode == "frees-its-data" => {
            let status = orchard.only("close");
            orchard.data.set(None);
            status
        }
        (_, _, "s") if orchard.mode.starts_with("hands-over") => {
            let status = orchard.run_another();
            if orchard.mode.contains("and-waits") {
                let long = "Press a key to see the page again, ".repeat(4) + "please";
                let words = if orchard.mode.ends_with("with-many-words") {
                    &long
                } else {
                    "Press a key\u{1b}[2J to go back"
                };
                let waits = orchard.one_text("await_key", "words", words);
                note(format!("await_key {waits}"));
            }
            if orchard.mode.ends_with("and-leaves") {
                return orchard.leave(7);
            }
            if orchard.mode.ends_with("and-closes") {
                orchard.only("close");
                return OK;
            }
            status
        }
        (_, _, "s") if orchard.mode == "waits-with-nothing-handed-over" => {
            orchard.one_text("await_key", "words", "Press a key")
        }
        (_, _, "s") => orchard.leave(7),
        ("home", "trees", "enter") => orchard.one_text("go", "page", "trees"),
        ("trees", _, "n") => orchard.one_text("go", "page", "form"),
        ("home", "start", "enter") if orchard.beehive.get().is_some() => {
            orchard.one_text("go", "page", "hive/hives")
        }
        ("form", "plant", _) => orchard.only("back"),
        _ => OK,
    };
    if status != OK || key == "s" {
        note(format!("answered {status}"));
    }
    OK
}

unsafe extern "C" fn filled(
    orchard: *const Orchard,
    page: *const c_char,
    field: *const c_char,
    value: *const c_char,
) -> u32 {
    let (orchard, [page, field, value]) = unsafe { (&*orchard, texts([page, field, value])) };
    orchard.needs_its_data();
    note(format!("filled {page} {field} {value}"));
    OK
}

unsafe extern "C" fn draw(
    orchard: *const Orchard,
    page: *const c_char,
    area: *const c_char,
    columns: u32,
    lines: u32,
) -> u32 {
    let (orchard, [page, area]) = unsafe { (&*orchard, texts([page, area])) };
    orchard.needs_its_data();
    let mut put = orchard.described.new_struct("terminal_put");
    put.set("column", 2);
    put.set("line", 1);
    put.set_text("text", "a tree");
    put.set("background", 6);
    let status = orchard.given("put", &mut put);
    note(format!("draws {page} {area} {columns}x{lines}: {status}"));
    if orchard.mode == "closes-in-draw" {
        orchard.only("close");
    }
    OK
}

unsafe extern "C" fn left(orchard: *const Orchard, page: *const c_char) -> u32 {
    let (orchard, [page]) = unsafe { (&*orchard, texts([page])) };
    orchard.needs_its_data();
    let status = orchard.only("back");
    note(format!("left {page}, and back answers {status}"));
    OK
}

/// Keys told as text and an output that takes no commands, as a console keeps them after a program that set them.
#[cfg(windows)]
fn take_more_than_is_given_back() {
    use windows_sys::Win32::System::Console::{
        ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_INPUT, GetStdHandle, STD_INPUT_HANDLE,
        STD_OUTPUT_HANDLE, SetConsoleMode,
    };
    // SAFETY: both take a handle of this process and a number.
    unsafe {
        SetConsoleMode(
            GetStdHandle(STD_INPUT_HANDLE),
            ENABLE_VIRTUAL_TERMINAL_INPUT,
        );
        SetConsoleMode(GetStdHandle(STD_OUTPUT_HANDLE), ENABLE_PROCESSED_OUTPUT);
    }
}

/// The foreground, as a program with jobs of its own takes it.
#[cfg(unix)]
fn take_more_than_is_given_back() {
    // SAFETY: they take numbers, and the signal is only ignored.
    unsafe {
        libc::signal(libc::SIGTTOU, libc::SIG_IGN);
        assert_eq!(libc::setpgid(0, 0), 0);
        assert_eq!(libc::tcsetpgrp(libc::STDIN_FILENO, libc::getpid()), 0);
    }
}

/// Some programs stop themselves alone when the user presses Ctrl+Z, some all that was started with them.
#[cfg(unix)]
fn stop_as_ctrl_z_does(stops: &str) {
    note("other stops");
    // SAFETY: 0 is the process's group, and the signal is one that stops.
    unsafe {
        let who = if stops == "itself" { libc::getpid() } else { 0 };
        assert_eq!(libc::kill(who, libc::SIGTSTP), 0);
    }
    std::thread::sleep(Duration::from_millis(300));
}

/// Twice stopped by Ctrl+Z, each time followed by a line it reads, which the system lets no program in the background do.
#[cfg(unix)]
fn stop_and_read_in_a_group_of_its_own() {
    // SAFETY: they take numbers alone.
    while unsafe { libc::tcgetpgrp(libc::STDIN_FILENO) != libc::getpgrp() } {
        std::thread::sleep(Duration::from_millis(10));
    }
    for round in 1..=2 {
        note(format!("other stops {round}"));
        // SAFETY: as above.
        assert_eq!(unsafe { libc::kill(libc::getpid(), libc::SIGTSTP) }, 0);
        std::thread::sleep(Duration::from_millis(100));
        note(format!("other goes on {round}"));
        read_a_line();
    }
}

#[cfg(unix)]
fn read_a_line() {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).expect("it is read");
    note(format!("other read {}", line.trim()));
}

/// What stands in the console's input without any help of the library.
#[cfg(windows)]
fn read_what_was_typed() {
    use ratatui::crossterm::event::{self, Event};
    ratatui::crossterm::terminal::enable_raw_mode().expect("it is raw");
    while event::poll(Duration::from_millis(500)).expect("it is looked at") {
        if let Event::Key(key) = event::read().expect("it is read")
            && key.is_press()
        {
            note(format!("other hears {:?} {:?}", key.code, key.modifiers));
        }
    }
    ratatui::crossterm::terminal::disable_raw_mode().expect("it is as it was");
}

/// Not a test of its own: a program that takes the terminal for itself and leaves it as no program should.
#[test]
fn another_program() {
    let Some(mode) = std::env::var(MODE).ok().and_then(|mode| {
        mode.strip_prefix("other-hands-over-to-one-that-")
            .map(str::to_owned)
    }) else {
        return;
    };
    println!("the other program");
    if mode.starts_with("says-why") {
        println!("could not sign in: no such door");
        if mode.contains("above-its-own-text") {
            (1..=14).for_each(|line| println!("step {line} of 14"));
            print!("\u{1b}[14A");
            std::io::Write::flush(&mut std::io::stdout()).unwrap();
        }
        std::process::exit(0);
    }
    if mode == "asks-the-terminal-and-reads-no-answer" {
        print!("{}", "\u{1b}[c".repeat(5));
        std::io::Write::flush(&mut std::io::stdout()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        std::process::exit(0);
    }
    #[cfg(windows)]
    if mode == "reads-what-was-typed" {
        read_what_was_typed();
        std::process::exit(0);
    }
    #[cfg(unix)]
    if mode == "stops-in-a-group-of-its-own" {
        stop_and_read_in_a_group_of_its_own();
        std::process::exit(0);
    }
    #[cfg(unix)]
    if mode == "is-in-a-group-of-its-own-behind" {
        note("other reads");
        read_a_line();
        std::process::exit(0);
    }
    #[cfg(unix)]
    if let Some(stops) = mode.strip_prefix("stops-") {
        stop_as_ctrl_z_does(stops);
        note("other goes on");
        std::process::exit(0);
    }
    if mode == "is-interrupted" || mode == "is-hung-up" {
        note("other waits");
        std::thread::sleep(Duration::from_secs(20));
        note("nobody interrupted it");
        return;
    }
    ratatui::crossterm::terminal::enable_raw_mode().expect("it is raw");
    print!(
        "\u{1b}[?1049h\u{1b}[?25l\u{1b}[?1000h\u{1b}[?1006h\u{1b}[5;10r\u{1b}[31mthe other program is drawn"
    );
    std::io::Write::flush(&mut std::io::stdout()).unwrap();
    take_more_than_is_given_back();
    note("other is raw");
    if mode == "is-killed" {
        std::thread::sleep(Duration::from_secs(20));
    }
    std::process::exit(0);
}

/// Not a test of its own: the program the tests below start in a pseudo terminal.
#[test]
fn the_program_in_the_terminal() {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    #[cfg(unix)]
    if mode == UNHEARD {
        // SAFETY: nothing listens to the signal yet.
        unsafe { libc::signal(libc::SIGHUP, libc::SIG_IGN) };
    }
    let orchard = Orchard {
        described: Described::load(),
        mode,
        terminal: Cell::new(0),
        told: Cell::new(0),
        data: Cell::new(Some("the orchard")),
        beehive: OnceCell::new(),
    };
    let mut program = orchard.described.new_struct("terminal_program");
    program.set("context", &raw const orchard as usize);
    orchard
        .described
        .set_function(&mut program, "tell", tell as *const _);
    orchard
        .described
        .set_function(&mut program, "chosen", chosen as *const _);
    orchard
        .described
        .set_function(&mut program, "filled", filled as *const _);
    orchard
        .described
        .set_function(&mut program, "left", left as *const _);
    orchard
        .described
        .set_function(&mut program, "draw", draw as *const _);
    #[cfg(windows)]
    {
        hear_control_c();
        note(format!("modes before {:?}", console_modes()));
    }
    let (status, detail) = orchard.open(&mut program);
    note(format!("open {status} {detail}"));
    if status == OK {
        walk_through(&orchard);
    }
    #[cfg(windows)]
    note(format!("modes after {:?}", console_modes()));
    drop(program);
    note(format!("never called {:?}", orchard.described.not_called()));
    orchard.described.unload();
    println!("the shell again");
    std::thread::sleep(Duration::from_millis(300));
}

/// A program started by one that ignores Ctrl+C ignores it too, as whoever runs the tests may do.
#[cfg(windows)]
fn hear_control_c() {
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
    // SAFETY: without a routine it only changes whether the key is heard.
    unsafe { SetConsoleCtrlHandler(None, 0) };
}

#[cfg(windows)]
fn console_modes() -> [u32; 2] {
    use windows_sys::Win32::System::Console::{
        GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE].map(|which| {
        let mut mode = 0;
        // SAFETY: the mode is written into the local.
        unsafe { GetConsoleMode(GetStdHandle(which), &raw mut mode) };
        mode
    })
}

/// Ctrl+Break, as the console tells every program in it.
#[cfg(windows)]
fn break_later() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(1));
        break_now();
    });
}

#[cfg(windows)]
fn break_now() {
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
    // SAFETY: it takes two numbers; 0 is every program of this console.
    unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0) };
}

#[cfg(unix)]
fn break_now() {
    // SAFETY: both numbers are the process's own and a signal's.
    unsafe { libc::kill(libc::getpid(), libc::SIGTERM) };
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
                described.call("changed", &[])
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
        "joins-pages" => {
            let beehive = Beehive::open(orchard.described.writer(), c"hive/");
            assert!(orchard.beehive.set(beehive).is_ok());
            note(format!("run {:?}", orchard.run()));
            orchard.beehive.get().unwrap().close();
        }
        "writes-after-close" => {
            orchard.only("close");
            note(format!("after the close {:?}", orchard.write_everything()));
            let described = &raw const orchard.described as usize;
            let other = std::thread::spawn(move || {
                let described = unsafe { &*(described as *const Described) };
                described.call("changed", &[])
            });
            note(format!("from another thread {}", other.join().unwrap()));
            return;
        }
        "hands-over-outside" => {
            note(format!("hand_over {}", orchard.only("hand_over")));
            note(format!("run {:?}", orchard.run()));
        }
        "leaves-twice" => {
            note(format!("run {:?}", orchard.run()));
            note(format!("run {:?}", orchard.run()));
        }
        _ => note(format!("run {:?}", orchard.run())),
    }
    if [
        "closes-inside",
        "closes-inside-and-is-signalled",
        "closes-in-draw",
        "frees-its-data",
    ]
    .contains(&orchard.mode.as_str())
        || orchard.mode.ends_with("and-closes")
    {
        return;
    }
    if orchard.mode.ends_with("hung-up") {
        std::thread::sleep(Duration::from_secs(1));
        note("ended its work");
        orchard.only("close");
        std::process::exit(0);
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

/// The program may have freed its pages by then.
fn assert_nothing_is_told_after_the_close(report: &[String]) {
    assert!(
        !report.iter().any(|line| line.starts_with("left")),
        "{report:?}"
    );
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
    pseudo.wait_for("it is watched");
    pseudo.press(&[DOWN, DOWN, "\r"]);
    pseudo.wait_for("Orchard / Trees");
    pseudo.wait_for("[ here ]");
    pseudo.wait_for("tree  state");
    pseudo.wait_for("\u{203a} Plum  sleeps");
    pseudo.wait_for("50%   half full");
    pseudo.wait_for("The ladder is on its way.");
    pseudo.wait_for("n new   tab all   / search   esc back");
    pseudo.press(&["\t", "n"]);
    pseudo.wait_for("Orchard / Trees / New");
    pseudo.press(&["g", "7", "\r"]);
    pseudo.wait_for("\u{203a} Plant it");
    pseudo.press(&["\r"]);
    pseudo.wait_for("\u{203a} Plum  sleeps");
    pseudo.press(&["\u{1b}"]);
    pseudo.wait_for("\u{203a} Trees");
    pseudo.press(&["s"]);
    pseudo.wait_for("\u{203a} Start");
    pseudo.press(&["\u{1b}"]);
    let (status, all) = pseudo.ended();
    let mut report = all.clone();
    report.retain(|line| !line.starts_with("modes") && !line.starts_with("never"));
    assert!(status.success(), "{status:?} {report:?}");
    assert_eq!(
        report,
        [
            "open 0 ".to_owned(),
            "chosen home trees enter".to_owned(),
            "chosen trees all tab".to_owned(),
            "chosen trees plum n".to_owned(),
            "filled form code g7".to_owned(),
            "chosen form plant enter".to_owned(),
            "left form, and back answers 3".to_owned(),
            "left trees, and back answers 3".to_owned(),
            "chosen home trees s".to_owned(),
            "answered 0".to_owned(),
            "left home, and back answers 3".to_owned(),
            format!("run {:?}", (OK, [ASKED, 7, 0], "")),
            "left home, and back answers 3".to_owned(),
            format!("run {:?}", (OK, [LEFT, 0, 0], "")),
            format!("text outside {REFUSED}"),
            "closed".to_owned(),
        ]
    );
    let not_called = "never called [\"area\", \"await_key\", \"changed\", \"hand_over\", \"put\"]";
    assert_eq!(line(&all, "never"), not_called);
    assert_put_back(&pseudo);
}

#[test]
fn the_terminal_is_handed_over_and_taken_back_however_the_other_program_ends() {
    for (ends, is_well) in [
        ("leaves-it-raw", true),
        ("is-killed", false),
        ("is-interrupted", false),
    ] {
        let mode = format!("hands-over-to-one-that-{ends}");
        let mut pseudo = Pseudo::start(PROGRAM, &mode, 80, &[]);
        pseudo.wait_for("Trees");
        #[cfg(unix)]
        let was_raw = pseudo.is_raw();
        pseudo.press(&["s"]);
        if ends == "is-interrupted" {
            pseudo.wait_for("the other program");
            pseudo.wait_until("other waits", |pseudo| {
                pseudo.report().iter().any(|line| line == "other waits")
            });
            #[cfg(unix)]
            assert!(
                was_raw && !pseudo.is_raw(),
                "the other program found it raw"
            );
            pseudo.press(&["\u{3}"]);
        }
        pseudo.wait_for("told 2 times");
        assert!(
            !pseudo.screen().contains("the other program"),
            "{}",
            pseudo.screen()
        );
        pseudo.press(&[DOWN, "\r"]);
        pseudo.wait_for("Orchard / Trees");
        pseudo.press(&["\u{1b}", "\u{1b}"]);
        let (status, report) = pseudo.ended();
        assert!(status.success(), "{ends}: {status:?} {report:?}");
        let ended = format!("the other ended well: {is_well}");
        assert!(report.contains(&ended), "{ends}: {report:?}");
        assert!(
            report.contains(&"answered 0".to_owned()),
            "{ends}: {report:?}"
        );
        assert_eq!(
            line(&report, "run"),
            format!("run {:?}", (OK, [LEFT, 0, 0], ""))
        );
        assert_put_back(&pseudo);
        assert_goes_on_below(&pseudo);
        #[cfg(unix)]
        assert!(!pseudo.is_raw(), "{ends}: the shell is left raw");
        #[cfg(windows)]
        assert_eq!(
            line(&report, "modes before"),
            line(&report, "modes after").replace("after", "before")
        );
    }
}

/// What another program said last stands until the user pressed a key, which is not for the page.
#[test]
fn the_last_words_of_the_other_program_stand_until_a_key_is_pressed() {
    let mode = "hands-over-to-one-that-says-why-and-waits";
    let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["s"]);
    pseudo.wait_for("Press a key");
    std::thread::sleep(Duration::from_millis(500));
    let screen = pseudo.screen();
    assert!(
        screen.contains("could not sign in: no such door"),
        "{screen}"
    );
    assert!(!screen.contains("Trees"), "{screen}");
    pseudo.press(&["x"]);
    pseudo.wait_for("told 2 times");
    assert!(!pseudo.screen().contains("no such door"));
    pseudo.press(&["\u{1b}"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    assert_eq!(line(&report, "await_key"), "await_key 0");
    assert!(
        !report
            .iter()
            .any(|line| line.starts_with("chosen") && line.ends_with(" x")),
        "{report:?}"
    );
    assert_eq!(
        line(&report, "run"),
        format!("run {:?}", (OK, [LEFT, 0, 0], ""))
    );
    assert!(
        !pseudo.screen().contains("Press a key"),
        "{}",
        pseudo.screen()
    );
    assert_put_back(&pseudo);
    assert_goes_on_below(&pseudo);
}

#[test]
#[cfg(unix)]
fn half_a_paste_does_not_outlast_the_terminal_changing_hands() {
    let mode = "hands-over-to-one-that-says-why-and-waits";
    let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&[&format!("s{}", HALF_TOLD[1])]);
    pseudo.wait_for("Press a key");
    std::thread::sleep(Duration::from_millis(500));
    pseudo.press(&[&format!("x{}", HALF_TOLD[1])]);
    pseudo.wait_for("told 2 times");
    pseudo.press(&["\u{1b}"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
}

#[test]
fn words_wider_than_the_window_are_taken_away_whole() {
    let mode = "hands-over-to-one-that-says-why-and-waits-with-many-words";
    let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["s"]);
    pseudo.wait_for("please");
    // What is typed while the words come is dropped with what was meant for the other program.
    std::thread::sleep(Duration::from_millis(500));
    pseudo.press(&["x"]);
    pseudo.wait_for("told 2 times");
    pseudo.press(&["\u{1b}"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    let screen = pseudo.screen();
    assert!(!screen.contains("Press a key"), "{screen}");
    assert!(screen.contains("no such door"), "{screen}");
    assert_goes_on_below(&pseudo);
}

#[test]
fn what_the_other_program_left_beneath_its_cursor_stays() {
    let mode = "hands-over-to-one-that-says-why-above-its-own-text-and-waits-with-many-words";
    let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["s"]);
    pseudo.wait_for("please");
    std::thread::sleep(Duration::from_millis(500));
    pseudo.press(&["x"]);
    pseudo.wait_for("told 2 times");
    pseudo.press(&["\u{1b}"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    let screen = pseudo.screen();
    assert!(screen.contains("step 14 of 14"), "{screen}");
    assert!(!screen.contains("Press a key"), "{screen}");
    assert!(!screen.contains("key to see"), "{screen}");
}

#[test]
fn no_key_is_waited_for_once_the_pages_end() {
    let mode = "hands-over-to-one-that-says-why-and-waits-and-leaves";
    let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["s"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    assert_eq!(
        line(&report, "run"),
        format!("run {:?}", (OK, [ASKED, 7, 0], ""))
    );
    assert_put_back(&pseudo);
}

#[test]
fn waiting_for_a_key_with_nothing_handed_over_is_refused() {
    let mode = "waits-with-nothing-handed-over";
    let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["s"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    assert_eq!(line(&report, "answered"), "answered 3");
    assert!(
        line(&report, "run (3").contains("no other program had the terminal"),
        "{report:?}"
    );
}

/// What the shell says next stands below what stood there before the pages.
fn assert_goes_on_below(pseudo: &Pseudo) {
    let screen = pseudo.screen();
    let place = |text: &str| {
        let mut lines = screen.lines();
        lines
            .position(|line| line.contains(text))
            .unwrap_or_else(|| {
                panic!("`{text}` stands there no more:\n{screen}");
            })
    };
    assert!(
        place("running 1 test") < place("the shell again"),
        "{screen}"
    );
}

#[test]
fn closing_after_a_hand_over_leaves_the_terminal_as_it_was() {
    let mode = "hands-over-to-one-that-leaves-it-raw-and-closes";
    let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["s"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    assert_eq!(
        line(&report, "run"),
        format!("run {:?}", (OK, [LEFT, 0, 0], ""))
    );
    assert_nothing_is_told_after_the_close(&report);
    assert_put_back(&pseudo);
    #[cfg(unix)]
    assert!(!pseudo.is_raw(), "the shell is left raw");
    #[cfg(windows)]
    assert_eq!(
        line(&report, "modes before"),
        line(&report, "modes after").replace("after", "before")
    );
}

#[test]
fn a_program_that_hands_over_at_the_wrong_time_is_told_by_run_too() {
    let mut pseudo = Pseudo::start(PROGRAM, "hands-over-at-the-wrong-time", 80, &[]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    assert_eq!(line(&report, "hand_over"), "hand_over 3");
    assert!(
        line(&report, "run (3").contains("not being told what was chosen"),
        "{report:?}"
    );
}

#[test]
fn closing_inside_draw_ends_every_call() {
    let mut pseudo = Pseudo::start(PROGRAM, "closes-in-draw", 80, &[]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    let draws = report
        .iter()
        .filter(|line| line.starts_with("draws"))
        .count();
    assert_eq!(draws, 1, "{report:?}");
    assert_nothing_is_told_after_the_close(&report);
    assert_put_back(&pseudo);
}

#[test]
fn a_signal_goes_before_a_refusal() {
    let mut pseudo = Pseudo::start(PROGRAM, "signalled-and-answers-7", 80, &[]);
    let (_, report) = pseudo.ended();
    assert!(
        line(&report, "run (").starts_with("run (0, [3, 0, "),
        "{report:?}"
    );
}

#[test]
#[cfg(unix)]
fn nothing_is_written_while_nothing_happens() {
    let pseudo = Pseudo::start(PROGRAM, "idle", 80, &[]);
    pseudo.wait_for("Trees");
    std::thread::sleep(Duration::from_millis(500));
    let written = pseudo.written();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(pseudo.written(), written);
}

#[test]
#[cfg(unix)]
fn a_window_of_another_size_is_drawn_once() {
    let pseudo = Pseudo::start(PROGRAM, "idle", 80, &[]);
    pseudo.wait_for("Trees");
    std::thread::sleep(Duration::from_millis(500));
    let before = pseudo.written();
    pseudo.resize(60);
    pseudo.wait_until("a new frame", |pseudo| pseudo.written() > before);
    std::thread::sleep(Duration::from_millis(500));
    let written = pseudo.written();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(pseudo.written(), written);
}

/// Not a test of its own: what reads a terminal where there may be none, or where the system refuses to wait.
#[test]
#[cfg(unix)]
fn the_reader_in_its_own_process() {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    // SAFETY: each changes this process alone, which ends with this test.
    unsafe {
        if mode == "without-a-terminal" {
            libc::setsid();
        } else {
            let none = libc::rlimit {
                rlim_cur: 1,
                rlim_max: 1,
            };
            terminal_pages::stage::next_event(Duration::ZERO).expect("it is looked at");
            assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &raw const none), 0);
        }
    }
    let error = terminal_pages::stage::next_event(Duration::from_secs(1)).unwrap_err();
    println!("read as {:?}", error.kind());
}

#[test]
#[cfg(unix)]
fn a_process_without_a_terminal_reads_one_that_is_gone() {
    let itself = std::env::current_exe().expect("the test's path");
    let read = std::process::Command::new(itself)
        .args(["the_reader_in_its_own_process", "--exact", "--nocapture"])
        .env(MODE, "without-a-terminal")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("it runs");
    let said = String::from_utf8_lossy(&read.stdout);
    assert!(said.contains("read as NotConnected"), "{said}");
}

/// Linux alone counts what is waited for against how many files a process may have open.
#[test]
#[cfg(target_os = "linux")]
fn a_wait_the_system_refuses_is_told() {
    let mut pseudo = Pseudo::start("the_reader_in_its_own_process", "refused", 80, &[]);
    pseudo.wait_for("read as InvalidInput");
    pseudo.ended();
}

#[test]
#[cfg(unix)]
fn a_window_closed_under_a_shell_ends_the_run_and_leaves_the_program_its_time() {
    for mode in ["hung-up", "hands-over-to-one-that-is-hung-up"] {
        let mut pseudo = Pseudo::start_in_a_shell(PROGRAM, mode, false);
        pseudo.wait_for("Trees");
        let is_noted =
            |pseudo: &Pseudo, what: &str| pseudo.report().iter().any(|line| line == what);
        if mode.starts_with("hands-over") {
            pseudo.press(&["s"]);
            pseudo.wait_until("other waits", |pseudo| is_noted(pseudo, "other waits"));
        }
        assert_the_run_ends_with_the_window(&mut pseudo);
    }
}

#[cfg(unix)]
fn assert_the_run_ends_with_the_window(pseudo: &mut Pseudo) {
    pseudo.close_the_window();
    wait_until_noted(pseudo, "ended its work");
    let report = pseudo.report();
    assert!(
        line(&report, "run (").starts_with("run (0, [3, 0, 1]"),
        "{report:?}"
    );
}

/// What a terminal sends of Alt+[, and of a key or a paste whose rest is still to come.
#[cfg(unix)]
const HALF_TOLD: [&str; 2] = ["\u{1b}[", "\u{1b}[200~half a paste"];

/// A program started by `nohup` ignores the signal of a closed window.
#[cfg(unix)]
const UNHEARD: &str = "unheard-and-hung-up";

#[test]
#[cfg(unix)]
fn a_window_closed_unheard_ends_the_run_all_the_same() {
    for typed in ["", HALF_TOLD[0], HALF_TOLD[1]] {
        let mut pseudo = Pseudo::start(PROGRAM, UNHEARD, 80, &[]);
        pseudo.wait_for("Trees");
        pseudo.press(&[typed]);
        pseudo.close_the_window();
        wait_until_noted(&pseudo, "ended its work");
        let report = pseudo.report();
        assert!(
            line(&report, "run (").starts_with(&format!("run ({REFUSED}, ")),
            "{report:?}"
        );
    }
}

#[test]
#[cfg(unix)]
fn a_window_closed_in_the_midst_of_a_key_or_a_paste_ends_the_run() {
    for half in HALF_TOLD {
        let mut pseudo = Pseudo::start_in_a_shell(PROGRAM, "hung-up", false);
        pseudo.wait_for("Trees");
        pseudo.press(&[half]);
        assert_the_run_ends_with_the_window(&mut pseudo);
    }
}

#[test]
#[cfg(unix)]
fn a_window_closed_in_the_midst_of_the_key_that_is_waited_for_ends_the_run() {
    let mode = "hands-over-to-one-that-says-why-and-waits-until-it-is-hung-up";
    let mut pseudo = Pseudo::start_in_a_shell(PROGRAM, mode, false);
    pseudo.wait_for("Trees");
    pseudo.press(&["s"]);
    pseudo.wait_for("Press a key");
    pseudo.press(&[HALF_TOLD[0]]);
    assert_the_run_ends_with_the_window(&mut pseudo);
}

#[test]
#[cfg(unix)]
fn a_signal_in_the_midst_of_a_key_ends_the_run() {
    let mut pseudo = Pseudo::start(PROGRAM, "idle", 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&[HALF_TOLD[0]]);
    let program = libc::pid_t::try_from(pseudo.process_id()).expect("a process's number");
    // SAFETY: it takes numbers alone, and the program was not waited for yet.
    assert_eq!(unsafe { libc::kill(program, libc::SIGTERM) }, 0);
    let (_, report) = pseudo.ended();
    assert!(
        line(&report, "run (").starts_with("run (0, [3, 0, 15]"),
        "{report:?}"
    );
}

#[cfg(unix)]
fn wait_until_noted(pseudo: &Pseudo, what: &str) {
    pseudo.wait_until(what, |pseudo| {
        pseudo.report().iter().any(|line| line.starts_with(what))
    });
}

/// The shell answers only when it has the keyboard.
#[cfg(unix)]
fn assert_the_shell_answers(pseudo: &Pseudo, name: &str) {
    pseudo.press(&[&format!("echo {name}-$((1+1))\r")]);
    pseudo.wait_for(&format!("{name}-2"));
}

#[cfg(unix)]
fn assert_ctrl_z_and_fg(pseudo: &Pseudo, is_sent_to_the_background: bool) {
    pseudo.wait_for("Trees");
    pseudo.press(&["s"]);
    wait_until_noted(pseudo, "other stops");
    assert_the_shell_answers(pseudo, "first");
    std::thread::sleep(Duration::from_millis(600));
    let report = pseudo.report();
    assert!(
        !report.iter().any(|line| line == "other goes on"),
        "nobody brought it back: {report:?}"
    );
    if is_sent_to_the_background {
        pseudo.press(&["bg\r"]);
        wait_until_noted(pseudo, "the other ended well: true");
        assert_the_shell_answers(pseudo, "second");
    }
    pseudo.press(&["fg\r"]);
    wait_until_noted(pseudo, "the other ended well: true");
    pseudo.wait_for("told 2 times");
    pseudo.press(&["\u{1b}"]);
    wait_until_noted(pseudo, "closed");
    assert_the_shell_answers(pseudo, "third");
}

#[test]
#[cfg(unix)]
fn ctrl_z_in_the_other_program_gives_the_user_the_shell_and_fg_brings_both_back() {
    for stops in ["itself", "its-group"] {
        for is_sent_to_the_background in [false, true] {
            let mode = format!("hands-over-to-one-that-stops-{stops}");
            let pseudo = Pseudo::start_in_a_shell(PROGRAM, &mode, false);
            assert_ctrl_z_and_fg(&pseudo, is_sent_to_the_background);
        }
    }
}

#[test]
#[cfg(unix)]
fn a_shell_inside_a_shell_keeps_the_keyboard_after_bg() {
    let mode = "hands-over-to-one-that-stops-itself";
    let pseudo = Pseudo::start_in_a_shell(PROGRAM, mode, true);
    assert_ctrl_z_and_fg(&pseudo, true);
}

#[test]
#[cfg(unix)]
fn a_program_in_a_group_of_its_own_gets_through_ctrl_z_bg_and_fg_in_every_order() {
    for ways in [[false, false], [false, true], [true, false], [true, true]] {
        let mode = "hands-over-to-one-that-stops-in-a-group-of-its-own";
        let pseudo = Pseudo::start_in_a_shell(PROGRAM, mode, false);
        pseudo.wait_for("Trees");
        pseudo.press(&["s"]);
        for (round, is_sent_to_the_background) in (1..).zip(ways) {
            wait_until_noted(&pseudo, &format!("other stops {round}"));
            assert_the_shell_answers(&pseudo, &format!("stopped{round}"));
            std::thread::sleep(Duration::from_millis(400));
            let goes_on = format!("other goes on {round}");
            let report = pseudo.report();
            assert!(
                !report.contains(&goes_on),
                "nobody brought it back: {report:?}"
            );
            if is_sent_to_the_background {
                pseudo.press(&["bg\r"]);
                wait_until_noted(&pseudo, &goes_on);
                assert_the_shell_answers(&pseudo, &format!("behind{round}"));
            }
            pseudo.press(&["fg\r"]);
            wait_until_noted(&pseudo, &goes_on);
            std::thread::sleep(Duration::from_millis(400));
            pseudo.press(&[&format!("line{round}\r")]);
            wait_until_noted(&pseudo, &format!("other read line{round}"));
        }
        pseudo.wait_for("told 2 times");
        pseudo.press(&["\u{1b}"]);
        wait_until_noted(&pseudo, "closed");
        assert_the_shell_answers(&pseudo, "last");
    }
}

#[test]
#[cfg(unix)]
fn a_program_started_behind_and_never_put_in_front_gets_the_keyboard_when_it_asks() {
    let mode = "hands-over-to-one-that-is-in-a-group-of-its-own-behind";
    let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["s"]);
    wait_until_noted(&pseudo, "other reads");
    std::thread::sleep(Duration::from_millis(400));
    pseudo.press(&["line\r"]);
    wait_until_noted(&pseudo, "other read line");
    pseudo.wait_for("told 2 times");
    pseudo.press(&["\u{1b}"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
}

#[test]
#[cfg(unix)]
fn a_signal_after_closing_inside_a_page_finds_the_terminal_put_back() {
    let mut pseudo = Pseudo::start(PROGRAM, "closes-inside-and-is-signalled", 80, &[]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    assert!(
        line(&report, "run (").starts_with("run (0, [3, 0, 15]"),
        "{report:?}"
    );
    assert_put_back(&pseudo);
    assert!(!pseudo.is_raw(), "the shell is left raw");
}

#[test]
fn a_hand_over_refused_outside_a_run_does_not_end_the_next_one() {
    let mut pseudo = Pseudo::start(PROGRAM, "hands-over-outside", 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["\u{1b}"]);
    let (_, report) = pseudo.ended();
    assert_eq!(line(&report, "hand_over"), "hand_over 3");
    assert_eq!(
        line(&report, "run"),
        format!("run {:?}", (OK, [LEFT, 0, 0], ""))
    );
}

#[test]
#[cfg(unix)]
fn ctrl_z_without_a_shell_to_go_to_changes_nothing() {
    let mut pseudo = Pseudo::start(PROGRAM, "hands-over-to-one-that-stops-itself", 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["s"]);
    pseudo.wait_for("told 2 times");
    pseudo.press(&["\u{1b}"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    assert_eq!(line(&report, "other goes on"), "other goes on");
}

#[test]
fn an_area_is_drawn_through_the_text() {
    let mut pseudo = Pseudo::start(PROGRAM, "first-map", 80, &[]);
    pseudo.wait_for("a tree");
    pseudo.press(&["\u{1b}"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    assert_eq!(line(&report, "draws"), "draws map map 74x3: 0");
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

/// What was chosen, in its order.
fn chosen_of(report: &[String]) -> Vec<&str> {
    let lines = report.iter().map(String::as_str);
    lines.filter(|line| line.starts_with("chosen")).collect()
}

#[test]
fn keys_typed_while_a_page_is_busy_stay_keys() {
    let mut pseudo = Pseudo::start(PROGRAM, "slow", 80, &[]);
    pseudo.wait_for("Orchard");
    pseudo.press(&["\rs"]);
    let (_, report) = pseudo.ended();
    assert_eq!(
        chosen_of(&report),
        ["chosen home start enter", "chosen home start s"]
    );
}

#[test]
fn a_paste_among_keys_typed_while_a_page_is_busy_chooses_nothing() {
    let mut pseudo = Pseudo::start(PROGRAM, "slow", 80, &[]);
    pseudo.wait_for("Orchard");
    pseudo.press(&["\r\u{1b}[200~\rs\r\nstart\r\u{1b}[201~\u{1b}"]);
    let (_, report) = pseudo.ended();
    assert_eq!(chosen_of(&report), ["chosen home start enter"]);
}

/// The console reads 4096 bytes at a time and spoils a mark that crosses that border.
#[cfg(windows)]
#[test]
fn a_paste_whose_end_the_console_spoiled_swallows_no_later_key() {
    for length in [4085, 4086, 4089] {
        let mut pseudo = Pseudo::start(PROGRAM, "home", 80, &[]);
        pseudo.wait_for("Trees");
        let text = "\rs".repeat(length / 2) + &"s".repeat(length % 2);
        pseudo.press(&[&format!("\u{1b}[200~{text}\u{1b}[201~")]);
        std::thread::sleep(Duration::from_secs(3));
        assert_eq!(chosen_of(&pseudo.report()), [""; 0], "{length}");
        pseudo.press(&["\r", "s"]);
        let (_, report) = pseudo.ended();
        assert_eq!(
            chosen_of(&report),
            ["chosen home start enter", "chosen home start s"],
            "{length}"
        );
    }
}

/// A page behind a paste whose end the console spoiled.
#[cfg(windows)]
fn behind_a_spoiled_end() -> Pseudo {
    let pseudo = Pseudo::start(PROGRAM, "home", 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&[&format!("\u{1b}[200~{}\u{1b}[201~", "a".repeat(4085))]);
    pseudo
}

#[cfg(windows)]
#[test]
fn the_rest_of_a_paste_that_paused_belongs_to_it_up_to_its_mark() {
    for rest in ["\r", "\rs\ref\r"] {
        let mut pseudo = Pseudo::start(PROGRAM, "home", 80, &[]);
        pseudo.wait_for("Trees");
        pseudo.press(&["\u{1b}[200~ab"]);
        std::thread::sleep(Duration::from_millis(2600));
        pseudo.press(&[&format!("{rest}\u{1b}[201~"), "\r", "s"]);
        let (_, report) = pseudo.ended();
        assert_eq!(
            chosen_of(&report),
            ["chosen home start enter", "chosen home start s"],
            "{rest:?}"
        );
    }
}

#[cfg(windows)]
#[test]
fn the_way_out_is_open_behind_a_paste_whose_end_was_spoiled() {
    let mut pseudo = behind_a_spoiled_end();
    let has_left = |pseudo: &Pseudo| pseudo.report().iter().any(|line| line.starts_with("run"));
    let pressed = (0..5).take_while(|_| {
        std::thread::sleep(Duration::from_millis(850));
        let is_open = !has_left(&pseudo);
        if is_open {
            pseudo.press(&["\u{1b}"]);
        }
        is_open
    });
    assert!(pressed.count() < 5, "{:?}", pseudo.report());
    let (_, report) = pseudo.ended();
    assert_eq!(chosen_of(&report), [""; 0]);
}

#[cfg(windows)]
#[test]
fn whoever_types_on_behind_a_spoiled_end_is_believed_again() {
    let mut pseudo = behind_a_spoiled_end();
    std::thread::sleep(Duration::from_millis(2500));
    for _ in 0..3 {
        pseudo.press(&["jk"]);
        std::thread::sleep(Duration::from_millis(2850));
    }
    pseudo.press(&["\rs"]);
    let (_, report) = pseudo.ended();
    assert_eq!(
        chosen_of(&report),
        ["chosen home start enter", "chosen home start s"]
    );
}

#[test]
fn a_paste_stays_one_after_a_program_that_left_answers_of_the_terminal_unread() {
    let mode = "hands-over-to-one-that-asks-the-terminal-and-reads-no-answer";
    let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["s"]);
    pseudo.wait_for("told 2 times");
    std::thread::sleep(Duration::from_millis(300));
    pseudo.press(&["\u{1b}[200~s\u{1b}[201~", "\u{1b}"]);
    let (_, report) = pseudo.ended();
    assert_eq!(chosen_of(&report), ["chosen home start s"]);
}

#[cfg(windows)]
#[test]
fn keys_typed_ahead_are_for_the_program_the_terminal_is_handed_to_and_a_paste_is_not() {
    let mode = "hands-over-to-one-that-reads-what-was-typed";
    let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["sx\u{1f600}\u{1b}[B\u{1b}[200~quit\r\u{1b}[201~Y\r"]);
    pseudo.wait_for("told 2 times");
    pseudo.press(&["\u{1b}"]);
    let (_, report) = pseudo.ended();
    let heard = report
        .iter()
        .filter_map(|line| line.strip_prefix("other hears "));
    let expected = [
        "Char('x') KeyModifiers(0x0)",
        "Char('\u{1f600}') KeyModifiers(0x0)",
        "Down KeyModifiers(0x0)",
        "Char('Y') KeyModifiers(SHIFT)",
        "Enter KeyModifiers(0x0)",
    ];
    assert_eq!(heard.collect::<Vec<_>>(), expected);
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
fn a_panic_in_what_only_some_pages_use_ends_the_same_way() {
    let of_trees = [
        "heading", "column", "bar", "tab", "search", "stand", "status",
    ];
    let on_first = of_trees.map(|operation| (operation, "first-trees", &[][..]));
    let others = [
        ("field", "first-form", &[][..]),
        ("back", "first-form", &["\r", "\r"][..]),
        ("go", "first-home", &[DOWN, "\r"][..]),
        ("area", "first-map", &[][..]),
        ("put", "first-map", &[][..]),
    ];
    for (operation, mode, keys) in on_first.into_iter().chain(others) {
        let mut pseudo = Pseudo::start(PROGRAM, mode, 80, &[("TERMINAL_PAGES_FAULT", operation)]);
        if !keys.is_empty() {
            pseudo.wait_for("\u{203a}");
            pseudo.press(keys);
        }
        let (status, report) = pseudo.ended();
        assert!(status.success(), "{operation}: {status:?} {report:?}");
        let run = line(&report, "run (3, [0, 0, 0]");
        assert!(
            run.contains(&format!("a fault forced in {operation}")),
            "{run}"
        );
        assert!(
            !report.iter().any(|line| line.starts_with("left")),
            "{report:?}"
        );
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
    assert_eq!(line(&report, "answered"), "answered 3");
    assert!(line(&report, "run").contains("a fault forced in leave"));
    assert!(!report.iter().any(|line| line.starts_with("left")));
    assert_put_back(&pseudo);
}

const TABS_HAVE_THE_KEY: &str = "has tabs and goes through them with the Tab key";

#[test]
fn a_page_that_says_something_wrong_ends_the_walk_with_why() {
    for (mode, why) in [
        ("wrong-row", "the role 99 is none a text is drawn in"),
        ("answers-7", "the program answered 7 to `tell`"),
        ("a-shown-secret", "a secret was handed in to be shown"),
        ("fields-and-tabs", "the Tab key is for both"),
        (
            "too-many-cells",
            "the row has 1 cells and the columns room for 0",
        ),
        ("id-of-other-bytes", "is no UTF-8"),
        (
            "keys-on-a-row-without-an-id",
            "a row without an id has keys",
        ),
        ("a-key-twice-on-a-row", "the key d is named twice"),
        ("a-row-takes-the-key-of-the-search", "is searched with /"),
        ("a-searched-row-takes-that-key", "is searched with /"),
        (
            "a-row-takes-the-way-out",
            "a row takes esc, the way out of the page",
        ),
        ("a-page-takes-the-key-for-all-keys", "? shows all keys"),
        ("a-row-takes-the-key-for-all-keys", "? shows all keys"),
        ("a-row-takes-the-key-of-the-tabs", TABS_HAVE_THE_KEY),
        ("a-row-beside-tabs-takes-that-key", TABS_HAVE_THE_KEY),
        ("a-page-takes-the-key-of-the-tabs", TABS_HAVE_THE_KEY),
        ("a-page-with-tabs-takes-that-key", TABS_HAVE_THE_KEY),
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
    assert_nothing_is_told_after_the_close(&report);
    assert!(status.success(), "{status:?} {report:?}");
    assert_eq!(
        line(&report, "run (0"),
        format!("run {:?}", (OK, [LEFT, 0, 0], ""))
    );
    assert_eq!(
        line(&report, "a change"),
        format!("a change after it {REFUSED}")
    );
}

#[test]
fn a_program_that_freed_its_data_after_closing_is_not_called_again() {
    let mut pseudo = Pseudo::start(PROGRAM, "frees-its-data", 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["\u{1b}[B", "\r"]);
    pseudo.wait_for("Pear");
    pseudo.press(&["\r"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    assert_nothing_is_told_after_the_close(&report);
    assert_put_back(&pseudo);
}

#[test]
fn a_page_of_another_library_is_made_with_the_writer_alone() {
    let mut pseudo = Pseudo::start(PROGRAM, "joins-pages", 80, &[]);
    pseudo.wait_for("Trees");
    pseudo.press(&["\r"]);
    pseudo.wait_for("Orchard / Hives");
    pseudo.wait_for("The hives were told 1 times.");
    pseudo.press(&["r"]);
    pseudo.wait_for("The hives were told 2 times.");
    pseudo.wait_for("f feed them");
    pseudo.press(&["f"]);
    pseudo.wait_for("north was fed.");
    pseudo.press(&["\r"]);
    pseudo.wait_for("Orchard / Hives / North");
    pseudo.wait_for("The bees are asleep.");
    pseudo.press(&["\u{1b}"]);
    pseudo.wait_for("North hive");
    pseudo.press(&["\u{1b}"]);
    pseudo.wait_for("Trees");
    pseudo.press(&["\u{1b}"]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    assert_eq!(
        line(&report, "run"),
        format!("run {:?}", (OK, [LEFT, 0, 0], ""))
    );
    assert_put_back(&pseudo);
}

#[test]
fn a_writer_is_refused_once_its_terminal_was_closed() {
    let mut pseudo = Pseudo::start(PROGRAM, "writes-after-close", 80, &[]);
    let (status, report) = pseudo.ended();
    assert!(status.success(), "{status:?} {report:?}");
    let every_one = vec![REFUSED; 26];
    assert_eq!(
        line(&report, "after the close"),
        format!("after the close {every_one:?}")
    );
    assert_eq!(
        line(&report, "from another thread"),
        format!("from another thread {REFUSED}")
    );
    let not_called = "never called [\"leave\", \"run\"]";
    assert_eq!(line(&report, "never"), not_called);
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
    assert!(
        line(&report, "left").starts_with("left home"),
        "a page is told"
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
    assert!(
        line(&report, "left").starts_with("left home"),
        "a page is told"
    );
    assert!(!pseudo.is_drawn_on(), "the terminal was not put back");
}
