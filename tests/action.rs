//! A declared action run as a child process runtime's child start owns, never the program, its result or its failure
//! shown on its screen as C answered it.

mod fixture_home;

use fixture_home::{
    ACTION, FAILING_ACTION, FAILURE, FixtureHome, GARBAGE_ACTION, LOADER, NATIVE_PLUGIN, client,
    real_places_snapshot,
};
use spisor_interface::model::{ActionResult, Command, Message, Model, Screen, Session};
use spisor_interface::runtime_client::EntryKind;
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
        failure.starts_with("run_action answered ")
            && failure.contains("could not be read as JSON"),
        "{failure}"
    );
}
