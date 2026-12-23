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

/// What opens `address`, none for one that is no web address.
fn opening(address: &str) -> Option<Command> {
    is_web_address(address).then(|| opener(address))
}

/// Opens `address` in the user's browser when it is a web address, without waiting for it: the address stays on the
/// screen, so a system with no browser to open loses nothing.
pub fn browse(address: &str) {
    let Some(mut command) = opening(address) else {
        return;
    };
    let opened = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut browser) = opened {
        std::thread::spawn(move || browser.wait());
    }
}

#[cfg(test)]
mod tests {
    use super::opening;

    #[test]
    fn only_a_web_address_is_opened_and_it_is_handed_over_as_one_argument() {
        for refused in [
            "file:///etc/passwd",
            "calc.exe",
            "javascript:alert(1)",
            "",
            " https://a.example",
        ] {
            assert!(opening(refused).is_none(), "{refused}");
        }
        let address = "https://a.example/?b=1&c=2";
        let command = opening(address).expect("a web address is opened");
        assert_eq!(command.get_args().last(), Some(address.as_ref()));
    }
}
