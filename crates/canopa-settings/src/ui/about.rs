//! The About page: the device name (changed through hostnamed and polkit),
//! the hardware and the software.
use super::{Message, State, kit, live_page::LivePage, settings_group};
use crate::{
    about::{AboutAction, AboutService, AboutState, binary_size, decimal_size},
    firmware::{Finish, Firmware, FirmwareAction, FirmwareService, FirmwareState},
    live::{ControlStatus, Event, LiveAction, Status},
};
use canopa_ui::direction;
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, text},
};

pub(super) type AboutPage = LivePage<AboutService>;
pub(super) type FirmwarePage = LivePage<FirmwareService>;

/// The program that formats and encrypts drives (ADR 0177).
const DISKS: &str = "gnome-disks";

fn disks_program() -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    let folders: Vec<_> = std::env::split_paths(&path).collect();
    canopa_apps::find_program(DISKS, &folders)
}

pub(super) fn message(event: Event<AboutService>) -> Message {
    Message::About(event)
}

fn muted<'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    text(label).size(13).style(canopa_ui::muted).into()
}

fn fact<'a>(label: String, value: String) -> Element<'a, Message> {
    direction::row([
        text(label)
            .width(Length::Fixed(170.))
            .align_x(direction::text_start())
            .style(canopa_ui::muted)
            .into(),
        text(value)
            .width(Length::Fill)
            .align_x(direction::text_end())
            .into(),
    ])
    .spacing(12)
    .into()
}

#[derive(Clone, Debug)]
pub(super) enum Edit {
    Name(String),
    Rename,
    /// Ask before updating this device, or stop asking.
    ConfirmFirmware(Option<String>),
    UpdateFirmware(String),
    OpenDisks,
}

impl State {
    pub(super) fn about_edit(&mut self, change: Edit) -> Task<Message> {
        match change {
            Edit::Name(name) => {
                self.about_name = Some(name.chars().filter(|c| !c.is_control()).take(64).collect());
                Task::none()
            }
            Edit::Rename => match self.about_name.take() {
                Some(name) => self
                    .about
                    .update(Event::Apply(AboutAction::Rename(name)), message),
                None => Task::none(),
            },
            Edit::ConfirmFirmware(id) => {
                let shown = match (&id, &self.firmware_confirm) {
                    (Some(_), _) => Some("firmware-cancel".to_owned()),
                    (None, Some(asked)) => Some(format!("firmware-update-{asked}")),
                    (None, None) => None,
                };
                self.firmware_confirm = id;
                shown.map_or_else(Task::none, iced::widget::operation::focus)
            }
            Edit::UpdateFirmware(id) => {
                self.firmware_confirm = None;
                self.firmware
                    .update(Event::Apply(FirmwareAction::Update(id)), Message::Firmware)
            }
            Edit::OpenDisks => {
                self.notice.clear();
                if let Some(Err(error)) = disks_program().map(|path| {
                    std::process::Command::new(path)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn()
                }) {
                    self.notice = error.to_string();
                }
                Task::none()
            }
        }
    }

