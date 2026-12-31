//! The process behind an external module or a configured panel provider.
//!
//! It writes one `canopa-v5` line per update on its standard output, for its
//! bar module or its panel, and reads the panel's events on its standard
//! input, which closes when the shell is done with it.
use canopa_panel_protocol::v5::{HostMessage, Line, ModuleState, ProviderMessage};
use canopa_shell::panels::Host;
use iced::futures::{StreamExt, stream};
use std::{pin::pin, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin},
    sync::{mpsc, watch},
};

use crate::config::{ConfiguredCommand, ConfiguredCommandSpec};

/// How long a module's process stays stopped before it is started again.
const RESTART_DELAY: Duration = Duration::from_secs(5);
/// How long a process may take to exit once its standard input closes.
const EXIT_GRACE: Duration = Duration::from_secs(3);
/// How long a process whose input or output closed may take to exit, so that
/// its exit status is what gets reported.
const STATUS_GRACE: Duration = Duration::from_millis(250);
/// Events waiting for a process that does not read them.
const PENDING_EVENTS: usize = 32;
const STDERR_TAIL_BYTES: usize = 4096;

/// Run the `command` called `name` until the link of `host` is dropped, with
/// what its bar module shows in `module`: `None` once the process stops. Only
/// the latest state is kept, however fast the process writes. The process of
/// a module on a bar is `kept` running: it is started again after a pause, or
/// at once when its panel opens.
pub(crate) async fn run(
    name: String,
    command: ConfiguredCommand,
    mut host: Host,
    module: watch::Sender<Option<ModuleState>>,
    kept: bool,
) {
    let mut opening = false;
    loop {
        let reason = match Process::start(&command) {
            Ok(process) => {
                if opening {
                    process.tell(&HostMessage::open());
                }
                match process.serve(&mut host, &module, kept).await {
                    Ended::Dropped => return,
                    Ended::Failed(reason) => reason,
                }
            }
            Err(error) => fl!(
                "shell-provider-launch-failed",
                provider = name.clone(),
                error = error.to_string()
            ),
        };
        tracing::warn!(target: "canopa_shell::external_panel", %name, %reason, "external process stopped");
        host.fail(reason);
        module.send_replace(None);
        if !kept {
            return;
        }
        match restart_due(&mut host).await {
            Some(opened) => opening = opened,
            None => return,
        }
        host.restart();
    }
}

/// Wait for the time to restart, and say whether the panel opened, which the
/// new process has to hear. `None` when the link is dropped first.
async fn restart_due(host: &mut Host) -> Option<bool> {
    let mut pause = pin!(tokio::time::sleep(RESTART_DELAY));
    loop {
        tokio::select! {
            () = &mut pause => return Some(false),
            message = host.message() => if let HostMessage::Open { .. } = message? {
                return Some(true);
            },
        }
    }
}

enum Ended {
    /// The shell is done with it.
    Dropped,
    Failed(String),
}

struct Process {
    child: Child,
    group: crate::command::ProcessGroup,
    stdin: mpsc::Sender<Vec<u8>>,
}

impl Process {
    fn start(command: &ConfiguredCommand) -> std::io::Result<Self> {
        let mut process = match command.spec() {
            ConfiguredCommandSpec::Shell(command) => {
                let mut process = tokio::process::Command::new("sh");
                process.arg("-c").arg(command);
                process
            }
            ConfiguredCommandSpec::Argv { program, args } => {
                let mut process = tokio::process::Command::new(program);
                process.args(args);
                process
            }
        };
        let mut child = process
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()?;
        let (stdin, lines) = mpsc::channel(PENDING_EVENTS);
        if let Some(pipe) = child.stdin.take() {
            tokio::spawn(write(pipe, lines));
        }
        Ok(Self {
            group: crate::command::ProcessGroup::new(child.id()),
            child,
            stdin,
        })
    }

    /// Queue an event; `false` when too many wait already. One that finds the
    /// input closed is lost, which [`relay`](Self::relay) notices.
    fn tell(&self, message: &HostMessage) -> bool {
        let Ok(line) = message.encode() else {
            return true;
        };
        !matches!(
            self.stdin.try_send(line),
            Err(mpsc::error::TrySendError::Full(_))
        )
    }

    async fn serve(
        mut self,
        host: &mut Host,
        module: &watch::Sender<Option<ModuleState>>,
        kept: bool,
    ) -> Ended {
        let mut stderr = tokio::spawn(tail(self.child.stderr.take()));
        let ended = self.relay(host, module, kept).await;
        if matches!(ended, Ended::Dropped) {
            // Its standard input closes, which asks it to exit.
            drop(self.stdin);
            let _ = tokio::time::timeout(EXIT_GRACE, self.child.wait()).await;
        }
        self.group.terminate();
        if let Ok(Ok(tail)) = tokio::time::timeout(Duration::from_millis(250), &mut stderr).await
            && !tail.is_empty()
        {
            tracing::debug!(target: "canopa_shell::external_panel", tail = %String::from_utf8_lossy(&tail), "external process standard error");
        }
        ended
    }

