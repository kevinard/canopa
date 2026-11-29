//! The Network page's subpages: a Wi-Fi network's, a wired link's, a VPN's
//! and the hotspot's details, and the saved Wi-Fi networks. Each leads with
//! a large glyph, the name, its state and the action that changes it.
use super::*;
use canopa_services::network::{iwd, wifi_qr_payload};
use iced::widget::{column, svg};

/// A label and its value, with Copy where the value is worth pasting.
fn fact<'a>(
    forms: &NetworkForms,
    id: &str,
    label: String,
    value: String,
    copy: Option<String>,
) -> Element<'a, Message> {
    facts_list(forms, id, label, vec![value], copy.is_some())
}

/// A label and its values, one per line, with Copy for all of them when
/// `copy` is set.
fn facts_list<'a>(
    forms: &NetworkForms,
    id: &str,
    label: String,
    values: Vec<String>,
    copy: bool,
) -> Element<'a, Message> {
    let copied = copy.then(|| values.join("\n"));
    let lines = column(values.into_iter().map(|value| {
        text(value)
            .size(kit::size::BODY)
            .align_x(direction::text_end())
            .into()
    }))
    .align_x(direction::end());
    let mut parts = vec![lines.into()];
    if let Some(copied) = copied {
        parts.push(copy_button(forms, id, copied));
    }
    kit::row(
        label,
        None,
        direction::row(parts).spacing(6).align_y(Alignment::Center),
    )
}

/// The facts a connected link reports, as rows.
fn facts_rows<'a>(
    forms: &NetworkForms,
    facts: &model::Facts,
    interface: bool,
) -> Vec<Element<'a, Message>> {
    let mut rows = Vec::new();
    for (id, label, ips) in [
        ("network-copy-ipv4", "IPv4", facts.ipv4()),
        ("network-copy-ipv6", "IPv6", facts.ipv6()),
    ] {
        if !ips.is_empty() {
            rows.push(facts_list(forms, id, label.into(), ips, true));
        }
    }
    if let Some(router) = &facts.router {
        rows.push(fact(
            forms,
            "network-copy-router",
            fl!("settings-network-router"),
            router.clone(),
            None,
        ));
    }
    if !facts.dns.is_empty() {
        rows.push(facts_list(
            forms,
            "network-copy-dns",
            "DNS".into(),
            facts.dns.clone(),
            false,
        ));
    }
    if let Some(rate) = facts.rate {
        rows.push(fact(
            forms,
            "network-rate",
            fl!("settings-network-link-rate"),
            model::rate(rate),
            None,
        ));
    }
    if let Some(frequency) = facts.frequency {
        rows.push(fact(
            forms,
            "network-band",
            fl!("settings-network-band"),
            band_label(frequency),
            None,
        ));
    }
    if interface && let Some(name) = &facts.interface {
        rows.push(fact(
            forms,
            "network-interface",
            fl!("settings-network-interface"),
            name.clone(),
            None,
        ));
    }
    if let Some(hardware) = &facts.hardware {
        rows.push(fact(
            forms,
            "network-copy-hardware",
            fl!("settings-network-hardware-address"),
            hardware.clone(),
            Some(hardware.clone()),
        ));
    }
    rows
}

/// "5 GHz · channel 36".
fn band_label(frequency: u32) -> String {
    let (band, channel) = model::band(frequency);
    match channel {
        Some(channel) => fl!(
            "settings-network-band-channel",
            band = band,
            channel = channel
        ),
        None => band.to_owned(),
    }
}

/// The top of a subpage: a large glyph, the name, its state and the
/// action that changes it.
fn hero<'a>(
    lead: Glyph,
    tint: kit::Tint,
    name: String,
    status: impl Into<Element<'a, Message>>,
    action: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut parts = vec![
        glyph(lead, 32.0, tint),
        column![
            semantic(
                Node::heading(name.clone(), 1).key("settings-page-title"),
                text(name)
                    .size(22)
                    .font(kit::strong_font(iced::font::Weight::Semibold))
                    .width(Length::Fill)
                    .align_x(direction::text_start()),
            ),
            status.into(),
        ]
        .spacing(2)
        .width(Length::Fill)
        .into(),
    ];
    parts.extend(action);
    direction::row(parts)
        .spacing(16)
        .align_y(Alignment::Center)
        .into()
}

