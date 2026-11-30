//! The terminal's own handling of a running action: the user's cancel requests it, and a quit returns only once it
//! was stopped.

mod fixture_home;

use std::sync::mpsc::{Receiver, channel};

use fixture_home::{FixtureHome, HANG_ACTION, PATIENCE, client};
use spisor_interface::model::{ActionResult, Command, Message};
use spisor_interface::terminal::{Work, run_until_quit};
use spisor_interface::work::Actions;

fn work_in(home: &FixtureHome) -> (Work, Receiver<Message>) {
    let (sender, receiver) = channel();
    let work = Work {
        worker: home.worker(),
        sender,
        actions: Actions::default(),
    };
    (work, receiver)
}

#[test]
fn the_terminal_requests_a_running_action_s_cancel_when_the_user_cancels_it() {
    let home = FixtureHome::lay_out_with_actions("terminal-cancel");
    let client = client();
    let (model, request) = home.running(&client, HANG_ACTION);
    let (work, receiver) = work_in(&home);
    work.take(Command::RunAction(request), &model);
    let hung = home.hung_processes();
    work.take(Command::CancelAction, &model);
    let finished = receiver
        .recv_timeout(PATIENCE)
        .expect("the run answered once the terminal took the cancel");
    assert!(
        matches!(&finished, Message::Finished(ActionResult::Cancelled(_))),
        "{finished:?}"
    );
    assert!(hung.all_stopped(), "still running: {:?}", hung.0);
}

#[test]
fn the_terminal_s_quit_returns_only_once_a_running_action_was_stopped() {
    let home = FixtureHome::lay_out_with_actions("terminal-quit");
    let client = client();
    let (model, request) = home.running(&client, HANG_ACTION);
    let (work, _receiver) = work_in(&home);
    work.take(Command::RunAction(request), &model);
    let hung = home.hung_processes();
    let (quit, quitted) = channel();
    std::thread::spawn(move || {
        run_until_quit(&work, || ());
        let _ = quit.send(());
    });
    quitted.recv_timeout(PATIENCE).expect("the quit returned");
    assert!(hung.all_stopped(), "still running: {:?}", hung.0);
}
