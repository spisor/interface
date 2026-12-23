//! A declared action run as a child process runtime's child start owns, never the program, its result or its failure
//! shown on its screen as C answered it.

mod fixture_home;

use std::sync::mpsc::Receiver;
use std::time::Duration;

use fixture_home::{
    ACTION, FAILING_ACTION, FAILURE, FixtureHome, GARBAGE_ACTION, HANG_ACTION, LOADER,
    NATIVE_PLUGIN, PATIENCE, client, real_places_snapshot,
};
use spisor_interface::model::{
    ActionResult, Command, ListRequest, Message, Model, Screen, Session,
};
use spisor_interface::runtime_client::{EntryKind, RuntimeClient};
use spisor_interface::work::Actions;
use weivel_rust::host::Tree;

fn action_result(model: &Model) -> Option<ActionResult> {
    let Screen::Action { result, .. } = &model.screen else {
        panic!("not an action screen: {:?}", model.screen);
    };
    result.clone()
}

#[test]
fn the_run_c_is_asked_for_names_the_session_s_host_and_the_places_its_environment_resolves_to() {
    let home = FixtureHome::lay_out_with_actions("action-request");
    let client = client();
    let session = Session::read(&client, &home.variables, Some(LOADER)).expect("the session reads");
    assert_eq!(session.host, LOADER);
    let mut model = Model::open(&client, session).expect("the model opens");
    let entry = model
        .navigation
        .iter()
        .find(|entry| entry.kind == EntryKind::Action && entry.id == ACTION)
        .cloned()
        .unwrap_or_else(|| panic!("no action {ACTION}: {:?}", model.navigation));
    model.update(Message::Open(entry), &client);
    let Command::RunAction(request) = model.update(Message::Run, &client) else {
        panic!("the run asks for no child start: {:?}", model.failure);
    };
    let places = client
        .places(&home.variables)
        .expect("the home's places resolve");
    assert_eq!(
        (
            request.loader.as_str(),
            request.plugin.as_str(),
            request.action.as_str()
        ),
        (LOADER, NATIVE_PLUGIN, ACTION)
    );
    assert_eq!((request.cache, request.state), (places.cache, places.state));
    assert_eq!(request.environment.0, home.variables);
    assert_eq!(request.input, Tree::Record(Vec::new()));
}

#[test]
fn an_action_s_result_is_what_its_child_answered_and_nothing_outside_the_home_is_written() {
    let before = real_places_snapshot();
    let home = FixtureHome::lay_out_with_actions("action-result");
    let client = client();
    let model = home.ran(&client, ACTION);
    assert_eq!(model.pending, None);
    assert_eq!(
        action_result(&model),
        Some(ActionResult::Answered(Tree::Text("hello".to_owned())))
    );
    drop(client);
    assert_eq!(real_places_snapshot(), before);
}

#[test]
fn a_failing_action_shows_what_its_child_wrote_to_standard_error() {
    let home = FixtureHome::lay_out_with_actions("action-failure");
    let client = client();
    let model = home.ran(&client, FAILING_ACTION);
    assert_eq!(
        action_result(&model),
        Some(ActionResult::Failed(FAILURE.to_owned()))
    );
}

#[test]
fn a_run_c_refuses_shows_c_s_reason() {
    let home = FixtureHome::lay_out_with_actions("action-refused");
    let client = client();
    let model = home.ran(&client, GARBAGE_ACTION);
    let Some(ActionResult::Failed(failure)) = action_result(&model) else {
        panic!("a refused run shows no failure: {:?}", model.screen);
    };
    assert!(
        failure.starts_with("the result the action's run wrote could not be read as JSON"),
        "{failure}"
    );
}

/// What `waited` received in time; else the hung action's processes are killed, so the failing test leaves none
/// running, and it fails naming `what`.
fn in_time<T>(home: &FixtureHome, waited: &Receiver<T>, what: &str) -> T {
    waited.recv_timeout(PATIENCE).unwrap_or_else(|_| {
        drop(home.hung_processes());
        panic!("{what} did not happen in time")
    })
}

fn answered(home: &FixtureHome, run: &Receiver<Message>) -> Message {
    in_time(home, run, "the run's answer once its cancel was requested")
}

fn assert_cancelled(model: &Model) {
    assert_eq!(model.pending, None);
    let Some(ActionResult::Cancelled(said)) = action_result(model) else {
        panic!("the run shows no cancel: {:?}", model.screen);
    };
    assert!(said.contains("cancelled"), "{said}");
}

fn results_left(home: &FixtureHome, client: &RuntimeClient) -> usize {
    let state = client
        .places(&home.variables)
        .expect("the places resolve")
        .state;
    std::fs::read_dir(std::path::Path::new(&state).join("results"))
        .map(|entries| entries.count())
        .unwrap_or(0)
}

#[test]
fn a_user_s_cancel_stops_a_hung_action_and_everything_it_started_and_shows_it_was_cancelled() {
    let home = FixtureHome::lay_out_with_actions("action-cancel");
    let client = client();
    let actions = Actions::default();
    let (mut model, request) = home.running(&client, HANG_ACTION);
    let run = home.run_on_a_worker(&request, &actions);
    let hung = home.hung_processes();
    assert_eq!(
        model.update(Message::Cancel, &client),
        Command::CancelAction
    );
    assert!(
        model.pending.is_some(),
        "the run is pending until it answers"
    );
    actions.cancel_all();
    model.update(answered(&home, &run), &client);
    assert_cancelled(&model);
    assert!(hung.all_stopped(), "still running: {:?}", hung.0);
}

