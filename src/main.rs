use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(spisor_interface::command_line::main(
        std::env::args_os().skip(1).collect(),
    ))
}
