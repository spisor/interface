mod fixture_home;

use fixture_home::{FixtureHome, PLUGIN, client, manifest, tree};
use spisor_interface::model::{Model, Session};
use std::ffi::OsString;

use spisor_interface::runtime_client::{EntryKind, SettingDeclaration, SettingsLayer};
use spisor_interface::theme::ColourDepth;

#[test]
fn the_session_c_answers_holds_the_installed_plugin_its_description_and_its_config_scope() {
    let home = FixtureHome::lay_out("session-read");
    let client = client();
    let session = Session::read(&client, &home.variables, None).expect("the session reads");
    assert_eq!(session.host, "spisor-host");
    let plugin = session
        .plugins
        .iter()
        .find(|plugin| plugin.config.plugin == PLUGIN)
        .unwrap_or_else(|| panic!("the session holds no {PLUGIN}: {session:?}"));
    assert_eq!(plugin.description, tree(&manifest()));
    let mut declared = plugin.config.settings.clone();
    declared.sort_by(|left, right| left.key.cmp(&right.key));
    assert_eq!(
        declared,
        vec![
            SettingDeclaration {
                key: "greeting".to_owned(),
                kind: Some("text".to_owned()),
                layer: SettingsLayer::Default,
            },
            SettingDeclaration {
                key: "loud".to_owned(),
                kind: Some("toggle".to_owned()),
                layer: SettingsLayer::Portable,
            },
            SettingDeclaration {
                key: "token".to_owned(),
                kind: Some("secret".to_owned()),
                layer: SettingsLayer::Default,
            },
        ]
    );
    assert_eq!(plugin.config.home, home.application_home);
    assert_eq!(
        session.install.environment.0, home.variables,
        "an install the session asks for runs in the places it was read in"
    );
}

#[test]
fn a_model_built_over_c_s_session_lists_its_plugin_s_settings_and_actions() {
    let home = FixtureHome::lay_out("session-model");
    let client = client();
    let session = Session::read(&client, &home.variables, None).expect("the session reads");
    let model = Model::open(&client, session).expect("the model opens");
    assert!(
        model
            .navigation
            .iter()
            .any(|entry| entry.kind == EntryKind::Settings
                && entry.plugin.as_deref() == Some(PLUGIN)),
        "{:?}",
        model.navigation
    );
}

#[test]
fn a_loader_that_is_not_registered_is_refused_with_c_s_reason() {
    let home = FixtureHome::lay_out("session-unregistered");
    let client = client();
    let refused = Session::read(&client, &home.variables, Some("claude-code-loader"));
    assert!(
        refused.as_ref().is_err_and(
            |why| why.starts_with("session answered ") && why.contains("claude-code-loader")
        ),
        "{refused:?}"
    );
}

#[test]
fn no_color_is_c_s_answer_counting_only_a_value_that_is_not_empty_and_the_terminal_draws_by_it() {
    let home = FixtureHome::lay_out("session-no-color");
    let client = client();
    let read = |no_color: Option<&str>| {
        let mut environment = home.variables.clone();
        environment.extend(no_color.map(|value| ("NO_COLOR".to_owned(), value.to_owned())));
        Session::read(&client, &environment, None).expect("the session reads")
    };
    let truecolour = |name: &str| (name == "COLORTERM").then(|| OsString::from("truecolor"));
    for (no_color, answered, depth) in [
        (None, false, ColourDepth::TrueColour),
        (Some(""), false, ColourDepth::TrueColour),
        (Some("1"), true, ColourDepth::None),
    ] {
        let session = read(no_color);
        assert_eq!(session.no_color, answered, "NO_COLOR={no_color:?}");
        assert_eq!(
            ColourDepth::of_terminal(session.no_color, truecolour),
            depth,
            "NO_COLOR={no_color:?}"
        );
    }
}
