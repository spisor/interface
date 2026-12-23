//! Opening an address in the user's browser.

use std::process::{Command, Stdio};

fn opener(address: &str) -> Command {
    if cfg!(windows) {
        let mut command = Command::new("rundll32.exe");
        command.args(["url.dll,FileProtocolHandler", address]);
        return command;
    }
    let mut command = Command::new(if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    command.arg(address);
    command
}

/// Whether `address` is one a browser opens and never a file or program a plugin's answer names.
pub fn is_web_address(address: &str) -> bool {
    ["https://", "http://"]
        .iter()
        .any(|scheme| address.starts_with(scheme))
}

/// Opens `address` in the user's browser when it is a web address, without waiting for it: the address stays on the
/// screen, so a system with no browser to open loses nothing.
pub fn browse(address: &str) {
    if !is_web_address(address) {
        return;
    }
    let opened = opener(address)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut browser) = opened {
        std::thread::spawn(move || browser.wait());
    }
}
