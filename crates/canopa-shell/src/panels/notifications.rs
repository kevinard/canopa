//! The Notification Center. Notify keeps the notifications, their history and
//! the state of the view; the panel shows what it sends and answers with what
//! the person does.
use super::{link::Event, *};
use crate::file_events::Retry;
use canopa_notify_client::{CenterInteraction, CenterSession, default_socket};
use canopa_panel_protocol::PanelContent;
use std::path::PathBuf;

/// Why a session ended.
enum End {
    /// The shell dropped the panel.
    Panel,
    /// The person closed a view they had used: the next one starts at the top.
    View,
    /// Notify has gone.
    Notify,
}

/// `socket` is Notify's control socket, or `None` for the session's own.
pub(super) async fn run(mut host: Host, socket: Option<PathBuf>) {
    let Some(socket) = socket.or_else(|| default_socket().ok()) else {
        host.publish(unavailable());
        while host.message().await.is_some() {}
        return;
    };
    let mut retry = Retry::new([socket.clone()]);
    loop {
        if let Ok((session, content)) = CenterSession::connect(&socket).await {
            retry.reset();
            host.publish(content);
            match serve(&mut host, session).await {
                End::Panel => return,
                End::View => continue,
                End::Notify => {}
            }
        }
        host.publish(unavailable());
        tokio::select! {
            () = retry.wait() => {}
            event = host.next() => if event.is_none() { return },
        }
    }
}

async fn serve(host: &mut Host, mut session: CenterSession) -> End {
    let mut used = false;
    loop {
        tokio::select! {
            content = session.next() => match content {
                Ok(content) => host.publish(content),
                Err(_) => return End::Notify,
            },
            event = host.next() => match event {
                None => return End::Panel,
                Some(Event::Rich { event, activation_token }) => {
                    used = true;
                    let interaction = CenterInteraction { interaction: event, activation_token };
                    if session.send(&interaction).await.is_err() {
                        return End::Notify;
                    }
                }
                Some(Event::Close) if used => return End::View,
                Some(Event::Open | Event::Close | Event::Form(_)) => {}
            }
        }
    }
}

fn unavailable() -> PanelContent {
    PanelContent::error(
        fl!("shell-panel-notifications"),
        fl!("shell-notifications-unavailable"),
    )
}

#[cfg(test)]
mod tests {
    use super::{link::testing::Shell, *};
    use canopa_panel_protocol::{InteractionTarget, PanelAction};
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::{UnixListener, UnixStream},
    };

    /// Accept a session as Notify does, and show a view called `title`.
    async fn accept(listener: &UnixListener, title: &str) -> BufReader<UnixStream> {
        let mut stream = BufReader::new(listener.accept().await.unwrap().0);
        assert_eq!(
            line(&mut stream).await,
            canopa_notify_client::CENTER_REQUEST
        );
        let mut content = PanelContent::new(title);
        content.actions.push(PanelAction::new("clear", "Clear"));
        let content = serde_json::to_string(&content).unwrap() + "\n";
        stream.write_all(content.as_bytes()).await.unwrap();
        stream
    }

    async fn line(stream: &mut BufReader<UnixStream>) -> String {
        let mut line = String::new();
        stream.read_line(&mut line).await.unwrap();
        line
    }

    #[tokio::test]
    async fn the_center_waits_for_notify_forwards_actions_and_starts_over_when_closed() {
        let _english = crate::i18n_testing::english();
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("control.sock");
        let (link, host) = link();
        let mut shell = Shell::new(link);
        let panel = tokio::spawn(run(host, Some(socket.clone())));
        shell.rich(|content| content.error.is_some()).await;

        let notify = UnixListener::bind(&socket).unwrap();
        let mut session = accept(&notify, "First view").await;
        let (first, _) = shell.rich(|content| content.title == "First view").await;
        // Looking at the view is no reason to replace it.
        shell.open();
        shell.close();
        shell.invoke(first, InteractionTarget::Content, "clear", None);
        let sent: CenterInteraction = serde_json::from_str(&line(&mut session).await).unwrap();
        assert_eq!(sent.activation_token, None);
        shell.close();
        let session = accept(&notify, "Second view").await;
        shell.rich(|content| content.title == "Second view").await;

        // Notify stops, and what it said last is no longer true.
        drop((session, notify));
        shell.rich(|content| content.error.is_some()).await;
        drop(shell);
        panel.await.unwrap();
    }
}
