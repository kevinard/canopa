//! Network module subscription over the shared status observer and the
//! rfkill radios, merged into one reading.
use crate::modules::network::{NetworkEvent, NetworkState};
use canopa_services::{
    ServiceState,
    network::{NetworkStatus, status},
    rfkill,
};
use iced::futures::StreamExt;

struct NetworkConnData(zbus::Connection);

impl std::hash::Hash for NetworkConnData {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        "network-subscription".hash(h);
        self.0.unique_name().hash(h);
        self.0.server_guid().hash(h);
    }
}

/// One side of the merged stream.
enum Update {
    Status(ServiceState<NetworkStatus>),
    Radios(ServiceState<rfkill::Airplane>),
}

fn build_network_stream(
    data: &NetworkConnData,
) -> std::pin::Pin<Box<dyn iced::futures::Stream<Item = crate::app::Message> + Send + 'static>> {
    let updates = iced::futures::stream::select(
        status::watch(data.0.clone()).map(Update::Status),
        rfkill::watch().map(Update::Radios),
    );
    Box::pin(
        updates
            .scan(
                // The last status (`None` before the first), and the radios.
                (None::<Option<NetworkStatus>>, rfkill::Airplane::default()),
                |(status, airplane), update| {
                    match update {
                        Update::Status(ServiceState::Available(reading)) => {
                            *status = Some(Some(reading));
                        }
                        Update::Status(ServiceState::Unavailable) => *status = Some(None),
                        Update::Radios(ServiceState::Available(radios)) => *airplane = radios,
                        Update::Radios(ServiceState::Unavailable) => {
                            *airplane = rfkill::Airplane::default();
                        }
                    }
                    // Before the first status reading, the radios alone say nothing.
                    let event = status.as_ref().map(|status| match status {
                        Some(status) => NetworkEvent::StateChanged(reading(status, *airplane)),
                        None => NetworkEvent::Unavailable,
                    });
                    std::future::ready(Some(event))
                },
            )
            .filter_map(|event| {
                std::future::ready(event.map(|event| {
                    crate::app::Message::Modules(crate::app::messages::ModuleRuntimeEvent::Network(
                        event,
                    ))
                }))
            }),
    )
}

fn reading(status: &NetworkStatus, airplane: rfkill::Airplane) -> NetworkState {
    let mut wifi = status.wifi.clone();
    // iwd does not report a hardware switch; rfkill does.
    if let Some(wifi) = &mut wifi {
        wifi.hardware_blocked |= airplane.wifi_hard_blocked;
    }
    NetworkState {
        connectivity: status.connectivity.clone(),
        label: status.label.clone(),
        kind: status.kind,
        vpn: status.vpn.clone(),
        wifi,
        wired: status.wired,
        airplane,
        wifi_refusal: None,
        airplane_refusal: None,
    }
}

/// Returns an Iced subscription for network state.
/// Tries NetworkManager first; falls back to systemd-networkd; emits Unavailable if both absent.
pub(crate) fn network_subscription(
    conn: zbus::Connection,
) -> iced::Subscription<crate::app::Message> {
    iced::Subscription::run_with(NetworkConnData(conn), build_network_stream)
}
