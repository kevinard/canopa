//! Freedesktop wire contract, live identity, and authoritative signal publication.
use canopa_notify::{Daemon, INLINE_REPLY_ACTION, NotificationServerRequest, SenderEvent};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedValue;

mod ids;
mod portal;
mod sender;
use ids::{IdError, NotificationSenderIds, SenderNotificationId};
use sender::Sandboxes;

pub(crate) const PORTAL_BUS_NAME: &str = portal::BUS_NAME;
pub(crate) struct NotificationServerHandle(portal::Handle);

impl NotificationServerHandle {
    pub(crate) async fn shutdown(self) -> anyhow::Result<()> {
        self.0.shutdown().await
    }
}

#[cfg(test)]
mod tests;

struct NotificationServer {
    daemon: Daemon,
    sender_ids: NotificationSenderIds,
    sandboxes: Sandboxes,
}

const IMPLEMENTED_SPECIFICATION_CAPABILITIES: &[&str] = &[
    "actions",
    "action-icons",
    "body",
    "body-images",
    "body-markup",
    "icon-static",
    "persistence",
];
const ACTIVATION_TOKEN_EXTENSION_CAPABILITY: &str = "activation-token";
/// KDE's extension: an `inline-reply` action opens a text field, and the text
/// comes back in `NotificationReplied`.
const INLINE_REPLY_EXTENSION_CAPABILITY: &str = INLINE_REPLY_ACTION;

#[derive(Clone, Debug, PartialEq, Eq)]
struct CapabilityAdvertisement {
    specification: Vec<&'static str>,
    extensions: Vec<&'static str>,
}

impl CapabilityAdvertisement {
    fn for_runtime(sound: bool, activation_token: bool, links: bool, reply: bool) -> Self {
        let mut specification = IMPLEMENTED_SPECIFICATION_CAPABILITIES.to_vec();
        if links {
            specification.push("body-hyperlinks");
        }
        if sound {
            specification.push("sound");
        }

        let mut extensions = Vec::new();
        if activation_token {
            extensions.push(ACTIVATION_TOKEN_EXTENSION_CAPABILITY);
        }
        if reply {
            extensions.push(INLINE_REPLY_EXTENSION_CAPABILITY);
        }

        Self {
            specification,
            extensions,
        }
    }

    fn into_dbus_values(self) -> Vec<String> {
        self.specification
            .into_iter()
            .chain(self.extensions)
            .map(str::to_string)
            .collect()
    }
}

