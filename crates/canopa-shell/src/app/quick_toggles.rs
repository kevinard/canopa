//! Quick settings radios: Wi-Fi and Bluetooth switches beside the rows that
//! open their providers, and airplane mode. NetworkManager or iwd, BlueZ and
//! rfkill own the state and policy; the Shell asks them to change it and shows
//! what they report, or why they refused. The Night light switch asks
//! `canopa-night-light` the same way.
use canopa_services::{
    ServiceState, backlight, bluetooth,
    power_profiles::{self, PowerProfiles},
};
use iced::Task;

use super::{App, Message, panels::tell};

#[derive(Debug, Clone)]
pub enum QuickToggle {
    Wireless(bool),
    Bluetooth(bool),
}

#[derive(Debug, Clone)]
pub enum Event {
    Toggle(QuickToggle),
    Bluetooth(Box<ServiceState<bluetooth::Snapshot>>),
    /// The default output, named on the Sound card.
    AudioDefaults(Box<ServiceState<canopa_services::audio::Defaults>>),
    /// The built-in display, polled while Power & display can be opened.
    Backlight(Box<ServiceState<backlight::Backlight>>),
    /// The power profiles, while Power & display can be opened.
    PowerProfiles(Box<ServiceState<PowerProfiles>>),
    /// The Quick settings brightness slider, in perceptual percent.
    SetBrightness(u8),
    /// A control's switch was refused, and why.
    Refused(Control, String),
    /// A refusal has been shown long enough (when it still says this).
    RefusalSeen(Control, String),
    /// Switch airplane mode: soft-block, or unblock, every radio.
    ToggleAirplane,
    /// Turn Night light on or off until its schedule changes it.
    ToggleNightLight,
}

/// A Quick settings control that can be refused and say why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Wifi,
    Airplane,
}

/// How long a refusal stays beside its switch.
const REFUSAL_SHOWN: std::time::Duration = std::time::Duration::from_secs(6);

fn set_brightness(percent: u8) -> Message {
    Message::QuickToggles(Event::SetBrightness(percent))
}

/// The hardware behind the Bluetooth and Power & display controls, as last
/// reported. The BlueZ snapshot also addresses the adapters to switch.
#[derive(Default)]
pub(super) struct QuickToggles {
    bluetooth: Option<bluetooth::Snapshot>,
    backlight: Option<backlight::Backlight>,
    power_profiles: bool,
}

struct BluetoothWatch(zbus::Connection);

impl std::hash::Hash for BluetoothWatch {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        "quick-settings-bluetooth".hash(h);
        self.0.unique_name().hash(h);
        self.0.server_guid().hash(h);
    }
}

struct PowerProfilesWatch(zbus::Connection);

impl std::hash::Hash for PowerProfilesWatch {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        "quick-settings-power-profiles".hash(h);
        self.0.unique_name().hash(h);
        self.0.server_guid().hash(h);
    }
}

#[derive(Hash)]
struct AudioDefaultsWatch;

#[derive(Hash)]
struct BacklightWatch;

impl App {
    /// The default output's name, while a volume module can show it.
    fn audio_defaults_subscription(&self) -> iced::Subscription<Message> {
        if !self.has_module_kind(crate::modules::ModuleKind::Volume) {
            return iced::Subscription::none();
        }
        iced::Subscription::run_with(AudioDefaultsWatch, |_| {
            let receiver = canopa_services::audio::watch_defaults(None);
            iced::futures::stream::unfold(Some(receiver), |receiver| async move {
                let mut receiver = receiver?;
                receiver.changed().await.ok()?;
                let state = receiver.borrow_and_update().clone();
                Some((
                    Message::QuickToggles(Event::AudioDefaults(Box::new(state))),
                    Some(receiver),
                ))
            })
        })
    }

    /// Whether a module opens the panel called `name`, or it is open.
    fn watches_for(&self, name: &str) -> bool {
        self.modules.opens_provider(name) || self.panels.runs(name)
    }

    /// The backlight is followed only while Power & display can be opened.
    fn backlight_subscription(&self) -> iced::Subscription<Message> {
        use iced::futures::StreamExt;
        if !self.watches_for("power") {
            return iced::Subscription::none();
        }
        iced::Subscription::run_with(BacklightWatch, |_| {
            backlight::watch(std::time::Duration::from_secs(60))
                .map(|state| Message::QuickToggles(Event::Backlight(Box::new(state))))
        })
    }