    async fn relay(
        &mut self,
        host: &mut Host,
        module: &watch::Sender<Option<ModuleState>>,
        kept: bool,
    ) -> Ended {
        let Some(stdout) = self.child.stdout.take() else {
            return Ended::Failed("its standard output is unavailable".into());
        };
        // Reading a line is not cancel-safe; the pinned stream keeps its place.
        let mut messages = pin!(stream::unfold(
            BufReader::new(stdout),
            |mut stdout| async move {
                let message = ProviderMessage::read_async(&mut stdout).await.transpose()?;
                Some((message, stdout))
            }
        ));
        // Its input is found closed by the first event that cannot be written.
        // A process that exits closes it too: its output then ends the wait.
        let stdin = self.stdin.clone();
        let mut deaf = pin!(async move {
            stdin.closed().await;
            tokio::time::sleep(STATUS_GRACE).await;
        });
        let mut status = None;
        loop {
            tokio::select! {
                message = messages.next() => match message {
                    Some(Ok(ProviderMessage::Panel(response))) => {
                        if let Err(error) = host.relay(response) {
                            return Ended::Failed(error.to_string());
                        }
                    }
                    Some(Ok(ProviderMessage::Module(update))) => {
                        module.send_replace(Some(update.module));
                    }
                    Some(Err(error)) => return Ended::Failed(error.to_string()),
                    None => {
                        if status.is_none() {
                            let exit = tokio::time::timeout(STATUS_GRACE, self.child.wait());
                            status = exit.await.ok().and_then(Result::ok);
                        }
                        return Ended::Failed(match status {
                            Some(status) => format!("the process stopped ({status})"),
                            None => "the process closed its standard output".into(),
                        });
                    }
                },
                message = host.message() => match message {
                    None => return Ended::Dropped,
                    // Started because its panel opened.
                    Some(HostMessage::Open { .. }) if !kept => {}
                    Some(message) => if !self.tell(&message) {
                        return Ended::Failed("the process does not read its events".into());
                    },
                },
                () = &mut deaf => {
                    return Ended::Failed("the process closed its standard input".into());
                }
                exit = self.child.wait(), if status.is_none() => {
                    status = exit.ok();
                    // What it left behind would keep the output open.
                    self.group.terminate();
                }
            }
        }
    }
}

async fn write(mut stdin: ChildStdin, mut lines: mpsc::Receiver<Vec<u8>>) {
    while let Some(line) = lines.recv().await {
        if stdin.write_all(&line).await.is_err() || stdin.flush().await.is_err() {
            return;
        }
    }
}

