//! Canopa's Lockdown switches (`org.freedesktop.impl.portal.Lockdown` on the
//! session bus): what the desktop portal refuses for every application.
//!
//! The portal backend stores the switches and publishes them to the portal
//! frontend. A backend started with a read-only policy refuses every change
//! with [`Error::NotAuthorized`].
//!
//! ```no_run
//! use canopa_services::lockdown::{self, Feature};
//! # async fn page() -> Result<(), canopa_services::Error> {
//! let session = canopa_services::bus::session().await?;
//! if lockdown::read(&session).await?.allows(Feature::Camera) {
//!     lockdown::set_allowed(&session, Feature::Camera, false).await?;
//! }
//! # Ok(()) }
//! ```
use crate::{Error, bus::DEADLINE};
use std::collections::HashMap;
use zbus::zvariant::OwnedValue;

pub const SERVICE: &str = "org.freedesktop.impl.portal.desktop.canopa";
pub const PATH: &str = "/org/freedesktop/portal/desktop";
pub const INTERFACE: &str = "org.freedesktop.impl.portal.Lockdown";

/// What a switch turns off. The backend's microphone and sound output switches
/// are left out: nothing enforces them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Feature {
    Camera,
    Location,
    Printing,
    SavingFiles,
    OpeningApplications,
}

impl Feature {
    pub const ALL: [Self; 5] = [
        Self::Camera,
        Self::Location,
        Self::Printing,
        Self::SavingFiles,
        Self::OpeningApplications,
    ];

    /// The property that is `true` when the feature is refused.
    pub fn property(self) -> &'static str {
        match self {
            Self::Camera => "disable-camera",
            Self::Location => "disable-location",
            Self::Printing => "disable-printing",
            Self::SavingFiles => "disable-save-to-disk",
            Self::OpeningApplications => "disable-application-handlers",
        }
    }
}

/// Which features the portal allows, in [`Feature::ALL`] order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lockdown([bool; Feature::ALL.len()]);

impl Lockdown {
    pub fn allows(self, feature: Feature) -> bool {
        self.0[feature as usize]
    }
}

async fn proxy(connection: &zbus::Connection) -> Result<zbus::Proxy<'static>, Error> {
    Ok(zbus::proxy::Builder::new(connection)
        .destination(SERVICE)?
        .path(PATH)?
        .interface(INTERFACE)?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await?)
}

/// Read every switch.
pub async fn read(connection: &zbus::Connection) -> Result<Lockdown, Error> {
    let values: HashMap<String, OwnedValue> = tokio::time::timeout(
        DEADLINE,
        connection.call_method(
            Some(SERVICE),
            PATH,
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &(INTERFACE,),
        ),
    )
    .await??
    .body()
    .deserialize()?;
    let mut allowed = [true; Feature::ALL.len()];
    for feature in Feature::ALL {
        let refused = values
            .get(feature.property())
            .and_then(|value| bool::try_from(value).ok())
            .ok_or(Error::Unavailable)?;
        allowed[feature as usize] = !refused;
    }
    Ok(Lockdown(allowed))
}

/// Allow or refuse a feature for every application.
pub async fn set_allowed(
    connection: &zbus::Connection,
    feature: Feature,
    allowed: bool,
) -> Result<(), Error> {
    Ok(tokio::time::timeout(
        DEADLINE,
        proxy(connection)
            .await?
            .set_property(feature.property(), !allowed),
    )
    .await??)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TestBus, lockdown::FakeLockdown};

    #[tokio::test]
    async fn switches_are_read_and_changed() {
        let bus = TestBus::new();
        let session = bus.connect().await;
        assert_eq!(read(&session).await, Err(Error::Unavailable));
        let fake = FakeLockdown::serve(&bus).await;
        let all = read(&session).await.unwrap();
        assert!(Feature::ALL.into_iter().all(|feature| all.allows(feature)));
        for feature in Feature::ALL {
            set_allowed(&session, feature, false).await.unwrap();
            assert!(fake.refused(feature.property()));
            let state = read(&session).await.unwrap();
            for other in Feature::ALL {
                assert_eq!(state.allows(other), other != feature);
            }
            set_allowed(&session, feature, true).await.unwrap();
        }
        fake.make_read_only();
        assert_eq!(
            set_allowed(&session, Feature::Camera, false).await,
            Err(Error::NotAuthorized)
        );
    }
}
