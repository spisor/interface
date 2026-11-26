//! The size of the program Cargo built for the profile this test runs under, printed and never judged: run with
//! `--profile smallest` it is the stripped binary an interface item ships.
//!
//! A target without the standard harness, so its line reaches the log of a run that passes.

use std::path::Path;

fn main() {
    let program = Path::new(env!("CARGO_BIN_EXE_spisor-interface"));
    let bytes = std::fs::metadata(program)
        .expect("the program is built")
        .len();
    let profile = program
        .parent()
        .and_then(Path::file_name)
        .map_or_else(|| "unknown".into(), |name| name.to_string_lossy());
    println!(
        "size spisor-interface profile={profile} on {} {}: {bytes} bytes ({} KiB)",
        std::env::consts::OS,
        std::env::consts::ARCH,
        bytes / 1024
    );
}
