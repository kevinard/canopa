//! A single in-flight operation, streamed progress, and responsive host input.
use super::transport::{Action, Transport};
use super::*;
use canopa_panel_protocol::ProtocolError;
#[cfg(test)]
use canopa_panel_protocol::v1::{HostMessage, ProviderMessage, read_frame, write_frame};
use canopa_panel_protocol::v5::Update;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::mpsc,
};

enum Operation {
    Scan,
    Synchronize,
    Event(ProviderEvent),
    Rich(canopa_panel_protocol::InteractionEvent),
}

/// Called after the handshake. The reader owns frame assembly so a backend
/// update cannot cancel a partially consumed input frame.
pub async fn run<B, R, W>(
    provider: WifiPanelProvider<B>,
    reader: R,
    writer: W,
    changes: mpsc::Receiver<()>,
) -> Result<(), ProtocolError>
where
    B: WifiControlBackend,
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin,
{
    run_with_transport(provider, reader, writer, changes, Transport::V1).await
}

/// Serve the panel until the host closes it. A rich host sees the list at
/// once and a scan in the background: input interrupts the scan, which runs
/// again afterwards. A connection attempt streams progress and holds input
/// until it ends, so no second attempt starts.
pub async fn run_with_transport<B, R, W>(
    mut provider: WifiPanelProvider<B>,
    reader: R,
    mut writer: W,
    mut changes: mpsc::Receiver<()>,
    transport: Transport,
) -> Result<(), ProtocolError>
where
    B: WifiControlBackend,
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin,
{
    let rich = transport.rich();
    let reader = tokio::io::BufReader::new(reader);
    let input_transport = transport.clone();
    let mut input = crate::provider_io::Input::new(
        reader,
        move |reader| {
            let transport = input_transport.clone();
            Box::pin(async move { transport.read(reader).await.map(Some) })
        },
        super::transport::Input::is_terminal,
    );
    let (progress_tx, mut progress) = mpsc::unbounded_channel();
    provider.stream_progress(progress_tx);
    let mut next = Some(Operation::Scan);
    let mut dirty = false;
    let mut rescan = false;
    let mut changes_open = true;
    loop {
        let operation = if let Some(operation) = next.take() {
            operation
        } else {
            tokio::select! {
                biased;
                message = input.next() => match transport.action(message.ok().flatten()) {
                    Action::Close => {
                        provider.finish_launches().await;
                        return Ok(());
                    }
                    Action::Event(event) => Operation::Event(event),
                    Action::Rich(event) => Operation::Rich(event),
                    Action::Ignore => continue,
                },
                changed = changes.recv(), if changes_open => {
                    if changed.is_none() { changes_open = false; continue; }
                    Operation::Synchronize
                }
            }
        };
        let update = if matches!(
            &operation,
            Operation::Synchronize | Operation::Event(ProviderEvent::TextInputChanged { .. })
        ) {
            Update::PreserveFormEdits
        } else {
            Update::Replace
        };
        let scanning = matches!(operation, Operation::Scan);
        if scanning
            && rich
            && let Some(view) = provider.begin_scan()
        {
            transport
                .write(&mut writer, view, false, Update::Replace)
                .await?;
        }
        // The work borrows the provider until this block ends; a close
        // waits for it to end.
        let mut closing = false;
        let finished = {
            let work = async {
                match operation {
                    Operation::Scan if rich => provider.rich_scan().await,
                    Operation::Scan => provider.refresh().await.map(|d| vec![View::Form(d)]),
                    Operation::Synchronize if rich => provider.rich_synchronize().await,
                    Operation::Synchronize => {
                        provider.synchronize().await.map(|d| vec![View::Form(d)])
                    }
                    Operation::Event(event) => provider
                        .handle_event(event)
                        .await
                        .map(|documents| documents.into_iter().map(View::Form).collect()),
                    Operation::Rich(event) => provider.handle_rich(event).await,
                }
            };
            tokio::pin!(work);
            let mut busy = false;
            let mut finished = false;
            loop {
                tokio::select! {
                    biased;
                    // Immediate edits complete before the next input is consumed.
                    result = &mut work => {
                        while let Ok(view) = progress.try_recv() {
                            busy = true;
                            transport.write(&mut writer, view, false, Update::Replace).await?;
                        }
                        if busy {
                            while let Some(message) = input.try_next()? {
                                closing |= matches!(transport.action(Some(message)), Action::Close);
                            }
                            if closing {
                                break;
                            }
                        }
                        let views = result.unwrap_or_else(|err| vec![failure(rich, err.category())]);
                        for view in views { transport.write(&mut writer, view, false, update).await?; }
                        finished = true;
                        break;
                    },
                    Some(view) = progress.recv() => {
                        // Only scan/connect publish progress before awaiting a backend.
                        busy = true;
                        transport.write(&mut writer, view, false, Update::Replace).await?;
                    },
                    message = input.next() => match transport.action(message.ok().flatten()) {
                        Action::Close => {
                            closing = true;
                            break;
                        }
                        action @ (Action::Event(_) | Action::Rich(..)) if !busy => {
                            // A background snapshot may yield to input, without
                            // discarding edits or submission from the current view.
                            // An interrupted scan runs again after it.
                            dirty = true;
                            rescan |= scanning;
                            next = Some(match action {
                                Action::Event(event) => Operation::Event(event),
                                Action::Rich(event) => Operation::Rich(event),
                                Action::Close | Action::Ignore => unreachable!(),
                            });
                            break;
                        }
                        // During a join the busy row holds the panel, so the
                        // host sends nothing; anything stale is dropped.
                        Action::Event(_) | Action::Rich(..) | Action::Ignore => {}
                    },
                    changed = changes.recv(), if changes_open => {
                        if changed.is_some() { dirty = true; } else { changes_open = false; }
                    }
                }
            }
            finished
        };
        if closing {
            provider.finish_launches().await;
            return Ok(());
        }
        if finished {
            if std::mem::take(&mut rescan) || provider.take_rescan() {
                next = Some(Operation::Scan);
            } else if dirty {
                next = Some(Operation::Synchronize);
            }
            dirty = false;
        }
    }
}

