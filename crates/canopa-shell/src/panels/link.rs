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
use std::{collections::HashMap, sync::Arc};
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
    /// Counts the frames of this panel, across restarts of its owner.
    pub serial: u64,
    /// The frame that opened each field, by item and input key. The shell may
    /// skip frames, and what was typed belongs to a field only while it stays
    /// open in every one of them.
    pub inputs: HashMap<(String, String), u64>,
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
    /// The last [`Frame::serial`].
    serial: u64,
    /// The open fields, by item and input key.
    inputs: HashMap<(String, String), OpenInput>,
    /// The content installed last, unless an event arrived since: an answer
    /// is published even when it repeats what is shown.
    settled: Option<Content>,
    events: mpsc::UnboundedReceiver<HostMessage>,
    content: watch::Sender<Published>,
    decoder: Option<Decoder>,
}

/// A field of a rich panel, and the frame and revision that opened it.
struct OpenInput {
    field: PanelInput,
    frame: u64,
    revision: u64,
}

/// Decodes the pictures of one frame at a time, then of the latest one, so
/// that frames coming faster than that still show.
struct Decoder {
    frames: watch::Sender<Frame>,
    task: tokio::task::JoinHandle<()>,
}

impl Decoder {
    fn start(frame: Frame, content: watch::Sender<Published>) -> Self {
        let (frames, next) = watch::channel(frame);
        Self {
            frames,
            task: tokio::spawn(decode(next, content)),
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn decode(mut frames: watch::Receiver<Frame>, content: watch::Sender<Published>) {
    loop {
        let mut frame = frames.borrow_and_update().clone();
        if let Content::Rich(rich) = &frame.response.content {
            frame.assets = canopa_images::References::of(rich).decode().await;
        }
        content.send_if_modified(|shown| {
            // Dropped meanwhile: what the panel shows is newer.
            if frames.has_changed().is_err() {
                return false;
            }
            *shown = Published::Content(Arc::new(frame));
            true
        });
        if frames.changed().await.is_err() {
            return;
        }
    }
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
            serial: 0,
            inputs: HashMap::new(),
            settled: None,
            events,
            content,
            decoder: None,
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

    /// Show a decoded response whose revision its owner manages. An error is a
    /// revision that does not follow the last one.
    pub fn relay(&mut self, response: Response) -> Result<(), ProtocolError> {
        self.session.follow(response.clone())?;
        self.show(response);
        Ok(())
    }

    /// Pictures are decoded first, off this task.
    fn show(&mut self, response: Response) {
        self.serial += 1;
        self.revision = response.revision;
        self.inputs = self.open_inputs(&response);
        let pictures = match &response.content {
            Content::Rich(content) => canopa_images::References::of(content),
            Content::Form(_) => Default::default(),
        };
        let frame = Frame {
            response,
            assets: PreparedAssets::default(),
            serial: self.serial,
            inputs: self
                .inputs
                .iter()
                .map(|(key, open)| (key.clone(), open.frame))
                .collect(),
        };
        if pictures.is_empty() {
            self.decoder = None;
            self.content
                .send_replace(Published::Content(Arc::new(frame)));
        } else if let Some(decoder) = &self.decoder {
            decoder.frames.send_replace(frame);
        } else {
            self.decoder = Some(Decoder::start(frame, self.content.clone()));
        }
    }

    pub fn fail(&mut self, reason: String) {
        self.decoder = None;
        self.settled = None;
        self.content.send_replace(Published::Failed(reason));
    }

    /// Forget what is shown, as a restarted owner has nothing to show yet and
    /// numbers its revisions anew.
    pub fn restart(&mut self) {
        self.decoder = None;
        self.session = Session::default();
        self.revision = 0;
        self.inputs.clear();
        self.settled = None;
        self.content.send_replace(Published::Waiting);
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
        self.inputs
            .get(&(id.clone(), action_key.clone()))
            .is_some_and(|open| {
                (open.revision..self.revision).contains(revision) && open.field.accepts(value)
            })
    }

    fn open_inputs(&self, response: &Response) -> HashMap<(String, String), OpenInput> {
        let Content::Rich(content) = &response.content else {
            return HashMap::new();
        };
        content
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter_map(|item| {
                let field = item.input.as_ref()?;
                let key = (item.id.clone(), field.key.clone());
                let (frame, revision) = self
                    .inputs
                    .get(&key)
                    .map_or((self.serial, response.revision), |open| {
                        (open.frame, open.revision)
                    });
                let field = field.clone();
                Some((
                    key,
                    OpenInput {
                        field,
                        frame,
                        revision,
                    },
                ))
            })
            .collect()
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
    use std::time::Duration;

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
    async fn each_field_counts_the_frames_it_stayed_open() {
        let field = |id: &str| {
            let mut item = row(Some(PanelInput {
                key: "code".into(),
                label: "Code".into(),
                max_bytes: 8,
                ..Default::default()
            }))
            .sections
            .remove(0)
            .items
            .remove(0);
            item.id = id.into();
            item
        };
        let fields = |ids: &[&str]| {
            let mut content = row(None);
            content.sections[0].items = ids.iter().map(|id| field(id)).collect();
            content
        };
        let (link, mut host) = link();
        host.publish(fields(&["one", "two"]));
        host.publish(fields(&["one"]));
        host.publish(fields(&["one", "two"]));
        let content = link.content();
        let Published::Content(frame) = &*content.borrow() else {
            panic!("the last frame")
        };
        let since = |id: &str| frame.inputs[&(id.to_owned(), "code".to_owned())];
        assert_eq!((since("one"), since("two"), frame.serial), (1, 3, 3));
    }

    #[tokio::test]
    async fn frames_faster_than_their_pictures_still_show() {
        // Large enough to take longer than the next frame.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("icon.png");
        image::RgbaImage::from_pixel(1024, 1024, image::Rgba([9, 9, 9, 255]))
            .save(&path)
            .unwrap();
        let picture = |title: &str| {
            let mut content = row(None);
            content.title = title.into();
            content.sections[0].icon = Some(canopa_panel_protocol::PanelIcon::LocalPath {
                path: path.to_str().unwrap().into(),
            });
            content
        };
        let (link, mut host) = link();
        let content = link.content();
        let mut shell = Shell::new(link);
        // Another comes before each has its pictures, without an end.
        let first = async {
            for number in 0.. {
                host.publish(picture(&format!("frame {number}")));
                tokio::task::yield_now().await;
                if matches!(&*content.borrow(), Published::Content(_)) {
                    break;
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(10), first)
            .await
            .expect("one of them shows");
        host.publish(picture("last"));
        shell.rich(|content| content.title == "last").await;
        host.publish(picture("late"));
        tokio::task::yield_now().await;
        // Without pictures it shows at once, and what was decoded comes late.
        host.publish(row(None));
        assert_eq!(shell.rich(|_| true).await.1.title, "Wi-Fi");
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(shell.rich(|_| true).await.1.title, "Wi-Fi");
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
