//! Toolkit-free clients for the system services Canopa presents.
//!
//! System services own state and policy; this crate only reads, observes and
//! asks them. It has no Iced, Wayland or panel-protocol dependency, so the Shell,
//! its headless providers and Settings share one client per service
//! (see `docs/architecture/foundations.md`).
//!
//! | Module | Service | Snapshot | Changes | Commands |
//! | --- | --- | --- | --- | --- |
//! | [`network`] | NetworkManager, systemd-networkd, iwd | [`network::NetworkStatus`] (with kind, VPNs, wired link and [`network::WifiStatus`] on both stacks), [`network::wifi::WifiSnapshot`], [`network::manager::Overview`] (with link details), [`network::iwd::Overview`] (with diagnostics), [`network::networkd::Link`] | [`network::status::watch`], `RuntimeBackend::changes`, [`network::manager::watch`], [`network::iwd::watch`], [`network::networkd::watch`] | Wi-Fi scan, connect, radio ([`network::set_wifi_enabled`]), disconnect, forget; iwd saved networks and auto-connect; profiles (Wi-Fi with WPA-Enterprise, wired IP and DNS, VPN, WireGuard, hotspot, metered, proxy); saved Wi-Fi passwords and [`network::wifi_qr_payload`]; [`network::secret_agent`] |
//! | [`rfkill`] | the kernel's `/dev/rfkill` (`CANOPA_RFKILL_DEVICE` for fakes) | [`rfkill::Airplane`] | [`rfkill::watch`] | [`rfkill::set`] (airplane mode) |
//! | [`bluetooth`] | BlueZ | [`bluetooth::Snapshot`] (with device kind, battery and trust) | [`bluetooth::watch`] | power, visibility, discovery, connect, disconnect, trust, block, forget, [`bluetooth::pair`] |
//! | `audio` (feature `audio`) | PulseAudio protocol (PipeWire) | `audio::AudioSnapshot` (with streams and cards from `audio::mixer`), `audio::Defaults` | `audio::monitor`, `audio::mixer`, `audio::watch_defaults`, `audio::level_meter` | volume, mute, balance, default device, stream volume and mute, card profiles, `audio::change_default` |
//! | [`upower`] | UPower | [`upower::DisplayDevice`], [`upower::PowerSupply`] (batteries, health, lid) | [`upower::watch`], [`upower::watch_power_supply`] | – |
//! | [`power_profiles`] | power-profiles-daemon | [`power_profiles::PowerProfiles`] | [`power_profiles::watch`] | [`power_profiles::PowerProfiles::set`] |
//! | [`power_switches`] | logind's lid switch | [`power_switches::LidAction`] | – | [`power_switches::handle_lid`] |
//! | [`logind`] | systemd-logind | [`logind::Capabilities`], [`logind::InhibitorLock`] | [`logind::watch_capabilities`] | [`logind::request`], [`logind::inhibit`], [`logind::Session::set_brightness`] |
//! | [`backlight`] | sysfs display and keyboard backlights through logind | [`backlight::Backlight`], [`backlight::KeyboardBacklight`] | [`backlight::watch`] (polling), [`backlight::hardware_changes`] | [`backlight::Backlight::set`], `set_level`, `set_perceptual` |
//! | [`timedate`] | systemd-timedated | [`timedate::Clock`] | [`timedate::watch`] | time zone, network time, system clock (polkit) |
//! | [`hostname`] | systemd-hostnamed | [`hostname::Host`] (names, hardware, OS) | [`hostname::watch`] | [`hostname::rename`] (polkit) |
//! | [`locale`] | systemd-localed | [`locale::SystemLocale`] (locale, X11 and console keyboard) | [`locale::watch`] | [`locale::set_locale`], [`locale::set_x11_keyboard`] (polkit) |
//! | [`accounts`] | AccountsService | [`accounts::Accounts`] ([`accounts::User`]: name, type, language, picture, automatic login) | [`accounts::watch`] | add, remove, rename, account type, language, formats, picture, automatic login, password at next login (polkit) |
//! | [`permission_store`] | the portal permission store (session bus) | [`permission_store::Permissions`] per entry | [`permission_store::changes`] | set, revoke, delete |
//! | [`lockdown`] | the Canopa portal backend (session bus) | [`lockdown::Lockdown`] | – | [`lockdown::set_allowed`] |
//! | [`file_chooser`] | the desktop portal (session bus) | – | – | [`file_chooser::open`] |
//! | [`cups_pk_helper`] | cups-pk-helper (CUPS administration through polkit) | – | – | add, remove, default printer, cancel any job |
//! | [`geoclue`] | GeoClue | [`geoclue::Place`] | – | [`geoclue::locate`] (once, city accuracy) |
//! | [`idle`] | `canopa-idle` (session bus) | [`idle::State`] | [`idle::watch`] | [`idle::pause`], [`idle::resume`] |
//! | [`night_light`] | `canopa-night-light` (session bus) | [`night_light::NightLight`] | [`night_light::watch`] | [`night_light::set_active`], [`night_light::preview`] |
//! | [`mpris`] | MPRIS 2 players | [`mpris::Player`] | [`mpris::Registry`] building blocks | [`mpris::control`] |
//! | `recording` (feature `recording`) | PipeWire's graph, `/dev/video*` | `recording::Recording` (microphone, camera, screen) | `recording::watch`, `recording::watch_camera_devices` | – |
//!
//! Observers yield [`ServiceState`]: a missing service is `Unavailable`, not an
//! error, and streams recover by themselves. Commands return [`Error`] or a
//! service-specific error. Every client is async on Tokio; the audio client
//! runs its libpulse main loop on its own thread.
//!
//! Each module starts with an example. Tests use the fakes in `testing`,
//! enabled by the `test-support` feature.

#[macro_use]
pub mod i18n;
pub mod accounts;
#[cfg(feature = "audio")]
pub mod audio;
pub mod backlight;
pub mod bluetooth;
pub mod bus;
pub mod cups_pk_helper;
mod error;
pub mod file_chooser;
pub mod geoclue;
pub mod hostname;
pub mod idle;
pub mod locale;
pub mod lockdown;
pub mod logind;
pub mod mpris;
pub mod network;
pub mod night_light;
pub mod permission_store;
pub mod power_profiles;
pub mod power_switches;
#[cfg(feature = "recording")]
pub mod recording;
pub mod rfkill;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod timedate;
pub mod upower;
pub mod window_preview;
pub mod zones;

pub use error::{Error, ServiceState};
