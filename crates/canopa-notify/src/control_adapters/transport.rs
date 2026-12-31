use super::{
    CtlRequest, SocketControlRequest, center_command, control_socket_response,
    invalid_control_reply,
};
use anyhow::Context;
use canopa_notify::{ControlCommand, ControlReply, NotifyControl};
use canopa_notify_client::{CenterInteraction, MAX_CENTER_BYTES};
use canopa_panel_protocol::PanelContent;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

const MAX_CONTROL_FRAME_BYTES: usize = 64 * 1024;
const MAX_CONTROL_REPLY_BYTES: usize = 8 * 1024 * 1024;
pub(super) const CONTROL_REPLY_TOO_LARGE: &str = "error control reply exceeds the 8 MiB limit\n";
/// Center commands waiting for the one that runs.
const COMMAND_QUEUE: usize = 32;
const CONTROL_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const CONTROL_WRITE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const CONTROL_EXCHANGE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

pub(crate) async fn run_ctl(socket: &Path, request: CtlRequest) -> anyhow::Result<()> {
    let line = request.line();
    anyhow::ensure!(
        line.len() <= MAX_CONTROL_FRAME_BYTES,
        "Canopa Notify control request exceeds 64 KiB; command was not sent"
    );
    let bytes = tokio::time::timeout(CONTROL_EXCHANGE_TIMEOUT, async {
        let mut stream = tokio::net::UnixStream::connect(socket).await.map_err(|source| {
            anyhow::anyhow!(
                "Canopa Notify daemon unavailable at {}: {source}",
                socket.display()
            )
        })?;
        tokio::time::timeout(CONTROL_WRITE_TIMEOUT, stream.write_all(line.as_bytes()))
            .await
            .context("Canopa Notify control write exceeded its five-second deadline; command outcome may be unknown")?
            .context("Canopa Notify control write failed; command outcome may be unknown")?;
        let mut bytes = Vec::with_capacity(MAX_CONTROL_REPLY_BYTES + 1);
        BufReader::new(stream)
            .take((MAX_CONTROL_REPLY_BYTES + 1) as u64)
            .read_until(b'\n', &mut bytes)
            .await
            .context("Canopa Notify control read failed; command outcome may be unknown")?;
        Ok::<_, anyhow::Error>(bytes)
    })
    .await
    .context("Canopa Notify control exchange exceeded its 30-second deadline; command outcome may be unknown")??;
    anyhow::ensure!(
        bytes.len() <= MAX_CONTROL_REPLY_BYTES,
        "Canopa Notify control reply exceeds 8 MiB; command outcome may be unknown"
    );
    anyhow::ensure!(bytes.last() == Some(&b'\n'), invalid_control_reply());
    let response = String::from_utf8(bytes).map_err(|_| invalid_control_reply())?;
    print!("{}", request.reply_text(&response)?);
    Ok(())
}

#[derive(Clone)]
pub(crate) struct ControlSocket {
    control: NotifyControl,
    connections: Arc<tokio::sync::Semaphore>,
    center_sessions: Arc<tokio::sync::Semaphore>,
    summary_subscriptions: Arc<tokio::sync::Semaphore>,
}

impl ControlSocket {
    pub(crate) fn new(control: NotifyControl) -> Self {
        Self {
            control,
            connections: Arc::new(tokio::sync::Semaphore::new(64)),
            center_sessions: Arc::new(tokio::sync::Semaphore::new(8)),
            summary_subscriptions: Arc::new(tokio::sync::Semaphore::new(8)),
        }
    }

    pub(crate) fn accept(&self, stream: tokio::net::UnixStream) {
        let Ok(permit) = self.connections.clone().try_acquire_owned() else {
            return;
        };
        let server = self.clone();
        tokio::spawn(async move {
            let _permit = permit;
            if let Err(error) = server.handle_connection(stream).await {
                eprintln!("level=warn component=control event=request_failed error={error:#}");
            }
        });
    }

