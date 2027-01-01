//! Idle actions: Canopa's own `canopa-idle`, which locks the session, turns
//! the displays off and suspends while nobody uses the computer, on the
//! session bus.
//!
//! The delays are the `idle` block of `config.kdl`, which the service follows.
//! Its bus interface says whether the actions apply now and pauses them.
//!
//! ```text
//! org.canopa.Idle1 at /org/canopa/Idle
//!   State s          active, paused (by the person) or inhibited (by an
//!                    application's logind idle inhibitor)
//!   Pause(u)         for this many seconds; 0 until Resume
//!   Resume()
//! ```
use crate::{
    Error,
    bus::{DEADLINE, StateStream, watch_service},
};

pub const SERVICE: &str = "org.canopa.Idle";
pub const PATH: &str = "/org/canopa/Idle";
pub const INTERFACE: &str = "org.canopa.Idle1";

/// Whether the idle actions apply now. Inhibitors that only the compositor
/// knows, such as a playing film's, are not reported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Active,
    Paused,
    Inhibited,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Inhibited => "inhibited",
        }
    }
}

pub async fn read(connection: &zbus::Connection) -> Result<State, Error> {
    let properties = crate::bus::properties(connection, SERVICE, PATH, INTERFACE).await?;
    let name = properties
        .get("State")
        .and_then(|value| <&str>::try_from(value).ok());
    [State::Active, State::Paused, State::Inhibited]
        .into_iter()
        .find(|state| name == Some(state.name()))
        .ok_or(Error::Invalid("idle state"))
}

/// The state now and after each change; unavailable while the service is not
/// running.
pub fn watch(connection: zbus::Connection) -> StateStream<State> {
    watch_service(connection, SERVICE, |connection| async move {
        read(&connection).await
    })
}

async fn call<B>(connection: &zbus::Connection, method: &str, body: &B) -> Result<(), Error>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let proxy = zbus::Proxy::new(connection, SERVICE, PATH, INTERFACE).await?;
    Ok(tokio::time::timeout(DEADLINE, proxy.call::<_, _, ()>(method, body)).await??)
}

/// Hold the idle actions off for `seconds`; 0 until [`resume`].
pub async fn pause(connection: &zbus::Connection, seconds: u32) -> Result<(), Error> {
    call(connection, "Pause", &seconds).await
}

pub async fn resume(connection: &zbus::Connection) -> Result<(), Error> {
    call(connection, "Resume", &()).await
}
