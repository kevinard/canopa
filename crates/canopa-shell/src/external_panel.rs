use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[cfg(test)]
use tokio::io::AsyncRead;
use tokio::io::{AsyncBufRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr};

#[cfg(test)]
mod canopa_session_tests;

mod v5;

pub(crate) mod protocol {
    pub(crate) use canopa_shell::external_panel::protocol::*;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProviderProtocol {
    #[default]
    NiribarV1,
    CanopaV4,
    CanopaV5,
}
pub(crate) struct ExternalPanelStartedSession {
    pub(crate) content: crate::surface::panel::ExternalPanelDocument,
    pub(crate) handle: ExternalPanelSessionHandle,
}

#[derive(Clone)]
pub struct ExternalPanelSessionHandle {
    session_id: String,
    stdin: Arc<tokio::sync::Mutex<ProviderStdin>>,
    stdout: Arc<tokio::sync::Mutex<ProviderStdout>>,
    child: Arc<tokio::sync::Mutex<Option<Child>>>,
    group: Arc<crate::command::ProcessGroup>,
    close_grace: std::time::Duration,
    closed: Arc<AtomicBool>,
    stderr_tail: Arc<tokio::sync::Mutex<ProviderStderrTail>>,
    adapter: ProviderAdapter,
}

#[derive(Clone)]
enum ProviderAdapter {
    V1,
    V4(canopa_shell::external_panel::canopa::CanopaSession),
    V5(v5::Session),
}

impl std::fmt::Debug for ExternalPanelSessionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExternalPanelSessionHandle")
            .field("session_id", &self.session_id)
            .finish_non_exhaustive()
    }
}

type ProviderStdin = Box<dyn AsyncWrite + Unpin + Send>;
type ProviderStdout = Box<dyn AsyncBufRead + Unpin + Send>;
const PROVIDER_CLOSE_GRACE: std::time::Duration = std::time::Duration::from_millis(250);
// Wi-Fi may need to finish a 30s creation RPC, then undo daemon resources.
// The panel closes immediately; this deadline only bounds process cleanup.
const WIFI_PROVIDER_CLOSE_GRACE: std::time::Duration = std::time::Duration::from_secs(35);
fn provider_close_grace(name: &str) -> std::time::Duration {
    if name == "wifi" {
        WIFI_PROVIDER_CLOSE_GRACE
    } else if name == "bluetooth" {
        std::time::Duration::from_secs(3)
    } else {
        PROVIDER_CLOSE_GRACE
    }
}
const PROVIDER_STDERR_TAIL_BYTES: usize = 4096;

#[derive(Debug)]
struct ProviderStderrTail {
    bytes: Vec<u8>,
    max_bytes: usize,
}

impl ProviderStderrTail {
    fn new(max_bytes: usize) -> Self {
        Self {
            bytes: Vec::new(),
            max_bytes,
        }
    }

    fn push(&mut self, chunk: &[u8]) {
        self.bytes.extend_from_slice(chunk);
        if self.bytes.len() > self.max_bytes {
            let excess = self.bytes.len() - self.max_bytes;
            self.bytes.drain(0..excess);
        }
    }

    fn snapshot(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

impl ExternalPanelSessionHandle {
    pub(crate) fn uses_v5(&self) -> bool {
        matches!(self.adapter, ProviderAdapter::V5(_))
    }

    pub(crate) async fn submit_rich_input(
        &self,
        action_id: &str,
    ) -> Result<bool, protocol::ProtocolError> {
        let ProviderAdapter::V5(session) = &self.adapter else {
            return Err(protocol::ProtocolError::UnexpectedMessage);
        };
        if self.closed.load(Ordering::Acquire) {
            return Err(protocol::ProtocolError::Io(
                "external panel session is closed".into(),
            ));
        }
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            let mut stdin = self.stdin.lock().await;
            session.submit(&mut *stdin, action_id).await
        })
        .await
        .map_err(|_| protocol::ProtocolError::Io("provider event write timed out".into()))?
    }

