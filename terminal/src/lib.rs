//! Pages in a terminal for a program in any language. The program says what stands on a page and is told what was
//! chosen; drawing, keys, colours, signals and putting the terminal back are done here. It knows no program that uses
//! it. `terminal/pages.contracts` of the pinned library is what a program in another language calls; `CONTRACT.md` says
//! what each part does.

#[cfg(all(feature = "contract", panic = "abort"))]
compile_error!("a panic must become a refusal, so this library is built with panic = \"unwind\"");

pub mod canvas;
#[cfg(windows)]
mod console;
#[cfg(feature = "contract")]
pub mod contract;
pub mod draw;
#[cfg(unix)]
mod jobs;
pub mod keys;
pub mod open;
pub mod paint;
pub mod paste;
#[cfg(unix)]
mod reading;
#[cfg(any(windows, test))]
mod records;
pub mod refused;
#[cfg(any(unix, test))]
mod sent;
mod sequence;
pub mod sheet;
pub mod signals;
pub mod stage;
pub mod table;
pub mod theme;
pub mod typing;
pub mod walk;
pub mod wrap;
