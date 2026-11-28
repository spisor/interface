//! Builds the native siblings the tests load from the library's own CMake project in Release, so the core and the
//! standard are the very checkouts runtime links, and gathers them into `build/native`: the core's and the standard's
//! shared libraries at its root, runtime and runtime-testing each with its declaration beside it in a folder of its
//! own, and the library's action fixture, the native language host entry a test runs an action through.

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX, EXE_SUFFIX};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Built {
    SharedLibrary,
    Program,
}

struct BuiltLibrary {
    target: &'static str,
    built: Built,
    file_stem: &'static str,
    built_under: &'static str,
    gathered_under: &'static str,
    /// Its declaration in the library's checkout, copied beside it as `library.json`.
    declaration: Option<&'static str>,
}

const LIBRARIES: [BuiltLibrary; 5] = [
    BuiltLibrary {
        target: "weivel_core_shared",
        built: Built::SharedLibrary,
        file_stem: "weivel_core",
        built_under: "weivel/core/bin",
        gathered_under: "",
        declaration: None,
    },
    BuiltLibrary {
        target: "weivel_standard_shared",
        built: Built::SharedLibrary,
        file_stem: "weivel_standard",
        built_under: "weivel/standard/bin",
        gathered_under: "",
        declaration: None,
    },
    BuiltLibrary {
        target: "runtime",
        built: Built::SharedLibrary,
        file_stem: "runtime",
        built_under: "bin",
        gathered_under: "runtime",
        declaration: Some("runtime/library.json"),
    },
    BuiltLibrary {
        target: "runtime_testing",
        built: Built::SharedLibrary,
        file_stem: "runtime_testing",
        built_under: "bin",
        gathered_under: "runtime-testing",
        declaration: Some("runtime/testing/library.json"),
    },
    BuiltLibrary {
        target: "action_fixture",
        built: Built::Program,
        file_stem: "action_fixture",
        built_under: "bin",
        gathered_under: "action-fixture",
        declaration: None,
    },
];

/// The library's build directory under `build/`, kept short since MSBuild's paths below it are long.
const BUILD_NAME: &str = "lib";

/// The library's own siblings, which its project reads from `siblings/library/siblings`.
const LIBRARY_SIBLINGS: [&str; 4] = ["core", "standard", "c", "naula"];

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn run_cmake(arguments: &[String]) -> Result<(), String> {
    let status = Command::new("cmake").args(arguments).status().map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            "cmake is not on the PATH. Building the library needs CMake 3.19 or later and a C compiler.".to_owned()
        } else {
            format!("cmake could not be started: {error}")
        }
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("cmake {} failed: {status}", arguments.join(" ")))
    }
}

fn require_checkout(directory: &Path, named: &str) -> Result<(), String> {
    if directory.join("CMakeLists.txt").is_file() {
        Ok(())
    } else {
        Err(format!(
            "{named} is missing. CI checks it out from repo.json; locally, link or clone it there at the commit \
             repo.json pins."
        ))
    }
}

fn require_siblings(library: &Path) -> Result<(), String> {
    require_checkout(library, "siblings/library")?;
    LIBRARY_SIBLINGS.iter().try_for_each(|sibling| {
        require_checkout(
            &library.join("siblings").join(sibling),
            &format!("siblings/library/siblings/{sibling}"),
        )
    })
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn file_name(library: &BuiltLibrary) -> String {
    match library.built {
        Built::SharedLibrary => format!("{DLL_PREFIX}{}{DLL_SUFFIX}", library.file_stem),
        Built::Program => format!("{}{EXE_SUFFIX}", library.file_stem),
    }
}

fn find_built(build_directory: &Path, library: &BuiltLibrary) -> Result<PathBuf, String> {
    let directory = build_directory.join(library.built_under);
    let name = file_name(library);
    let candidates = [directory.join("Release").join(&name), directory.join(&name)];
    candidates
        .iter()
        .find(|candidate| candidate.is_file())
        .cloned()
        .ok_or_else(|| {
            format!(
                "{name} was not built; looked for {} and {}",
                candidates[0].display(),
                candidates[1].display()
            )
        })
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    fs::copy(from, to).map(|_| ()).map_err(|error| {
        format!(
            "{} could not be copied to {}: {error}",
            from.display(),
            to.display()
        )
    })
}

fn gather(root: &Path, build_directory: &Path, library: &BuiltLibrary) -> Result<(), String> {
    let gathered = root
        .join("build")
        .join("native")
        .join(library.gathered_under);
    fs::create_dir_all(&gathered)
        .map_err(|error| format!("{} could not be made: {error}", gathered.display()))?;
    copy(
        &find_built(build_directory, library)?,
        &gathered.join(file_name(library)),
    )?;
    if let Some(declaration) = library.declaration {
        copy(
            &root.join("siblings").join("library").join(declaration),
            &gathered.join("library.json"),
        )?;
    }
    Ok(())
}

fn build_everything() -> Result<(), String> {
    let root = repository_root();
    let library = root.join("siblings").join("library");
    require_siblings(&library)?;
    let build_directory = root.join("build").join(BUILD_NAME);
    run_cmake(&[
        "-S".to_owned(),
        path_text(&library),
        "-B".to_owned(),
        path_text(&build_directory),
        "-DCMAKE_BUILD_TYPE=Release".to_owned(),
    ])?;
    let mut build = vec![
        "--build".to_owned(),
        path_text(&build_directory),
        "--config".to_owned(),
        "Release".to_owned(),
        "--target".to_owned(),
    ];
    build.extend(LIBRARIES.iter().map(|built| built.target.to_owned()));
    build.push("--parallel".to_owned());
    run_cmake(&build)?;
    LIBRARIES
        .iter()
        .try_for_each(|built| gather(&root, &build_directory, built))
}

fn main() -> ExitCode {
    match build_everything() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("native: {message}");
            ExitCode::FAILURE
        }
    }
}
