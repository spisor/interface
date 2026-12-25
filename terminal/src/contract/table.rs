//! The structs of the contract, laid out as `library.contracts` says.

use std::ffi::{c_char, c_void};

pub type Status = u32;

/// A walk a program opened, seen from outside as an address.
pub type Opened = c_void;

#[repr(C)]
pub struct Options {
    pub size: u32,
    pub name: *const c_char,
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
pub struct Row {
    pub size: u32,
    pub id: *const c_char,
    pub label: *const c_char,
    pub detail: *const c_char,
    pub role: u32,
}

/// The program's own table: a page it hands in.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Page {
    pub size: u32,
    pub context: *mut c_void,
    pub tell: Option<unsafe extern "C" fn(*mut c_void) -> Status>,
    pub chosen: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> Status>,
}

type TwoTexts =
    unsafe extern "C" fn(*mut c_void, *mut Opened, *const c_char, *const c_char) -> Status;

#[repr(C)]
pub struct Pages {
    pub size: u32,
    pub context: *mut c_void,
    pub open: unsafe extern "C" fn(
        *mut c_void,
        *const Options,
        *const Page,
        *mut *mut Opened,
        *mut Refusal,
    ) -> Status,
    pub run: unsafe extern "C" fn(*mut c_void, *mut Opened, *mut Ending, *mut Refusal) -> Status,
    pub changed: unsafe extern "C" fn(*mut c_void, *mut Opened) -> Status,
    pub leave: unsafe extern "C" fn(*mut c_void, *mut Opened, u32) -> Status,
    pub title: TwoTexts,
    pub text: unsafe extern "C" fn(*mut c_void, *mut Opened, *const c_char, u32) -> Status,
    pub row: unsafe extern "C" fn(*mut c_void, *mut Opened, *const Row) -> Status,
    pub key: TwoTexts,
    pub close: unsafe extern "C" fn(*mut c_void, *mut Opened),
    pub release_refusal: unsafe extern "C" fn(*mut c_void, *mut Refusal),
}

/// The table is written once and never changed, and its context is null.
unsafe impl Sync for Pages {}
