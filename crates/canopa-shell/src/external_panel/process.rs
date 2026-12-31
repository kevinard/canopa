//! The process behind an external module or a configured panel provider.
//!
//! It writes one `canopa-v5` line per update on its standard output, for its
//! bar module or its panel, and reads the panel's events on its standard
//! input, which closes when the shell is done with it.
use canopa_panel_protocol::v5::{HostMessage, Line, ModuleState, ProviderMessage};
use canopa_shell::panels::Host;
use iced::futures::{SinkExt, Stream, StreamExt, channel::mpsc::Sender, stream};
use std::{pin::pin, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin},
    sync::mpsc,
};

use crate::config::{ConfiguredCommand, ConfiguredCommandSpec};

/// How long a module's process stays stopped before it is started again.
const RESTART_DELAY: Duration = Duration::from_secs(5);
/// How long a process may take to exit once its standard input closes.
const EXIT_GRACE: Duration = Duration::from_secs(3);
/// Events waiting for a process that does not read them.
const PENDING_EVENTS: usize = 32;
const STDERR_TAIL_BYTES: usize = 4096;

/// Run the `command` called `name` until the link of `host` is dropped, yielding what its bar
/// module shows, or `None` when the process stops. The process of a module
/// on a bar is `kept` running: it is started again after a pause, or at once
/// when its panel opens.
pub(crate) fn run(
    name: String,
    command: ConfiguredCommand,
    mut host: Host,
    kept: bool,
) -> impl Stream<Item = Option<ModuleState>> + Send {
    iced::stream::channel(4, async move |mut module: Sender<_>| {
        loop {
            let reason = match Process::start(&command) {
                Ok(process) => match process.serve(&mut host, &mut module, kept).await {
                    Ended::Dropped => return,
                    Ended::Failed(reason) => reason,
                },
                Err(error) => fl!(
                    "shell-provider-launch-failed",
                    provider = name.clone(),
                    error = error.to_string()
                ),
            };
            tracing::warn!(target: "canopa_shell::external_panel", %name, %reason, "external process stopped");
            host.fail(reason);
            if !kept || module.send(None).await.is_err() || !restart_due(&mut host).await {
                return;
            }
            host.restart();
        }
    })
}

/// Wait for the time to restart; `false` when the link is dropped first.
async fn restart_due(host: &mut Host) -> bool {
    let mut pause = pin!(tokio::time::sleep(RESTART_DELAY));
    loop {
        tokio::select! {
            () = &mut pause => return true,
            message = host.message() => match message {
                None => return false,
                Some(HostMessage::Open { .. }) => return true,
                Some(_) => {}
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

    async fn serve(
        mut self,
        host: &mut Host,
        module: &mut Sender<Option<ModuleState>>,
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
        module: &mut Sender<Option<ModuleState>>,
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
        let mut status = None;
        loop {
            tokio::select! {
                message = messages.next() => match message {
                    Some(Ok(ProviderMessage::Panel(response))) => host.relay(response),
                    Some(Ok(ProviderMessage::Module(update))) => {
                        let _ = module.send(Some(update.module)).await;
                    }
                    Some(Err(error)) => return Ended::Failed(error.to_string()),
                    None => {
                        if status.is_none() {
                            let exit = tokio::time::timeout(Duration::from_millis(250), self.child.wait());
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
                    Some(message) => {
                        if let Ok(line) = message.encode()
                            && let Err(mpsc::error::TrySendError::Full(_)) = self.stdin.try_send(line)
                        {
                            return Ended::Failed("the process does not read its events".into());
                        }
                    }
                },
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

    type Modules = std::pin::Pin<Box<dyn Stream<Item = Option<ModuleState>> + Send>>;

    fn start(script: &str, kept: bool) -> (Link, Modules) {
        let (link, host) = link();
        let command = ConfiguredCommand::shell_for_test(script);
        (link, Box::pin(run("test".into(), command, host, kept)))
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
        let (link, mut modules) = start(&script, true);
        let first = soon(modules.next()).await.unwrap().unwrap();
        assert_eq!(
            (first.text.as_str(), first.state.as_deref()),
            ("2 trains", Some("late"))
        );
        let rest = tokio::spawn(modules.collect::<Vec<_>>());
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
        assert!(soon(rest).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_module_starts_again_when_its_panel_opens() {
        let (link, mut modules) = start(
            r#"echo '{"protocol_version":5,"module":{"text":"up"}}'; exit 3"#,
            true,
        );
        assert_eq!(soon(modules.next()).await.unwrap().unwrap().text, "up");
        assert_eq!(soon(modules.next()).await, Some(None), "it stopped");
        let Published::Failed(reason) = link.content().borrow().clone() else {
            panic!("the panel says why")
        };
        assert!(reason.contains('3'), "{reason}");
        link.send(HostMessage::open()).unwrap();
        tokio::time::timeout(RESTART_DELAY / 2, async {
            assert_eq!(modules.next().await.unwrap().unwrap().text, "up");
        })
        .await
        .expect("opening does not wait for the pause");
    }

    #[tokio::test]
    async fn a_panel_only_process_ends_with_its_panel_or_with_an_invalid_line() {
        let (link, modules) = start(&format!("{PANEL} panel 1 ready; cat >/dev/null"), false);
        let running = tokio::spawn(modules.collect::<Vec<_>>());
        shown(&link, "ready").await;
        drop(link);
        soon(running).await.unwrap();

        let (missing, host) = canopa_shell::panels::link();
        let command = ConfiguredCommand::argv_for_test("/missing-panel-program", Vec::new());
        soon(run("test".into(), command, host, false).collect::<Vec<_>>()).await;
        let Published::Failed(reason) = missing.content().borrow().clone() else {
            panic!("the panel says why")
        };
        assert!(reason.contains("Could not launch provider"), "{reason}");

        let (link, modules) = start("echo not-json; sleep 60", false);
        soon(modules.collect::<Vec<_>>()).await;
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
        let (link, modules) = start(&script, false);
        let running = tokio::spawn(modules.collect::<Vec<_>>());
        shown(&link, "ready").await;
        drop(link);
        soon(running).await.unwrap();
        let child = std::fs::read_to_string(pid).unwrap();
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", child.trim()));
        assert!(
            stat.is_err() || stat.unwrap().contains(") Z "),
            "the child outlived its group"
        );
    }
}
