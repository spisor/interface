//! The sizes of the files that ship, printed and never judged: the program Cargo built for the profile this test runs
//! under, which is `smallest`, and the terminal library in the same with its panics caught.
//!
//! A target without the standard harness, so its lines reach the log of a run that passes.

#[path = "support/terminal_library.rs"]
mod terminal_library;

use std::env::consts::{ARCH, OS};
use std::path::Path;

const LIBRARY_PROFILE: &str = "smallest-library";

fn print_size(name: &str, file: &Path) {
    let bytes = std::fs::metadata(file).expect("the file is built").len();
    let profile = file
        .parent()
        .and_then(Path::file_name)
        .map_or_else(|| "unknown".into(), |name| name.to_string_lossy());
    println!(
        "size {name} profile={profile} on {OS} {ARCH}: {bytes} bytes ({} KiB)",
        bytes / 1024
    );
}

fn main() {
    let program = Path::new(env!("CARGO_BIN_EXE_spisor-interface"));
    print_size("spisor-interface", program);
    let profile = program.parent().and_then(Path::file_name);
    if profile.is_some_and(|profile| profile == "smallest") {
        print_size(
            "terminal-pages",
            &terminal_library::build(LIBRARY_PROFILE, LIBRARY_PROFILE),
        );
    }
}
