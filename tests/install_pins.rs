//! The interface ships `runtime` and the weivel core and standard beside a program built on `weivel-rust`, so it runs
//! the library's one check that an install carries one commit of every repository rather than a copy of its own.

mod support;

use std::process::Command;

use support::repository_root;

#[test]
fn the_install_carries_one_commit_of_every_repository() {
    let root = repository_root();
    let check = root
        .join("siblings")
        .join("library")
        .join("cmake")
        .join("check_install_pins.cmake");
    let output = Command::new("cmake")
        .arg(format!("-DREPO={}", root.display()))
        .arg("-P")
        .arg(&check)
        .output()
        .unwrap_or_else(|error| panic!("cmake could not run {}: {error}", check.display()));
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
