//! A fake portal backend with the Lockdown switches.
use super::TestBus;
use crate::lockdown::{PATH, SERVICE};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};
use zbus::fdo;

#[derive(Default)]
struct Switches {
    refused: HashSet<&'static str>,
    read_only: bool,
}

struct Backend(Arc<Mutex<Switches>>);

impl Backend {
    fn get(&self, name: &str) -> bool {
        self.0.lock().unwrap().refused.contains(name)
    }
    fn set(&self, name: &'static str, value: bool) -> fdo::Result<()> {
        let mut switches = self.0.lock().unwrap();
        if switches.read_only {
            return Err(fdo::Error::AccessDenied("The policy is read-only".into()));
        }
        if value {
            switches.refused.insert(name);
        } else {
            switches.refused.remove(name);
        }
        Ok(())
    }
}

macro_rules! switches {
    ($($get:ident $set:ident $name:literal)*) => {
        #[zbus::interface(name = "org.freedesktop.impl.portal.Lockdown")]
        impl Backend {
            $(
                #[zbus(property, name = $name)]
                fn $get(&self) -> bool { self.get($name) }
                #[zbus(property, name = $name)]
                fn $set(&self, value: bool) -> fdo::Result<()> { self.set($name, value) }
            )*
        }
    };
}
switches! {
    camera set_camera "disable-camera"
    location set_location "disable-location"
    printing set_printing "disable-printing"
    saving set_saving "disable-save-to-disk"
    handlers set_handlers "disable-application-handlers"
}

pub struct FakeLockdown {
    switches: Arc<Mutex<Switches>>,
    _connection: zbus::Connection,
}

impl FakeLockdown {
    pub async fn serve(bus: &TestBus) -> Self {
        let switches = Arc::<Mutex<Switches>>::default();
        let connection = bus.connect().await;
        connection
            .object_server()
            .at(PATH, Backend(switches.clone()))
            .await
            .unwrap();
        connection.request_name(SERVICE).await.unwrap();
        Self {
            switches,
            _connection: connection,
        }
    }

    pub fn refused(&self, property: &str) -> bool {
        self.switches.lock().unwrap().refused.contains(property)
    }

    pub fn make_read_only(&self) {
        self.switches.lock().unwrap().read_only = true;
    }
}