    /// BlueZ and the power profiles daemon are watched only while the panel
    /// that shows them can be opened.
    pub(super) fn quick_toggle_subscription(&self) -> iced::Subscription<Message> {
        use iced::futures::StreamExt;
        let mut sources = vec![
            self.audio_defaults_subscription(),
            self.backlight_subscription(),
        ];
        if let Some(connection) = &self.shared.dbus.system {
            if self.watches_for("bluetooth") {
                sources.push(iced::Subscription::run_with(
                    BluetoothWatch(connection.clone()),
                    |watch| {
                        bluetooth::watch(watch.0.clone())
                            .map(|state| Message::QuickToggles(Event::Bluetooth(Box::new(state))))
                    },
                ));
            }
            if self.watches_for("power") {
                sources.push(iced::Subscription::run_with(
                    PowerProfilesWatch(connection.clone()),
                    |watch| {
                        // The first read starts a daemon that D-Bus activates;
                        // the watch alone only follows a running one.
                        let connection = watch.0.clone();
                        iced::futures::stream::once(async move {
                            let _ = power_profiles::read(&connection).await;
                            power_profiles::watch(connection)
                        })
                        .flatten()
                        .map(|state| Message::QuickToggles(Event::PowerProfiles(Box::new(state))))
                    },
                ));
            }
        }
        iced::Subscription::batch(sources)
    }

    /// Whether the machine has what a built-in hardware provider controls: a
    /// Bluetooth adapter, or a backlight, power profiles or a battery for
    /// Power & display. Hidden until the first reading says so. A provider or
    /// streaming module of the same name, and any other, is always present.
    pub(super) fn provider_hardware_present(&self, provider: &str) -> bool {
        let toggles = &self.quick_toggles;
        let catalog = crate::external_panel::PanelCatalog::new(&self.config);
        if catalog.resolve(provider) != Some(crate::external_panel::PanelSource::Builtin) {
            return true;
        }
        match provider {
            "bluetooth" => toggles
                .bluetooth
                .as_ref()
                .is_some_and(|snapshot| !snapshot.adapters.is_empty()),
            "power" => {
                toggles.backlight.is_some()
                    || toggles.power_profiles
                    || self
                        .modules
                        .states_of_kind(crate::modules::ModuleKind::Battery)
                        .any(|state| crate::modules::battery::panel_summary(state).is_some())
            }
            _ => true,
        }
    }

    fn publish_backlight(&mut self) {
        let status = self.quick_toggles.backlight.as_ref().map(|light| {
            super::module_runtime::ProviderStatus {
                summary: fl!("shell-provider-power-description"),
                switch: None,
                level: Some((light.perceptual().clamp(1, 100) as u8, set_brightness)),
            }
        });
        self.modules.set_provider_status("power", status);
    }

    /// Whether a network icon pulses while Wi-Fi connects, so the bar redraws.
    pub(super) fn network_icon_pulses(&self) -> bool {
        !crate::theme::appearance().reduced_motion()
            && self
                .modules
                .states_of_kind(crate::modules::ModuleKind::Network)
                .any(|state| {
                    matches!(state, crate::modules::ModuleState::Network(network)
                        if crate::modules::network::BarIcon::of(network).connecting)
                })
    }

    /// Show (or clear) why a control did not switch; see
    /// `ModuleDataSourceRuntime::network_refusal`.
    fn show_refusal(
        &mut self,
        control: Control,
        refusal: Option<String>,
        only: Option<&str>,
    ) -> Task<Message> {
        match self.data_sources.network_refusal(control, refusal, only) {
            Some(transition) => self.apply_module_data_source_transition(transition),
            None => Task::none(),
        }
    }

    /// A Quick settings press on the media card, sent like the panel's and the
    /// media keys' to the Shell's own media source.
    pub(super) fn handle_media_control(
        &mut self,
        event: crate::modules::media::Event,
    ) -> Task<Message> {
        use crate::modules::{ModuleKind, ModuleState, media::Event};
        let request = match event {
            Event::Request(request) => Some(request),
            Event::Step(seconds) => {
                self.modules
                    .states_of_kind(ModuleKind::Media)
                    .find_map(|state| match state {
                        ModuleState::Media(media) => media.step(seconds),
                        _ => None,
                    })
            }
        };
        let (Some(request), Some(session)) = (request, self.shared.dbus.session.clone()) else {
            return Task::none();
        };
        Task::future(async move {
            if let Err(error) = canopa_shell::media::request(&session, &request).await {
                tracing::debug!(%error, "media control refused");
            }
        })
        .discard()
    }

