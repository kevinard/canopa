//! The shell's side of an open provider panel: built in, or drawn by an
//! external process.
use canopa_panel_protocol::{
    ProtocolError,
    v5::{FormEvent, HostMessage},
};
use canopa_shell::panels::{Link, Published};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

use crate::config::{Config, ConfiguredCommand, ModuleConfig, PanelProviderConfig};
use crate::surface::panel::ExternalPanelDocument;

pub(crate) mod process;
mod v5;

/// One opening of a panel. It lives from the panel's first content until the
/// panel closes; the link behind it may outlive it.
#[derive(Clone)]
pub struct ExternalPanelSessionHandle {
    link: Link,
    /// What the panel last read; new content is what differs from it.
    content: Arc<Mutex<watch::Receiver<Published>>>,
    session: v5::Session,
    closed: Arc<watch::Sender<bool>>,
}

impl std::fmt::Debug for ExternalPanelSessionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExternalPanelSessionHandle")
            .finish_non_exhaustive()
    }
}

impl ExternalPanelSessionHandle {
    pub(crate) fn open(session_id: String, link: Link) -> Self {
        // Fails only when the owner has gone, which reading says better.
        let _ = link.send(HostMessage::open());
        Self {
            content: Arc::new(Mutex::new(link.content())),
            link,
            session: v5::Session::new(session_id),
            closed: Default::default(),
        }
    }

    /// The content published since the last call, if any.
    pub(crate) fn take_content(&self) -> Option<Result<ExternalPanelDocument, ProtocolError>> {
        let mut content = self.content.lock().unwrap();
        let published = content.borrow_and_update();
        if !published.has_changed() {
            return self
                .link
                .is_closed()
                .then(|| Err(ProtocolError::Io("the panel has stopped".into())));
        }
        match &*published {
            Published::Waiting => None,
            Published::Content(frame) => Some(self.session.show(frame)),
            Published::Failed(reason) => Some(Err(ProtocolError::Io(reason.clone()))),
        }
    }

    /// Wait for something to [take](Self::take_content); `false` once closed.
    pub(crate) async fn changed(&self) -> bool {
        let mut content = self.content.lock().unwrap().clone();
        let mut closed = self.closed.subscribe();
        tokio::select! {
            _ = closed.wait_for(|closed| *closed) => false,
            _ = content.changed() => true,
        }
    }

    /// Wait for new content; `None` once closed.
    pub(crate) async fn next_content(
        &self,
    ) -> Option<Result<ExternalPanelDocument, ProtocolError>> {
        while self.changed().await {
            if let Some(content) = self.take_content() {
                return Some(content);
            }
        }
        None
    }

    /// Send typed text; `false` when its field no longer accepts it.
    pub(crate) fn submit_rich_input(&self, action_id: &str) -> Result<bool, ProtocolError> {
        let Some(message) = self.session.submission(action_id) else {
            return Ok(false);
        };
        self.send(message)?;
        Ok(true)
    }

    pub(crate) fn send_event(
        &self,
        event: FormEvent,
        activation_token: Option<String>,
    ) -> Result<(), ProtocolError> {
        match self.session.event(event, activation_token)? {
            Some(message) => self.send(message),
            None => Ok(()),
        }
    }

    fn send(&self, message: HostMessage) -> Result<(), ProtocolError> {
        if *self.closed.borrow() {
            return Err(ProtocolError::Io("the panel is closed".into()));
        }
        self.link.send(message)
    }

    pub(crate) fn requests_activation(&self, event: &FormEvent) -> bool {
        !*self.closed.borrow() && self.session.requests_activation(event)
    }

    pub(crate) fn input_fits(&self, event: &FormEvent) -> bool {
        self.session.input_fits(event)
    }

    pub(crate) fn close(&self) {
        if !self.closed.send_replace(true) {
            let _ = self.link.send(HostMessage::close());
        }
    }
}

pub(crate) fn next_session_id() -> String {
    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("external-panel-{id}")
}

/// Where a panel opened by name comes from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PanelSource<'a> {
    /// A command under `panel-providers`.
    Provider(&'a PanelProviderConfig),
    /// The process of a streaming module.
    Module(&'a ModuleConfig, &'a ConfiguredCommand),
    /// The shell itself.
    Builtin,
}

/// Every panel that can be opened by name. A configured provider comes before
/// a module, and both before a built-in panel.
#[derive(Clone, Copy)]
pub(crate) struct PanelCatalog<'a>(&'a Config);

impl<'a> PanelCatalog<'a> {
    pub(crate) fn new(config: &'a Config) -> Self {
        Self(config)
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        self.resolve(name).is_some()
    }