    fn firmware_row<'a>(&'a self, device: &'a Firmware) -> Element<'a, Message> {
        let control = FirmwareAction::Update(device.id.clone()).control();
        let applying = self.firmware.live.control(&control) == ControlStatus::Applying;
        let confirming = self.firmware_confirm.as_deref() == Some(device.id.as_str());
        let detail = if device.waiting {
            match device.finish {
                Finish::Shutdown => fl!("settings-firmware-waiting-shutdown"),
                _ => fl!("settings-firmware-waiting-restart"),
            }
        } else if let Some(update) = &device.update {
            let available = fl!(
                "settings-firmware-available",
                version = device.version.as_str(),
                update = update.as_str()
            );
            match device.finish {
                Finish::Immediately => available,
                Finish::Restart => fl!("settings-firmware-restarts", available = available),
                Finish::Shutdown => fl!("settings-firmware-shuts-down", available = available),
            }
        } else {
            device.version.clone()
        };
        let trailing: Element<'_, Message> = if device.update.is_none() {
            muted(if device.waiting {
                String::new()
            } else {
                fl!("settings-firmware-up-to-date")
            })
        } else if confirming {
            direction::row([
                self.treated_action(
                    "firmware-cancel",
                    fl!("settings-firmware-cancel"),
                    Some(Message::AboutForm(Edit::ConfirmFirmware(None))),
                    kit::Treatment::Secondary,
                ),
                self.treated_action(
                    "firmware-confirm",
                    fl!("settings-firmware-confirm-button"),
                    Some(Message::AboutForm(Edit::UpdateFirmware(device.id.clone()))),
                    kit::Treatment::Primary,
                ),
            ])
            .spacing(8)
            .into()
        } else {
            self.treated_action(
                format!("firmware-update-{}", device.id),
                fl!("settings-firmware-update"),
                (!applying)
                    .then(|| Message::AboutForm(Edit::ConfirmFirmware(Some(device.id.clone())))),
                kit::Treatment::Primary,
            )
        };
        let detail = if confirming {
            fl!("settings-firmware-confirm")
        } else {
            detail
        };
        let row = column![kit::row(device.name.clone(), Some(detail), trailing)].spacing(8);
        row.push(self.firmware.control_status(&control, Message::Firmware))
            .into()
    }

    fn firmware_section<'a>(&'a self, state: &'a FirmwareState) -> Element<'a, Message> {
        let control = FirmwareAction::Check.control();
        let applying = self.firmware.live.control(&control) == ControlStatus::Applying;
        let checked = state.checked.map(|checked| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |now| now.as_secs() as i64);
            fl!(
                "settings-firmware-checked",
                when = canopa_i18n::format::relative(now - checked)
            )
        });
        let check = column![
            kit::row(
                fl!("settings-firmware-look"),
                checked,
                self.treated_action(
                    "firmware-check",
                    fl!("settings-firmware-check"),
                    (!applying).then_some(Message::Firmware(Event::Apply(FirmwareAction::Check))),
                    kit::Treatment::Secondary,
                ),
            ),
            self.firmware.control_status(&control, Message::Firmware),
        ]
        .spacing(8);
        settings_group(
            fl!("settings-about-firmware"),
            kit::rows(
                state
                    .devices
                    .iter()
                    .map(|device| self.firmware_row(device))
                    .chain([check.into()]),
            ),
        )
    }

    fn about_sections<'a>(&'a self, state: &'a AboutState) -> Element<'a, Message> {
        let info = &state.system;
        let name: Element<'_, Message> = match &state.host {
            None => kit::caption(fl!("settings-about-no-hostnamed-hint")),
            Some(host) => {
                let current = host.pretty_or_static();
                let typed = self.about_name.as_deref().unwrap_or(current);
                let changed = self
                    .about_name
                    .as_deref()
                    .is_some_and(|name| !name.trim().is_empty() && name.trim() != current);
                column![
                    kit::row(
                        fl!("settings-about-device-name"),
                        Some(fl!(
                            "settings-about-network-name",
                            name = if host.static_hostname.is_empty() {
                                host.hostname.as_str()
                            } else {
                                host.static_hostname.as_str()
                            }
                        )),
                        // Rename appears once the typed name differs.
                        direction::row(
                            [Some(super::bare_field(
                                "about-name",
                                fl!("settings-about-device-name"),
                                "",
                                typed,
                                |value| Message::AboutForm(Edit::Name(value)),
                                Length::Fixed(kit::PICK_WIDTH),
                            ))]
                            .into_iter()
                            .chain([changed.then(|| {
                                self.treated_action(
                                    "settings-button-rename",
                                    fl!("settings-about-rename"),
                                    Some(Message::AboutForm(Edit::Rename)),
                                    super::kit::Treatment::Primary,
                                )
                            })])
                            .flatten(),
                        )
                        .spacing(8)
                        .align_y(Alignment::Center),
                    ),
                    self.about.control_status("name", message),
                ]
                .spacing(8)
                .into()
            }
        };
        let host = state.host.as_ref();
        let pick = |from_host: Option<&String>, local: &String| {
            from_host
                .filter(|value| !value.is_empty())
                .unwrap_or(local)
                .clone()
        };
        let vendor = pick(host.map(|h| &h.vendor), &info.vendor);
        let model = pick(host.map(|h| &h.model), &info.model);
        let mut hardware: Vec<Element<'_, Message>> = Vec::new();
        let computer = [vendor, model]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if !computer.is_empty() {
            hardware.push(fact(fl!("settings-about-model"), computer));
        }
        if !info.cpu.is_empty() {
            hardware.push(fact(
                fl!("settings-about-processor"),
                if info.cores > 1 {
                    format!("{} × {}", info.cpu, info.cores)
                } else {
                    info.cpu.clone()
                },
            ));
        }
        if info.memory_bytes > 0 {
            hardware.push(fact(
                fl!("settings-about-memory"),
                binary_size(info.memory_bytes),
            ));
        }
        for (index, graphics) in info.graphics.iter().enumerate() {
            hardware.push(fact(
                if index == 0 {
                    fl!("settings-about-graphics")
                } else {
                    String::new()
                },
                graphics.clone(),
            ));
        }
        if !info.disks.is_empty() {
            let total: u64 = info.disks.iter().map(|(_, size)| size).sum();
            let detail = info
                .disks
                .iter()
                .map(|(name, size)| {
                    fl!(
                        "settings-about-disk",
                        name = name.as_str(),
                        size = decimal_size(*size)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            hardware.push(fact(
                fl!("settings-about-disk-capacity"),
                fl!(
                    "settings-about-disks",
                    total = decimal_size(total),
                    disks = detail
                ),
            ));
        }
        let updates = match self.firmware.live.status() {
            Status::Ready(state) => state.as_ref(),
            Status::Loading | Status::Unavailable(_) => None,
        };
        let firmware = pick(host.map(|h| &h.firmware), &info.firmware);
        // The firmware section shows it when fwupd knows this computer.
        let listed = updates.is_some_and(|state| {
            state
                .devices
                .iter()
                .any(|device| device.version == firmware)
        });
        if !firmware.is_empty() && !listed {
            hardware.push(fact(fl!("settings-about-firmware"), firmware));
        }
        hardware.push(kit::row(
            fl!("settings-about-format-drive"),
            Some("GNOME Disks".to_owned()),
            if disks_program().is_some() {
                self.treated_action(
                    "about-open-disks",
                    fl!("settings-about-open-disks"),
                    Some(Message::AboutForm(Edit::OpenDisks)),
                    kit::Treatment::Secondary,
                )
            } else {
                muted(fl!("settings-about-not-installed"))
            },
        ));
        let os = [info.os_name.as_str(), info.os_version.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let mut software: Vec<Element<'_, Message>> = vec![fact(fl!("settings-about-os"), os)];
        if !info.os_build.is_empty() {
            software.push(fact(fl!("settings-about-build"), info.os_build.clone()));
        }
        let kernel = pick(host.map(|h| &h.kernel), &info.kernel);
        if !kernel.is_empty() {
            software.push(fact(fl!("settings-about-kernel"), kernel));
        }
        software.push(fact("Canopa".into(), info.canopa_version.clone()));
        column![
            settings_group(fl!("settings-about-name"), name),
            settings_group(fl!("settings-about-hardware"), kit::rows(hardware)),
        ]
        .push(updates.map(|state| self.firmware_section(state)))
        .push(settings_group(
            fl!("settings-about-software"),
            kit::rows(software),
        ))
        .spacing(28)
        .into()
    }

    pub(super) fn about_view(&self) -> Element<'_, Message> {
        self.about.view(message, |state| self.about_sections(state))
    }
}