    pub(super) fn handle_quick_toggle_event(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Refused(control, message) => {
                let shown = self.show_refusal(control, Some(message.clone()), None);
                let seen = Task::future(tokio::time::sleep(REFUSAL_SHOWN)).map(move |()| {
                    Message::QuickToggles(Event::RefusalSeen(control, message.clone()))
                });
                Task::batch([shown, seen])
            }
            Event::RefusalSeen(control, message) => {
                self.show_refusal(control, None, Some(&message))
            }
            Event::Backlight(state) => {
                let light = match *state {
                    ServiceState::Available(light) => Some(light),
                    ServiceState::Unavailable => None,
                };
                tell(&self.panels.sources.backlight, light.clone());
                self.quick_toggles.backlight = light;
                self.publish_backlight();
                Task::none()
            }
            Event::PowerProfiles(state) => {
                let profiles = match *state {
                    ServiceState::Available(profiles) => Some(profiles),
                    ServiceState::Unavailable => None,
                };
                self.quick_toggles.power_profiles = profiles.is_some();
                tell(&self.panels.sources.profiles, profiles);
                Task::none()
            }
            Event::SetBrightness(percent) => {
                let (Some(light), Some(connection)) = (
                    self.quick_toggles.backlight.clone(),
                    self.shared.dbus.system.clone(),
                ) else {
                    return Task::none();
                };
                let percent = u16::from(percent.clamp(1, 100));
                // Show the new level now; the next poll confirms it.
                if let Some(shown) = &mut self.quick_toggles.backlight {
                    shown.value = shown.perceptual_level(percent);
                }
                self.publish_backlight();
                tokio::spawn(async move {
                    if let Err(error) = light.set_perceptual(&connection, percent).await {
                        tracing::warn!(target: "canopa_shell::modules", %error, "brightness change refused");
                    }
                });
                Task::none()
            }
            Event::AudioDefaults(state) => {
                let output = match *state {
                    ServiceState::Available(defaults) => defaults.output,
                    ServiceState::Unavailable => None,
                };
                self.modules.set_provider_status(
                    "audio",
                    output
                        .filter(|output| !output.description.trim().is_empty())
                        .map(|output| super::module_runtime::ProviderStatus {
                            summary: output.description,
                            switch: None,
                            level: None,
                        }),
                );
                Task::none()
            }
            Event::Bluetooth(state) => {
                let snapshot = match *state {
                    ServiceState::Available(snapshot) if snapshot.owner.is_some() => Some(snapshot),
                    _ => None,
                };
                self.modules
                    .set_provider_status("bluetooth", snapshot.as_ref().and_then(bluetooth_status));
                tell(
                    &self.panels.sources.bluetooth,
                    snapshot.clone().unwrap_or_default(),
                );
                self.quick_toggles.bluetooth = snapshot;
                Task::none()
            }
            Event::ToggleAirplane => {
                // A new click replaces what the last one said.
                let cleared = self.show_refusal(Control::Airplane, None, None);
                let Some(on) = self
                    .data_sources
                    .airplane()
                    .map(|airplane| !airplane.enabled)
                else {
                    return Task::none();
                };
                // Success shows itself in the next reading.
                let switch = Task::future(canopa_services::rfkill::set(on)).then(|result| match result {
                    Ok(()) => Task::none(),
                    Err(error) => {
                        tracing::warn!(target: "canopa_shell::modules", %error, "airplane mode switch refused");
                        Task::done(Message::QuickToggles(Event::Refused(
                            Control::Airplane,
                            fl!(
                            "shell-network-airplane-refused",
                            reason = error.to_string()
                        ))))
                    }
                });
                Task::batch([cleared, switch])
            }
            Event::ToggleNightLight => {
                let (Some(active), Some(session)) = (
                    self.data_sources.night_light(),
                    self.shared.dbus.session.clone(),
                ) else {
                    return Task::none();
                };
                // The service reports the new state.
                tokio::spawn(async move {
                    if let Err(error) =
                        canopa_services::night_light::set_active(&session, !active).await
                    {
                        tracing::warn!(target: "canopa_shell::modules", %error, "Night light switch refused");
                    }
                });
                Task::none()
            }
            Event::Toggle(toggle) => {
                let Some(connection) = self.shared.dbus.system.clone() else {
                    return Task::none();
                };
                match toggle {
                    QuickToggle::Wireless(on) => {
                        let cleared = self.show_refusal(Control::Wifi, None, None);
                        let switch = Task::future(async move {
                            canopa_services::network::set_wifi_enabled(&connection, on).await
                        })
                        .then(|result| match result {
                            Ok(()) => Task::none(),
                            Err(error) => {
                                tracing::warn!(target: "canopa_shell::modules", %error, "Wi-Fi switch refused");
                                Task::done(Message::QuickToggles(Event::Refused(
                                    Control::Wifi,
                                    fl!(
                                    "shell-network-refused",
                                    reason = error.to_string()
                                ))))
                            }
                        });
                        return Task::batch([cleared, switch]);
                    }
                    QuickToggle::Bluetooth(on) => {
                        let Some(snapshot) = self.quick_toggles.bluetooth.clone() else {
                            return Task::none();
                        };
                        let Some(owner) = snapshot.owner.clone() else {
                            return Task::none();
                        };
                        tokio::spawn(async move {
                            for adapter in &snapshot.adapters {
                                if let Err(error) = bluetooth::set_powered(
                                    &connection,
                                    &owner,
                                    adapter.path.as_str(),
                                    on,
                                )
                                .await
                                {
                                    tracing::warn!(target: "canopa_shell::modules", %error, "Bluetooth switch refused");
                                }
                            }
                        });
                    }
                }
                Task::none()
            }
        }
    }
}

