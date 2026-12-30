//! The structs of the contract, laid out as `terminal/pages.contracts` of the pinned library says.

use std::ffi::{c_char, c_void};

pub type Status = u32;

/// A walk a program opened, seen from outside as an address.
pub type Opened = c_void;

#[repr(C)]
pub struct Options {
    pub size: u32,
    pub name: *const c_char,
    pub page: *const c_char,
    pub scheme: u32,
    pub colours: *const Colour,
    pub colour_count: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Colour {
    pub role: u32,
    pub scheme: u32,
    pub colour: u32,
    pub sixteen: u32,
}

#[repr(C)]
pub struct Refusal {
    pub size: u32,
    pub detail: *const c_char,
    pub fix: *const c_char,
    pub storage: *mut c_void,
}

#[repr(C)]
pub struct Ending {
    pub size: u32,
    pub reason: u32,
    pub code: u32,
    pub signal: u32,
}

#[repr(C)]
pub struct Column {
    pub size: u32,
    pub label: *const c_char,
    pub align: u32,
    pub cut: u32,
    pub rank: u32,
}

#[repr(C)]
pub struct Row {
    pub size: u32,
    pub id: *const c_char,
    pub label: *const c_char,
    pub cells: *const Cell,
    pub cell_count: usize,
    pub about: *const c_char,
    pub keys: *const Key,
    pub key_count: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Key {
    pub key: *const c_char,
    pub label: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Cell {
    pub text: *const c_char,
    pub role: u32,
}

#[repr(C)]
pub struct Bar {
    pub size: u32,
    pub label: *const c_char,
    pub is_known: u32,
    pub thousandths: u32,
    pub role: u32,
    pub detail: *const c_char,
}

#[repr(C)]
pub struct Field {
    pub size: u32,
    pub id: *const c_char,
    pub label: *const c_char,
    pub kind: u32,
    pub value: *const c_char,
    pub is_held: u32,
    pub choices: *const Choice,
    pub choice_count: usize,
    pub help: *const c_char,
    pub problem: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Choice {
    pub value: *const c_char,
    pub label: *const c_char,
}

#[repr(C)]
pub struct Area {
    pub size: u32,
    pub id: *const c_char,
    pub lines: u32,
}

#[repr(C)]
pub struct Put {
    pub size: u32,
    pub column: u32,
    pub line: u32,
    pub text: *const c_char,
    pub role: u32,
    pub background: u32,
    pub is_bold: u32,
}

pub type ToldPage = unsafe extern "C" fn(*mut c_void, *const c_char) -> Status;
pub type ToldValue =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char) -> Status;

pub type DrawnArea =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, u32, u32) -> Status;

/// The program's own table, which it hands in.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Program {
    pub size: u32,
    pub context: *mut c_void,
    pub tell: Option<ToldPage>,
    pub chosen: Option<ToldValue>,
    pub filled: Option<ToldValue>,
    pub left: Option<ToldPage>,
    pub draw: Option<DrawnArea>,
}

type Plain = unsafe extern "C" fn(*mut c_void) -> Status;
type OneText = unsafe extern "C" fn(*mut c_void, *const c_char) -> Status;
type TwoTexts = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> Status;
type TextInRole = unsafe extern "C" fn(*mut c_void, *const c_char, u32) -> Status;
type Given<T> = unsafe extern "C" fn(*mut c_void, *const T) -> Status;

/// What a page is made with, bound to one opened terminal by its context.
#[repr(C)]
pub struct Writer {
    pub size: u32,
    pub context: *mut c_void,
    pub changed: Plain,
    pub go: OneText,
    pub back: Plain,
    pub hand_over: Plain,
    pub await_key: OneText,
    pub title: TwoTexts,
    pub text: TextInRole,
    pub heading: OneText,
    pub column: Given<Column>,
    pub row: Given<Row>,
    pub bar: Given<Bar>,
    pub field: Given<Field>,
    pub area: Given<Area>,
    pub put: Given<Put>,
    pub tab: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, u32) -> Status,
    pub search: OneText,
    pub status: TextInRole,
    pub key: TwoTexts,
    pub stand: OneText,
}

#[repr(C)]
pub struct Pages {
    pub size: u32,
    pub context: *mut c_void,
    pub open: unsafe extern "C" fn(
        *mut c_void,
        *const Options,
        *const Program,
        *mut *mut Opened,
        *mut *const Writer,
        *mut Refusal,
    ) -> Status,
    pub run: unsafe extern "C" fn(*mut c_void, *mut Opened, *mut Ending, *mut Refusal) -> Status,
    pub leave: unsafe extern "C" fn(*mut c_void, *mut Opened, u32) -> Status,
    pub close: unsafe extern "C" fn(*mut c_void, *mut Opened),
    pub release_refusal: unsafe extern "C" fn(*mut c_void, *mut Refusal),
}

/// The table is written once and never changed, and its context is null.
unsafe impl Sync for Pages {}
