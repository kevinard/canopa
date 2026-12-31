//! The two ends of a panel: the content its owner publishes and the events
//! the shell sends back, as `canopa-v5` messages without a transport.
//!
//! The owner holds a [`Host`] and runs on its own task: a built-in panel from
//! `crate::panels`, or the pump of an external process. The shell keeps the
//! [`Link`] for as long as something can open the panel, so its content is
//! there before it is needed. Dropping either end stops the other.
//!
//! These types carry passwords and pairing codes, typed and shown, so none of
//! them implements `Debug` outside tests.
use crate::external_panel::canopa_images::{self, PreparedAssets};
use canopa_panel_protocol::{
    InteractionEvent, InteractionTarget, PanelInput, ProtocolError,
    v5::{Content, FormEvent, HostMessage, Interaction, Response, Session, Update},
};
use std::sync::Arc;
use tokio::sync::{mpsc, watch};

/// What a panel shows now.
#[derive(Clone, Default)]
#[cfg_attr(test, derive(Debug))]
pub enum Published {
    /// Nothing yet: its owner is starting.
    #[default]
    Waiting,
    Content(Arc<Frame>),
    /// Its owner stopped or misbehaved, and why.
    Failed(String),
}

/// One response with its pictures decoded, ready to draw.
#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub struct Frame {
    pub response: Response,
    pub assets: PreparedAssets,
    /// The revision that opened the field a rich panel shows. The shell may
    /// skip frames, and what was typed belongs to a field only while it stays
    /// open in every one of them.
    pub input_since: Option<u64>,
}

/// The shell's end.
#[derive(Clone)]
pub struct Link {
    events: mpsc::UnboundedSender<HostMessage>,
    content: watch::Receiver<Published>,
}

impl Link {
    pub fn send(&self, message: HostMessage) -> Result<(), ProtocolError> {
        self.events
            .send(message)
            .map_err(|_| ProtocolError::Io("the panel has stopped".into()))
    }

    pub fn content(&self) -> watch::Receiver<Published> {
        self.content.clone()
    }

    /// Whether the owner has gone, so that the panel needs a new link.
    pub fn is_closed(&self) -> bool {
        self.events.is_closed()
    }
}

/// The owner's end.
pub struct Host {
    session: Session,
    revision: u64,
    input: Option<OpenInput>,
    /// The content installed last, unless an event arrived since: an answer
    /// is published even when it repeats what is shown.
    settled: Option<Content>,
    events: mpsc::UnboundedReceiver<HostMessage>,
    content: watch::Sender<Published>,
    decoding: Option<tokio::task::JoinHandle<()>>,
}

/// The field a rich panel shows, and the revision that opened it. A panel
/// shows at most one at a time.
struct OpenInput {
    item: String,
    field: PanelInput,
    since: u64,
}

/// What the person did with a panel.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub enum Event {
    Open,
    Close,
    Form(FormEvent),
    Rich {
        event: InteractionEvent,
        /// For an action that asked for one.
        activation_token: Option<String>,
    },
}

impl Event {
    /// The item, action key and value of an action on an item.
    pub(super) fn item(&self) -> Option<(&str, &str, Option<&str>)> {
        let Self::Rich {
            event:
                InteractionEvent::Invoke {
                    target: InteractionTarget::Item { id },
                    action_key,
                    value,
                },
            ..
        } = self
        else {
            return None;
        };
        Some((id, action_key, value.as_deref()))
    }
}

pub fn link() -> (Link, Host) {
    let (events_tx, events) = mpsc::unbounded_channel();
    let (content, content_rx) = watch::channel(Published::Waiting);
    (
        Link {
            events: events_tx,
            content: content_rx,
        },
        Host {
            session: Session::default(),
            revision: 0,
            input: None,
            settled: None,
            events,
            content,
            decoding: None,
        },
    )
}

impl Host {
    /// Show `content`. Content that repeats what is shown is not published
    /// again, so the actions on screen stay valid.
    pub fn publish(&mut self, content: impl Into<Content>) {
        let content = content.into();
        if self.settled.as_ref() == Some(&content) {
            return;
        }
        match self.session.replace(content.clone(), Update::Replace) {
            Ok(response) => {
                self.settled = Some(content);
                self.show(response);
            }
            Err(error) => self.fail(error.to_string()),
        }
    }

    /// Show a response whose revision its owner already manages. An error is
    /// a revision that does not follow the last one.
    pub fn relay(&mut self, response: Response) -> Result<(), ProtocolError> {
        self.session.observe(response.clone())?;
        self.show(response);
        Ok(())
    }

