use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The terminal library built in `profile`, whose files Cargo puts below `folder`. Cargo tells a test nothing of where a
/// shared library lies, so it is built into a folder of its own.
pub fn build(profile: &str, folder: &str) -> PathBuf {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("library");
    let built = Command::new(env!("CARGO"))
        .args(["build", "--locked", "--package", "terminal-pages"])
        .args(["--profile", profile, "--target-dir"])
        .arg(&target)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .status()
        .expect("cargo starts");
    assert!(built.success(), "the library is not built");
    target
        .join(folder)
        .join(format!("{DLL_PREFIX}terminal_pages{DLL_SUFFIX}"))
}