    pub(crate) fn requests_activation(&self, event: &protocol::ProviderEvent) -> bool {
        !self.closed.load(Ordering::Acquire)
            && matches!(&self.adapter, ProviderAdapter::V5(session) if session.requests_activation(event))
    }
    pub(crate) fn input_fits(&self, event: &protocol::ProviderEvent) -> bool {
        match &self.adapter {
            ProviderAdapter::V5(session) => session.input_fits(event),
            _ => true,
        }
    }

    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }

    pub(crate) async fn wait_for_exit(&self) -> Result<Option<String>, protocol::ProtocolError> {
        loop {
            if self.closed.load(Ordering::Acquire) {
                self.send_close_event_best_effort().await;
                return self.wait_for_close_or_terminate().await;
            }

            {
                let mut child_slot = self.child.lock().await;
                let Some(child) = child_slot.as_mut() else {
                    return Ok(None);
                };
                match child.try_wait() {
                    Ok(Some(status)) => {
                        self.group.terminate();
                        *child_slot = None;
                        self.trace_stderr_tail("external panel provider exited unexpectedly")
                            .await;
                        return Ok(Some(format!("provider process exited with {status}")));
                    }
                    Ok(None) => {}
                    Err(err) => return Err(protocol::ProtocolError::Io(err.to_string())),
                }
            }

            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
    }

    async fn send_close_event_best_effort(&self) {
        let _ = tokio::time::timeout(PROVIDER_CLOSE_GRACE, async {
            let mut stdin = self.stdin.lock().await;
            if matches!(self.adapter, ProviderAdapter::V4(_)) {
                let _ = stdin.shutdown().await;
            } else if let ProviderAdapter::V5(session) = &self.adapter {
                let _ = session
                    .write(&mut *stdin, protocol::ProviderEvent::Close)
                    .await;
                let _ = stdin.shutdown().await;
            } else {
                let _ = protocol::write_frame(
                    &mut *stdin,
                    &protocol::HostMessage::Event(protocol::ProviderEvent::Close),
                )
                .await;
            }
        })
        .await;
    }

    async fn wait_for_close_or_terminate(&self) -> Result<Option<String>, protocol::ProtocolError> {
        let deadline = tokio::time::Instant::now() + self.close_grace;
        loop {
            {
                let mut child_slot = self.child.lock().await;
                let Some(child) = child_slot.as_mut() else {
                    return Ok(None);
                };
                match child.try_wait() {
                    Ok(Some(_status)) => {
                        self.group.terminate();
                        *child_slot = None;
                        return Ok(None);
                    }
                    Ok(None) => {}
                    Err(err) => return Err(protocol::ProtocolError::Io(err.to_string())),
                }
            }

            if tokio::time::Instant::now() >= deadline {
                let child = {
                    let mut child_slot = self.child.lock().await;
                    child_slot.take()
                };
                if let Some(mut child) = child {
                    self.group.terminate();
                    let _ = child.start_kill();
                    let _ =
                        tokio::time::timeout(std::time::Duration::from_secs(1), child.wait()).await;
                }
                self.trace_stderr_tail("external panel provider terminated after close grace")
                    .await;
                return Ok(None);
            }

            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    }

    async fn trace_stderr_tail(&self, message: &'static str) {
        let stderr_tail = self.stderr_tail.lock().await.snapshot();
        if stderr_tail.is_empty() {
            return;
        }
        tracing::debug!(
            target: "canopa_shell::external_panel",
            session = self.session_id.as_str(),
            provider_stderr_tail = stderr_tail.as_str(),
            "{message}"
        );
    }

    pub(crate) async fn send_event(
        &self,
        event: protocol::ProviderEvent,
    ) -> Result<(), protocol::ProtocolError> {
        self.send_event_with_activation(event, None).await
    }

    pub(crate) async fn send_event_with_activation(
        &self,
        event: protocol::ProviderEvent,
        activation_token: Option<String>,
    ) -> Result<(), protocol::ProtocolError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(protocol::ProtocolError::Io(
                "external panel session is closed".into(),
            ));
        }
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            let mut stdin = self.stdin.lock().await;
            if let ProviderAdapter::V5(session) = &self.adapter {
                session
                    .write_with_activation(&mut *stdin, event, activation_token)
                    .await
            } else if let ProviderAdapter::V4(canopa) = &self.adapter {
                match event {
                    protocol::ProviderEvent::ButtonActivated { element_id } => {
                        canopa.write_interaction(&mut *stdin, &element_id).await?;
                    }
                    protocol::ProviderEvent::Close => stdin
                        .shutdown()
                        .await
                        .map_err(|error| protocol::ProtocolError::Io(error.to_string()))?,
                    _ => return Err(protocol::ProtocolError::UnexpectedMessage),
                }
                Ok(())
            } else {
                protocol::write_frame(&mut *stdin, &protocol::HostMessage::Event(event)).await
            }
        })
        .await
        .map_err(|_| protocol::ProtocolError::Io("provider event write timed out".into()))?
    }

    pub(crate) async fn read_next_content(
        &self,
    ) -> Result<crate::surface::panel::ExternalPanelDocument, protocol::ProtocolError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(protocol::ProtocolError::Io(
                "external panel session is closed".into(),
            ));
        }
        let mut stdout = self.stdout.lock().await;
        if let ProviderAdapter::V5(session) = &self.adapter {
            return session.read_content(&mut *stdout).await;
        }
        if let ProviderAdapter::V4(canopa) = &self.adapter {
            return Ok(crate::surface::panel::ExternalPanelDocument::Canopa(
                Box::new(canopa.read_content(&mut *stdout).await?),
            ));
        }
        match protocol::read_provider_frame(&mut *stdout).await? {
            protocol::ProviderMessage::Content { content } => {
                content
                    .validate()
                    .map_err(|err| protocol::ProtocolError::InvalidContent(err.to_string()))?;
                Ok(content.into())
            }
            _ => Err(protocol::ProtocolError::UnexpectedMessage),
        }
    }

    #[cfg(test)]
    pub(crate) fn v5_for_test(
        session_id: &str,
        stdin: impl AsyncWrite + Unpin + Send + 'static,
        stdout: impl AsyncRead + Unpin + Send + 'static,
    ) -> Self {
        let mut handle = Self::for_test(session_id, stdin, stdout);
        handle.adapter = ProviderAdapter::V5(v5::Session::new(session_id.into()));
        handle
    }

    #[cfg(test)]
    pub(crate) fn for_test(
        session_id: impl Into<String>,
        stdin: impl AsyncWrite + Unpin + Send + 'static,
        stdout: impl AsyncRead + Unpin + Send + 'static,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            stdin: Arc::new(tokio::sync::Mutex::new(Box::new(stdin))),
            stdout: Arc::new(tokio::sync::Mutex::new(Box::new(BufReader::new(stdout)))),
            child: Arc::new(tokio::sync::Mutex::new(None)),
            group: Arc::new(crate::command::ProcessGroup::new(None)),
            close_grace: PROVIDER_CLOSE_GRACE,
            adapter: ProviderAdapter::V1,
            closed: Arc::new(AtomicBool::new(false)),
            stderr_tail: Arc::new(tokio::sync::Mutex::new(ProviderStderrTail::new(
                PROVIDER_STDERR_TAIL_BYTES,
            ))),
        }
    }
}

