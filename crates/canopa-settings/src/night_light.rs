//! Night light on the Displays page: the `night-light` block of `config.kdl`,
//! and what `canopa-night-light`, which follows it, reports.
use crate::{
    live::{LiveAction, LiveService, ServiceError},
    session::Paths,
    storage::Snapshot,
};
use anyhow::Result;
use canopa_config::{Component, Document, Format, night_light::NightLight as Policy};
use canopa_services::{
    Error, ServiceState, bus,
    night_light::{self, NightLight},
};
use futures_util::{FutureExt, StreamExt, future::BoxFuture, stream::BoxStream};
use std::sync::Arc;
use tokio::sync::OnceCell;

/// Show this temperature in kelvin for a few seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preview(pub u16);

impl LiveAction for Preview {
    fn control(&self) -> String {
        "temperature".into()
    }
}

#[derive(Clone, Default)]
pub struct NightLightService {
    session: Arc<OnceCell<zbus::Connection>>,
}

fn failure(error: Error) -> ServiceError {
    match error {
        Error::Unavailable => ServiceError::Unavailable(String::new()),
        error => ServiceError::Failed(error.to_string()),
    }
}

impl NightLightService {
    /// The service on an existing connection (tests).
    pub fn with(session: zbus::Connection) -> Self {
        Self {
            session: Arc::new(OnceCell::new_with(Some(session))),
        }
    }
    async fn session(self) -> Result<zbus::Connection, ServiceError> {
        self.session
            .get_or_try_init(bus::session)
            .await
            .cloned()
            .map_err(failure)
    }
}

impl LiveService for NightLightService {
    type State = NightLight;
    type Action = Preview;

    fn name(&self) -> String {
        fl!("settings-night-light")
    }
    fn snapshot(&self) -> BoxFuture<'static, Result<NightLight, ServiceError>> {
        let service = self.clone();
        async move {
            let session = service.session().await?;
            // Whatever keeps it from answering, Night light is not there.
            night_light::read(&session)
                .await
                .map_err(|_| ServiceError::Unavailable(String::new()))
        }
        .boxed()
    }
    fn updates(&self) -> BoxStream<'static, Result<NightLight, ServiceError>> {
        let service = self.clone();
        async move {
            match service.session().await {
                Ok(session) => night_light::watch(session)
                    .map(|state| match state {
                        ServiceState::Available(state) => Ok(state),
                        ServiceState::Unavailable => Err(ServiceError::Unavailable(String::new())),
                    })
                    .boxed(),
                Err(error) => futures_util::stream::iter([Err(error)]).boxed(),
            }
        }
        .flatten_stream()
        .boxed()
    }
    fn apply(
        &self,
        Preview(kelvin): Preview,
    ) -> BoxFuture<'static, Result<Option<NightLight>, ServiceError>> {
        let service = self.clone();
        async move {
            let session = service.session().await?;
            night_light::preview(&session, kelvin.into())
                .await
                .map_err(failure)?;
            Ok(None)
        }
        .boxed()
    }
}

/// The block in `text`, or its defaults.
pub fn policy(text: &str) -> Result<Policy> {
    if text.trim().is_empty() {
        return Ok(Policy::default());
    }
    let document = Document::parse(
        text.into(),
        None,
        Format::CanopaV1,
        Component::NightLight,
        "",
    )?;
    Ok(Policy::parse(document.selected())?)
}

fn with_policy(text: &str, policy: &Policy) -> Result<String> {
    let mut document: kdl::KdlDocument = if text.trim().is_empty() {
        "schema-version 1\n".parse()?
    } else {
        text.parse()?
    };
    policy.write(crate::preferences::block(&mut document, "night-light")?);
    Ok(document.to_string())
}

/// Validate and save `config.kdl`, which `canopa-night-light` follows. Returns
/// the replaced and the saved versions, for the pages that share the file.
pub fn set_policy(paths: &Paths, policy: Policy) -> Result<(Snapshot, Snapshot)> {
    let source = Snapshot::load(paths.common())?;
    let text = with_policy(&source.text, &policy)?;
    let saved = crate::preferences::save_common(&source, &text)?;
    Ok((source, saved))
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopa_config::night_light::{Schedule, Time};

    #[test]
    fn the_block_is_written_beside_the_rest_of_the_file() {
        assert_eq!(policy("").unwrap(), Policy::default());
        let evening = Policy {
            schedule: Schedule::Times,
            from: Time::new(22, 30).unwrap(),
            ..Policy::default()
        };
        let text = "schema-version 1\n// keep\nlockscreen {\n    dim 40\n}\n";
        let set = with_policy(text, &evening).unwrap();
        assert_eq!(policy(&set).unwrap(), evening);
        assert!(set.contains("// keep") && set.contains("dim 40"), "{set}");
        assert!(!set.contains("temperature"), "a default: {set}");
        // Back to the defaults, the values it wrote are replaced.
        let back = with_policy(&set, &Policy::default()).unwrap();
        assert_eq!(policy(&back).unwrap(), Policy::default());
        assert_eq!(
            policy(&with_policy("", &evening).unwrap()).unwrap(),
            evening
        );
        assert!(policy("schema-version 1\nnight-light { temperature 90; }\n").is_err());
        // Personalization and Widgets keep their sections, so they rebase.
        assert_eq!(
            crate::preferences::common_sections(text).unwrap(),
            crate::preferences::common_sections(&set).unwrap()
        );
    }
}
