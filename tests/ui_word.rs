mod support;

use std::env::consts::EXE_SUFFIX;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Mutex, PoisonError};

use spisor_interface::runtime_client::{RuntimeClient, WeivelLibraries};
use support::{Scratch, core_library, runtime_library, standard_library};
use weivel_rust::host::{DescribedAnswer, Inputs, Members, Tree, Value};
use weivel_rust::testing::{DescribedLibraryOptions, described_library};

const USAGE: &str =
    "usage: spisor-interface ui <runtime library> [<loader>] [--window] [--screen <screen>]";
const NO_TERMINAL: &str =
    "spisor-interface ui: the terminal interface needs a terminal, and standard output is not one";

/// Held while a program is copied and while one is started: a child started during a copy inherits the copy's open file,
/// and Linux refuses to start a program that is open for writing.
static COPY_OR_START: Mutex<()> = Mutex::new(());

/// The program copied into `folder` with the core and the standard beside it, where it looks for them.
fn program_in(folder: &Path) -> PathBuf {
    let _alone = COPY_OR_START.lock().unwrap_or_else(PoisonError::into_inner);
    let program = folder.join(format!("spisor-interface{EXE_SUFFIX}"));
    std::fs::copy(env!("CARGO_BIN_EXE_spisor-interface"), &program).expect("the program is copied");
    for library in [core_library(), standard_library()] {
        std::fs::copy(&library, folder.join(library.file_name().unwrap()))
            .expect("a weivel library is copied");
    }
    program
}

fn text(value: &str) -> Value {
    Value::Text(Some(value.to_owned()))
}

fn variable_of(variable: &Value) -> (String, String) {
    let Value::Struct(members) = variable else {
        panic!("a variable is no struct: {variable:?}");
    };
    let member = |name: &str| match members.get(name) {
        Some(Value::Text(Some(text))) => text.clone(),
        other => panic!("a variable's {name} is {other:?}"),
    };
    (member("name"), member("value"))
}

fn weivel_libraries() -> DescribedLibraryOptions {
    DescribedLibraryOptions {
        core_library: support::core_library(),
        standard_library: support::standard_library(),
    }
}

/// The variables of a home runtime-testing lays out at `base`, which a child started with them resolves every place
/// from, so nothing it writes reaches the real home.
fn home_variables(base: &Path) -> Vec<(String, String)> {
    let testing = described_library(
        &support::native().join("runtime-testing"),
        &weivel_libraries(),
    )
    .expect("runtime-testing binds");
    let argument = Members::from([
        ("base", text(&base.to_string_lossy())),
        ("host_id", text("spisor-host")),
        ("installs", Value::Array(Vec::new())),
        ("libraries", Value::Array(Vec::new())),
        ("holder", Value::I64(0)),
    ]);
    let laid_out = testing
        .get("runtime.testing")
        .expect("runtime.testing is described")
        .call(
            "lay_out_home",
            &Inputs::from([("argument".to_owned(), Value::Struct(argument))]),
        );
    let Ok(DescribedAnswer::Answered(answers)) = laid_out else {
        panic!("lay_out_home answered {laid_out:?}");
    };
    let Some(Value::Struct(home)) = answers.value() else {
        panic!("lay_out_home answered no home");
    };
    let Some(Value::Array(variables)) = home.get("variables") else {
        panic!("the home carries no variables");
    };
    variables.iter().map(variable_of).collect()
}

fn start(program: &Path, arguments: &[&str], variables: &[(String, String)]) -> Child {
    let _alone = COPY_OR_START.lock().unwrap_or_else(PoisonError::into_inner);
    Command::new(program)
        .args(arguments)
        .envs(variables.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts")
}

fn run(program: &Path, arguments: &[&str], variables: &[(String, String)]) -> Output {
    start(program, arguments, variables)
        .wait_with_output()
        .expect("the program runs")
}

fn standard_output(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned()
}

fn standard_error(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr)
        .trim_end()
        .to_owned()
}

