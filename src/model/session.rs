//! A session read from C: the places resolved from the environment, then `ui.session` for them.

use super::{InstallScope, Session, SessionPlugin};
use crate::runtime_client::{Environment, RuntimeClient};

impl Session {
    /// The session of `loader`'s layer, or spisor-host's own with none, in the places `environment` resolves to.
    pub fn read(
        client: &RuntimeClient,
        environment: &[(String, String)],
        loader: Option<&str>,
    ) -> Result<Session, String> {
        let places = client.places(environment)?;
        let answer = client.session(&places, loader, environment)?;
        Ok(Session {
            host: answer.host,
            plugins: answer
                .plugins
                .into_iter()
                .map(|plugin| SessionPlugin {
                    description: plugin.description,
                    config: plugin.config,
                })
                .collect(),
            problems: answer.problems,
            ui_settings: answer.ui,
            plugin_groups: answer.groups,
            install: InstallScope {
                sources: answer.sources,
                portable: places.portable,
                state: places.state,
                cache: places.cache,
                environment: Environment(environment.to_vec()),
                platform: None,
            },
            no_color: answer.no_color,
            loader: answer.loader,
        })
    }
}
