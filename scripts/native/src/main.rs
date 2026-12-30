//! Builds the native siblings the tests load from the library's own CMake project in Release, so the core and the
//! standard are the very checkouts runtime links, and gathers them into `build/native`: the core's and the standard's
//! shared libraries at its root, runtime and runtime-testing each with its declaration beside it in a folder of its
//! own, the library's action fixture, the native language host entry a test runs an action through, and `spisor-host`,
//! whose builder of catalogs a test hands the terminal library to. Beside them stands weivel's own tool for the authors
//! of libraries. It is no part of an install, whose pins are one tested set, so it is fetched here at a commit of its
//! own. With it, the C header of the terminal library is made as somebody else would make it, and an invented library of
//! theirs is built against that.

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

const LIBRARIES: [BuiltLibrary; 6] = [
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
    BuiltLibrary {
        target: "spisor_host",
        built: Built::Program,
        file_stem: "spisor-host",
        built_under: "bin",
        gathered_under: "",
        declaration: None,
    },
];

struct Fetched {
    address: &'static str,
    commit: &'static str,
    /// Below the tool's folder.
    folder: &'static str,
}

/// The tool's repository at the first commit that has it, and what it is built with there.
const TOOL_SOURCES: [Fetched; 3] = [
    Fetched {
        address: "https://github.com/weivel/standard.git",
        commit: "2451490a1be1d004e75ad4f2861d4cb2346758e2",
        folder: "",
    },
    Fetched {
        address: "https://github.com/weivel/core.git",
        commit: "d2f6ec1317478ad351ba0f7a87db28819f1e75dd",
        folder: "siblings/core",
    },
    Fetched {
        address: "https://github.com/libffi/libffi.git",
        commit: "0051b11c99779f8aa9ea912919c8421dea3e7a24",
        folder: "siblings/libffi",
    },
];

/// The tools that read what a library says of itself, and that write it from a header.
const DESCRIBING: [BuiltLibrary; 2] = [
    describing_tool("weivel-library"),
    describing_tool("weivel-describe"),
];

const fn describing_tool(name: &'static str) -> BuiltLibrary {
    BuiltLibrary {
        target: name,
        built: Built::Program,
        file_stem: name,
        built_under: "bin",
        gathered_under: "",
        declaration: None,
    }
}

/// The invented library whose pages the terminal library's tests show.
const BEEHIVE: BuiltLibrary = BuiltLibrary {
    target: "beehive",
    built: Built::SharedLibrary,
    file_stem: "beehive",
    built_under: "bin",
    gathered_under: "",
    declaration: None,
};

/// The build directories under `build/`, kept short since MSBuild's paths below them are long.
const BUILD_NAME: &str = "lib";
const DESCRIBING_BUILD_NAME: &str = "tool";
const DESCRIBING_SOURCE_NAME: &str = "tool-source";
const BEEHIVE_BUILD_NAME: &str = "beehive";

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

fn run_git(folder: &Path, arguments: &[&str]) -> Result<String, String> {
    let ran = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(arguments)
        .output()
        .map_err(|error| format!("git could not be started: {error}"))?;
    if !ran.status.success() {
        let said = String::from_utf8_lossy(&ran.stderr);
        return Err(format!("git {} failed: {said}", arguments.join(" ")));
    }
    Ok(String::from_utf8_lossy(&ran.stdout).trim().to_owned())
}

/// Checks `fetched` out below `into`, where it does not stand at its commit yet.
fn fetch(into: &Path, fetched: &Fetched) -> Result<(), String> {
    let folder = into.join(fetched.folder);
    fs::create_dir_all(&folder)
        .map_err(|error| format!("{} could not be made: {error}", folder.display()))?;
    if !folder.join(".git").exists() {
        run_git(&folder, &["init", "--quiet"])?;
    }
    if run_git(&folder, &["rev-parse", "HEAD"]).as_deref() == Ok(fetched.commit) {
        return Ok(());
    }
    let from = ["fetch", "--quiet", "--depth", "1", fetched.address];
    run_git(&folder, &[&from[..], &[fetched.commit]].concat())?;
    run_git(&folder, &["checkout", "--quiet", "FETCH_HEAD"]).map(|_| ())
}

fn build(
    source: &Path,
    build_directory: &Path,
    targets: &[&BuiltLibrary],
    settings: &[String],
) -> Result<(), String> {
    let mut configure = vec![
        "-S".to_owned(),
        path_text(source),
        "-B".to_owned(),
        path_text(build_directory),
        "-DCMAKE_BUILD_TYPE=Release".to_owned(),
    ];
    configure.extend_from_slice(settings);
    run_cmake(&configure)?;
    let mut build = vec![
        "--build".to_owned(),
        path_text(build_directory),
        "--config".to_owned(),
        "Release".to_owned(),
        "--target".to_owned(),
    ];
    build.extend(targets.iter().map(|built| built.target.to_owned()));
    build.push("--parallel".to_owned());
    run_cmake(&build)
}

fn build_everything() -> Result<(), String> {
    let root = repository_root();
    let library = root.join("siblings").join("library");
    require_siblings(&library)?;
    let build_directory = root.join("build").join(BUILD_NAME);
    build(
        &library,
        &build_directory,
        &LIBRARIES.iter().collect::<Vec<_>>(),
        &[],
    )?;
    LIBRARIES
        .iter()
        .try_for_each(|built| gather(&root, &build_directory, built))?;
    let describing = root.join("build").join(DESCRIBING_SOURCE_NAME);
    TOOL_SOURCES
        .iter()
        .try_for_each(|fetched| fetch(&describing, fetched))?;
    let build_directory = root.join("build").join(DESCRIBING_BUILD_NAME);
    build(
        &describing,
        &build_directory,
        &DESCRIBING.iter().collect::<Vec<_>>(),
        &[],
    )?;
    DESCRIBING
        .iter()
        .try_for_each(|built| gather(&root, &build_directory, built))?;
    build_the_beehive(&root, &describing)
}

/// Writes the terminal library's C header from its text, and answers the folder to include from.
fn write_the_header(root: &Path) -> Result<PathBuf, String> {
    let native = root.join("build").join("native");
    let ran = Command::new(native.join(file_name(&DESCRIBING[0])))
        .arg("header")
        .arg(
            root.join("siblings/library/include/terminal")
                .join("pages.contracts"),
        )
        .output()
        .map_err(|error| format!("weivel-library could not be started: {error}"))?;
    if !ran.status.success() {
        let said = String::from_utf8_lossy(&ran.stderr);
        return Err(format!("the terminal's header was not written: {said}"));
    }
    let include = native.join("include");
    let header = include.join("terminal").join("pages.h");
    fs::create_dir_all(include.join("terminal"))
        .and_then(|()| fs::write(&header, ran.stdout))
        .map_err(|error| format!("{} could not be written: {error}", header.display()))?;
    Ok(include)
}

fn build_the_beehive(root: &Path, describing: &Path) -> Result<(), String> {
    let core = describing.join("siblings").join("core").join("include");
    let headers = [write_the_header(root)?, core]
        .map(|folder| folder.display().to_string().replace('\\', "/"));
    let source = root.join("terminal").join("tests").join("beehive");
    let build_directory = root.join("build").join(BEEHIVE_BUILD_NAME);
    let setting = format!("-DHEADERS={}", headers.join(";"));
    build(&source, &build_directory, &[&BEEHIVE], &[setting])?;
    gather(root, &build_directory, &BEEHIVE)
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