    pub(crate) fn resolve(&self, name: &str) -> Option<PanelSource<'a>> {
        let Self(config) = self;
        if let Some(provider) = config.panel_providers.iter().find(|it| it.name == name) {
            return Some(PanelSource::Provider(provider));
        }
        if let Some(module) = config.modules.iter().find(|module| module.name == name)
            && let Some(command) = module.params.streaming_command()
        {
            return Some(PanelSource::Module(module, command));
        }
        canopa_shell::panels::NAMES
            .contains(&name)
            .then_some(PanelSource::Builtin)
    }
}

/// A program installed beside the shell, or found on `PATH`.
pub(crate) fn companion_binary(binary_name: &str) -> String {
    match std::env::current_exe() {
        Ok(current_exe) => {
            resolve_companion_binary(binary_name, &current_exe, |path| path.is_file())
        }
        Err(_) => binary_name.to_string(),
    }
}

fn resolve_companion_binary(
    binary_name: &str,
    current_exe: &std::path::Path,
    exists: impl Fn(&std::path::Path) -> bool,
) -> String {
    if let Some(parent) = current_exe.parent() {
        let sibling = parent.join(binary_name);
        if exists(&sibling) {
            return sibling.to_string_lossy().into_owned();
        }
    }
    binary_name.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopa_panel_protocol::v5::{Content, FormContent, FormElement};
    use canopa_shell::panels::link;

    fn form(text: &str) -> Content {
        Content::Form(FormContent {
            elements: vec![FormElement::Text { text: text.into() }],
        })
    }

    #[tokio::test]
    async fn a_panel_with_content_opens_with_it_and_follows_changes() {
        let (link, mut host) = link();
        host.publish(form("ready"));
        let handle = ExternalPanelSessionHandle::open("session-1".into(), link.clone());
        let shown = handle.take_content().unwrap().unwrap();
        assert_eq!(
            shown.elements(),
            [FormElement::Text {
                text: "ready".into()
            }]
        );
        assert!(handle.take_content().is_none(), "nothing new");
        host.publish(form("changed"));
        assert!(handle.changed().await);
        assert!(handle.take_content().unwrap().is_ok());

        host.fail("it broke".into());
        assert!(handle.take_content().unwrap().is_err());
        assert!(
            handle.take_content().is_none(),
            "told once while its owner runs"
        );
        drop(host);
        assert!(handle.changed().await);
        assert!(
            handle.take_content().unwrap().is_err(),
            "the owner has gone"
        );
    }

    #[tokio::test]
    async fn closing_tells_the_owner_once_and_ends_the_wait() {
        let (link, mut host) = link();
        let handle = ExternalPanelSessionHandle::open("session-1".into(), link.clone());
        let waiting = handle.clone();
        let first = tokio::spawn(async move { waiting.next_content().await.is_none() });
        handle.close();
        handle.close();
        assert!(first.await.unwrap());
        drop((handle, link));
        assert_eq!(host.message().await, Some(HostMessage::open()));
        assert_eq!(host.message().await, Some(HostMessage::close()));
        assert_eq!(host.message().await, None);
    }

    #[test]
    fn a_companion_beside_the_shell_comes_before_the_path() {
        let current_exe = std::path::Path::new("/opt/canopa/canopa-shell");
        let sibling = std::path::Path::new("/opt/canopa/canopa-notify");
        assert_eq!(
            resolve_companion_binary("canopa-notify", current_exe, |path| path == sibling),
            "/opt/canopa/canopa-notify"
        );
        assert_eq!(
            resolve_companion_binary("canopa-notify", current_exe, |_| false),
            "canopa-notify"
        );
    }

    #[test]
    fn a_configured_provider_comes_before_a_module_and_a_builtin_panel() {
        let command = |name: &str| ConfiguredCommand::argv_for_test(name, Vec::new());
        let mut config = Config {
            modules: vec![crate::config::streaming_module_for_test(
                "wifi",
                command("module"),
            )],
            ..Config::default()
        };
        let catalog = PanelCatalog::new(&config);
        let Some(PanelSource::Module(_, module)) = catalog.resolve("wifi") else {
            panic!("the module's panel")
        };
        assert_eq!(module, &command("module"));
        assert_eq!(catalog.resolve("audio"), Some(PanelSource::Builtin));
        assert!(!catalog.contains("missing"));
        config.panel_providers.push(PanelProviderConfig {
            name: "wifi".into(),
            command: command("provider"),
        });
        assert!(matches!(
            PanelCatalog::new(&config).resolve("wifi"),
            Some(PanelSource::Provider(provider)) if provider.command == command("provider")
        ));
    }
}
