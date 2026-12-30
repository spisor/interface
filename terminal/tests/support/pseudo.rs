//! A pseudo terminal in which this very test binary runs again as a program with pages of its own.

use std::io::{Read, Write};
use std::num::NonZero;
#[cfg(unix)]
use std::os::fd::BorrowedFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, ExitStatus, MasterPty, PtySize, native_pty_system};

use super::described::{LIBRARY, built_library};

pub const MODE: &str = "TERMINAL_PAGES_TEST_MODE";
pub const REPORT: &str = "TERMINAL_PAGES_TEST_REPORT";
const PROGRAM: &str = "<program>";
/// How this test binary runs one of its tests as a program.
const ARGUMENTS: [&str; 4] = [PROGRAM, "--exact", "--nocapture", "--test-threads=1"];
const PATIENCE: Duration = Duration::from_secs(30);
/// What a console asks before it starts anything, where the cursor is, and the answer.
const WHERE_IS_THE_CURSOR: &str = "\u{1b}[6n";
const AT_THE_TOP: &[u8] = b"\x1b[1;1R";

struct Seen {
    screen: vt100::Parser,
    raw: String,
}

pub struct Pseudo {
    seen: Arc<Mutex<Seen>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Box<dyn Child + Send + Sync>,
    report: PathBuf,
    is_closing: Arc<AtomicBool>,
    /// None once the window was closed.
    master: Option<Box<dyn MasterPty + Send>>,
}

impl Pseudo {
    /// Starts the test `program` of this binary as the program in the terminal, in `mode`.
    pub fn start(program: &str, mode: &str, columns: u16, variables: &[(&str, &str)]) -> Pseudo {
        Pseudo::start_as(program, mode, columns, variables, false)
    }

    /// Starts it as a user does, typed into a shell with jobs, which another one may have started.
    #[cfg(unix)]
    pub fn start_in_a_shell(program: &str, mode: &str, is_inside_another: bool) -> Pseudo {
        let pseudo = Pseudo::start_as(program, mode, 80, &[], true);
        std::thread::sleep(Duration::from_millis(500));
        if is_inside_another {
            pseudo.press(&["bash --norc --noprofile -i\r"]);
            std::thread::sleep(Duration::from_millis(500));
        }
        let itself = std::env::current_exe().expect("the test's path");
        let words = ARGUMENTS.map(|word| if word == PROGRAM { program } else { word });
        pseudo.press(&[&format!("'{}' {}\r", itself.display(), words.join(" "))]);
        pseudo
    }

    fn start_as(
        program: &str,
        mode: &str,
        columns: u16,
        variables: &[(&str, &str)],
        is_in_a_shell: bool,
    ) -> Pseudo {
        let size = PtySize {
            rows: 24,
            cols: columns,
            pixel_width: 0,
            pixel_height: 0,
        };
        let pair = native_pty_system()
            .openpty(size)
            .expect("a pseudo terminal");
        static STARTED: AtomicUsize = AtomicUsize::new(0);
        let report = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "report-{}-{}",
            std::process::id(),
            STARTED.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_file(&report);
        let itself = std::env::current_exe().expect("the test's path");
        let mut command = if is_in_a_shell {
            let mut shell = CommandBuilder::new("bash");
            shell.args(["--norc", "--noprofile", "-i"]);
            shell
        } else {
            let mut itself = CommandBuilder::new(&itself);
            itself.args(ARGUMENTS.map(|word| if word == PROGRAM { program } else { word }));
            itself
        };
        command.env(MODE, mode);
        command.env(REPORT, &report);
        command.env(LIBRARY, built_library());
        command.env("TERM", "xterm-256color");
        command.env_remove("NO_COLOR");
        for (name, value) in variables {
            command.env(name, value);
        }
        let child = pair
            .slave
            .spawn_command(command)
            .expect("the program starts");
        drop(pair.slave);
        let writer = Arc::new(Mutex::new(typing_side(pair.master.as_ref())));
        let seen = Arc::new(Mutex::new(Seen {
            screen: vt100::Parser::new(
                NonZero::new(24).unwrap(),
                NonZero::new(columns).unwrap(),
                0,
            ),
            raw: String::new(),
        }));
        let mut reader = pair.master.try_clone_reader().expect("a reader");
        let (into, answers) = (Arc::clone(&seen), Arc::clone(&writer));
        let is_closing = Arc::new(AtomicBool::new(false));
        let closes = Arc::clone(&is_closing);
        #[cfg(unix)]
        let terminal = pair.master.as_raw_fd().expect("the terminal's own side");
        std::thread::spawn(move || {
            let mut bytes = [0; 4096];
            loop {
                #[cfg(unix)]
                while !has_something(terminal) {
                    if closes.load(Ordering::Acquire) {
                        return;
                    }
                }
                #[cfg(windows)]
                let _ = &closes;
                let Ok(count @ 1..) = reader.read(&mut bytes) else {
                    return;
                };
                let part = String::from_utf8_lossy(&bytes[..count]).into_owned();
                if part.contains(WHERE_IS_THE_CURSOR) {
                    let _ = answers.lock().unwrap().write_all(AT_THE_TOP);
                }
                let mut seen = into.lock().unwrap();
                seen.screen.process(&bytes[..count]);
                seen.raw.push_str(&part);
            }
        });
        Pseudo {
            seen,
            writer,
            child,
            report,
            is_closing,
            master: Some(pair.master),
        }
    }

