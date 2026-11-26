#![allow(dead_code)]

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX, EXE_SUFFIX};
use std::path::{Path, PathBuf};

pub fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// What `cargo run -p native` gathered, `build/native`.
pub fn native() -> PathBuf {
    repository_root().join("build").join("native")
}

pub fn shared_library_name(stem: &str) -> String {
    format!("{DLL_PREFIX}{stem}{DLL_SUFFIX}")
}

/// A shared library `cargo run -p native` gathered, failing with what to run when it is missing.
pub fn gathered(relative: &Path) -> PathBuf {
    let path = native().join(relative);
    assert!(
        path.is_file(),
        "{} is missing: run `cargo run -p native` first",
        path.display()
    );
    path
}

pub fn runtime_library() -> PathBuf {
    gathered(&Path::new("runtime").join(shared_library_name("runtime")))
}

pub fn core_library() -> PathBuf {
    gathered(Path::new(&shared_library_name("weivel_core")))
}

pub fn standard_library() -> PathBuf {
    gathered(Path::new(&shared_library_name("weivel_standard")))
}

/// An empty folder of the test's own under `build/scratch`, removed when dropped.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Scratch {
        let path = repository_root()
            .join("build")
            .join("scratch")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("the scratch folder is made");
        Scratch(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The program copied into `folder` with the core and the standard beside it, where it looks for them.
pub fn program_in(folder: &Path) -> PathBuf {
    let program = folder.join(format!("spisor-interface{EXE_SUFFIX}"));
    std::fs::copy(env!("CARGO_BIN_EXE_spisor-interface"), &program).expect("the program is copied");
    for library in [core_library(), standard_library()] {
        std::fs::copy(&library, folder.join(library.file_name().unwrap()))
            .expect("a weivel library is copied");
    }
    program
}
