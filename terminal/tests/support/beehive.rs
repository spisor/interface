//! The invented library in C whose pages stand among a program's own, called as a program calls any library.

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::{null, null_mut};

use libloading::Library;

use super::described::{OK, native_folder};

#[repr(C)]
struct OpenArgument {
    size: u32,
    writer: usize,
    prefix: *const c_char,
}

type Told = unsafe extern "C" fn(*mut c_void, *const c_char) -> u32;
type Chosen = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char) -> u32;

/// The beginning of `terminal_program`.
#[repr(C)]
struct Program {
    size: u32,
    context: *mut c_void,
    tell: Told,
    chosen: Chosen,
}

#[repr(C)]
struct Table {
    size: u32,
    context: *mut c_void,
    open: unsafe extern "C" fn(
        *mut c_void,
        *const OpenArgument,
        *mut *mut c_void,
        *mut *const Program,
        *mut c_void,
    ) -> u32,
    close: unsafe extern "C" fn(*mut c_void, *mut c_void),
}

pub struct Beehive {
    table: *const Table,
    pages: *mut c_void,
    program: *const Program,
    _library: Library,
}

impl Beehive {
    pub fn open(writer: usize, prefix: &'static CStr) -> Beehive {
        let library = native_folder().join(format!("{DLL_PREFIX}beehive{DLL_SUFFIX}"));
        // SAFETY: the structs are those of `beehive/pages.h` and `terminal/pages.h`.
        unsafe {
            let library = Library::new(library).expect("run `cargo run -p native` first");
            let table = library
                .get::<unsafe extern "C" fn() -> *const Table>(b"beehive_pages_table\0")
                .expect("the table's function is exported")();
            let argument = OpenArgument {
                size: size_of::<OpenArgument>() as u32,
                writer,
                prefix: prefix.as_ptr(),
            };
            let (mut pages, mut program) = (null_mut(), null());
            let status = ((*table).open)(
                (*table).context,
                &raw const argument,
                &raw mut pages,
                &raw mut program,
                null_mut(),
            );
            assert_eq!(status, OK);
            Beehive {
                table,
                pages,
                program,
                _library: library,
            }
        }
    }

    pub fn tell(&self, page: &str) -> u32 {
        let page = CString::new(page).unwrap();
        // SAFETY: the program lives until `close`.
        unsafe { ((*self.program).tell)((*self.program).context, page.as_ptr()) }
    }

    pub fn chosen(&self, page: &str, row: &str, key: &str) -> u32 {
        let [page, row, key] = [page, row, key].map(|text| CString::new(text).unwrap());
        let context = unsafe { (*self.program).context };
        // SAFETY: as above.
        unsafe { ((*self.program).chosen)(context, page.as_ptr(), row.as_ptr(), key.as_ptr()) }
    }

    pub fn close(&self) {
        // SAFETY: nothing is told of the pages any more.
        unsafe { ((*self.table).close)((*self.table).context, self.pages) };
    }
}
