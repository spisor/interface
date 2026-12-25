//! A terminal's signal stops every running action before the interface ends. The test has a file of its own, since a
//! process takes the signal handling once.

mod fixture_home;

use std::sync::mpsc::channel;

use fixture_home::{FixtureHome, HANG_ACTION, PATIENCE, client};
use spisor_interface::model::{ActionResult, Message};
use spisor_interface::terminal::stop_actions_on_signal;
use spisor_interface::work::Actions;

#[cfg(unix)]
fn signal_this_process() {
    let sent = std::process::Command::new("kill")
        .args(["-TERM", &std::process::id().to_string()])
        .status()
        .expect("kill runs");
    assert!(sent.success());
}

/// The console calls its routine on a thread of its own, as this does.
#[cfg(windows)]
fn signal_this_process() {
    use windows_sys::Win32::System::Console::CTRL_CLOSE_EVENT;
    let (sender, handled) = channel();
    std::thread::spawn(move || {
        let _ = sender.send(terminal_pages::signals::console_event(CTRL_CLOSE_EVENT));
    });
    assert_eq!(
        handled
            .recv_timeout(PATIENCE)
            .expect("the routine returned"),
        0,
        "the console's own handling still ends the process"
    );
}

#[test]
fn a_terminal_signal_stops_every_running_action_before_the_interface_ends() {
    let home = FixtureHome::lay_out_with_actions("terminal-signal");
    let client = client();
    let actions = Actions::default();
    let (mut model, request) = home.running(&client, HANG_ACTION);
    let run = home.run_on_a_worker(&request, &actions);
    let hung = home.hung_processes();
    let (ended, signalled) = channel();
    let _signals = stop_actions_on_signal(actions.clone(), move |_signal| {
        let _ = ended.send(());
    })
    .expect("the signals are taken");
    signal_this_process();
    if signalled.recv_timeout(PATIENCE).is_err() {
        drop(hung);
        panic!("the interface did not end once its actions were stopped");
    }
    assert!(hung.all_stopped(), "still running: {:?}", hung.0);
    let finished = run.recv_timeout(PATIENCE).expect("the run answered");
    assert!(
        matches!(&finished, Message::Finished(ActionResult::Cancelled(_))),
        "{finished:?}"
    );
    model.update(finished, &client);
    assert_eq!(model.pending, None);
}
