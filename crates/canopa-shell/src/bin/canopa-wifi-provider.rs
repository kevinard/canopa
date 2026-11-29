use canopa_panel_protocol::v1::{
    ExternalPanelDocument, ExternalPanelElement, ExternalPanelSeverity, ProviderEvent,
};
use canopa_panel_protocol::v5::Update;
use canopa_services::network::wifi::backends::choose_backend;
use canopa_shell::wifi_provider::transport::{Action, Transport};
use canopa_shell::wifi_provider::{View, WifiBackendErrorCategory, WifiPanelProvider};

/// The Shell's messages, checked against its English file.
macro_rules! fl {
    ($($args:tt)*) => {
        canopa_i18n::checked_fl!(canopa_shell::i18n::LOADER.get(), $($args)*)
    };
}

#[tokio::main]
async fn main() {
    canopa_i18n::init();
    if let Err(err) = run().await {
        eprintln!("canopa-wifi-provider: {err}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let transport = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["--protocol", "niribar-v1"] => Transport::V1,
        [] | ["--protocol", "canopa-v5"] => Transport::v5(),
        _ => return Err("usage: canopa-wifi-provider [--protocol niribar-v1|canopa-v5]".into()),
    };
    let mut stdin = tokio::io::BufReader::new(tokio::io::stdin());
    let mut stdout = tokio::io::stdout();
    transport.handshake(&mut stdin).await?;

    let mut initial = true;
    let backend = loop {
        if let Some(backend) = choose_backend().await {
            break backend;
        }
        transport
            .write(
                &mut stdout,
                no_control(&transport),
                initial,
                Update::Replace,
            )
            .await?;
        initial = false;
        loop {
            let input = transport.read(&mut stdin).await.ok();
            match transport.action(input) {
                Action::Close => return Ok(()),
                Action::Event(ProviderEvent::ButtonActivated { element_id })
                    if element_id == "refresh" =>
                {
                    break;
                }
                Action::Rich(canopa_panel_protocol::InteractionEvent::Invoke {
                    action_key,
                    ..
                }) if action_key == "refresh" => {
                    break;
                }
                _ => {}
            }
        }
    };

    let daemon_changes = backend.changes().await?;
    let cleanup = backend.cleanup();
    let mut provider = WifiPanelProvider::new(backend);
    if let Ok(system) = canopa_services::bus::system().await {
        provider.watch_status(system);
    }
    let (airplane, changes) = watch_changes(daemon_changes);
    provider.watch_airplane(airplane);
    let initial_view = async {
        if transport.rich() {
            provider.rich_initial().await.map(View::Panel)
        } else {
            provider.initial_content().await.map(View::Form)
        }
    };
    let category = match tokio::time::timeout(std::time::Duration::from_secs(2), initial_view).await
    {
        Ok(Ok(view)) => Ok(view),
        Ok(Err(err)) => Err(err.category()),
        Err(_) => Err(WifiBackendErrorCategory::NoControl),
    };
    let view = category.unwrap_or_else(|category| backend_error(&transport, category));
    transport
        .write(&mut stdout, view, initial, Update::Replace)
        .await?;
    let result = canopa_shell::wifi_provider::session::run_with_transport(
        provider, stdin, stdout, changes, transport,
    )
    .await;
    cleanup.finish().await;
    result?;
    Ok(())
}

/// Airplane mode from rfkill, and one stream of reasons to read the daemon
/// again: its own changes and airplane mode's.
fn watch_changes(
    mut daemon: tokio::sync::mpsc::Receiver<()>,
) -> (
    tokio::sync::watch::Receiver<canopa_services::rfkill::Airplane>,
    tokio::sync::mpsc::Receiver<()>,
) {
    use canopa_services::{ServiceState, rfkill};
    use futures_util::StreamExt;
    let (airplane_tx, airplane) = tokio::sync::watch::channel(rfkill::Airplane::default());
    let (tx, changes) = tokio::sync::mpsc::channel(1);
    tokio::spawn(async move {
        let mut radios = rfkill::watch();
        let (mut daemon_open, mut radios_open) = (true, true);
        while daemon_open || radios_open {
            tokio::select! {
                _ = tx.closed() => break,
                change = daemon.recv(), if daemon_open => match change {
                    Some(()) => { let _ = tx.try_send(()); }
                    None => daemon_open = false,
                },
                state = radios.next(), if radios_open => match state {
                    Some(state) => {
                        let state = match state {
                            ServiceState::Available(state) => state,
                            ServiceState::Unavailable => rfkill::Airplane::default(),
                        };
                        if airplane_tx.send_replace(state) != state {
                            let _ = tx.try_send(());
                        }
                    }
                    None => radios_open = false,
                },
            }
        }
    });
    (airplane, changes)
}

/// The panel while no daemon controls Wi-Fi, with a "Check again" action.
fn no_control(transport: &Transport) -> View {
    if transport.rich() {
        let mut content = canopa_panel_protocol::PanelContent::error(
            fl!("shell-wifi-title"),
            category_message(WifiBackendErrorCategory::NoControl),
        );
        content
            .actions
            .push(canopa_panel_protocol::PanelAction::new(
                "refresh",
                fl!("shell-wifi-check-again"),
            ));
        View::Panel(content)
    } else {
        View::Form(canopa_shell::wifi_provider::no_control_document())
    }
}

fn backend_error(transport: &Transport, category: WifiBackendErrorCategory) -> View {
    if transport.rich() {
        View::Panel(canopa_panel_protocol::PanelContent::error(
            fl!("shell-wifi-unavailable"),
            category_message(category),
        ))
    } else {
        View::Form(ExternalPanelDocument {
            elements: vec![ExternalPanelElement::Status {
                title: fl!("shell-wifi-unavailable"),
                message: category_message(category),
                severity: ExternalPanelSeverity::Error,
            }],
        })
    }
}

fn category_message(category: WifiBackendErrorCategory) -> String {
    match category {
        WifiBackendErrorCategory::TargetChanged => fl!("shell-wifi-error-target-changed"),
        WifiBackendErrorCategory::NoControl => fl!("shell-wifi-error-no-backend"),
        WifiBackendErrorCategory::ScanFailed => fl!("shell-wifi-error-scan-failed"),
        WifiBackendErrorCategory::ConnectionFailed => fl!("shell-wifi-error-connection-failed"),
        WifiBackendErrorCategory::CredentialRejected => fl!("shell-wifi-error-credential-rejected"),
        WifiBackendErrorCategory::UnsupportedNetwork => fl!("shell-wifi-error-unsupported"),
        WifiBackendErrorCategory::AuthorizationRequired => {
            fl!("shell-wifi-error-authorization-required")
        }
    }
}