fn capability_advertisement(daemon: &Daemon) -> CapabilityAdvertisement {
    CapabilityAdvertisement::for_runtime(
        daemon.supports_sound(),
        daemon.supports_activation_tokens(),
        daemon.link_opening_status().available,
        daemon.supports_replies(),
    )
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl NotificationServer {
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
        #[zbus(connection)] connection: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<u32> {
        let request = NotificationServerRequest {
            app_name,
            replaces_id,
            app_icon,
            summary,
            body,
            actions,
            hints,
            expire_timeout,
        };
        let mut input = request
            .into_notification_input()
            .map_err(|error| zbus::fdo::Error::LimitsExceeded(error.to_string()))?;
        // Only a protected name or notification makes the sender matter.
        let sandbox = if self.sandboxes.installed(&input.app_identity())
            || self.sender_ids.owner(replaces_id).is_some()
        {
            sandbox(connection, &header).await
        } else {
            None
        };
        self.sandboxes.identify(&mut input, sandbox.as_deref());
        let owner = input.verified.then(|| input.app_identity());
        let resolved = std::sync::Arc::new(std::sync::OnceLock::new());
        let registered = resolved.clone();
        let sender_ids = self.sender_ids.clone();

        self.daemon
            .receive_notification_with_preparation(
                || {
                    let sender_id = self.sender_ids.prepare(replaces_id, sandbox.as_deref())?;
                    // A wire ID is never a SQLite row ID. Resolve under the mutation boundary.
                    input.replaces_id = sender_id.replacement_target;
                    // Progress and volume updates do not chime again, unless the
                    // sender asks for a sound.
                    input.suppress_sound |= input.replaces_id.is_some() && input.sound.is_none();
                    resolved.set(sender_id).unwrap();
                    Ok(input)
                },
                move |receipt| {
                    sender_ids.commit(*registered.get().unwrap(), receipt.notification_id);
                    if let Some(owner) = owner {
                        sender_ids.own(receipt.notification_id, owner);
                    }
                },
            )
            .await
            .map_err(|error| match error.downcast_ref::<IdError>() {
                Some(IdError::Foreign) => zbus::fdo::Error::AccessDenied(error.to_string()),
                Some(IdError::Exhausted | IdError::Fragmented) => {
                    zbus::fdo::Error::LimitsExceeded(error.to_string())
                }
                None if error.is::<canopa_notify::NotificationLimitExceeded>() => {
                    zbus::fdo::Error::LimitsExceeded(error.to_string())
                }
                None => zbus::fdo::Error::Failed(error.to_string()),
            })?;

        Ok(resolved.get().unwrap().value.get())
    }

    async fn close_notification(
        &self,
        id: u32,
        #[zbus(connection)] connection: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<()> {
        let Some(internal_id) = self.sender_ids.internal_id(id) else {
            return Err(empty_dbus_error());
        };
        if let Some(owner) = self.sender_ids.owner(id)
            && sandbox(connection, &header).await != Some(owner)
        {
            return Err(zbus::fdo::Error::AccessDenied(IdError::Foreign.to_string()));
        }

        self.daemon
            .close_notification(internal_id)
            .await
            .map_err(|_error| empty_dbus_error())
    }

    // An injected header makes zbus validate the empty argument list. Without any
    // parameters its generated dispatcher skips body deserialization entirely.
    fn get_capabilities(&self, #[zbus(header)] _header: zbus::message::Header<'_>) -> Vec<String> {
        capability_advertisement(&self.daemon).into_dbus_values()
    }

    fn get_server_information(
        &self,
        #[zbus(header)] _header: zbus::message::Header<'_>,
    ) -> (String, String, String, String) {
        (
            "Canopa Notify".to_string(),
            "Canopa".to_string(),
            env!("CARGO_PKG_VERSION").to_string(),
            "1.3".to_string(),
        )
    }

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn notification_replied(
        emitter: &SignalEmitter<'_>,
        id: u32,
        text: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn activation_token(
        emitter: &SignalEmitter<'_>,
        id: u32,
        activation_token: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;
}

#[cfg(test)]
async fn start_notification_server(
    bus_name: String,
    daemon: Daemon,
) -> anyhow::Result<zbus::Connection> {
    let connection = zbus::connection::Builder::session()?
        .name(bus_name)?
        .build()
        .await?;
    attach_notification_server(connection.clone(), daemon).await?;
    Ok(connection)
}

/// Serve the notification interfaces. They answer calls once this returns, so the
/// caller may then take the bus names that clients wait for.
pub(crate) async fn attach_notification_server(
    connection: zbus::Connection,
    daemon: Daemon,
) -> anyhow::Result<NotificationServerHandle> {
    let sandboxes = Sandboxes::system();
    attach_with_ids(connection, daemon, NotificationSenderIds::new(), sandboxes).await
}

async fn attach_with_ids(
    connection: zbus::Connection,
    daemon: Daemon,
    sender_ids: NotificationSenderIds,
    sandboxes: Sandboxes,
) -> anyhow::Result<NotificationServerHandle> {
    let portal_registry = portal::Registry::default();
    daemon.install_sender_event_publisher(DbusSenderPublisher::start(
        connection.clone(),
        sender_ids.clone(),
        portal_registry.clone(),
    )?)?;
    let (portal, handle) =
        portal::PortalServer::start(daemon.clone(), portal_registry, sandboxes.clone());
    connection.object_server().at(portal::PATH, portal).await?;
    connection
        .object_server()
        .at(
            "/org/freedesktop/Notifications",
            NotificationServer {
                daemon,
                sender_ids,
                sandboxes,
            },
        )
        .await?;
    wait_for_dispatch(&connection).await?;
    Ok(NotificationServerHandle(handle))
}

/// zbus starts reading method calls in a task and never answers one that arrived
/// earlier. Ping ourselves until that task runs.
async fn wait_for_dispatch(connection: &zbus::Connection) -> anyhow::Result<()> {
    let ping = || {
        connection.call_method(
            connection.unique_name().map(|name| name.as_str()),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.DBus.Peer"),
            "Ping",
            &(),
        )
    };
    for _ in 0..100 {
        if let Ok(answer) = tokio::time::timeout(Duration::from_millis(100), ping()).await {
            answer?;
            return Ok(());
        }
    }
    anyhow::bail!("the notification interface does not answer on D-Bus")
}

async fn sandbox(
    connection: &zbus::Connection,
    header: &zbus::message::Header<'_>,
) -> Option<String> {
    sender::sandbox(connection, header.sender()?).await
}

struct DbusSenderPublisher {
    queue: tokio::sync::mpsc::Sender<SenderPublication>,
    sender_ids: NotificationSenderIds,
    portal_registry: portal::Registry,
    error: Arc<Mutex<Option<String>>>,
}

enum SenderPublication {
    Event(SenderNotificationId, SenderEvent),
    Portal(portal::Publication),
    Flush(tokio::sync::oneshot::Sender<()>),
}

impl DbusSenderPublisher {
    fn start(
        connection: zbus::Connection,
        sender_ids: NotificationSenderIds,
        portal_registry: portal::Registry,
    ) -> anyhow::Result<Self> {
        let emitter =
            SignalEmitter::new(&connection, "/org/freedesktop/Notifications")?.into_owned();
        let (queue, mut events) = tokio::sync::mpsc::channel(64);
        let error = Arc::new(Mutex::new(None));
        let transport_error = error.clone();
        tokio::spawn(async move {
            while let Some(publication) = events.recv().await {
                match publication {
                    SenderPublication::Portal(publication) => {
                        if let Err(error) = publication.emit(&connection).await {
                            *transport_error.lock().unwrap() = Some(format!("{error:#}"));
                            eprintln!(
                                "level=error component=dbus event=portal_sender_signal_failed"
                            );
                            break;
                        }
                    }
                    SenderPublication::Event(sender_id, event) => {
                        if let Err(error) = emit_sender_event(&emitter, sender_id, &event).await {
                            *transport_error.lock().unwrap() = Some(format!("{error:#}"));
                            eprintln!("level=error component=dbus event=sender_signal_failed");
                            break;
                        }
                    }
                    SenderPublication::Flush(complete) => {
                        let _ = complete.send(());
                    }
                }
            }
        });
        Ok(Self {
            queue,
            sender_ids,
            portal_registry,
            error,
        })
    }
}

impl canopa_notify::SenderEventPublisher for DbusSenderPublisher {
    fn publish(&self, event: SenderEvent) -> canopa_notify::SenderEventPublication {
        if let Some(publication) = self.portal_registry.freeze(&event) {
            let queue = self.queue.clone();
            return Box::pin(async move {
                if let Some(publication) = publication {
                    queue
                        .send(SenderPublication::Portal(publication))
                        .await
                        .map_err(|_| anyhow::anyhow!("D-Bus sender publisher disconnected"))?;
                }
                Ok(())
            });
        }
        // Freeze identity at commitment, before waiting for transport capacity.
        // A failed or delayed signal cannot keep a closed registration alive.
        let sender_id = match &event {
            SenderEvent::NotificationClosed {
                notification_id, ..
            } => self.sender_ids.retire(*notification_id),
            // As in KDE, a reply is one `NotificationReplied`, without `ActionInvoked`.
            SenderEvent::ActionInvoked { action_key, .. } if action_key == INLINE_REPLY_ACTION => {
                None
            }
            SenderEvent::ActivationToken {
                notification_id, ..
            }
            | SenderEvent::ActionInvoked {
                notification_id, ..
            }
            | SenderEvent::ReplyText {
                notification_id, ..
            } => self.sender_ids.sender_id(*notification_id),
        };
        let queue = self.queue.clone();
        Box::pin(async move {
            if let Some(sender_id) = sender_id {
                queue
                    .send(SenderPublication::Event(sender_id, event))
                    .await
                    .map_err(|_| anyhow::anyhow!("D-Bus sender publisher disconnected"))?;
            }
            Ok(())
        })
    }

    fn flush(&self) -> canopa_notify::SenderEventPublication {
        let queue = self.queue.clone();
        Box::pin(async move {
            let (complete, received) = tokio::sync::oneshot::channel();
            queue
                .send(SenderPublication::Flush(complete))
                .await
                .map_err(|_| anyhow::anyhow!("D-Bus sender publisher disconnected during drain"))?;
            received
                .await
                .map_err(|_| anyhow::anyhow!("D-Bus sender publisher failed during drain"))
        })
    }

    fn error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }
}

async fn emit_sender_event(
    emitter: &SignalEmitter<'_>,
    sender_id: SenderNotificationId,
    event: &SenderEvent,
) -> zbus::Result<()> {
    let sender_id = sender_id.get();
    match event {
        SenderEvent::ActivationToken {
            activation_token, ..
        } => {
            emitter
                .activation_token(sender_id, activation_token)
                .await?;
        }
        SenderEvent::ActionInvoked { action_key, .. } => {
            emitter.action_invoked(sender_id, action_key).await?;
        }
        SenderEvent::ReplyText { text, .. } => {
            emitter.notification_replied(sender_id, text).await?;
        }
        SenderEvent::NotificationClosed { reason, .. } => {
            emitter
                .notification_closed(sender_id, close_reason_code(*reason))
                .await?;
        }
    }

    Ok(())
}

fn empty_dbus_error() -> zbus::fdo::Error {
    zbus::fdo::Error::Failed(String::new())
}

fn close_reason_code(reason: canopa_notify::SenderCloseReason) -> u32 {
    match reason {
        canopa_notify::SenderCloseReason::Expired => 1,
        canopa_notify::SenderCloseReason::Dismissed => 2,
        canopa_notify::SenderCloseReason::Closed => 3,
        canopa_notify::SenderCloseReason::Undefined => 4,
    }
}