/// The end of what a process writes on its standard error.
async fn tail(stderr: Option<tokio::process::ChildStderr>) -> Vec<u8> {
    let mut tail = Vec::new();
    let Some(mut stderr) = stderr else {
        return tail;
    };
    let mut buffer = [0; 1024];
    while let Ok(read @ 1..) = stderr.read(&mut buffer).await {
        tail.extend_from_slice(&buffer[..read]);
        tail.drain(..tail.len().saturating_sub(STDERR_TAIL_BYTES));
    }
    tail
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopa_panel_protocol::v5::{Content, FormElement, FormEvent, Interaction};
    use canopa_shell::panels::{Link, Published, link};

    /// The process, running, and what its bar module shows.
    struct Running {
        module: watch::Receiver<Option<ModuleState>>,
        task: tokio::task::JoinHandle<()>,
    }

    impl Running {
        async fn module(&mut self, wanted: Option<&str>) {
            let shows = |state: &Option<ModuleState>| {
                state.as_ref().map(|state| state.text.as_str()) == wanted
            };
            soon(self.module.wait_for(shows)).await.unwrap();
        }
    }

    fn start_command(command: ConfiguredCommand, kept: bool) -> (Link, Running) {
        let (link, host) = link();
        let (state, module) = watch::channel(None);
        let task = tokio::spawn(run("test".into(), command, host, state, kept));
        (link, Running { module, task })
    }

    fn start(script: &str, kept: bool) -> (Link, Running) {
        start_command(ConfiguredCommand::shell_for_test(script), kept)
    }

    /// Why the panel failed, once it did.
    async fn failure(link: &Link) -> String {
        let mut content = link.content();
        let failed = soon(content.wait_for(|content| matches!(content, Published::Failed(_))));
        match &*failed.await.unwrap() {
            Published::Failed(reason) => reason.clone(),
            _ => unreachable!(),
        }
    }

    async fn soon<T>(future: impl Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(10), future)
            .await
            .expect("the process answers")
    }

    /// The text of the panel, once it differs from `Waiting`.
    async fn shown(link: &Link, wanted: &str) {
        let mut content = link.content();
        soon(content.wait_for(|published| {
            let Published::Content(frame) = published else {
                return false;
            };
            let Content::Form(form) = &frame.response.content else {
                return false;
            };
            form.elements.iter().any(
                |element| matches!(element, FormElement::Text { text } if text.as_str() == wanted),
            )
        }))
        .await
        .unwrap();
    }

    const PANEL: &str = r#"
        panel() {
            printf '{"protocol_version":5,"revision":%s,"content":{"kind":"form","body":{"elements":[' "$1"
            printf '{"type":"text","text":"%s"},{"type":"button","id":"next","label":"Next"}]}}}\n' "$2"
        }
    "#;

    #[tokio::test]
    async fn one_process_draws_its_module_and_its_panel_and_reads_events() {
        let script = format!(
            r#"{PANEL}
            echo '{{"protocol_version":5,"module":{{"text":"2 trains","state":"late"}}}}'
            panel 1 ready
            while read -r line; do
                case $line in
                    *'"type":"open"'*) panel 2 opened ;;
                    *button-activated*) panel 3 pressed ;;
                esac
            done
            echo '{{"protocol_version":5,"module":{{"text":"done"}}}}'"#
        );
        let (link, mut running) = start(&script, true);
        running.module(Some("2 trains")).await;
        let state = running.module.borrow().as_ref().unwrap().state.clone();
        assert_eq!(state.as_deref(), Some("late"));
        shown(&link, "ready").await;
        link.send(HostMessage::open()).unwrap();
        shown(&link, "opened").await;
        let press = Interaction::Form(FormEvent::ButtonActivated {
            element_id: "next".into(),
        });
        link.send(HostMessage::event(2, press)).unwrap();
        shown(&link, "pressed").await;
        // Dropping the link closes its input; it exits by itself.
        drop(link);
        soon(running.task).await.unwrap();
        let last = running.module.borrow().clone();
        assert_eq!(last.unwrap().text, "2 trains", "it did not fail");
    }

    #[tokio::test]
    async fn a_module_starts_again_when_its_panel_opens() {
        let dir = tempfile::tempdir().unwrap();
        // Its panel has content only once it opens.
        let script = format!(
            r#"{PANEL}
            [ -e '{0}' ] || {{ touch '{0}'; exit 3; }}
            read -r line
            case $line in *'"type":"open"'*) panel 1 opened ;; esac
            cat >/dev/null"#,
            dir.path().join("started").display()
        );
        let (link, _running) = start(&script, true);
        let reason = failure(&link).await;
        assert!(reason.contains('3'), "{reason}");
        link.send(HostMessage::open()).unwrap();
        tokio::time::timeout(RESTART_DELAY / 2, shown(&link, "opened"))
            .await
            .expect("opening does not wait for the pause");
    }

    #[tokio::test]
    async fn a_process_that_closes_its_input_fails_at_the_first_event() {
        let script = format!("{PANEL} exec <&-; panel 1 ready; sleep 60");
        let (link, _running) = start(&script, true);
        shown(&link, "ready").await;
        link.send(HostMessage::open()).unwrap();
        let reason = failure(&link).await;
        assert!(reason.contains("standard input"), "{reason}");
    }

    #[tokio::test]
    async fn a_panel_only_process_ends_with_its_panel_or_with_an_invalid_line() {
        let (link, running) = start(&format!("{PANEL} panel 1 ready; cat >/dev/null"), false);
        shown(&link, "ready").await;
        drop(link);
        soon(running.task).await.unwrap();

        let command = ConfiguredCommand::argv_for_test("/missing-panel-program", Vec::new());
        let (missing, _running) = start_command(command, false);
        let reason = failure(&missing).await;
        assert!(reason.contains("Could not launch provider"), "{reason}");

        let (link, running) = start("echo not-json; sleep 60", false);
        soon(running.task).await.unwrap();
        assert!(link.is_closed());
        assert!(matches!(&*link.content().borrow(), Published::Failed(_)));
    }

    #[tokio::test]
    async fn a_process_that_ignores_the_end_of_its_input_is_killed_with_its_children() {
        let dir = tempfile::tempdir().unwrap();
        let pid = dir.path().join("child");
        let script = format!(
            "{PANEL} sleep 60 & echo $! > '{}'; panel 1 ready; trap '' PIPE; while :; do sleep 60; done",
            pid.display()
        );
        let (link, running) = start(&script, false);
        shown(&link, "ready").await;
        drop(link);
        soon(running.task).await.unwrap();
        let child = std::fs::read_to_string(pid).unwrap();
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", child.trim()));
        assert!(
            stat.is_err() || stat.unwrap().contains(") Z "),
            "the child outlived its group"
        );
    }
}