/// Run with its output piped, the program has read the session C answers by the time it finds no terminal, so the
/// refusal it ends on is the terminal's and not the session's.
#[test]
fn the_ui_word_reads_the_session_then_refuses_an_output_that_is_no_terminal() {
    let scratch = Scratch::new("ui-word");
    let home = scratch.0.join("home");
    std::fs::create_dir_all(&home).expect("the home's base is made");
    let variables = home_variables(&home);
    let program = program_in(&scratch.0);
    let runtime = runtime_library();
    let output = run(&program, &["ui", runtime.to_str().unwrap()], &variables);
    assert_eq!(output.status.code(), Some(1), "{}", standard_error(&output));
    assert_eq!(standard_error(&output), NO_TERMINAL);
    assert_eq!(standard_output(&output), "");
}

#[test]
fn a_loader_c_does_not_know_exits_1_with_the_session_s_refusal() {
    let scratch = Scratch::new("ui-word-loader");
    let home = scratch.0.join("home");
    std::fs::create_dir_all(&home).expect("the home's base is made");
    let variables = home_variables(&home);
    let program = program_in(&scratch.0);
    let runtime = runtime_library();
    let output = run(
        &program,
        &["ui", runtime.to_str().unwrap(), "example-app-loader"],
        &variables,
    );
    assert_eq!(output.status.code(), Some(1), "{}", standard_error(&output));
    assert!(
        standard_error(&output)
            .starts_with("spisor-interface ui: the host example-app-loader is not registered"),
        "{}",
        standard_error(&output)
    );
}

#[test]
fn the_window_reads_the_session_before_it_opens_and_exits_1_with_its_refusal() {
    let scratch = Scratch::new("ui-word-window");
    let home = scratch.0.join("home");
    std::fs::create_dir_all(&home).expect("the home's base is made");
    let variables = home_variables(&home);
    let program = program_in(&scratch.0);
    let runtime = runtime_library();
    let output = run(
        &program,
        &[
            "ui",
            runtime.to_str().unwrap(),
            "example-app-loader",
            "--window",
        ],
        &variables,
    );
    assert_eq!(output.status.code(), Some(1), "{}", standard_error(&output));
    assert!(
        standard_error(&output)
            .starts_with("spisor-interface ui: the host example-app-loader is not registered"),
        "{}",
        standard_error(&output)
    );
}

#[test]
fn any_word_but_ui_exits_2_with_the_usage_line() {
    let scratch = Scratch::new("other-words");
    let program = program_in(&scratch.0);
    let runtime = runtime_library();
    for arguments in [
        vec!["host", runtime.to_str().unwrap()],
        vec!["host"],
        vec!["draw", runtime.to_str().unwrap()],
        vec![],
        vec!["ui"],
    ] {
        let output = run(&program, &arguments, &[]);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert_eq!(standard_error(&output), USAGE, "{arguments:?}");
        assert_eq!(standard_output(&output), "", "{arguments:?}");
    }
}

#[test]
fn a_runtime_library_that_will_not_load_exits_1_saying_why() {
    let scratch = Scratch::new("no-runtime");
    let program = program_in(&scratch.0);
    let missing = scratch
        .0
        .join("absent")
        .join(support::shared_library_name("runtime"));
    let output = run(&program, &["ui", missing.to_str().unwrap()], &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        standard_error(&output).starts_with("spisor-interface ui: the declaration "),
        "{}",
        standard_error(&output)
    );
}

#[test]
fn navigation_calls_ui_which_answers_well_formed_descriptions_and_refuses_others() {
    let client = RuntimeClient::open_with(
        &runtime_library(),
        &WeivelLibraries {
            core: support::core_library(),
            standard: support::standard_library(),
        },
    )
    .expect("runtime binds");
    let navigation = client.navigation(&[], &Tree::Record(Vec::new()));
    assert!(
        navigation
            .as_ref()
            .is_ok_and(|navigation| navigation.entries.is_empty()),
        "{navigation:?}"
    );
    let no_id = Tree::Record(vec![("version".to_owned(), Tree::Text("1.0.0".to_owned()))]);
    let refused = client.navigation(&[no_id], &Tree::Record(Vec::new()));
    assert!(
        refused
            .as_ref()
            .is_err_and(|why| why.starts_with("navigation answered ")),
        "{refused:?}"
    );
}