/// "Off", "On", or the connected device: "Headphones" or "2 devices".
fn bluetooth_status(
    snapshot: &bluetooth::Snapshot,
) -> Option<super::module_runtime::ProviderStatus> {
    if snapshot.adapters.is_empty() {
        return None;
    }
    let on = snapshot.adapters.iter().any(|adapter| adapter.powered);
    let connected: Vec<_> = snapshot
        .devices
        .iter()
        .filter(|device| device.connected)
        .collect();
    let summary = match (on, connected.as_slice()) {
        (false, _) => fl!("shell-switch-off"),
        (true, []) => fl!("shell-bluetooth-on"),
        (true, [device]) => device.label.clone(),
        (true, devices) => fl!("shell-bluetooth-connected-count", count = devices.len()),
    };
    Some(super::module_runtime::ProviderStatus {
        summary,
        switch: Some((
            on,
            Message::QuickToggles(Event::Toggle(QuickToggle::Bluetooth(!on))),
        )),
        level: None,
    })
}

#[cfg(test)]
impl Event {
    /// BlueZ answering with this many powered adapters.
    pub(super) fn bluetooth_adapters(count: usize) -> Self {
        Self::Bluetooth(Box::new(ServiceState::Available(bluetooth::Snapshot {
            owner: Some(":1.1".try_into().unwrap()),
            adapters: (0..count)
                .map(|index| bluetooth::Adapter {
                    path: format!("/org/bluez/hci{index}").try_into().unwrap(),
                    powered: true,
                    label: "Test adapter".into(),
                    address: String::new(),
                    discoverable: false,
                    discovering: false,
                })
                .collect(),
            ..Default::default()
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::ModuleId;

    #[test]
    fn hardware_buttons_show_only_what_the_machine_has() {
        let (config, _) = crate::config::load(&canopa_config::Request::Defaults, false).unwrap();
        let (mut app, _) = App::boot(config, vec![]);
        let shown = |app: &App| {
            ["bluetooth", "power-and-brightness", "session-lock"]
                .map(|name| app.module_offered(&ModuleId::new(name)))
        };
        assert_eq!(shown(&app), [false, false, true]);

        // BlueZ running without an adapter is no Bluetooth.
        let _ = app.update(Message::QuickToggles(Event::bluetooth_adapters(0)));
        assert_eq!(shown(&app), [false, false, true]);
        let _ = app.update(Message::QuickToggles(Event::bluetooth_adapters(1)));
        assert_eq!(shown(&app), [true, false, true]);

        // Any one of these is enough for Power & display.
        let _ = app.update(Message::QuickToggles(Event::PowerProfiles(Box::new(
            ServiceState::Available(PowerProfiles::default()),
        ))));
        assert_eq!(shown(&app), [true, true, true]);
        let _ = app.update(Message::QuickToggles(Event::PowerProfiles(Box::new(
            ServiceState::Unavailable,
        ))));
        let light = backlight::Backlight {
            name: "test".into(),
            max: 100,
            value: 50,
        };
        let _ = app.update(Message::QuickToggles(Event::Backlight(Box::new(
            ServiceState::Available(light),
        ))));
        assert_eq!(shown(&app), [true, true, true]);

        // The adapter was unplugged and the daemon stopped.
        for gone in [
            Event::Bluetooth(Box::new(ServiceState::Unavailable)),
            Event::Backlight(Box::new(ServiceState::Unavailable)),
        ] {
            let _ = app.update(Message::QuickToggles(gone));
        }
        assert_eq!(shown(&app), [false, false, true]);
    }

    #[test]
    fn a_replaced_panel_keeps_its_button_without_the_hardware() {
        let (config, _) = crate::config::load(&canopa_config::Request::Defaults, false).unwrap();
        let command =
            crate::config::ConfiguredCommand::argv_for_test("my-bluetooth-panel", Vec::new());
        let present = |config| {
            App::boot(config, vec![])
                .0
                .provider_hardware_present("bluetooth")
        };
        assert!(!present(config.clone()));
        let mut provider = config.clone();
        provider.panel_providers = vec![crate::config::PanelProviderConfig {
            name: "bluetooth".into(),
            command: command.clone(),
        }];
        assert!(present(provider));
        let mut module = config;
        module.modules.retain(|module| module.name != "bluetooth");
        let streaming = crate::config::streaming_module_for_test("bluetooth", command);
        module.modules.push(streaming);
        assert!(present(module));
    }
}