    async fn handle_connection(self, stream: tokio::net::UnixStream) -> anyhow::Result<()> {
        let control = self.control;
        let mut stream = BufReader::new(stream);
        let mut request = String::new();
        {
            let mut limited = (&mut stream).take((MAX_CONTROL_FRAME_BYTES + 1) as u64);
            tokio::time::timeout(CONTROL_READ_TIMEOUT, limited.read_line(&mut request)).await??;
        }
        if request.len() > MAX_CONTROL_FRAME_BYTES || !request.ends_with('\n') {
            write_socket_frame(
                stream.get_mut(),
                b"error control frame too large or incomplete\n",
            )
            .await?;
            stream.get_mut().shutdown().await?;
            return Ok(());
        }
        let request = request.trim_end_matches(['\r', '\n']);
        let request = SocketControlRequest::parse(request);
        eprintln!(
            "level=info component=control event=request command={}",
            request.kind()
        );

        if matches!(request, SocketControlRequest::LockScreenSubscribe) {
            let Ok(_permit) = self.summary_subscriptions.try_acquire() else {
                write_socket_frame(stream.get_mut(), b"error too many summary subscriptions\n")
                    .await?;
                return Ok(());
            };
            return stream_lock_screen_subscription(&mut stream, control).await;
        }

        if matches!(request, SocketControlRequest::SummarySubscribe) {
            let Ok(_permit) = self.summary_subscriptions.try_acquire() else {
                write_socket_frame(stream.get_mut(), b"error too many summary subscriptions\n")
                    .await?;
                return Ok(());
            };
            return stream_summary_subscription(&mut stream, control).await;
        }

        if matches!(request, SocketControlRequest::CenterSession) {
            let Ok(_permit) = self.center_sessions.try_acquire() else {
                let refusal = center_error_line(fl!("notify-center-too-many-subscriptions"))?;
                write_socket_frame(stream.get_mut(), refusal.as_bytes()).await?;
                stream.get_mut().shutdown().await?;
                return Ok(());
            };
            return serve_center(&mut stream, control).await;
        }

        let response = control_socket_response(request, &control)
            .await
            .unwrap_or_else(|_| {
                "error request rejected; inspect daemon status for configuration or health errors\n"
                    .to_string()
            });

        let stream = stream.get_mut();
        write_socket_frame(stream, response.as_bytes()).await?;
        stream.shutdown().await?;
        Ok(())
    }
}

/// One view of the Center: its content after each change, and what the person
/// does in it, one line each way.
async fn serve_center(
    stream: &mut BufReader<tokio::net::UnixStream>,
    control: NotifyControl,
) -> anyhow::Result<()> {
    let mut session = super::pages::Session::default();
    let mut changes = control.subscribe_notification_state();
    // Commands run in order, beside the view: it shows their effect as a change.
    let (commands, queue) = tokio::sync::mpsc::channel(COMMAND_QUEUE);
    tokio::spawn(run_center_commands(control.clone(), queue));
    let mut line = Vec::new();
    loop {
        let room = MAX_CONTROL_FRAME_BYTES - line.len();
        let mut input = (&mut *stream).take(room as u64);
        tokio::select! {
            read = input.read_until(b'\n', &mut line) => {
                read?;
                // End of file, or a line over the limit.
                if line.last() != Some(&b'\n') { break; }
                let center = serde_json::from_slice::<CenterInteraction>(&line);
                line.clear();
                let Ok(center) = center else {
                    eprintln!("level=warn component=center event=input_rejected");
                    continue;
                };
                if session.navigate(&center.interaction) {
                    let frame = session.frame(&control, false).await?;
                    write_socket_frame(stream.get_mut(), frame.as_bytes()).await?;
                } else if let Some(command) = center_command(center)
                    && commands.try_send(command).is_err()
                {
                    eprintln!("level=warn component=center event=interaction_dropped");
                }
            }
            changed = changes.changed() => {
                if !changed { break; }
                let frame = session.frame(&control, true).await?;
                write_socket_frame(stream.get_mut(), frame.as_bytes()).await?;
            }
        }
    }
    stream.get_mut().shutdown().await?;
    Ok(())
}

async fn run_center_commands(
    control: NotifyControl,
    mut queue: tokio::sync::mpsc::Receiver<ControlCommand>,
) {
    while let Some(command) = queue.recv().await {
        let failed = !matches!(
            control.execute(command).await,
            Ok(ControlReply::CommandApplied
                | ControlReply::Cleared { .. }
                | ControlReply::DoNotDisturbStatus(_))
        );
        if failed {
            eprintln!("level=warn component=center event=interaction_failed");
        }
    }
}

