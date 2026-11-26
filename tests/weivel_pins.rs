//! One weivel, one commit: the program loads `weivel_core` and `weivel_standard` beside a `runtime` that links the
//! standard statically, so the core and standard `weivel-rust` was written against, those the library pins, and those
//! this repository checks out for the library's build must all be the same commits.

mod support;

use std::path::Path;

use serde_json::Value;
use support::repository_root;

const WEIVEL_PINS: [&str; 2] = ["core", "standard"];
const LIBRARY_SIBLINGS: &str = "siblings/library/siblings/";

fn repo_file(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "{} could not be read ({error}): check out what repo.json pins",
            path.display()
        )
    });
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("{} is no JSON: {error}", path.display()))
}

fn dependencies(repo: &Value) -> &Vec<Value> {
    repo["dependencies"]
        .as_array()
        .expect("a repo file lists its dependencies")
}

fn text<'a>(dependency: &'a Value, member: &str) -> &'a str {
    dependency[member].as_str().unwrap_or("")
}

/// The commit a repo file pins `import_name` at in its own `siblings/`, its path left out or `siblings/<import_name>`.
fn pinned(repo: &Value, import_name: &str) -> String {
    let own_path = format!("siblings/{import_name}");
    dependencies(repo)
        .iter()
        .find(|dependency| {
            let path = text(dependency, "path");
            text(dependency, "importName") == import_name && (path.is_empty() || path == own_path)
        })
        .map(|dependency| text(dependency, "commit").to_owned())
        .unwrap_or_else(|| panic!("no pin of {import_name} in its own siblings/"))
}

fn sibling_repo(name: &str) -> Value {
    repo_file(
        &repository_root()
            .join("siblings")
            .join(name)
            .join("repo.json"),
    )
}

#[test]
fn weivel_rust_pins_the_core_and_the_standard_the_library_pins() {
    let rust = sibling_repo("rust");
    let library = sibling_repo("library");
    for import_name in WEIVEL_PINS {
        assert_eq!(
            pinned(&rust, import_name),
            pinned(&library, import_name),
            "{import_name}: siblings/rust/repo.json against siblings/library/repo.json"
        );
    }
}

#[test]
fn the_library_is_built_from_its_own_siblings_at_its_own_pins() {
    let own = repo_file(&repository_root().join("repo.json"));
    let library = sibling_repo("library");
    let nested: Vec<&Value> = dependencies(&own)
        .iter()
        .filter(|dependency| text(dependency, "path").starts_with(LIBRARY_SIBLINGS))
        .collect();
    assert!(
        !nested.is_empty(),
        "repo.json checks out none of the library's siblings"
    );
    for dependency in nested {
        let import_name = text(dependency, "importName");
        assert_eq!(
            text(dependency, "commit"),
            pinned(&library, import_name),
            "{import_name}: repo.json against siblings/library/repo.json"
        );
    }
}

#[test]
fn cargo_builds_the_weivel_rust_repo_json_pins() {
    let own = repo_file(&repository_root().join("repo.json"));
    let manifest =
        std::fs::read_to_string(repository_root().join("Cargo.toml")).expect("Cargo.toml is read");
    let dependency = manifest
        .lines()
        .find(|line| line.starts_with("weivel-rust = "))
        .expect("Cargo.toml depends on weivel-rust");
    assert!(
        dependency.contains(&format!("rev = \"{}\"", pinned(&own, "rust"))),
        "Cargo.toml's weivel-rust is not repo.json's rust commit: {dependency}"
    );
}
