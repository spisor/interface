//! The contract bound as a program in any language binds it: every operation, parameter and member found by name, its
//! place computed by weivel's own tool from the text the library carries. Nothing here knows the library's Rust types.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::env::consts::{DLL_PREFIX, DLL_SUFFIX, EXE_SUFFIX};
use std::ffi::{CStr, CString, OsStr, c_char, c_void};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use libloading::Library;

pub const OK: u32 = 0;
pub const MALFORMED: u32 = 2;
pub const REFUSED: u32 = 3;

pub fn crate_folder() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// Names the library for a program the test starts, so that it builds none itself.
pub const LIBRARY: &str = "TERMINAL_PAGES_TEST_LIBRARY";

/// The shared library as it stands in the source now, built with the faults a test forces. Cargo tells a test nothing of
/// where a shared library lies, so it is built into a folder of its own.
pub fn built_library() -> PathBuf {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT
        .get_or_init(|| std::env::var_os(LIBRARY).map_or_else(build_the_library, PathBuf::from))
        .clone()
}

fn build_the_library() -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("library");
    let built = Command::new(env!("CARGO"))
        .args(["build", "--locked", "--features", "faults", "--target-dir"])
        .arg(&folder)
        .current_dir(crate_folder())
        .output()
        .expect("cargo starts");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    folder
        .join("debug")
        .join(format!("{DLL_PREFIX}terminal_pages{DLL_SUFFIX}"))
}

/// Where `cargo run -p native` gathers what is built from C.
pub fn native_folder() -> PathBuf {
    crate_folder().join("..").join("build").join("native")
}

pub fn weivel_library(arguments: &[&Path]) -> (bool, String) {
    weivel_tool("weivel-library", arguments)
}

/// A tool of weivel's, run to its end, with what it printed.
pub fn weivel_tool(name: &str, arguments: &[impl AsRef<OsStr>]) -> (bool, String) {
    let program = native_folder().join(format!("{name}{EXE_SUFFIX}"));
    let answered = Command::new(&program)
        .args(arguments)
        .output()
        .unwrap_or_else(|error| {
            panic!(
                "{} could not be started ({error}): run `cargo run -p native` first",
                program.display()
            )
        });
    let printed = [answered.stdout, answered.stderr].concat();
    let printed = String::from_utf8(printed).expect("the tool prints UTF-8");
    (answered.status.success(), printed.replace('\r', ""))
}

/// The contract, which the library that offers it keeps.
pub fn contract() -> PathBuf {
    crate_folder().join("../siblings/library/include/terminal/pages.contracts")
}

pub fn layout() -> String {
    let (is_done, printed) = weivel_library(&[Path::new("layout"), &contract()]);
    assert!(is_done, "{printed}");
    printed
}

/// The text the library carries, as whoever loads it reads it.
pub fn carried_contract() -> String {
    // SAFETY: the library is the one just built, and the function has the type the contract's form gives it.
    unsafe {
        let library = Library::new(built_library()).expect("the library loads");
        text_of(&library)
    }
}

/// # Safety
/// `library` is a build of the terminal library.
unsafe fn text_of(library: &Library) -> String {
    // SAFETY: as the caller says; the text lives as long as the library, and is copied.
    unsafe {
        let contracts = *library
            .get::<unsafe extern "C" fn() -> *const c_char>(b"terminal_pages_contracts\0")
            .expect("the text is exported");
        CStr::from_ptr(contracts())
            .to_str()
            .expect("UTF-8")
            .to_owned()
    }
}

pub struct Described {
    library: Library,
    table: *const u8,
    /// The table `open` answered for one terminal, zero before.
    writer: Cell<usize>,
    /// Each operation's place in its table and the names of its parameters after the context.
    operations: HashMap<(String, String), (usize, Vec<String>)>,
    members: HashMap<(String, String), (usize, String)>,
    sizes: HashMap<String, usize>,
    called: RefCell<BTreeSet<String>>,
}

/// A struct of the contract in memory, laid out by its description alone, with guard bytes behind it.
pub struct Struct<'a> {
    described: &'a Described,
    name: &'static str,
    bytes: Vec<u64>,
    texts: Vec<CString>,
}

const GUARD: u8 = 0xa5;
const GUARDED: usize = 64;

