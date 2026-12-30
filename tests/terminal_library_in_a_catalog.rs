//! What an install fetches it finds in a catalog, and the builder of one leaves a library out that does not say in which
//! form it offers itself.

mod support;
#[path = "support/terminal_library.rs"]
mod terminal_library;

use std::env::consts::EXE_SUFFIX;
use std::path::Path;
use std::process::Command;

use serde_json::Value;
use support::{Scratch, gathered, repository_root};

const ID: &str = "terminal-pages";

fn read(file: &Path) -> Value {
    let text = std::fs::read_to_string(file)
        .unwrap_or_else(|error| panic!("{} could not be read: {error}", file.display()));
    serde_json::from_str(&text).expect("the file holds JSON")
}

#[test]
fn a_catalog_lists_the_built_library() {
    let scratch = Scratch::new("terminal-catalog");
    let staged = scratch.0.join("staged");
    let catalog = scratch.0.join("catalog");
    std::fs::create_dir_all(&staged).expect("the folder is made");
    let library = terminal_library::build("dev", "debug");
    let file_name = library.file_name().expect("it is a file");
    let declaration = repository_root().join("terminal").join("library.json");
    std::fs::copy(&library, staged.join(file_name)).expect("the library is staged");
    std::fs::copy(&declaration, staged.join("library.json")).expect("its declaration is staged");

    let program = gathered(Path::new(&format!("spisor-host{EXE_SUFFIX}")));
    let ran = Command::new(program)
        .args(["catalog", "build", "--library"])
        .arg(format!("{ID}={}@linux-x64", staged.display()))
        .arg("--out")
        .arg(&catalog)
        .env("HOME", &scratch.0)
        .env("USERPROFILE", &scratch.0)
        .env("LOCALAPPDATA", &scratch.0)
        .env("APPDATA", &scratch.0)
        .output()
        .expect("spisor-host starts");
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{said}");
    assert_eq!(said, "", "nothing was left out");

    let listed = read(&catalog.join("catalog.json"));
    let item = &listed["items"][ID];
    let declared = read(&declaration);
    let number = declared["version"].as_str().expect("it has a number");
    assert_eq!(item["kind"], "library", "{listed}");
    assert_eq!(item["latest"], number, "{listed}");
    let version = &item["versions"][number];
    assert_eq!(version["libraryForm"], 1, "{listed}");
    let files = &version["platforms"]["linux-x64"]["files"];
    assert!(
        files[file_name.to_str().expect("UTF-8")].is_object(),
        "{listed}"
    );
}