#[derive(Debug)]
pub(crate) struct ExternalPanelProcess {
    child: Child,
    group: crate::command::ProcessGroup,
}

impl ExternalPanelProcess {
    pub(crate) async fn start_session_for_protocol(
        mut self,
        handshake: protocol::HostHandshake,
        transport: ProviderProtocol,
    ) -> Result<ExternalPanelStartedSession, protocol::ProtocolError> {
        let session_id = handshake.session_id.clone();
        let close_grace = provider_close_grace(&handshake.provider_name);
        let stdout = self.child.stdout.take().ok_or_else(|| {
            protocol::ProtocolError::Io("provider stdout pipe unavailable".into())
        })?;
        let mut stdout = BufReader::new(stdout);
        let mut stdin =
            self.child.stdin.take().ok_or_else(|| {
                protocol::ProtocolError::Io("provider stdin pipe unavailable".into())
            })?;
        let stderr_tail = Arc::new(tokio::sync::Mutex::new(ProviderStderrTail::new(
            PROVIDER_STDERR_TAIL_BYTES,
        )));
        if let Some(stderr) = self.child.stderr.take() {
            capture_provider_stderr(stderr, stderr_tail.clone());
        }
        let adapter = match transport {
            ProviderProtocol::NiribarV1 => ProviderAdapter::V1,
            ProviderProtocol::CanopaV4 => ProviderAdapter::V4(Default::default()),
            ProviderProtocol::CanopaV5 => ProviderAdapter::V5(v5::Session::new(session_id.clone())),
        };
        let content = match &adapter {
            ProviderAdapter::V1 => protocol::perform_handshake(&mut stdout, &mut stdin, handshake)
                .await?
                .into(),
            ProviderAdapter::V4(canopa) => crate::surface::panel::ExternalPanelDocument::Canopa(
                Box::new(canopa.read_content(&mut stdout).await?),
            ),
            ProviderAdapter::V5(session) => session.read_content(&mut stdout).await?,
        };
        let handle = ExternalPanelSessionHandle {
            session_id,
            stdin: Arc::new(tokio::sync::Mutex::new(Box::new(stdin))),
            stdout: Arc::new(tokio::sync::Mutex::new(Box::new(stdout))),
            child: Arc::new(tokio::sync::Mutex::new(Some(self.child))),
            group: Arc::new(self.group),
            close_grace,
            adapter,
            closed: Arc::new(AtomicBool::new(false)),
            stderr_tail,
        };
        Ok(ExternalPanelStartedSession { content, handle })
    }
}

