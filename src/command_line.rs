//! The command line every interface item accepts, `ui <runtime library> [<loader>] [--window]`.

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use weivel_rust::core::CoreBinary;
use weivel_rust::host::{
    BoundDefinition, DescribedAnswer, Host, HostOptions, Inputs, Members, Tree, Value,
};
use weivel_rust::standard::Standard;

pub const USAGE: &str = "usage: spisor-interface ui <runtime library> [<loader>] [--window]";
pub const NOTHING_TO_DRAW: &str = "spisor-interface ui: nothing to draw yet";
pub const USAGE_EXIT: u8 = 2;
pub const FAILED_EXIT: u8 = 1;

const UI_WORD: &str = "ui";
const WINDOW_FLAG: &str = "--window";
const DECLARATION_FILE_NAME: &str = "library.json";
const UI_SERVICE: &str = "ui";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiRequest {
    pub runtime_library: PathBuf,
    pub loader: Option<String>,
    pub window: bool,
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
    };
    for word in words {
        if word.to_str() == Some(WINDOW_FLAG) && !request.window {
            request.window = true;
        } else if !is_flag(&word) && request.loader.is_none() && !request.window {
            request.loader = Some(word.into_string().ok()?);
        } else {
            return None;
        }
    }
    Some(request)
}

/// A shared library named as CMake names `name`, beside the running program.
fn beside_the_program(name: &str) -> Result<PathBuf, String> {
    let file = format!("{DLL_PREFIX}{name}{DLL_SUFFIX}");
    let program = std::env::current_exe().map_err(|error| {
        format!(
            "the program's own path could not be read, so {file} cannot be found beside it: {error}"
        )
    })?;
    program
        .parent()
        .map(|directory| directory.join(&file))
        .ok_or_else(|| {
            format!(
                "the program's path {} has no folder to find {file} in",
                program.display()
            )
        })
}

fn host_checked_by(standard: &Standard) -> Result<Host, String> {
    let core_library = beside_the_program("weivel_core")?;
    let core = CoreBinary::load(&core_library).map_err(|failure| {
        format!(
            "the core {} could not be loaded: {failure}",
            core_library.display()
        )
    })?;
    Host::create(
        &core,
        HostOptions {
            description_check: Some(Arc::new(standard.descriptions().clone())),
            ..HostOptions::default()
        },
    )
    .map_err(|answer| format!("the host could not be made: {answer}"))
}

fn ui_service_of(
    host: &Host,
    standard: &Standard,
    runtime_library: &Path,
) -> Result<BoundDefinition, String> {
    let declaration = runtime_library
        .parent()
        .unwrap_or(Path::new(""))
        .join(DECLARATION_FILE_NAME);
    let json = std::fs::read(&declaration).map_err(|error| {
        format!(
            "the declaration {} could not be read: {error}",
            declaration.display()
        )
    })?;
    let declared = standard.read_library(&json).map_err(|refused| {
        format!(
            "the standard refused the declaration {}: {refused}",
            declaration.display()
        )
    })?;
    let library = host
        .load_library(runtime_library, &declared)
        .map_err(|answer| {
            format!(
                "{} could not be loaded: {answer}",
                runtime_library.display()
            )
        })?;
    library.described(UI_SERVICE).ok_or_else(|| {
        format!(
            "{} serves no described {UI_SERVICE}",
            runtime_library.display()
        )
    })
}

/// The navigation argument of no plugin under no `ui` settings.
pub fn empty_navigation_argument() -> Members {
    Members::from([
        ("descriptions", Value::Tree(Tree::List(Vec::new()))),
        ("ui", Value::Tree(Tree::Record(Vec::new()))),
    ])
}

/// Asks `ui` for the navigation of `argument`, which proves the binding before anything is drawn.
pub fn read_navigation(ui: &BoundDefinition, argument: Members) -> Result<(), String> {
    let inputs = Inputs::from([("argument".to_owned(), Value::Struct(argument))]);
    match ui.call("navigation", &inputs) {
        Ok(DescribedAnswer::Answered(_)) => Ok(()),
        Ok(DescribedAnswer::None) => Err("ui.navigation answered nothing".to_owned()),
        Err(refused) => Err(format!("ui.navigation refused: {refused}")),
    }
}

fn draw(request: &UiRequest) -> Result<(), String> {
    let standard_library = beside_the_program("weivel_standard")?;
    let standard = Standard::load(&standard_library).map_err(|failure| {
        format!(
            "the standard {} could not be loaded: {failure}",
            standard_library.display()
        )
    })?;
    let host = host_checked_by(&standard)?;
    let navigated = ui_service_of(&host, &standard, &request.runtime_library)
        .and_then(|ui| read_navigation(&ui, empty_navigation_argument()));
    host.destroy().wait();
    navigated
}

/// Runs the interface from its command line, without the program's own name, and answers the code to exit with.
pub fn main(command_line: Vec<OsString>) -> u8 {
    let Some(request) = request_of(command_line) else {
        eprintln!("{USAGE}");
        return USAGE_EXIT;
    };
    match draw(&request) {
        Ok(()) => {
            println!("{NOTHING_TO_DRAW}");
            0
        }
        Err(failure) => {
            eprintln!("spisor-interface ui: {failure}");
            FAILED_EXIT
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{UiRequest, request_of};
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
            })
        );
        assert_eq!(
            request(&["ui", "runtime.dll"]),
            Some(UiRequest {
                runtime_library: PathBuf::from("runtime.dll"),
                loader: None,
                window: false,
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
        ] {
            assert_eq!(request(words), None, "{words:?}");
        }
    }
}
