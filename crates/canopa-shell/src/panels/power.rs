//! Brightness and the power profile, from the readings behind Quick settings.
use super::{link::Event, *};
use canopa_panel_protocol::{PanelAction, PanelContent, PanelSlider};
use canopa_services::backlight;
use std::{path::Path, time::Duration};

fn profile_label(profile: &str) -> String {
    match profile {
        "power-saver" => fl!("shell-power-saver"),
        "balanced" => fl!("shell-power-balanced"),
        "performance" => fl!("shell-power-performance"),
        other => other.to_owned(),
    }
}

#[derive(Default)]
struct Power {
    light: Option<Backlight>,
    profiles: Option<PowerProfiles>,
    bus: Option<String>,
}

impl Power {
    /// Do what an action asks and read the result back; `None` for an action
    /// this panel does not have.
    async fn apply(&mut self, action: (&str, &str, Option<&str>)) -> Option<anyhow::Result<()>> {
        const LIMIT: Duration = Duration::from_secs(2);
        let bus = self.bus.clone();
        let system = system_bus(bus.as_deref());
        Some(match action {
            ("display", "brightness", Some(percent)) => {
                let percent = percent.parse().ok()?;
                let light = self.light.clone()?;
                let result = tokio::time::timeout(LIMIT, async {
                    Ok(light.set_perceptual(&system.await?, percent).await?)
                })
                .await;
                self.light = Backlight::discover(Path::new(backlight::ROOT));
                result.unwrap_or_else(|error| Err(error.into()))
            }
            ("profiles", profile, None) => {
                let profiles = self.profiles.clone()?;
                tokio::time::timeout(LIMIT, async {
                    let system = system.await?;
                    profiles.set(&system, profile).await?;
                    self.profiles = PowerProfiles::discover(&system).await;
                    Ok(())
                })
                .await
                .unwrap_or_else(|error| Err(error.into()))
            }
            _ => return None,
        })
    }

    fn content(&self, error: Option<&str>) -> PanelContent {
        let mut content = PanelContent::new(fl!("shell-power-title"));
        content.error = error.map(str::to_owned);
        let light = if let Some(light) = &self.light {
            let mut row = item("display", fl!("shell-power-built-in-display"));
            row.slider = Some(PanelSlider {
                key: "brightness".into(),
                label: fl!("shell-osd-brightness"),
                min: 1,
                max: 100,
                step: 1,
                // The slider moves on the same perceptual curve as the brightness keys.
                value: light.perceptual().max(1),
                unit: "%".into(),
            });
            row
        } else {
            item("display", fl!("shell-power-brightness-unavailable"))
        };
        let mut profiles = item("profiles", fl!("shell-power-profile"));
        if let Some(state) = &self.profiles {
            profiles.body = Some(fl!(
                "shell-power-profile-active",
                profile = profile_label(&state.active)
            ));
            profiles.actions = state
                .supported
                .iter()
                .filter(|name| **name != state.active)
                .map(|name| PanelAction::new(*name, profile_label(name)))
                .collect();
        } else {
            profiles.body = Some(fl!("shell-power-profiles-unavailable"));
        }
        content.sections = vec![
            section("brightness", "", vec![light]),
            section("power", "", vec![profiles]),
        ];
        content
    }
}

/// `bus` is the address of the system bus, or `None` for the machine's own.
pub(super) async fn run(
    mut host: Host,
    mut backlight: watch::Receiver<Option<Option<Backlight>>>,
    mut profiles: watch::Receiver<Option<Option<PowerProfiles>>>,
    bus: Option<String>,
) {
    tokio::join!(first(&mut backlight), first(&mut profiles));
    let mut power = Power {
        light: backlight.borrow_and_update().clone().flatten(),
        profiles: profiles.borrow_and_update().clone().flatten(),
        bus,
    };
    let mut error = None;
    loop {
        host.publish(power.content(error.as_deref()));
        tokio::select! {
            Ok(()) = backlight.changed() => {
                power.light = backlight.borrow_and_update().clone().flatten();
            }
            Ok(()) = profiles.changed() => {
                power.profiles = profiles.borrow_and_update().clone().flatten();
            }
            event = host.next() => {
                let Some(event) = event else { return };
                if event == Event::Close {
                    error = None;
                } else if let Some(action) = event.item()
                    && let Some(result) = power.apply(action).await
                {
                    error = result.err().map(|_| fl!("shell-power-change-failed"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{link::testing::Shell, *};
    use crate::test_bus::TestBus;
    use std::collections::HashMap;
    use zbus::zvariant::{OwnedValue, Str};

    struct Profiles(std::sync::Mutex<String>);

    #[zbus::interface(name = "org.freedesktop.UPower.PowerProfiles")]
    impl Profiles {
        #[zbus(property)]
        fn active_profile(&self) -> String {
            self.0.lock().unwrap().clone()
        }

        #[zbus(property)]
        fn set_active_profile(&self, profile: String) {
            *self.0.lock().unwrap() = profile;
        }

        #[zbus(property)]
        fn profiles(&self) -> Vec<HashMap<String, OwnedValue>> {
            ["balanced", "power-saver"]
                .into_iter()
                .map(|name| HashMap::from([("Profile".into(), Str::from(name).into())]))
                .collect()
        }
    }

    fn profiles(content: &PanelContent) -> Vec<&str> {
        content.sections[1].items[0]
            .actions
            .iter()
            .map(|action| action.key.as_str())
            .collect()
    }

    #[tokio::test]
    async fn the_first_content_lists_the_profiles_and_a_change_is_read_back() {
        let bus = TestBus::new();
        let service = bus.connect().await;
        service
            .object_server()
            .at(
                "/org/freedesktop/UPower/PowerProfiles",
                Profiles(std::sync::Mutex::new("balanced".into())),
            )
            .await
            .unwrap();
        service
            .request_name("org.freedesktop.UPower.PowerProfiles")
            .await
            .unwrap();
        let client = bus.connect().await;
        let (_light, backlight) = watch::channel(Some(None));
        let (_profiles, readings) = watch::channel(Some(PowerProfiles::discover(&client).await));
        let (link, host) = link();
        let mut shell = Shell::new(link);
        let panel = tokio::spawn(run(host, backlight, readings, Some(bus.address.clone())));
        let (revision, first) = shell.rich(|_| true).await;
        assert_eq!(profiles(&first), ["power-saver"]);
        shell.item(revision, "profiles", "power-saver", None);
        shell
            .rich(|content| profiles(content) == ["balanced"])
            .await;
        drop(shell);
        panel.await.unwrap();
    }
}
