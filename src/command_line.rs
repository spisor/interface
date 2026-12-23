//! The command line every interface item accepts, `ui <runtime library> [<loader>] [--window] [--screen <screen>]`.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::model::{Left, Page};
use crate::{terminal, window};

pub const USAGE: &str =
    "usage: spisor-interface ui <runtime library> [<loader>] [--window] [--screen <screen>]";
pub const USAGE_EXIT: u8 = 2;
pub const FAILED_EXIT: u8 = 1;
/// How the interface has spisor-host start the loader's application in its place, `RUNTIME_INTERFACE_START_EXIT` in C.
pub const START_EXIT: u8 = 90;

const UI_WORD: &str = "ui";
const WINDOW_FLAG: &str = "--window";
const SCREEN_FLAG: &str = "--screen";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiRequest {
    pub runtime_library: PathBuf,
    pub loader: Option<String>,
    pub window: bool,
    /// The page a loader's home opens on, none for the home itself.
    pub screen: Option<Page>,
}

fn is_flag(word: &OsString) -> bool {
    word.to_str().is_some_and(|word| word.starts_with("--"))
}

/// The command line read into a request, `None` for any command line of another form. The runtime library is any
/// path, UTF-8 or not, as the platform names it.
pub fn request_of(command_line: Vec<OsString>) -> Option<UiRequest> {
    let mut words = command_line.into_iter();
    if words.next()?.to_str()? != UI_WORD {
        return None;
    }
    let runtime_library = words.next().filter(|word| !is_flag(word))?;
    let mut request = UiRequest {
        runtime_library: PathBuf::from(runtime_library),
        loader: None,
        window: false,
        screen: None,
    };
    while let Some(word) = words.next() {
        match word.to_str() {
            Some(WINDOW_FLAG) if !request.window => request.window = true,
            Some(SCREEN_FLAG) if request.screen.is_none() => {
                request.screen = Some(Page::named(words.next()?.to_str()?)?);
            }
            Some(loader)
                if !is_flag(&word)
                    && request.loader.is_none()
                    && !request.window
                    && request.screen.is_none() =>
            {
                request.loader = Some(loader.to_owned());
            }
            _ => return None,
        }
    }
    (request.screen.is_none() || request.loader.is_some()).then_some(request)
}

/// Runs the interface from its command line, without the program's own name, and answers the code to exit with.
pub fn main(command_line: Vec<OsString>) -> u8 {
    let Some(request) = request_of(command_line) else {
        eprintln!("{USAGE}");
        return USAGE_EXIT;
    };
    let outcome = if request.window {
        window::run(&request).map(|()| Left::Quit)
    } else {
        terminal::run(&request)
    };
    match outcome {
        Ok(Left::Quit) => 0,
        Ok(Left::Start) => START_EXIT,
        Err(failure) => {
            eprintln!("spisor-interface ui: {failure}");
            FAILED_EXIT
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{UiRequest, request_of};
    use crate::model::Page;
    use std::ffi::OsString;
    use std::path::PathBuf;

    fn request(words: &[&str]) -> Option<UiRequest> {
        request_of(words.iter().map(OsString::from).collect())
    }

    #[test]
    fn the_ui_word_takes_a_runtime_library_a_loader_and_the_window_flag() {
        assert_eq!(
            request(&["ui", "runtime.dll", "claude-code-loader", "--window"]),
            Some(UiRequest {
                runtime_library: PathBuf::from("runtime.dll"),
                loader: Some("claude-code-loader".to_owned()),
                window: true,
                screen: None,
            })
        );
        assert_eq!(
            request(&["ui", "runtime.dll"]),
            Some(UiRequest {
                runtime_library: PathBuf::from("runtime.dll"),
                loader: None,
                window: false,
                screen: None,
            })
        );
        assert_eq!(
            request(&[
                "ui",
                "runtime.dll",
                "claude-code-loader",
                "--screen",
                "models"
            ]),
            Some(UiRequest {
                runtime_library: PathBuf::from("runtime.dll"),
                loader: Some("claude-code-loader".to_owned()),
                window: false,
                screen: Some(Page::Models),
            })
        );
    }

    #[cfg(unix)]
    fn not_utf8() -> OsString {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(vec![b'r', 0xff, b'.', b's', b'o'])
    }

    #[cfg(windows)]
    fn not_utf8() -> OsString {
        use std::os::windows::ffi::OsStringExt;
        OsString::from_wide(&[u16::from(b'r'), 0xd800, u16::from(b'.')])
    }

    #[test]
    fn a_runtime_library_path_need_not_be_utf8_but_a_loader_must() {
        let path = not_utf8();
        assert_eq!(
            request_of(vec!["ui".into(), path.clone(), "--window".into()]),
            Some(UiRequest {
                runtime_library: PathBuf::from(&path),
                loader: None,
                window: true,
                screen: None,
            })
        );
        assert_eq!(
            request_of(vec!["ui".into(), "runtime.dll".into(), path]),
            None
        );
    }

    #[test]
    fn any_other_form_is_refused() {
        for words in [
            &[][..],
            &["host"],
            &["host", "runtime.dll"],
            &["ui"],
            &["ui", "--window"],
            &["ui", "runtime.dll", "--window", "loader"],
            &["ui", "runtime.dll", "--window", "--window"],
            &["ui", "runtime.dll", "one", "two"],
            &["ui", "runtime.dll", "--terminal"],
            &["ui", "runtime.dll", "--screen", "models"],
            &["ui", "runtime.dll", "loader", "--screen"],
            &["ui", "runtime.dll", "loader", "--screen", "nowhere"],
            &[
                "ui",
                "runtime.dll",
                "loader",
                "--screen",
                "models",
                "--screen",
                "models",
            ],
        ] {
            assert_eq!(request(words), None, "{words:?}");
        }
    }
}