/// `actions`' stop_all on a thread of its own, its return sent on the receiver, so a stop that never returns fails the
/// test rather than hanging it.
fn stopping_all(actions: &Actions) -> Receiver<()> {
    let (sender, stopped) = std::sync::mpsc::channel();
    let actions = actions.clone();
    std::thread::spawn(move || {
        actions.stop_all();
        let _ = sender.send(());
    });
    stopped
}

#[test]
fn quitting_stops_every_running_action_before_it_returns() {
    let home = FixtureHome::lay_out_with_actions("action-quit");
    let client = client();
    let actions = Actions::default();
    let (mut model, request) = home.running(&client, HANG_ACTION);
    let run = home.run_on_a_worker(&request, &actions);
    let hung = home.hung_processes();
    in_time(&home, &stopping_all(&actions), "the quit's return");
    assert!(hung.all_stopped(), "still running: {:?}", hung.0);
    assert_eq!(results_left(&home, &client), 0);
    model.update(answered(&home, &run), &client);
    assert_cancelled(&model);
}

#[test]
fn quitting_waits_for_a_run_whose_worker_has_not_started_it_yet() {
    let home = FixtureHome::lay_out_with_actions("action-quit-early");
    let client = client();
    let actions = Actions::default();
    let (mut model, request) = home.running(&client, HANG_ACTION);
    let started = actions.start();
    let stopped = stopping_all(&actions);
    assert!(
        stopped.recv_timeout(Duration::from_millis(500)).is_err(),
        "the quit returned before the run answered"
    );
    let worker = home.worker();
    let (sender, run) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(worker.action_finished(&request, started));
    });
    in_time(&home, &stopped, "the quit's return");
    model.update(answered(&home, &run), &client);
    assert_cancelled(&model);
}

#[test]
fn a_cancel_requested_before_the_child_starts_stops_it_as_it_starts() {
    let home = FixtureHome::lay_out_with_actions("action-cancel-early");
    let client = client();
    let actions = Actions::default();
    let (mut model, request) = home.running(&client, HANG_ACTION);
    let started = actions.start();
    actions.cancel_all();
    let worker = home.worker();
    let (sender, run) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(worker.action_finished(&request, started));
    });
    model.update(answered(&home, &run), &client);
    assert_cancelled(&model);
}

#[test]
fn a_cancel_with_nothing_running_is_refused() {
    let home = FixtureHome::lay_out_with_actions("action-cancel-idle");
    let client = client();
    let mut model = home.ran(&client, ACTION);
    assert_eq!(model.update(Message::Cancel, &client), Command::None);
    assert!(
        model
            .failure
            .as_deref()
            .is_some_and(|failure| failure.contains("no action is running")),
        "{:?}",
        model.failure
    );
}

#[test]
fn a_run_whose_worker_never_starts_it_does_not_hold_up_a_quit() {
    let home = FixtureHome::lay_out_with_actions("action-never-started");
    let actions = Actions::default();
    drop(actions.start());
    in_time(&home, &stopping_all(&actions), "the quit's return");
}

/// A quit already waiting on `held`, a run no worker has answered yet, so it keeps waiting while the test goes on.
fn quitting_while_held(actions: &Actions) -> Receiver<()> {
    let stopped = stopping_all(actions);
    assert!(
        stopped.recv_timeout(Duration::from_millis(300)).is_err(),
        "the quit returned while a run was unanswered"
    );
    stopped
}

#[test]
fn an_action_started_while_quitting_is_cancelled_as_its_child_starts() {
    let home = FixtureHome::lay_out_with_actions("action-started-quitting");
    let client = client();
    let actions = Actions::default();
    let held = actions.start();
    let stopped = quitting_while_held(&actions);
    let (mut model, request) = home.running(&client, HANG_ACTION);
    let run = home.run_on_a_worker(&request, &actions);
    model.update(answered(&home, &run), &client);
    assert_cancelled(&model);
    drop(held);
    in_time(&home, &stopped, "the quit's return");
}

#[test]
fn quitting_waits_for_an_action_started_after_it_began() {
    let home = FixtureHome::lay_out_with_actions("action-started-later");
    let actions = Actions::default();
    let held = actions.start();
    let stopped = quitting_while_held(&actions);
    let later = actions.start();
    drop(held);
    assert!(
        stopped.recv_timeout(Duration::from_millis(500)).is_err(),
        "the quit returned while a run started after it was unanswered"
    );
    drop(later);
    in_time(&home, &stopped, "the quit's return");
}

#[test]
fn a_provider_that_lists_nothing_in_time_is_stopped_and_said_to_be_silent() {
    let home = FixtureHome::lay_out_with_actions("action-silent-provider");
    let client = client();
    let (_, run) = home.running(&client, HANG_ACTION);
    let request = ListRequest { round: 3, run };
    let actions = Actions::default();
    let answered = home
        .worker()
        .listed_within(&request, actions.start(), Duration::from_secs(2));
    assert_eq!(
        answered,
        Message::Listed {
            plugin: request.run.plugin.clone(),
            round: 3,
            result: ActionResult::Failed("it gave no answer within 2 seconds".to_owned()),
        }
    );
    assert!(home.hung_processes().all_stopped());
}