impl Described {
    pub fn load() -> Described {
        // SAFETY: the library is the one just built, and its functions have the types the contract's form gives them.
        unsafe {
            let library = Library::new(built_library()).expect("the library loads");
            let text = text_of(&library);
            let answered_by = text
                .lines()
                .find_map(|line| line.trim().strip_prefix("answered-by "))
                .expect("the text names the function");
            let table = *library
                .get::<unsafe extern "C" fn() -> *const u8>(answered_by.as_bytes())
                .expect("the table's function is exported");
            let table = table();
            let mut described = Described {
                library,
                table,
                writer: Cell::new(0),
                operations: HashMap::new(),
                members: HashMap::new(),
                sizes: HashMap::new(),
                called: RefCell::default(),
            };
            described.read(&text);
            described
        }
    }

    fn read(&mut self, text: &str) {
        let mut parameters: HashMap<(String, String), Vec<String>> = HashMap::new();
        let mut operation = None;
        for line in text.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["operation", definition, name, ..] => {
                    let key = ((*definition).to_owned(), (*name).to_owned());
                    parameters.insert(key.clone(), Vec::new());
                    operation = Some(key);
                }
                ["parameter", name, kind, ..] if *kind != "context" => parameters
                    .get_mut(
                        operation
                            .as_ref()
                            .expect("a parameter stands below an operation"),
                    )
                    .expect("its operation was read")
                    .push((*name).to_owned()),
                _ => {}
            }
        }
        for line in layout().lines() {
            match line.split_whitespace().collect::<Vec<_>>().as_slice() {
                ["struct", name, size, _] => {
                    self.sizes
                        .insert((*name).to_owned(), size.parse().expect("a size"));
                }
                ["member", owner, name, kind, offset, _] => {
                    let place = (offset.parse().expect("an offset"), (*kind).to_owned());
                    self.members
                        .insert(((*owner).to_owned(), (*name).to_owned()), place);
                }
                ["operation", definition, name, offset] => {
                    let key = ((*definition).to_owned(), (*name).to_owned());
                    let names = parameters.remove(&key).expect("the text has the operation");
                    self.operations
                        .insert(key, (offset.parse().expect("an offset"), names));
                }
                _ => {}
            }
        }
    }

    /// The operations of the text that were not called so far.
    pub fn not_called(&self) -> Vec<String> {
        let called = self.called.borrow();
        let mut names: Vec<String> = self
            .operations
            .keys()
            .filter(|(definition, name)| definition != "terminal_program" && !called.contains(name))
            .map(|(_, name)| name.clone())
            .collect();
        names.sort_unstable();
        names
    }

    /// The parameters of an operation of the library's own table, none for one of the writer's.
    pub fn parameters(&self, operation: &str) -> Option<&[String]> {
        let key = ("terminal_pages".to_owned(), operation.to_owned());
        self.operations.get(&key).map(|(_, names)| names.as_slice())
    }

    /// Lets `call` find the operations of the writer `open` answered.
    pub fn take_the_writer(&self, writer: usize) {
        self.writer.set(writer);
    }

    pub fn writer(&self) -> usize {
        self.writer.get()
    }

    /// The table that has the operation, its place in there, and its parameters.
    fn found(&self, operation: &str) -> (*const u8, usize, &[String]) {
        let place = |definition: &str| {
            let key = (definition.to_owned(), operation.to_owned());
            self.operations.get(&key)
        };
        if let Some((offset, names)) = place("terminal_pages") {
            return (self.table, *offset, names);
        }
        let (offset, names) = place("terminal_writer").expect("one of the two has it");
        assert_ne!(self.writer.get(), 0, "{operation} is called before `open`");
        (self.writer.get() as *const u8, *offset, names)
    }

    /// Calls an operation with its arguments by name, handed over in the order the text gives them.
    pub fn call(&self, operation: &str, arguments: &[(&str, usize)]) -> u32 {
        let (table, offset, names) = self.found(operation);
        self.called.borrow_mut().insert(operation.to_owned());
        assert_eq!(names.len(), arguments.len(), "arguments of {operation}");
        let given: Vec<usize> = names
            .iter()
            .map(|name| {
                arguments
                    .iter()
                    .find(|(known, _)| known == name)
                    .unwrap_or_else(|| panic!("{operation} takes `{name}`"))
                    .1
            })
            .collect();
        // SAFETY: the offset is the function's, and whole registers carry every kind the contract uses.
        unsafe {
            let function = table.add(offset).cast::<*const c_void>().read();
            let context = table.add(8).cast::<usize>().read();
            macro_rules! called {
                ($($at:literal)*) => {
                    std::mem::transmute::<*const c_void, unsafe extern "C" fn(usize $(, called!(@ $at))*) -> u32>(
                        function,
                    )(context $(, given[$at])*)
                };
                (@ $at:literal) => { usize };
            }
            match given.len() {
                0 => called!(),
                1 => called!(0),
                2 => called!(0 1),
                3 => called!(0 1 2),
                4 => called!(0 1 2 3),
                5 => called!(0 1 2 3 4),
                count => panic!("{operation} takes {count} arguments"),
            }
        }
    }

    pub fn new_struct(&self, name: &'static str) -> Struct<'_> {
        let size = self.sizes[name];
        self.struct_of(name, size)
    }

    /// The struct as a caller has it for whom it is `size` bytes long.
    pub fn struct_of(&self, name: &'static str, size: usize) -> Struct<'_> {
        let mut made = Struct {
            described: self,
            name,
            bytes: vec![0; (size + GUARDED).div_ceil(8)],
            texts: Vec::new(),
        };
        made.as_bytes_mut()[size..].fill(GUARD);
        if self
            .members
            .contains_key(&(name.to_owned(), "size".to_owned()))
        {
            made.set("size", size);
        }
        made
    }

    /// Where the struct ended when it was first published, which `last` is the last member of.
    pub fn first_shape(&self, name: &str, last: &str) -> usize {
        let (offset, kind) = &self.members[&(name.to_owned(), last.to_owned())];
        offset + if kind == "u32" { 4 } else { 8 }
    }

    /// Writes a function into a table the test makes.
    pub fn set_function(&self, made: &mut Struct, operation: &str, function: *const c_void) {
        let (offset, _) = self.operations[&(made.name.to_owned(), operation.to_owned())];
        made.as_bytes_mut()[offset..offset + 8].copy_from_slice(&(function as usize).to_ne_bytes());
    }

    /// Lets the library go as a host does that is done with it.
    pub fn unload(self) {
        self.library.close().expect("the library is let go");
    }
}

impl Struct<'_> {
    fn as_bytes_mut(&mut self) -> &mut [u8] {
        let length = self.bytes.len() * 8;
        // SAFETY: the same memory, as bytes.
        unsafe { std::slice::from_raw_parts_mut(self.bytes.as_mut_ptr().cast(), length) }
    }

    fn as_bytes(&self) -> &[u8] {
        // SAFETY: as above.
        unsafe { std::slice::from_raw_parts(self.bytes.as_ptr().cast(), self.bytes.len() * 8) }
    }

    fn place(&self, member: &str) -> (usize, usize) {
        let (offset, kind) = &self.described.members[&(self.name.to_owned(), member.to_owned())];
        (*offset, if kind == "u32" { 4 } else { 8 })
    }

    pub fn set(&mut self, member: &str, value: usize) {
        let (offset, width) = self.place(member);
        self.as_bytes_mut()[offset..offset + width].copy_from_slice(&value.to_ne_bytes()[..width]);
    }

    pub fn set_text(&mut self, member: &str, text: &str) {
        let text = CString::new(text).expect("a text without a NUL");
        self.set(member, text.as_ptr() as usize);
        self.texts.push(text);
    }

    pub fn get(&self, member: &str) -> usize {
        let (offset, width) = self.place(member);
        let mut value = [0; 8];
        value[..width].copy_from_slice(&self.as_bytes()[offset..offset + width]);
        usize::from_ne_bytes(value)
    }

    pub fn text(&self, member: &str) -> String {
        let text = self.get(member) as *const c_char;
        assert!(!text.is_null(), "{member} is NULL");
        // SAFETY: a text the library answered and nobody released yet.
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    }

    pub fn address(&mut self) -> usize {
        self.bytes.as_mut_ptr() as usize
    }

    /// The bytes behind the first `size`, which are the caller's own.
    pub fn is_untouched_behind(&self, size: usize) -> bool {
        self.as_bytes()[size..].iter().all(|byte| *byte == GUARD)
    }
}