/// A QR code that joins a network, with "Scan to join" and what else to
/// share beside it.
fn share_code<'a>(payload: &str, beside: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let code: Element<'a, Message> = match model::qr_svg(payload) {
        Some(source) => semantic(
            Node::image(fl!("settings-network-qr-label")).key("network-qr"),
            container(
                svg(svg::Handle::from_memory(source.into_bytes()))
                    .width(148)
                    .height(148),
            )
            .id(QR_CODE)
            .style(|_: &Theme| container::Style {
                background: Some(iced::Color::WHITE.into()),
                border: iced::border::rounded(8),
                ..Default::default()
            })
            .padding(4),
        ),
        None => muted(fl!("settings-network-qr-too-long")),
    };
    let mut words = column![kit::caption(fl!("settings-network-qr-hint"))].spacing(8);
    for part in beside {
        words = words.push(part);
    }
    direction::row([code, words.width(Length::Fill).into()])
        .spacing(20)
        .align_y(Alignment::Center)
        .into()
}

/// The Share section with `rows`.
fn share_card<'a>(rows: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    section(fl!("settings-network-share"), None, rows, Vec::new())
}

impl State {
    pub(super) fn network_subpage<'a>(
        &'a self,
        state: &'a NetworkState,
        subpage: &'a Subpage,
    ) -> Element<'a, Message> {
        match subpage {
            Subpage::Known => self.known_networks(state),
            Subpage::Wifi(id) => self.wifi_details(state, id),
            Subpage::Ethernet(interface) => self.ethernet_details(state, interface),
            Subpage::Vpn(uuid) => self.vpn_details(state, uuid),
            Subpage::Hotspot => self.hotspot_details(state),
        }
    }

    /// Something the subpage showed is gone.
    fn gone(&self) -> Element<'_, Message> {
        card(vec![kit::empty(fl!("settings-network-gone"))])
    }

    fn known_networks<'a>(&'a self, state: &'a NetworkState) -> Element<'a, Message> {
        let in_range = model::wifi_rows(state);
        let rows: Vec<_> = model::saved_networks(state)
            .into_iter()
            .map(|saved| {
                let bars = saved.strength.map(canopa_services::network::signal_bars);
                // The network in use says so, as in the list.
                let in_use = in_range
                    .iter()
                    .any(|row| row.id == saved.id && row.link.in_use());
                // The list's grammar: the name, its state as a suffix, the lock.
                let suffix = if in_use {
                    Some(fl!("settings-network-connected"))
                } else if bars.is_none() {
                    Some(fl!("settings-network-out-of-range"))
                } else {
                    None
                };
                button_row(
                    subpage_key(&Subpage::Wifi(saved.id.clone())),
                    wifi_row_label(&saved.name, saved.security, bars, suffix.as_deref()),
                    glyph(
                        Glyph::Signal(bars.unwrap_or(0)),
                        18.0,
                        if in_use {
                            kit::Tint::Accent
                        } else if bars.is_some() {
                            kit::Tint::Plain
                        } else {
                            kit::Tint::Muted
                        },
                    ),
                    named(&saved.name, suffix.map(|suffix| (suffix, false)), in_use),
                    vec![lock_slot(saved.security), trailing_chevron()],
                    edit(Edit::Open(Some(Subpage::Wifi(saved.id)))),
                )
            })
            .collect();
        if rows.is_empty() {
            return card(vec![kit::empty(fl!("settings-network-no-saved"))]);
        }
        card(rows)
    }

    fn wifi_details<'a>(&'a self, state: &'a NetworkState, id: &'a WifiId) -> Element<'a, Message> {
        let page = &self.network;
        let forms = &self.network_forms;
        let Some(details) = model::wifi_details(state, id) else {
            return self.gone();
        };
        let name = details.name.as_str();
        let control = id.control();
        let pending = page.live.pending(&control).is_some();
        let link = details.row.as_ref().map(|row| row.link);
        let status = match link {
            Some(Link::Connected) => fl!("settings-network-connected"),
            Some(Link::SignIn) => fl!("settings-network-sign-in"),
            Some(Link::NoInternet) => fl!("settings-network-reach-none"),
            Some(Link::Connecting) => fl!("settings-network-connecting"),
            _ if pending => fl!("settings-network-connecting"),
            Some(_) if details.saved.is_some() => fl!("settings-network-saved-short"),
            Some(_) => fl!("settings-network-in-range"),
            None => fl!("settings-network-out-of-range"),
        };
        // Band and channel have their own row below; a lock says the
        // network is secured, as in the list.
        let action = details
            .row
            .as_ref()
            .and_then(|row| match row.link.action() {
                model::LinkAction::Disconnect => {
                    let message = match row.source {
                        Source::Manager { saved, .. } => {
                            apply(NetworkAction::Deactivate(saved?.active.as_ref()?.0.clone()))
                        }
                        Source::Iwd(network) => {
                            apply(NetworkAction::Iwd(IwdAction::Disconnect(network.clone())))
                        }
                    };
                    Some(row_button(
                        "network-disconnect".into(),
                        fl!("settings-network-disconnect"),
                        Some(message),
                        kit::Treatment::Secondary,
                    ))
                }
                model::LinkAction::Connect => Some(row_button(
                    "network-connect".into(),
                    fl!("settings-network-connect"),
                    (!pending).then(|| edit(Edit::Join(id.clone()))),
                    kit::Treatment::Primary,
                )),
            });
        let current = link.is_some_and(Link::in_use);
        let bars = details.row.as_ref().map_or(0, WifiRow::bars);
        let mut body = column![hero(
            Glyph::Signal(bars),
            if current {
                kit::Tint::Accent
            } else {
                kit::Tint::Plain
            },
            name.to_owned(),
            direction::row([
                muted(status),
                if id.security == Security::Open {
                    iced::widget::space().width(0).into()
                } else {
                    glyph(Glyph::Lock, 14.0, kit::Tint::Muted)
                },
            ])
            .spacing(6)
            .align_y(Alignment::Center),
            action,
        )]
        .spacing(24);
        let mut statuses = vec![control.clone()];
        if let Some(Source::Manager {
            saved: Some(saved), ..
        }) = details.row.as_ref().map(|row| row.source)
            && let Some((active, _)) = &saved.active
        {
            statuses.push(format!("active-{active}"));
        }
        for control in &statuses {
            if page.live.control(control) != crate::live::ControlStatus::Idle {
                body = body.push(page.control_status(control, message));
            }
        }
        // What can be set for a saved network.
        let mut settings = Vec::new();
        let mut forget = None;
        match details.saved.as_ref().map(|saved| saved.source) {
            Some(model::Saved::Manager(connection)) => {
                settings.extend(self.connection_settings(connection));
                forget = Some((
                    apply(NetworkAction::Forget(Target::from(connection))),
                    format!("connection-{}", connection.uuid),
                ));
            }
            Some(model::Saved::Iwd(known)) => {
                settings.push(self.iwd_autoconnect(known));
                forget = Some((
                    apply(NetworkAction::Iwd(IwdAction::Forget(known.clone()))),
                    format!("known-{}", known.name),
                ));
            }
            None => {}
        }
        if !settings.is_empty() {
            body = body.push(card(settings));
        }
        if let Some(facts) = &details.facts {
            let rows = facts_rows(forms, facts, false);
            if !rows.is_empty() {
                body = body.push(card(rows));
            }
            if state.manager().is_none() {
                body = body.push(networkd_note(facts));
            }
        }
        if let Some(model::Saved::Manager(connection)) =
            details.saved.as_ref().map(|saved| saved.source)
        {
            body = body.push(self.ip_settings(connection));
            if let Some(share) = self.wifi_share(connection, name, id.security) {
                body = body.push(share);
            }
        }
        if let Some((message, control)) = forget {
            body =
                body.push(self.forget(fl!("settings-network-forget-network"), message, &control));
        }
        body.into()
    }

    /// Connect automatically and, on NetworkManager, Metered.
    fn connection_settings<'a>(&'a self, connection: &'a Connection) -> Vec<Element<'a, Message>> {
        let page = &self.network;
        let target = Target::from(connection);
        let key = |kind: &str| format!("change-{}-{kind}", connection.uuid);
        let autoconnect = match page.live.pending(&key("autoconnect")) {
            Some(NetworkAction::Change(_, Change::Autoconnect(value))) => *value,
            _ => connection.autoconnect,
        };
        let metered = match page.live.pending(&key("metered")) {
            Some(NetworkAction::Change(_, Change::Metered(value))) => *value,
            _ => connection.metered,
        };
        let mut rows = vec![
            column![
                toggle(
                    "network-autoconnect",
                    fl!("settings-network-autoconnect"),
                    autoconnect,
                    apply(NetworkAction::Change(
                        target.clone(),
                        Change::Autoconnect(!autoconnect),
                    )),
                ),
                page.control_status(&key("autoconnect"), message),
            ]
            .spacing(4)
            .into(),
        ];
        if !connection.kind.is_vpn() {
            let segments = METERED.iter().map(|choice| {
                self.segment(
                    format!("network-metered-{choice:?}").to_lowercase(),
                    metered_label(*choice),
                    Some(apply(NetworkAction::Change(
                        target.clone(),
                        Change::Metered(*choice),
                    ))),
                    *choice == metered,
                )
            });
            rows.push(
                column![
                    kit::row(
                        fl!("settings-network-metered"),
                        None,
                        kit::segmented(segments),
                    ),
                    page.control_status(&key("metered"), message),
                ]
                .spacing(4)
                .into(),
            );
        }
        rows
    }

    fn iwd_autoconnect<'a>(&'a self, known: &'a iwd::KnownNetwork) -> Element<'a, Message> {
        let page = &self.network;
        let control = format!("known-{}-autoconnect", known.name);
        let enabled = match page.live.pending(&control) {
            Some(NetworkAction::Iwd(IwdAction::Autoconnect(_, value))) => *value,
            _ => known.autoconnect,
        };
        column![
            toggle(
                "network-autoconnect",
                fl!("settings-network-autoconnect"),
                enabled,
                apply(NetworkAction::Iwd(IwdAction::Autoconnect(
                    known.clone(),
                    !enabled
                ))),
            ),
            page.control_status(&control, message),
        ]
        .spacing(4)
        .into()
    }

    /// A destructive button at the end of a subpage, with its result.
    fn forget<'a>(
        &'a self,
        label: String,
        message_: Message,
        control: &str,
    ) -> Element<'a, Message> {
        column![
            container(row_button(
                "network-forget".into(),
                label,
                Some(message_),
                kit::Treatment::Destructive,
            )),
            self.network.control_status(control, message),
        ]
        .spacing(6)
        .into()
    }

    /// Sharing a saved network: a QR code phones scan, and its password.
    /// NetworkManager reads the password only when asked, since it may ask
    /// polkit first.
    fn wifi_share<'a>(
        &'a self,
        connection: &'a Connection,
        name: &str,
        security: Security,
    ) -> Option<Element<'a, Message>> {
        let forms = &self.network_forms;
        // Phones join a hidden network only when the code says so.
        let hidden = matches!(connection.kind, ConnectionKind::Wifi { hidden: true, .. });
        match security {
            Security::Enterprise => None,
            // Nothing secret: the code shows at once.
            Security::Open => Some(share_card(vec![share_code(
                &wifi_qr_payload(name, Security::Open, None, hidden),
                Vec::new(),
            )])),
            Security::Personal => {
                let shown = forms
                    .shared
                    .as_ref()
                    .filter(|(path, _)| *path == connection.path)
                    .map(|(_, result)| result);
                // One control shows and hides the code, so the focus keeps a
                // place and hiding drops the password.
                let toggle = kit::row(
                    fl!("settings-network-share-network"),
                    None,
                    row_button(
                        "network-share".into(),
                        if shown.is_some() {
                            fl!("settings-network-hide-qr")
                        } else {
                            fl!("settings-network-show-qr")
                        },
                        Some(edit(match shown {
                            Some(_) => Edit::HideShare,
                            None => Edit::Share(connection.path.clone()),
                        })),
                        kit::Treatment::Secondary,
                    ),
                );
                let mut rows = vec![toggle];
                match shown {
                    Some(Ok(Some(password))) => {
                        let mut beside = Vec::new();
                        if forms.reveal {
                            beside.push(
                                direction::row([
                                    text(password.clone()).size(kit::size::BODY).into(),
                                    copy_button(forms, "network-copy-password", password.clone()),
                                ])
                                .spacing(6)
                                .align_y(Alignment::Center)
                                .into(),
                            );
                        }
                        // Aligned with "Scan to join" above it.
                        beside.push(flush_link(
                            "network-reveal".into(),
                            if forms.reveal {
                                fl!("settings-network-hide-password")
                            } else {
                                fl!("settings-network-show-password")
                            },
                            edit(Edit::RevealPassword),
                        ));
                        rows.push(semantic(
                            Node::status(fl!("settings-network-qr-shown")).key("network-qr-status"),
                            share_code(
                                &wifi_qr_payload(name, Security::Personal, Some(password), hidden),
                                beside,
                            ),
                        ));
                    }
                    Some(result) => rows.push(muted(match result {
                        Err(error) => error.clone(),
                        Ok(_) => fl!("settings-network-no-password"),
                    })),
                    None => {}
                }
                Some(share_card(rows))
            }
        }
    }

    /// NetworkManager's address, DNS and proxy editors, behind a disclosure.
    fn ip_settings<'a>(&'a self, connection: &'a Connection) -> Element<'a, Message> {
        let page = &self.network;
        let forms = &self.network_forms;
        let key = |kind: &str| format!("change-{}-{kind}", connection.uuid);
        let ip = |family: &'static str,
                  title: &'static str,
                  current: &str,
                  fields: [Field; 3]|
         -> Element<'a, Message> {
            let manual = current == "manual";
            let choose = if family == "ipv4" {
                Pick::Ip4
            } else {
                Pick::Ip6
            };
            let mut group = column![
                text(title).font(kit::strong_font(iced::font::Weight::Semibold)),
                pick(
                    format!("network-{family}-method"),
                    options(&IP_METHODS, |id| ip_label(family, id)),
                    Some(current.to_owned()),
                    move |value| edit(Edit::Choose(choose, value)),
                ),
            ]
            .spacing(8);
            if manual {
                group = group
                    .push(text_field(
                        forms,
                        fields[0],
                        fl!("settings-network-ip-addresses"),
                    ))
                    .push(text_field(
                        forms,
                        fields[1],
                        fl!("settings-network-ip-gateway"),
                    ));
            }
            group
                .push(text_field(forms, fields[2], fl!("settings-network-ip-dns")))
                .push(row_button(
                    format!("network-{family}-apply"),
                    fl!("settings-network-apply"),
                    Some(edit(Edit::ApplyIp(family))),
                    kit::Treatment::Secondary,
                ))
                .push(page.control_status(&key(family), message))
                .into()
        };
        let content = move || -> Element<'a, Message> {
            let mut proxy = column![
                text(fl!("settings-network-proxy"))
                    .font(kit::strong_font(iced::font::Weight::Semibold)),
                pick(
                    "network-proxy",
                    options(&PROXY, proxy_label),
                    Some(forms.proxy.clone()),
                    |value| { edit(Edit::Choose(Pick::Proxy, value)) }
                ),
            ]
            .spacing(8);
            match forms.proxy.as_str() {
                "manual" => {
                    proxy = proxy.push(text_field(
                        forms,
                        Field::Proxy,
                        fl!("settings-network-proxy-server"),
                    ));
                }
                "auto" => {
                    proxy = proxy.push(text_field(
                        forms,
                        Field::Proxy,
                        fl!("settings-network-proxy-url"),
                    ));
                }
                _ => {}
            }
            let proxy = proxy
                .push(row_button(
                    "network-proxy-apply".into(),
                    fl!("settings-network-apply"),
                    Some(edit(Edit::ApplyProxy)),
                    kit::Treatment::Secondary,
                ))
                .push(kit::caption(fl!("settings-network-proxy-hint")))
                .push(page.control_status(&key("proxy"), message));
            column![
                ip(
                    "ipv4",
                    "IPv4",
                    &forms.ip4,
                    [Field::Ip4Address, Field::Ip4Gateway, Field::Ip4Dns],
                ),
                ip(
                    "ipv6",
                    "IPv6",
                    &forms.ip6,
                    [Field::Ip6Address, Field::Ip6Gateway, Field::Ip6Dns],
                ),
                proxy,
            ]
            .spacing(20)
            .into()
        };
        card(vec![self.disclosure(
            "network-ip-settings",
            fl!("settings-network-ip-settings"),
            content,
        )])
    }

    fn ethernet_details<'a>(
        &'a self,
        state: &'a NetworkState,
        interface: &str,
    ) -> Element<'a, Message> {
        let forms = &self.network_forms;
        let links = model::wired(state);
        let Some((index, link)) = links
            .iter()
            .enumerate()
            .find(|(_, link)| link.interface == interface)
        else {
            return self.gone();
        };
        let action = link
            .connection
            .and_then(|connection| connection.active.as_ref())
            .map(|(active, _)| {
                row_button(
                    "network-disconnect".into(),
                    fl!("settings-network-disconnect"),
                    Some(apply(NetworkAction::Deactivate(active.clone()))),
                    kit::Treatment::Secondary,
                )
            });
        let mut body = column![hero(
            Glyph::Ethernet,
            if link.connected {
                kit::Tint::Accent
            } else {
                kit::Tint::Muted
            },
            ethernet_title(links.len() > 1, index),
            muted(ethernet_status(link)),
            action,
        )]
        .spacing(24);
        if let Some((active, _)) = link
            .connection
            .and_then(|connection| connection.active.as_ref())
        {
            let control = format!("active-{active}");
            if self.network.live.control(&control) != crate::live::ControlStatus::Idle {
                body = body.push(self.network.control_status(&control, message));
            }
        }
        if let Some(connection) = link.connection {
            body = body.push(card(self.connection_settings(connection)));
        }
        let mut facts = link.facts.clone();
        if !link.connected {
            facts = model::Facts {
                interface: facts.interface,
                hardware: facts.hardware,
                ..Default::default()
            };
        }
        let rows = facts_rows(forms, &facts, true);
        if !rows.is_empty() {
            body = body.push(card(rows));
        }
        match link.connection {
            Some(connection) => body = body.push(self.ip_settings(connection)),
            None if state.manager().is_none() => body = body.push(networkd_note(&link.facts)),
            None => {}
        }
        body.into()
    }

    fn vpn_details<'a>(&'a self, state: &'a NetworkState, uuid: &str) -> Element<'a, Message> {
        let page = &self.network;
        let Some(connection) = state.manager().and_then(|manager| {
            manager
                .overview
                .connections
                .iter()
                .find(|connection| connection.uuid == uuid)
        }) else {
            return self.gone();
        };
        let target = Target::from(connection);
        let (status, label, action, treatment) = match &connection.active {
            Some((path, _)) => (
                fl!("settings-network-connected"),
                fl!("settings-network-disconnect"),
                NetworkAction::Deactivate(path.clone()),
                kit::Treatment::Secondary,
            ),
            None => (
                fl!("settings-network-disconnected"),
                fl!("settings-network-connect"),
                NetworkAction::Activate(target.clone()),
                kit::Treatment::Primary,
            ),
        };
        let control = action.control();
        let kind = match &connection.kind {
            ConnectionKind::WireGuard => "WireGuard".to_owned(),
            ConnectionKind::Vpn(service) => service.rsplit('.').next().unwrap_or("VPN").to_owned(),
            _ => "VPN".to_owned(),
        };
        let mut body = column![hero(
            Glyph::Vpn,
            if connection.active.is_some() {
                kit::Tint::Accent
            } else {
                kit::Tint::Muted
            },
            connection.id.clone(),
            muted(format!("{kind} · {status}")),
            Some(row_button(
                "network-vpn-connect".into(),
                label,
                Some(apply(action)),
                treatment,
            )),
        )]
        .spacing(24);
        if page.live.control(&control) != crate::live::ControlStatus::Idle {
            body = body.push(page.control_status(&control, message));
        }
        body = body.push(card(self.connection_settings(connection)));
        body.push(self.forget(
            fl!("settings-network-forget-vpn"),
            apply(NetworkAction::Forget(target)),
            &format!("connection-{}", connection.uuid),
        ))
        .into()
    }

    fn hotspot_details<'a>(&'a self, state: &'a NetworkState) -> Element<'a, Message> {
        let page = &self.network;
        let forms = &self.network_forms;
        let Some(manager) = state
            .manager()
            .filter(|manager| wifi_device(manager).is_some())
        else {
            return self.gone();
        };
        let saved = hotspot(manager);
        let active = saved.and_then(|saved| saved.active.as_ref());
        let (action, control) = match (active, saved) {
            (Some((path, _)), _) => (
                row_button(
                    "network-hotspot-stop".into(),
                    fl!("settings-network-hotspot-stop"),
                    Some(apply(NetworkAction::Deactivate(path.clone()))),
                    kit::Treatment::Secondary,
                ),
                format!("active-{path}"),
            ),
            (None, saved) => (
                row_button(
                    "network-hotspot-start".into(),
                    fl!("settings-network-hotspot-start"),
                    // A new hotspot needs a name and a valid password first.
                    (saved.is_some()
                        || !forms.get(Field::HotspotSsid).trim().is_empty()
                            && passphrase_is_valid(forms.get(Field::HotspotPassword)))
                    .then(|| edit(Edit::StartHotspot)),
                    kit::Treatment::Primary,
                ),
                saved.map_or_else(
                    || "hotspot".into(),
                    |saved| format!("connection-{}", saved.uuid),
                ),
            ),
        };
        let mut body = column![hero(
            Glyph::Hotspot,
            if active.is_some() {
                kit::Tint::Accent
            } else {
                kit::Tint::Muted
            },
            fl!("settings-network-hotspot"),
            muted(if active.is_some() {
                fl!("settings-network-hotspot-on")
            } else {
                fl!("settings-network-hotspot-off")
            }),
            Some(action),
        )]
        .spacing(24);
        if page.live.control(&control) != crate::live::ControlStatus::Idle {
            body = body.push(page.control_status(&control, message));
        }
        match saved {
            Some(saved) => {
                let name = match &saved.kind {
                    ConnectionKind::Wifi { ssid, .. } => String::from_utf8_lossy(ssid).into_owned(),
                    _ => saved.id.clone(),
                };
                body = body.push(card(vec![fact(
                    forms,
                    "network-hotspot-name",
                    fl!("settings-network-name"),
                    name.clone(),
                    None,
                )]));
                if let Some(share) = self.wifi_share(saved, &name, Security::Personal) {
                    body = body.push(share);
                }
                if active.is_none() {
                    body = body.push(self.forget(
                        fl!("settings-network-hotspot-forget"),
                        apply(NetworkAction::Forget(Target::from(saved))),
                        &format!("connection-{}", saved.uuid),
                    ));
                }
            }
            None => {
                let name = forms.get(Field::HotspotSsid);
                let password = forms.get(Field::HotspotPassword);
                body = body.push(card(vec![
                    text_field(forms, Field::HotspotSsid, fl!("settings-network-name")),
                    column![
                        secret(
                            "hotspotpassword",
                            Some(fl!("settings-network-hotspot-password")),
                            String::new(),
                            password,
                            |value| edit(Edit::Text(Field::HotspotPassword, value)),
                            None,
                            FieldLook::revealable(forms.reveal_field),
                        ),
                        password_feedback(password, None),
                    ]
                    .spacing(6)
                    .into(),
                ]));
                if !name.trim().is_empty() && passphrase_is_valid(password) {
                    body = body.push(share_card(vec![share_code(
                        &wifi_qr_payload(name.trim(), Security::Personal, Some(password), false),
                        Vec::new(),
                    )]));
                }
            }
        }
        body.push(kit::footnote(fl!("settings-network-hotspot-hint")))
            .into()
    }
}

/// Where networkd takes a link's addresses from.
fn networkd_note<'a>(facts: &model::Facts) -> Element<'a, Message> {
    kit::footnote(match &facts.file {
        Some(file) => fl!("settings-network-networkd-file", file = file.as_str()),
        None => fl!("settings-network-wired-networkd-hint"),
    })
}