/// What a backend failure the provider did not handle itself shows.
fn failure(rich: bool, category: WifiBackendErrorCategory) -> View {
    if rich {
        View::Panel(canopa_panel_protocol::PanelContent::error(
            fl!("shell-wifi-title"),
            user_message_for_error(category),
        ))
    } else {
        View::Form(ExternalPanelDocument {
            elements: vec![ExternalPanelElement::Status {
                title: fl!("shell-wifi-problem"),
                message: user_message_for_error(category),
                severity: ExternalPanelSeverity::Error,
            }],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    struct Delayed {
        calls: Arc<AtomicUsize>,
    }
    fn snapshot() -> WifiSnapshot {
        WifiSnapshot {
            device_id: Some("test-device".into()),
            networks: vec![WifiNetwork {
                id: "home".into(),
                label: "Home".into(),
                signal_strength: 80,
                security: WifiSecurity::Open,
                known: false,
                active: false,
            }],
            scanning: false,
        }
    }
    impl WifiControlBackend for Delayed {
        fn name(&self) -> BackendName {
            BackendName::Iwd
        }
        fn capabilities(&self) -> BackendCapabilities {
            BackendCapabilities {
                can_scan_while_connecting: false,
            }
        }
        fn initial_snapshot(&mut self) -> WifiBackendFuture<'_, WifiSnapshot> {
            Box::pin(async { Ok(snapshot()) })
        }
        fn scan(&mut self) -> WifiBackendFuture<'_, WifiSnapshot> {
            self.initial_snapshot()
        }
        fn connect(&mut self, _request: WifiConnectRequest) -> WifiBackendFuture<'_, WifiSnapshot> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(std::future::pending())
        }
    }

    #[tokio::test]
    async fn buffered_credential_edits_and_submit_are_processed_in_order() {
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = WifiPanelProvider::new(Delayed {
            calls: calls.clone(),
        });
        let (mut host, transport) = tokio::io::duplex(65536);
        let (reader, writer) = tokio::io::split(transport);
        let (_updates, changes) = mpsc::channel(1);
        let task = tokio::spawn(run(provider, reader, writer, changes));
        for _ in 0..2 {
            read_frame::<_, ProviderMessage>(&mut host).await.unwrap();
        }
        write_frame(
            &mut host,
            &HostMessage::Event(ProviderEvent::SelectableListCustomValueSubmitted {
                element_id: "networks".into(),
                value: "Hidden".into(),
            }),
        )
        .await
        .unwrap();
        read_frame::<_, ProviderMessage>(&mut host).await.unwrap();
        // Send all frames together before reading any replacements.
        let mut frames = Vec::new();
        for event in [
            ProviderEvent::TextInputChanged {
                element_id: "credential".into(),
                value: "first".into(),
            },
            ProviderEvent::TextInputChanged {
                element_id: "credential".into(),
                value: "second-edit".into(),
            },
            ProviderEvent::ButtonActivated {
                element_id: "connect".into(),
            },
        ] {
            frames.extend(
                canopa_panel_protocol::v1::encode_frame(&HostMessage::Event(event)).unwrap(),
            );
        }
        tokio::io::AsyncWriteExt::write_all(&mut host, &frames)
            .await
            .unwrap();
        for expected in ["first", "second-edit"] {
            let ProviderMessage::Content { content } = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                read_frame::<_, ProviderMessage>(&mut host),
            )
            .await
            .unwrap()
            .unwrap() else {
                panic!("content")
            };
            assert!(content.elements.iter().any(|element| matches!(element, ExternalPanelElement::TextInput { value, .. } if value == expected)));
        }
        read_frame::<_, ProviderMessage>(&mut host).await.unwrap();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "the buffered submission must start the backend"
        );
        write_frame(&mut host, &HostMessage::Event(ProviderEvent::Close))
            .await
            .unwrap();
        task.await.unwrap().unwrap();
    }
    #[tokio::test]
    async fn progress_is_visible_while_pending_and_close_cancels_duplicate_input() {
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = WifiPanelProvider::new(Delayed {
            calls: calls.clone(),
        });
        let (mut host, transport) = tokio::io::duplex(65536);
        let (reader, writer) = tokio::io::split(transport);
        let (changes_tx, changes_rx) = mpsc::channel(1);
        let task = tokio::spawn(run(provider, reader, writer, changes_rx));
        // Initial scan progress and completion.
        for _ in 0..2 {
            read_frame::<_, ProviderMessage>(&mut host).await.unwrap();
        }
        changes_tx.send(()).await.unwrap();
        read_frame::<_, ProviderMessage>(&mut host).await.unwrap();
        let activate = HostMessage::Event(ProviderEvent::SelectableListEntryActivated {
            element_id: "networks".into(),
            entry_id: "home".into(),
        });
        write_frame(&mut host, &activate).await.unwrap();
        let progress = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            read_frame::<_, ProviderMessage>(&mut host),
        )
        .await
        .unwrap()
        .unwrap();
        let ProviderMessage::Content { content } = progress else {
            panic!("expected progress")
        };
        assert!(content.elements.iter().any(|element| matches!(element, ExternalPanelElement::Status { message, .. } if message == "Connecting to Home")));
        write_frame(&mut host, &activate).await.unwrap();
        write_frame(&mut host, &HostMessage::Event(ProviderEvent::Close))
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
    #[tokio::test]
    async fn v5_submits_a_typed_password_once_while_joining() {
        use canopa_panel_protocol::v5;
        use tokio::io::AsyncWriteExt;
        struct Credentials {
            received: Arc<std::sync::Mutex<Vec<String>>>,
        }
        impl WifiControlBackend for Credentials {
            fn name(&self) -> BackendName {
                BackendName::Iwd
            }
            fn capabilities(&self) -> BackendCapabilities {
                BackendCapabilities {
                    can_scan_while_connecting: false,
                }
            }
            fn initial_snapshot(&mut self) -> WifiBackendFuture<'_, WifiSnapshot> {
                Box::pin(async {
                    let mut value = snapshot();
                    value.networks[0].security = WifiSecurity::Personal;
                    Ok(value)
                })
            }
            fn scan(&mut self) -> WifiBackendFuture<'_, WifiSnapshot> {
                self.initial_snapshot()
            }
            fn connect(
                &mut self,
                request: WifiConnectRequest,
            ) -> WifiBackendFuture<'_, WifiSnapshot> {
                self.received
                    .lock()
                    .unwrap()
                    .push(request.credential.unwrap());
                Box::pin(std::future::pending())
            }
        }
        let received = Arc::new(std::sync::Mutex::new(Vec::new()));
        let provider = WifiPanelProvider::new(Credentials {
            received: received.clone(),
        });
        let (host, provider_io) = tokio::io::duplex(65536);
        let (reader, writer) = tokio::io::split(provider_io);
        let (mut host_read, mut host_write) = tokio::io::split(host);
        let mut host_read = tokio::io::BufReader::new(&mut host_read);
        let (_updates, changes) = mpsc::channel(1);
        let task = tokio::spawn(run_with_transport(
            provider,
            reader,
            writer,
            changes,
            Transport::v5(),
        ));
        async fn next(reader: &mut (impl tokio::io::AsyncBufRead + Unpin)) -> v5::Response {
            tokio::time::timeout(
                std::time::Duration::from_secs(2),
                v5::Response::read_async(reader),
            )
            .await
            .unwrap()
            .unwrap()
            .unwrap()
        }
        next(&mut host_read).await;
        let networks = next(&mut host_read).await;
        host_write
            .write_all(
                &v5::HostMessage::event(
                    networks.revision,
                    // The list is rich content: its rows connect through actions.
                    v5::Interaction::Rich(canopa_panel_protocol::InteractionEvent::Invoke {
                        target: canopa_panel_protocol::InteractionTarget::Item {
                            id: "home".into(),
                        },
                        action_key: "connect".into(),
                        value: None,
                    }),
                )
                .encode()
                .unwrap(),
            )
            .await
            .unwrap();
        let prompt = next(&mut host_read).await;
        let v5::Content::Rich(panel) = &prompt.content else {
            panic!("rich")
        };
        let home = panel
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .find(|item| item.id == "home")
            .unwrap();
        assert!(home.input.as_ref().is_some_and(|input| input.secret));
        // The host submits the typed text once; a repeat while joining waits.
        let submit = |text: &str| {
            v5::HostMessage::event(
                prompt.revision,
                v5::Interaction::Rich(canopa_panel_protocol::InteractionEvent::Invoke {
                    target: canopa_panel_protocol::InteractionTarget::Item { id: "home".into() },
                    action_key: "password".into(),
                    value: Some(text.into()),
                }),
            )
            .encode()
            .unwrap()
        };
        let mut bytes = submit("second-edit");
        bytes.extend(submit("again"));
        host_write.write_all(&bytes).await.unwrap();
        let joining = next(&mut host_read).await;
        let v5::Content::Rich(panel) = joining.content else {
            panic!("rich")
        };
        assert!(panel.sections[0].items[0].busy, "the row shows progress");
        assert_eq!(*received.lock().unwrap(), vec!["second-edit"]);
        host_write
            .write_all(&v5::HostMessage::close().encode().unwrap())
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn closing_right_after_network_settings_still_opens_them() {
        use canopa_panel_protocol::v5;
        use tokio::io::AsyncWriteExt;
        let mut provider = WifiPanelProvider::new(Delayed {
            calls: Arc::default(),
        });
        // The session takes a moment to accept the program.
        let opened = Arc::new(std::sync::Mutex::new(Vec::new()));
        let record = opened.clone();
        provider.set_launcher(Box::new(move |argv| {
            let record = record.clone();
            Box::pin(async move {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                record.lock().unwrap().push(argv);
            })
        }));
        let (host, provider_io) = tokio::io::duplex(65536);
        let (reader, writer) = tokio::io::split(provider_io);
        let (host_read, mut host_write) = tokio::io::split(host);
        let mut host_read = tokio::io::BufReader::new(host_read);
        let (_updates, changes) = mpsc::channel(1);
        let task = tokio::spawn(run_with_transport(
            provider,
            reader,
            writer,
            changes,
            Transport::v5(),
        ));
        // The list, then the scan's.
        v5::Response::read_async(&mut host_read).await.unwrap();
        let first = v5::Response::read_async(&mut host_read)
            .await
            .unwrap()
            .unwrap();
        // Network settings dismisses the panel: the host sends it, then closes.
        let mut bytes = v5::HostMessage::event(
            first.revision,
            v5::Interaction::Rich(canopa_panel_protocol::InteractionEvent::Invoke {
                target: canopa_panel_protocol::InteractionTarget::Content,
                action_key: "settings".into(),
                value: None,
            }),
        )
        .encode()
        .unwrap();
        bytes.extend(v5::HostMessage::close().encode().unwrap());
        host_write.write_all(&bytes).await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            *opened.lock().unwrap(),
            [["canopa-settings", "--page", "network"]]
        );
    }
}