    /// Pictures are decoded first, off this task.
    fn show(&mut self, response: Response) {
        self.stop_decoding();
        self.revision = response.revision;
        self.input = self.open_input(&response);
        let input_since = self.input.as_ref().map(|open| open.since);
        let pictures = match &response.content {
            Content::Rich(content) => canopa_images::References::of(content),
            Content::Form(_) => Default::default(),
        };
        let frame = move |assets| {
            Published::Content(Arc::new(Frame {
                response,
                assets,
                input_since,
            }))
        };
        if pictures.is_empty() {
            self.content.send_replace(frame(PreparedAssets::default()));
            return;
        }
        let content = self.content.clone();
        self.decoding = Some(tokio::spawn(async move {
            content.send_replace(frame(pictures.decode().await));
        }));
    }

    pub fn fail(&mut self, reason: String) {
        self.stop_decoding();
        self.settled = None;
        self.content.send_replace(Published::Failed(reason));
    }

    /// Forget what is shown, as a restarted owner has nothing to show yet and
    /// numbers its revisions anew.
    pub fn restart(&mut self) {
        self.stop_decoding();
        self.session = Session::default();
        self.revision = 0;
        self.input = None;
        self.settled = None;
        self.content.send_replace(Published::Waiting);
    }

    fn stop_decoding(&mut self) {
        if let Some(decoding) = self.decoding.take() {
            decoding.abort();
        }
    }

    /// The next message, or `None` once the shell drops the panel.
    /// Cancelling it loses nothing.
    pub async fn message(&mut self) -> Option<HostMessage> {
        self.events.recv().await
    }

    /// The next event that is valid for what [`publish`](Self::publish)
    /// showed last, or `None` once the shell drops the panel. Cancelling it
    /// loses nothing.
    pub async fn next(&mut self) -> Option<Event> {
        loop {
            let message = self.message().await?;
            if let Some(event) = self.accept(message) {
                return Some(event);
            }
        }
    }

    /// An event that already waits.
    pub(super) fn try_next(&mut self) -> Option<Event> {
        loop {
            let message = self.events.try_recv().ok()?;
            if let Some(event) = self.accept(message) {
                return Some(event);
            }
        }
    }

    fn accept(&mut self, message: HostMessage) -> Option<Event> {
        if !self.session.accepts(&message) && !self.crosses_revision(&message) {
            return None;
        }
        match message {
            HostMessage::Open { .. } => Some(Event::Open),
            HostMessage::Close { .. } => Some(Event::Close),
            HostMessage::Event {
                interaction,
                activation_token,
                ..
            } => {
                self.settled = None;
                Some(match interaction {
                    Interaction::Form(event) => Event::Form(event),
                    Interaction::Rich(event) => Event::Rich {
                        event,
                        activation_token,
                    },
                })
            }
        }
    }

    /// Whether a submission was sent just before the shell read the current
    /// revision. Only one to a field that stayed open can cross that gap.
    fn crosses_revision(&self, message: &HostMessage) -> bool {
        let HostMessage::Event {
            revision,
            interaction:
                Interaction::Rich(InteractionEvent::Invoke {
                    target: InteractionTarget::Item { id },
                    action_key,
                    value: Some(value),
                }),
            activation_token: None,
            ..
        } = message
        else {
            return false;
        };
        self.input.as_ref().is_some_and(|open| {
            (open.since..self.revision).contains(revision)
                && open.item == *id
                && open.field.key == *action_key
                && open.field.accepts(value)
        })
    }

    fn open_input(&self, response: &Response) -> Option<OpenInput> {
        let Content::Rich(content) = &response.content else {
            return None;
        };
        content
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .find_map(|item| {
                let field = item.input.as_ref()?;
                let since = self
                    .input
                    .as_ref()
                    .filter(|open| open.item == item.id && open.field.key == field.key)
                    .map_or(response.revision, |open| open.since);
                Some(OpenInput {
                    item: item.id.clone(),
                    field: field.clone(),
                    since,
                })
            })
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop_decoding();
    }
}

/// What tests read and send as the shell does.
#[cfg(test)]
pub(super) mod testing {
    use super::*;
    use canopa_panel_protocol::PanelContent;
    use std::time::Duration;

    pub struct Shell {
        link: Link,
        content: watch::Receiver<Published>,
    }

    impl Shell {
        pub fn new(link: Link) -> Self {
            Self {
                content: link.content(),
                link,
            }
        }