fn capture_provider_stderr(
    mut stderr: ChildStderr,
    tail: Arc<tokio::sync::Mutex<ProviderStderrTail>>,
) {
    tokio::spawn(async move {
        let mut buffer = [0_u8; 1024];
        loop {
            match tokio::io::AsyncReadExt::read(&mut stderr, &mut buffer).await {
                Ok(0) => return,
                Ok(read) => tail.lock().await.push(&buffer[..read]),
                Err(_) => return,
            }
        }
    });
}

pub(crate) fn next_session_id() -> String {
    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("external-panel-{id}")
}

pub(crate) fn spawn_provider_process(
    command: &crate::config::ConfiguredCommand,
) -> std::io::Result<ExternalPanelProcess> {
    let mut command = command_for_provider(command);
    command.stdin(std::process::Stdio::piped());
    command.stdout(std::process::Stdio::piped());
    command.stderr(std::process::Stdio::piped());
    command.kill_on_drop(true);
    command.process_group(0);
    let child = command.spawn()?;
    let group = crate::command::ProcessGroup::new(child.id());
    Ok(ExternalPanelProcess { child, group })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PanelProviderResolutionError {
    NotConfigured,
    BuiltinUnavailable,
}

pub(crate) struct PanelProviderCatalog<'a> {
    configured: &'a [crate::config::PanelProviderConfig],
}

impl<'a> PanelProviderCatalog<'a> {
    pub(crate) fn protocol(&self, name: &str) -> ProviderProtocol {
        self.configured
            .iter()
            .find(|provider| provider.name == name)
            .map(|provider| provider.protocol)
            .unwrap_or(if is_builtin_provider_name(name) {
                ProviderProtocol::CanopaV5
            } else {
                ProviderProtocol::default()
            })
    }
    pub(crate) fn new(configured: &'a [crate::config::PanelProviderConfig]) -> Self {
        Self { configured }
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        self.configured.iter().any(|provider| provider.name == name)
            || is_builtin_provider_name(name)
    }

    pub(crate) fn resolve(
        &self,
        name: &str,
    ) -> Result<crate::config::ConfiguredCommand, PanelProviderResolutionError> {
        if let Some(provider) = self
            .configured
            .iter()
            .find(|provider| provider.name == name)
        {
            return Ok(provider.command.clone());
        }
        if is_builtin_provider_name(name) {
            return builtin_provider_command(name)
                .ok_or(PanelProviderResolutionError::BuiltinUnavailable);
        }
        Err(PanelProviderResolutionError::NotConfigured)
    }
}

pub(crate) fn is_builtin_provider_name(name: &str) -> bool {
    matches!(
        name,
        "wifi" | "notifications" | "audio" | "media" | "bluetooth" | "power" | "privacy"
    )
}

