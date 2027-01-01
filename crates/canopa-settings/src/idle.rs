//! Idle on the Power page: the `idle` block of `config.kdl`, and what
//! `canopa-idle`, which follows it, reports.
use crate::{
    file_page::FileModel,
    live::{LiveAction, LiveService, ServiceError},
    registry,
    session::Paths,
    storage::Snapshot,
};
use anyhow::Result;
use canopa_config::{Component, Document, Format, idle::Idle};
use canopa_services::{
    Error, ServiceState, bus,
    idle::{self, State},
};
use futures_util::{FutureExt, StreamExt, future::BoxFuture, stream::BoxStream};
use std::sync::Arc;
use tokio::sync::OnceCell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Until the person resumes.
    Pause,
    Resume,
}

impl LiveAction for Action {
    fn control(&self) -> String {
        "pause".into()
    }
}

#[derive(Clone, Default)]
pub struct IdleService {
    session: Arc<OnceCell<zbus::Connection>>,
}

fn failure(error: Error) -> ServiceError {
    match error {
        Error::Unavailable => ServiceError::Unavailable(String::new()),
        error => ServiceError::Failed(error.to_string()),
    }
}

impl IdleService {
    async fn session(self) -> Result<zbus::Connection, ServiceError> {
        self.session
            .get_or_try_init(bus::session)
            .await
            .cloned()
            .map_err(failure)
    }
}

impl LiveService for IdleService {
    type State = State;
    type Action = Action;

    fn name(&self) -> String {
        fl!("settings-idle")
    }
    fn snapshot(&self) -> BoxFuture<'static, Result<State, ServiceError>> {
        let service = self.clone();
        async move {
            let session = service.session().await?;
            // Whatever keeps it from answering, the service is not there.
            idle::read(&session)
                .await
                .map_err(|_| ServiceError::Unavailable(String::new()))
        }
        .boxed()
    }
    fn updates(&self) -> BoxStream<'static, Result<State, ServiceError>> {
        let service = self.clone();
        async move {
            match service.session().await {
                Ok(session) => idle::watch(session)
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
    fn apply(&self, action: Action) -> BoxFuture<'static, Result<Option<State>, ServiceError>> {
        let service = self.clone();
        async move {
            let session = service.session().await?;
            match action {
                Action::Pause => idle::pause(&session, 0).await,
                Action::Resume => idle::resume(&session).await,
            }
            .map_err(failure)?;
            idle::read(&session).await.map(Some).map_err(failure)
        }
        .boxed()
    }
}

/// The block in `text`, or its defaults.
fn delays(text: &str) -> Result<Idle> {
    if text.trim().is_empty() {
        return Ok(Idle::default());
    }
    let document = Document::parse(text.into(), None, Format::CanopaV1, Component::Idle, "")?;
    Ok(Idle::parse(document.selected())?)
}

fn with_delays(text: &str, idle: &Idle) -> Result<String> {
    let mut document: kdl::KdlDocument = if text.trim().is_empty() {
        "schema-version 1\n".parse()?
    } else {
        text.parse()?
    };
    idle.write(crate::preferences::block(&mut document, "idle")?);
    Ok(document.to_string())
}

impl FileModel for Idle {
    const DOCUMENT: registry::Document = registry::Document::Common;

    fn path(paths: &Paths) -> std::path::PathBuf {
        paths.common()
    }
    fn read(source: &Snapshot) -> Result<Self> {
        delays(&source.text)
    }
    fn fallback() -> Self {
        Self::default()
    }
    /// A running `canopa-idle` follows the file.
    fn write(&self, _: &Paths, source: &Snapshot) -> Result<Snapshot> {
        crate::preferences::save_common(source, &with_delays(&source.text, self)?)
    }
    fn section(text: &str) -> Result<String> {
        delays(text).map(|idle| format!("{idle:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopa_config::idle::Stage;

    #[test]
    fn the_block_is_written_beside_the_rest_of_the_file() {
        assert_eq!(delays("").unwrap(), Idle::default());
        let mut later = Idle::default();
        later.ac[Stage::Lock] = 900;
        let text = "schema-version 1\n// keep\nlockscreen {\n    dim 40\n}\n";
        let set = with_delays(text, &later).unwrap();
        assert_eq!(delays(&set).unwrap(), later);
        assert!(set.contains("// keep") && set.contains("dim 40"), "{set}");
        assert_eq!(delays(&with_delays("", &later).unwrap()).unwrap(), later);
        // Personalization and Widgets keep their sections, so they rebase.
        assert_eq!(
            crate::preferences::common_sections(text).unwrap(),
            crate::preferences::common_sections(&set).unwrap()
        );
        // And their edits leave this one's alone.
        let theirs = set.replace("dim 40", "dim 50");
        assert_eq!(
            Idle::section(&set).unwrap(),
            Idle::section(&theirs).unwrap()
        );
        assert_ne!(Idle::section(&set).unwrap(), Idle::section(text).unwrap());
    }
}