        /// The first content shown from now on that `wanted` accepts.
        pub async fn shown(&mut self, wanted: impl Fn(&Content) -> bool) -> Response {
            tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    if let Published::Content(frame) = &*self.content.borrow_and_update()
                        && wanted(&frame.response.content)
                    {
                        return frame.response.clone();
                    }
                    self.content.changed().await.expect("the panel stopped");
                }
            })
            .await
            .unwrap_or_else(|_| panic!("the panel shows {:?}", self.content.borrow()))
        }

        pub async fn rich(
            &mut self,
            wanted: impl Fn(&PanelContent) -> bool,
        ) -> (u64, PanelContent) {
            let response = self
                .shown(|content| matches!(content, Content::Rich(content) if wanted(content)))
                .await;
            let Content::Rich(content) = response.content else {
                unreachable!()
            };
            (response.revision, content)
        }

        pub fn open(&self) {
            self.link.send(HostMessage::open()).unwrap();
        }

        pub fn close(&self) {
            self.link.send(HostMessage::close()).unwrap();
        }

        pub fn interact(&self, revision: u64, interaction: Interaction) {
            self.link
                .send(HostMessage::event(revision, interaction))
                .unwrap();
        }

        pub fn invoke(
            &self,
            revision: u64,
            target: InteractionTarget,
            key: &str,
            value: Option<&str>,
        ) {
            self.interact(
                revision,
                Interaction::Rich(InteractionEvent::Invoke {
                    target,
                    action_key: key.into(),
                    value: value.map(Into::into),
                }),
            );
        }

        pub fn item(&self, revision: u64, id: &str, key: &str, value: Option<&str>) {
            self.invoke(
                revision,
                InteractionTarget::Item { id: id.into() },
                key,
                value,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{testing::Shell, *};
    use canopa_panel_protocol::{PanelAction, PanelContent, PanelItem, PanelSection};

    fn row(input: Option<PanelInput>) -> PanelContent {
        let mut content = PanelContent::new("Wi-Fi");
        content.sections.push(PanelSection {
            id: "networks".into(),
            title: String::new(),
            icon: None,
            controls: Vec::new(),
            items: vec![PanelItem {
                id: "home".into(),
                title: "Home".into(),
                actions: vec![PanelAction::new("connect", "Connect")],
                input,
                ..Default::default()
            }],
        });
        content
    }

    #[tokio::test]
    async fn a_field_that_stays_open_takes_a_submission_from_an_earlier_revision() {
        let (link, mut host) = link();
        let mut shell = Shell::new(link);
        let field = PanelInput {
            key: "password".into(),
            label: "Password".into(),
            min_bytes: 8,
            max_bytes: 64,
            ..Default::default()
        };
        host.publish(row(Some(field.clone())));
        let (first, _) = shell.rich(|_| true).await;
        let refused = PanelInput {
            error: Some("Out of range".into()),
            ..field
        };
        host.publish(row(Some(refused.clone())));
        shell.item(first, "home", "password", Some("short"));
        shell.item(first, "home", "password", Some("test-password"));
        assert_eq!(
            host.next().await.unwrap().item(),
            Some(("home", "password", Some("test-password")))
        );
        // Closed in between: what was typed belongs to a field that is gone.
        host.publish(row(None));
        host.publish(row(Some(refused)));
        shell.item(first, "home", "password", Some("test-password"));
        shell.close();
        assert_eq!(host.next().await, Some(Event::Close));
    }

    #[tokio::test]
    async fn a_relayed_revision_never_decreases_until_its_owner_restarts() {
        let response = |revision| Response {
            protocol_version: canopa_panel_protocol::v5::PROTOCOL_VERSION,
            revision,
            content: row(None).into(),
        };
        let (_link, mut host) = link();
        host.relay(response(4)).unwrap();
        assert!(host.relay(response(3)).is_err());
        assert!(host.relay(response(4)).is_err(), "the actions are used up");
        host.restart();
        host.relay(response(1)).unwrap();
    }

    #[tokio::test]
    async fn repeated_content_keeps_its_actions_until_one_is_used() {
        let (link, mut host) = link();
        let mut shell = Shell::new(link);
        host.publish(row(None));
        let (first, _) = shell.rich(|_| true).await;
        host.publish(row(None));
        shell.item(first, "home", "connect", None);
        assert!(host.next().await.unwrap().item().is_some());
        host.publish(row(None));
        assert!(shell.rich(|_| true).await.0 > first, "an answer is shown");
        shell.item(first, "home", "connect", None);
        drop(shell);
        assert_eq!(host.next().await, None, "the used action is retired");
    }
}