async fn write_socket_frame(
    stream: &mut tokio::net::UnixStream,
    frame: &[u8],
) -> anyhow::Result<()> {
    tokio::time::timeout(CONTROL_WRITE_TIMEOUT, stream.write_all(frame)).await??;
    Ok(())
}

/// Center content that only says what went wrong.
fn center_error_line(message: String) -> anyhow::Result<String> {
    json_line(
        &PanelContent::error(super::PRODUCT_NAME, message),
        MAX_CENTER_BYTES,
    )?
    .ok_or_else(|| anyhow::anyhow!("Center error exceeds the frame limit"))
}

pub(super) fn control_reply_line(value: &impl serde::Serialize) -> anyhow::Result<String> {
    Ok(
        json_line(value, MAX_CONTROL_REPLY_BYTES)?
            .unwrap_or_else(|| CONTROL_REPLY_TOO_LARGE.into()),
    )
}

pub(super) fn json_line(
    value: &impl serde::Serialize,
    maximum: usize,
) -> anyhow::Result<Option<String>> {
    let mut buffer = JsonLineBuffer {
        bytes: Vec::with_capacity(4096.min(maximum)),
        maximum,
        exceeded: false,
    };
    if let Err(error) = serde_json::to_writer(&mut buffer, value) {
        if buffer.exceeded {
            return Ok(None);
        }
        return Err(error.into());
    }
    buffer.bytes.push(b'\n');
    Ok(Some(String::from_utf8(buffer.bytes)?))
}

struct JsonLineBuffer {
    bytes: Vec<u8>,
    maximum: usize,
    exceeded: bool,
}

impl Write for JsonLineBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.maximum - 1 - self.bytes.len() {
            self.exceeded = true;
            return Err(std::io::Error::other("JSON reply limit exceeded"));
        }
        // Grow geometrically within the limit, retaining room for the final newline.
        let required = self.bytes.len() + bytes.len() + 1;
        if required > self.bytes.capacity() {
            let capacity = required.max(self.bytes.capacity() * 2).min(self.maximum);
            self.bytes.reserve_exact(capacity - self.bytes.len());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Read-only lock-screen feed with the summary stream's framing and coalescing.
async fn stream_lock_screen_subscription(
    stream: &mut BufReader<tokio::net::UnixStream>,
    control: NotifyControl,
) -> anyhow::Result<()> {
    if !stream.buffer().is_empty() {
        return Ok(());
    }
    let mut subscription = control.subscribe_notification_state();
    let mut unexpected = [0];
    let mut last = None;
    loop {
        let snapshot = tokio::select! {
            biased;
            result = stream.read(&mut unexpected) => { result?; break; }
            snapshot = subscription.next_lock_screen() => snapshot?,
        };
        let Some(snapshot) = snapshot else {
            break;
        };
        if last.as_ref() == Some(&snapshot) {
            continue;
        }
        let line = json_line(&snapshot, canopa_notify_client::MAX_LOCK_SCREEN_BYTES)?
            .ok_or_else(|| anyhow::anyhow!("lock-screen feed exceeds frame limit"))?;
        write_socket_frame(stream.get_mut(), line.as_bytes()).await?;
        last = Some(snapshot);
    }
    Ok(())
}

async fn stream_summary_subscription(
    stream: &mut BufReader<tokio::net::UnixStream>,
    control: NotifyControl,
) -> anyhow::Result<()> {
    if !stream.buffer().is_empty() {
        return Ok(());
    }
    let mut subscription = control.subscribe_notification_state();
    let mut unexpected = [0];
    let mut last = None;
    loop {
        let snapshot = tokio::select! {
            biased;
            result = stream.read(&mut unexpected) => { result?; break; }
            snapshot = subscription.next_summary() => snapshot?,
        };
        let Some(snapshot) = snapshot else {
            break;
        };
        if last == Some(snapshot) {
            continue;
        }
        let line = json_line(&snapshot, canopa_notify_client::MAX_SUMMARY_BYTES)?
            .ok_or_else(|| anyhow::anyhow!("summary exceeds frame limit"))?;
        write_socket_frame(stream.get_mut(), line.as_bytes()).await?;
        last = Some(snapshot);
    }
    Ok(())
}
