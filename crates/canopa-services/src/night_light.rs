//! Night light: Canopa's own `canopa-night-light`, which makes the displays
//! warmer, on the session bus.
//!
//! The schedule and the temperature are the `night-light` block of
//! `config.kdl`. The service follows that file; its bus interface says what
//! applies now and turns Night light on or off until the schedule's next
//! change.
//!
//! ```text
//! org.canopa.NightLight1 at /org/canopa/NightLight
//!   Supported b      a display lets the service change its colors
//!   Active b         the displays are warmer now
//!   Until x          when Active ends, in Unix seconds; 0 when nothing ends it
//!   Start x, End x   the current or next scheduled period; 0 without one
//!   SetActive(b)     until the schedule's next change, or for good without one
//!   Preview(u)       show a temperature in kelvin for a few seconds
//! ```
use crate::{
    Error,
    bus::{DEADLINE, StateStream, watch_service},
};

pub const SERVICE: &str = "org.canopa.NightLight";
pub const PATH: &str = "/org/canopa/NightLight";
pub const INTERFACE: &str = "org.canopa.NightLight1";

/// What the service reports. Times are Unix seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NightLight {
    pub supported: bool,
    pub active: bool,
    /// When `active` ends; `None` when only the person ends it.
    pub until: Option<i64>,
    /// The current or next scheduled period.
    pub period: Option<(i64, i64)>,
}

async fn proxy(connection: &zbus::Connection) -> Result<zbus::Proxy<'static>, Error> {
    Ok(zbus::Proxy::new_owned(connection.clone(), SERVICE, PATH, INTERFACE).await?)
}

pub async fn read(connection: &zbus::Connection) -> Result<NightLight, Error> {
    let properties = crate::bus::properties(connection, SERVICE, PATH, INTERFACE).await?;
    let flag = |name: &str| {
        properties
            .get(name)
            .and_then(|value| bool::try_from(value).ok())
            .unwrap_or_default()
    };
    let time = |name: &str| {
        properties
            .get(name)
            .and_then(|value| i64::try_from(value).ok())
            .filter(|seconds| *seconds > 0)
    };
    Ok(NightLight {
        supported: flag("Supported"),
        active: flag("Active"),
        until: time("Until"),
        period: time("Start").zip(time("End")),
    })
}

/// The state now and after each change; unavailable while the service is not
/// running.
pub fn watch(connection: zbus::Connection) -> StateStream<NightLight> {
    watch_service(connection, SERVICE, |connection| async move {
        read(&connection).await
    })
}

async fn call<B>(connection: &zbus::Connection, method: &str, body: &B) -> Result<(), Error>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let proxy = proxy(connection).await?;
    Ok(tokio::time::timeout(DEADLINE, proxy.call::<_, _, ()>(method, body)).await??)
}

/// Turn Night light on or off until the schedule's next change.
pub async fn set_active(connection: &zbus::Connection, active: bool) -> Result<(), Error> {
    call(connection, "SetActive", &active).await
}

/// Show a color temperature for a few seconds, while the person chooses one.
pub async fn preview(connection: &zbus::Connection, kelvin: u32) -> Result<(), Error> {
    call(connection, "Preview", &kelvin).await
}
