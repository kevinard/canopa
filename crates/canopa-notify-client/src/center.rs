//! The Notification Center over one connection: Notify sends the content of the
//! view after each change, and the reader sends back what the person does.
use super::CONNECT_TIMEOUT;
use canopa_panel_protocol::{InteractionEvent, PanelContent};
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

pub const CENTER_REQUEST: &str = "center-session-v1\n";
/// One line of content, leaving room for a `canopa-v5` envelope around it.
pub const MAX_CENTER_BYTES: usize = canopa_panel_protocol::v5::MAX_FRAME_BYTES - 1024;
const SEND_TIMEOUT: Duration = Duration::from_secs(5);

/// An action on the content shown last, one line each. Not `Debug`: the token
/// lets its holder take the focus.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CenterInteraction {
    #[serde(flatten)]
    pub interaction: InteractionEvent,
    /// For an action that opens an application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation_token: Option<String>,
}

/// One view of the Center. Its page, grouping and open menus live in Notify for
/// as long as the connection does: a new session starts at the top. An error or
/// end of file means Notify has gone, and the reader connects again.
pub struct CenterSession {
    stream: BufReader<tokio::net::UnixStream>,
    /// The part of the next line that has arrived.
    partial: Vec<u8>,
}

impl CenterSession {
    /// Open a session, with its first content.
    pub async fn connect(socket: &Path) -> anyhow::Result<(Self, PanelContent)> {
        tokio::time::timeout(CONNECT_TIMEOUT, async {
            let mut stream = tokio::net::UnixStream::connect(socket).await?;
            stream.write_all(CENTER_REQUEST.as_bytes()).await?;
            let mut session = Self {
                stream: BufReader::new(stream),
                partial: Vec::new(),
            };
            let content = session.next().await?;
            Ok((session, content))
        })
        .await?
    }

    /// The next content. Cancelling it loses nothing.
    pub async fn next(&mut self) -> anyhow::Result<PanelContent> {
        let room = MAX_CENTER_BYTES - self.partial.len();
        (&mut self.stream)
            .take(room as u64)
            .read_until(b'\n', &mut self.partial)
            .await?;
        anyhow::ensure!(
            self.partial.last() == Some(&b'\n'),
            "incomplete Notification Center content"
        );
        let line = std::mem::take(&mut self.partial);
        serde_json::from_slice(&line)
            .map_err(|_| anyhow::anyhow!("invalid Notification Center content"))
    }

    pub async fn send(&mut self, interaction: &CenterInteraction) -> anyhow::Result<()> {
        let mut line = serde_json::to_vec(interaction)?;
        line.push(b'\n');
        tokio::time::timeout(SEND_TIMEOUT, self.stream.write_all(&line)).await??;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn content_survives_a_cancelled_read_and_interactions_go_back() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("control.sock");
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        let line = |title: &str| serde_json::to_string(&PanelContent::new(title)).unwrap() + "\n";
        let (first, second) = (line("First"), line("Second"));
        let notify = tokio::spawn(async move {
            let mut stream = BufReader::new(listener.accept().await.unwrap().0);
            let mut request = String::new();
            stream.read_line(&mut request).await.unwrap();
            assert_eq!(request, CENTER_REQUEST);
            let (start, rest) = second.split_at(10);
            stream.write_all((first + start).as_bytes()).await.unwrap();
            let mut interaction = String::new();
            stream.read_line(&mut interaction).await.unwrap();
            stream.write_all(rest.as_bytes()).await.unwrap();
            interaction
        });
        let (mut session, content) = CenterSession::connect(&path).await.unwrap();
        assert_eq!(content.title, "First");
        let half = tokio::time::timeout(Duration::from_millis(50), session.next()).await;
        assert!(half.is_err());
        let sent = CenterInteraction {
            interaction: InteractionEvent::Invoke {
                target: canopa_panel_protocol::InteractionTarget::Content,
                action_key: "clear".into(),
                value: None,
            },
            activation_token: Some("token".into()),
        };
        session.send(&sent).await.unwrap();
        assert_eq!(session.next().await.unwrap().title, "Second");
        let received = notify.await.unwrap();
        assert!(serde_json::from_str::<CenterInteraction>(&received).unwrap() == sent);
        assert!(session.next().await.is_err(), "Notify has gone");
    }
}