pub(crate) fn builtin_provider_command(name: &str) -> Option<crate::config::ConfiguredCommand> {
    let binary_name = match name {
        "wifi" => "canopa-wifi-provider",
        "audio" => "canopa-audio-provider",
        "media" => "canopa-media-provider",
        "bluetooth" | "power" | "privacy" => "canopa-shell",
        "notifications" => "canopa-notify",
        _ => return None,
    };
    let program = companion_binary(binary_name);
    let args = if name == "notifications" {
        vec![
            "panel-provider".into(),
            "--protocol".into(),
            "canopa-v5".into(),
        ]
    } else if matches!(name, "bluetooth" | "power" | "privacy") {
        vec!["--hardware-panel".into(), name.into()]
    } else {
        vec!["--protocol".into(), "canopa-v5".into()]
    };
    Some(crate::config::ConfiguredCommand::argv(
        program,
        args,
        &crate::config::CommandPolicy::default(),
    ))
}

pub(crate) fn companion_binary(binary_name: &str) -> String {
    match std::env::current_exe() {
        Ok(current_exe) => {
            resolve_builtin_provider_binary(binary_name, &current_exe, |path| path.is_file())
        }
        Err(_) => binary_name.to_string(),
    }
}

fn resolve_builtin_provider_binary(
    binary_name: &str,
    current_exe: &std::path::Path,
    exists: impl Fn(&std::path::Path) -> bool,
) -> String {
    if let Some(parent) = current_exe.parent() {
        let sibling = parent.join(binary_name);
        if exists(&sibling) {
            return sibling.to_string_lossy().into_owned();
        }
    }
    binary_name.to_string()
}