    pub fn screen(&self) -> String {
        self.seen.lock().unwrap().screen.screen().contents()
    }

    pub fn is_drawn_on(&self) -> bool {
        let seen = self.seen.lock().unwrap();
        let screen = seen.screen.screen();
        let hears_the_mouse = screen.mouse_protocol_mode() != vt100::MouseProtocolMode::None;
        screen.alternate_screen()
            || screen.hide_cursor()
            || screen.bracketed_paste()
            || hears_the_mouse
    }

    #[cfg(unix)]
    pub fn is_raw(&self) -> bool {
        let master = self.master.as_ref().expect("the window is open");
        let terminal = master.as_raw_fd().expect("the terminal's own side");
        let mut modes = std::mem::MaybeUninit::<libc::termios>::zeroed();
        // SAFETY: the terminal is open, and its modes are written into the local.
        let modes = unsafe {
            assert_eq!(libc::tcgetattr(terminal, modes.as_mut_ptr()), 0);
            modes.assume_init()
        };
        modes.c_lflag & (libc::ICANON | libc::ECHO) == 0
    }

    pub fn wait_for(&self, text: &str) {
        self.wait_until(text, |pseudo| pseudo.screen().contains(text));
    }

    pub fn wait_until(&self, what: &str, is_so: impl Fn(&Pseudo) -> bool) {
        let began = Instant::now();
        while !is_so(self) {
            assert!(
                began.elapsed() < PATIENCE,
                "`{what}` never came; the terminal shows:\n{}\nreport: {:?}",
                self.screen(),
                std::fs::read_to_string(&self.report)
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Types `keys`, each by itself so that they are no paste.
    pub fn press(&self, keys: &[&str]) {
        for key in keys {
            let mut writer = self.writer.lock().unwrap();
            writer.write_all(key.as_bytes()).expect("the key is typed");
            writer.flush().expect("the key is handed over");
            drop(writer);
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    pub fn process_id(&self) -> u32 {
        self.child.process_id().expect("a program that runs")
    }

    /// Closes the window, as a user does with everything in it still running.
    #[cfg(unix)]
    pub fn close_the_window(&mut self) {
        self.is_closing.store(true, Ordering::Release);
        std::thread::sleep(Duration::from_millis(300));
        self.master = None;
        *self.writer.lock().unwrap() = Box::new(std::io::sink());
    }

    #[cfg(unix)]
    pub fn resize(&self, columns: u16) {
        let size = PtySize {
            rows: 24,
            cols: columns,
            pixel_width: 0,
            pixel_height: 0,
        };
        let master = self.master.as_ref().expect("the window is open");
        master.resize(size).expect("the window has another size");
    }

    /// How much was written to the terminal so far.
    pub fn written(&self) -> usize {
        self.seen.lock().unwrap().raw.len()
    }

    /// What the program wrote down so far.
    pub fn report(&self) -> Vec<String> {
        let report = std::fs::read_to_string(&self.report).unwrap_or_default();
        report.lines().map(str::to_owned).collect()
    }

    /// Waits for the program's end and answers how it ended and what it wrote down.
    pub fn ended(&mut self) -> (ExitStatus, Vec<String>) {
        let began = Instant::now();
        let status = loop {
            if let Some(status) = self.child.try_wait().expect("the program is waited for") {
                break status;
            }
            assert!(
                began.elapsed() < PATIENCE,
                "the program never ended; the terminal shows:\n{}",
                self.screen()
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        std::thread::sleep(Duration::from_millis(200));
        let report = std::fs::read_to_string(&self.report).unwrap_or_default();
        let _ = std::fs::remove_file(&self.report);
        (status, report.lines().map(str::to_owned).collect())
    }
}

impl Drop for Pseudo {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What is typed goes in here. The writer portable-pty hands out types a line and Ctrl+D when it goes, which no window does
/// that is closed.
#[cfg(unix)]
fn typing_side(master: &dyn MasterPty) -> Box<dyn Write + Send> {
    let terminal = master.as_raw_fd().expect("the terminal's own side");
    // SAFETY: the terminal is open as long as it is borrowed.
    let terminal = unsafe { BorrowedFd::borrow_raw(terminal) };
    let typing = terminal.try_clone_to_owned().expect("a writer");
    Box::new(std::fs::File::from(typing))
}

#[cfg(windows)]
fn typing_side(master: &dyn MasterPty) -> Box<dyn Write + Send> {
    master.take_writer().expect("a writer")
}

/// Writes a line down for the test that started this program.
pub fn note(line: impl AsRef<str>) {
    let report = std::env::var_os(REPORT).expect("the report's path");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(report)
        .expect("the report opens");
    writeln!(file, "{}", line.as_ref()).expect("the report is written");
}

/// Whether something is to be read, looked for a moment.
#[cfg(unix)]
fn has_something(terminal: i32) -> bool {
    let mut asked = libc::pollfd {
        fd: terminal,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one descriptor is asked about, which stays open until the reader has ended.
    unsafe { libc::poll(&raw mut asked, 1, 50) > 0 }
}

/// What was written down so far, for a program that waits for another.
pub fn noted() -> String {
    let report = std::env::var_os(REPORT).expect("the report's path");
    std::fs::read_to_string(report).unwrap_or_default()
}