fn command_for_provider(command: &crate::config::ConfiguredCommand) -> tokio::process::Command {
    match command.spec() {
        crate::config::ConfiguredCommandSpec::Shell(command) => {
            let mut process = tokio::process::Command::new("sh");
            process.arg("-c").arg(command);
            process
        }
        crate::config::ConfiguredCommandSpec::Argv { program, args } => {
            let mut process = tokio::process::Command::new(program);
            process.args(args);
            process
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn sending_provider_event_does_not_wait_for_provider_content() {
        let (host_stdin, mut provider_reader) = tokio::io::duplex(4096);
        let (_provider_writer, host_stdout) = tokio::io::duplex(4096);
        let handle = ExternalPanelSessionHandle::for_test("session-1", host_stdin, host_stdout);

        tokio::time::timeout(
            std::time::Duration::from_millis(100),
            handle.send_event(protocol::ProviderEvent::ButtonActivated {
                element_id: "scan".into(),
            }),
        )
        .await
        .expect("event write should not wait for provider content")
        .unwrap();

        let mut header = vec![0_u8; protocol::FRAMED_MAGIC.len() + 8];
        provider_reader.read_exact(&mut header).await.unwrap();
        let mut len_bytes = [0_u8; 8];
        len_bytes.copy_from_slice(&header[protocol::FRAMED_MAGIC.len()..]);
        let payload_len = u64::from_be_bytes(len_bytes) as usize;
        let mut payload = vec![0_u8; payload_len];
        provider_reader.read_exact(&mut payload).await.unwrap();

        assert_eq!(
            serde_json::from_slice::<protocol::HostMessage>(&payload).unwrap(),
            protocol::HostMessage::Event(protocol::ProviderEvent::ButtonActivated {
                element_id: "scan".into(),
            })
        );
    }

    #[tokio::test]
    async fn reads_unsolicited_provider_content_replacement() {
        let (host_stdin, _provider_reader) = tokio::io::duplex(4096);
        let (mut provider_writer, host_stdout) = tokio::io::duplex(4096);
        let handle = ExternalPanelSessionHandle::for_test("session-1", host_stdin, host_stdout);
        let content = protocol::ExternalPanelDocument {
            elements: vec![crate::surface::panel::ExternalPanelElement::Text {
                text: "Scan complete".into(),
            }],
        };
        let frame = protocol::encode_frame(&protocol::ProviderMessage::Content {
            content: content.clone(),
        })
        .unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut provider_writer, &frame)
            .await
            .unwrap();

        assert_eq!(handle.read_next_content().await.unwrap(), content.into());
    }

    #[tokio::test]
    async fn invalid_streamed_provider_content_fails_before_rendering() {
        let (host_stdin, _provider_reader) = tokio::io::duplex(4096);
        let (mut provider_writer, host_stdout) = tokio::io::duplex(4096);
        let handle = ExternalPanelSessionHandle::for_test("session-1", host_stdin, host_stdout);
        let frame = protocol::encode_frame(&protocol::ProviderMessage::Content {
            content: protocol::ExternalPanelDocument {
                elements: vec![
                    crate::surface::panel::ExternalPanelElement::Button {
                        id: "dup".into(),
                        label: "One".into(),
                    },
                    crate::surface::panel::ExternalPanelElement::Button {
                        id: "dup".into(),
                        label: "Two".into(),
                    },
                ],
            },
        })
        .unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut provider_writer, &frame)
            .await
            .unwrap();

        let err = handle.read_next_content().await.unwrap_err();

        assert!(matches!(err, protocol::ProtocolError::InvalidContent(_)));
    }

    #[tokio::test]
    async fn closing_session_sends_best_effort_close_event() {
        let (host_stdin, mut provider_reader) = tokio::io::duplex(4096);
        let (_provider_writer, host_stdout) = tokio::io::duplex(4096);
        let handle = ExternalPanelSessionHandle::for_test("session-1", host_stdin, host_stdout);

        handle.close();
        handle.wait_for_exit().await.unwrap();

        let mut header = vec![0_u8; protocol::FRAMED_MAGIC.len() + 8];
        provider_reader.read_exact(&mut header).await.unwrap();
        let mut len_bytes = [0_u8; 8];
        len_bytes.copy_from_slice(&header[protocol::FRAMED_MAGIC.len()..]);
        let payload_len = u64::from_be_bytes(len_bytes) as usize;
        let mut payload = vec![0_u8; payload_len];
        provider_reader.read_exact(&mut payload).await.unwrap();

        assert_eq!(
            serde_json::from_slice::<protocol::HostMessage>(&payload).unwrap(),
            protocol::HostMessage::Event(protocol::ProviderEvent::Close)
        );
    }

    #[tokio::test]
    async fn closing_session_terminates_child_after_grace_period() {
        let mut child = tokio::process::Command::new("sh")
            .arg("-c")
            .arg("sleep 60")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stderr_tail = Arc::new(tokio::sync::Mutex::new(ProviderStderrTail::new(
            PROVIDER_STDERR_TAIL_BYTES,
        )));
        if let Some(stderr) = child.stderr.take() {
            capture_provider_stderr(stderr, stderr_tail.clone());
        }
        let group = Arc::new(crate::command::ProcessGroup::new(child.id()));
        let child = Arc::new(tokio::sync::Mutex::new(Some(child)));
        let handle = ExternalPanelSessionHandle {
            session_id: "session-1".into(),
            adapter: ProviderAdapter::V1,
            stdin: Arc::new(tokio::sync::Mutex::new(Box::new(stdin))),
            stdout: Arc::new(tokio::sync::Mutex::new(Box::new(BufReader::new(stdout)))),
            child: child.clone(),
            group,
            close_grace: PROVIDER_CLOSE_GRACE,
            closed: Arc::new(AtomicBool::new(false)),
            stderr_tail,
        };

        handle.close();
        tokio::time::timeout(std::time::Duration::from_secs(2), handle.wait_for_exit())
            .await
            .expect("provider should be terminated after close grace")
            .unwrap();

        assert!(child.lock().await.is_none());
    }

    #[tokio::test]
    async fn wifi_close_allows_daemon_cleanup_after_generic_provider_deadline() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("cleaned");
        let mut child = tokio::process::Command::new("sh")
            .args(["-c", "sleep 0.4; printf done > \"$1\"", "fixture"])
            .arg(&marker)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let group = Arc::new(crate::command::ProcessGroup::new(child.id()));
        let mut handle = ExternalPanelSessionHandle::for_test(
            "cleanup",
            child.stdin.take().unwrap(),
            child.stdout.take().unwrap(),
        );
        handle.child = Arc::new(tokio::sync::Mutex::new(Some(child)));
        handle.group = group;
        handle.close_grace = provider_close_grace("wifi");
        handle.close();
        tokio::time::timeout(std::time::Duration::from_secs(2), handle.wait_for_exit())
            .await
            .unwrap()
            .unwrap();
        assert!(
            marker.exists(),
            "host killed Wi-Fi before its daemon cleanup completed"
        );
    }

    #[test]
    fn provider_stderr_tail_keeps_bounded_suffix() {
        let mut tail = ProviderStderrTail::new(8);

        tail.push(b"first-line\n");
        tail.push(b"second-line\n");

        assert_eq!(tail.snapshot(), "nd-line\n");
    }

    #[test]
    fn builtin_provider_binary_prefers_sibling_of_current_executable() {
        let current_exe = std::path::Path::new("/opt/canopa-shell/canopa-shell");

        let resolved =
            resolve_builtin_provider_binary("canopa-wifi-provider", current_exe, |path| {
                path == std::path::Path::new("/opt/canopa-shell/canopa-wifi-provider")
            });

        assert_eq!(resolved, "/opt/canopa-shell/canopa-wifi-provider");
    }

    #[test]
    fn builtin_provider_binary_falls_back_to_path_resolution() {
        let current_exe = std::path::Path::new("/opt/canopa-shell/canopa-shell");

        let resolved =
            resolve_builtin_provider_binary("canopa-wifi-provider", current_exe, |_path| false);

        assert_eq!(resolved, "canopa-wifi-provider");
    }

    #[test]
    fn provider_catalog_prefers_configured_provider_over_builtin() {
        let command =
            crate::config::ConfiguredCommand::argv_for_test("custom-wifi-provider", Vec::new());
        let configured = vec![crate::config::PanelProviderConfig {
            protocol: Default::default(),
            name: "wifi".into(),
            command: command.clone(),
        }];
        let catalog = PanelProviderCatalog::new(&configured);

        assert_eq!(catalog.resolve("wifi").unwrap(), command);
    }

    #[test]
    fn builtin_providers_use_v5_and_allow_an_explicit_override() {
        let catalog = PanelProviderCatalog::new(&[]);
        assert_eq!(
            catalog.protocol("notifications"),
            ProviderProtocol::CanopaV5
        );
        let command = catalog.resolve("notifications").unwrap();
        let crate::config::ConfiguredCommandSpec::Argv { program, args } = command.spec() else {
            panic!("expected argv")
        };
        assert!(program.ends_with("canopa-notify"));
        assert_eq!(args, &["panel-provider", "--protocol", "canopa-v5"]);
        assert_eq!(catalog.protocol("wifi"), ProviderProtocol::CanopaV5);
        assert_eq!(catalog.protocol("audio"), ProviderProtocol::CanopaV5);
        let audio = catalog.resolve("audio").unwrap();
        let crate::config::ConfiguredCommandSpec::Argv { program, args } = audio.spec() else {
            panic!("audio argv")
        };
        assert!(program.ends_with("canopa-audio-provider"));
        assert_eq!(args, &["--protocol", "canopa-v5"]);
        let custom = crate::config::ConfiguredCommand::argv_for_test("custom", vec![]);
        let configured = vec![crate::config::PanelProviderConfig {
            name: "notifications".into(),
            protocol: ProviderProtocol::default(),
            command: custom.clone(),
        }];
        let catalog = PanelProviderCatalog::new(&configured);
        assert_eq!(
            catalog.protocol("notifications"),
            ProviderProtocol::default()
        );
        assert_eq!(catalog.resolve("notifications").unwrap(), custom);
    }

    #[test]
    fn provider_catalog_reports_missing_provider() {
        let catalog = PanelProviderCatalog::new(&[]);

        assert_eq!(
            catalog.resolve("missing").unwrap_err(),
            PanelProviderResolutionError::NotConfigured
        );
    }

    #[test]
    fn provider_catalog_treats_builtin_provider_as_resolvable() {
        let catalog = PanelProviderCatalog::new(&[]);

        assert!(catalog.contains("wifi"));
    }
}
