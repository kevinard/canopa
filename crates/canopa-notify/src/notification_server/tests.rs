use super::*;
use canopa_notify::{
    ActivationTokenFuture, ActivationTokenProvider, DaemonOptions, NotificationSoundPlayback,
    NotificationSoundSettings, SoundPresenter,
};
use futures_util::StreamExt;
use std::collections::VecDeque;

struct ServerFixture {
    temp: tempfile::TempDir,
    daemon: Daemon,
    _server: zbus::Connection,
    proxy: zbus::Proxy<'static>,
}

impl ServerFixture {
    async fn new(suffix: &str, ids: NotificationSenderIds) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let daemon = Daemon::open(DaemonOptions::headless(temp.path().join("history.db")))
            .await
            .unwrap();
        let bus_name = test_bus_name(suffix);
        let server = zbus::connection::Builder::session()
            .unwrap()
            .name(bus_name.clone())
            .unwrap()
            .build()
            .await
            .unwrap();
        let sandboxes = Sandboxes::for_test(temp.path().join("flatpak"));
        attach_with_ids(server.clone(), daemon.clone(), ids, sandboxes)
            .await
            .unwrap();
        let proxy = zbus::Proxy::new_owned(
            zbus::Connection::session().await.unwrap(),
            bus_name,
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        )
        .await
        .unwrap();
        Self {
            temp,
            daemon,
            _server: server,
            proxy,
        }
    }

    async fn notify(&self, replaces_id: u32, summary: &str) -> zbus::Result<u32> {
        self.proxy
            .call(
                "Notify",
                &(
                    "Test",
                    replaces_id,
                    "",
                    summary,
                    "",
                    Vec::<String>::new(),
                    HashMap::<String, OwnedValue>::new(),
                    0i32,
                ),
            )
            .await
    }

    async fn close(&self, id: u32) {
        self.proxy
            .call::<_, _, ()>("CloseNotification", &(id,))
            .await
            .unwrap();
    }
}

fn assert_dbus_error<T: std::fmt::Debug>(result: zbus::Result<T>, expected_name: &str) {
    let error = result.unwrap_err();
    assert!(
        matches!(&error, zbus::Error::MethodError(name, _, _) if name.as_str() == expected_name),
        "expected {expected_name}, got {error:?}"
    );
}

#[tokio::test]
async fn lost_bus_reports_publication_failure_without_undoing_closure() {
    let fixture = ServerFixture::new("LostBus", NotificationSenderIds::new()).await;
    fixture.notify(0, "Accepted before bus loss").await.unwrap();
    let id = fixture.daemon.snapshot().await.unwrap().active[0].id;
    // Close only this fixture's service connection; the shared private test bus stays healthy.
    fixture._server.clone().close().await.unwrap();
    fixture.daemon.close_notification(id).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while fixture.daemon.sender_publication_error().is_none() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("lost sender transport did not report its failure");
    let snapshot = fixture.daemon.snapshot().await.unwrap();
    assert!(snapshot.active.is_empty());
    assert_eq!(
        snapshot.history[0].status,
        canopa_notify::NotificationStatus::Closed
    );
    assert!(
        fixture
            .daemon
            .receive_notification(canopa_notify::NotificationInput {
                app_name: "After bus loss".into(),
                summary: "Reject".into(),
                ..Default::default()
            })
            .await
            .is_err()
    );
    assert!(
        fixture.daemon.shutdown().await.is_err(),
        "failed publication cannot be reported as a successful drain"
    );
}

#[tokio::test]
async fn wire_input_limits_reject_before_normalization_without_consuming_ids_or_replacements() {
    let fixture = ServerFixture::new("InputLimits", NotificationSenderIds::new()).await;
    assert_eq!(fixture.notify(0, "Original").await.unwrap(), 1);
    let before = fixture.daemon.snapshot().await.unwrap();
    let cases = [
        (1u32, "x".repeat(65_537), Vec::new(), HashMap::new()),
        // Malformed/duplicate actions still count toward the wire admission budget.
        (0, String::new(), vec![String::new(); 130], HashMap::new()),
        (
            7,
            String::new(),
            Vec::new(),
            (0..65)
                .map(|index| (format!("x-test-{index}"), OwnedValue::from(true)))
                .collect(),
        ),
        (
            7,
            String::new(),
            Vec::new(),
            HashMap::from([(
                "x-test".into(),
                OwnedValue::try_from(zbus::zvariant::Value::from("private".repeat(600))).unwrap(),
            )]),
        ),
        (
            7,
            String::new(),
            Vec::new(),
            (0..33)
                .map(|index| {
                    (
                        format!("x-test-{index}"),
                        OwnedValue::try_from(zbus::zvariant::Value::from("x".repeat(4096)))
                            .unwrap(),
                    )
                })
                .collect(),
        ),
    ];
    for (replacement, body, actions, hints) in cases {
        let result: zbus::Result<u32> = fixture
            .proxy
            .call(
                "Notify",
                &(
                    "Limits",
                    replacement,
                    "",
                    "Rejected",
                    body,
                    actions,
                    hints,
                    0i32,
                ),
            )
            .await;
        let error = result.unwrap_err();
        assert!(
            matches!(&error, zbus::Error::MethodError(name, _, _) if name.as_str() == "org.freedesktop.DBus.Error.LimitsExceeded"),
            "{error:?}"
        );
        assert!(!error.to_string().contains("private"));
        assert_eq!(fixture.daemon.snapshot().await.unwrap(), before);
        assert!(fixture.daemon.sender_events().await.is_empty());
    }
    assert_eq!(fixture.notify(0, "Fresh automatic").await.unwrap(), 2);
    assert_eq!(fixture.notify(7, "Fresh fixed").await.unwrap(), 7);
    fixture.close(1).await;
}

#[tokio::test]
async fn live_resource_exhaustion_returns_limits_exceeded_without_consuming_wire_ids() {
    let fixture = ServerFixture::new("LiveResourceLimits", NotificationSenderIds::new()).await;
    // Only an all-critical live set refuses; anything else retires its oldest.
    let original: u32 = fixture
        .proxy
        .call(
            "Notify",
            &(
                "Test",
                0u32,
                "",
                "Original",
                "",
                Vec::<String>::new(),
                HashMap::from([("urgency".to_string(), OwnedValue::from(2u8))]),
                0i32,
            ),
        )
        .await
        .unwrap();
    assert_eq!(original, 1);
    for _ in 1..1024 {
        fixture
            .daemon
            .receive_notification(canopa_notify::NotificationInput {
                summary: "Transient".into(),
                transient: true,
                urgency: canopa_notify::Urgency::Critical,
                expire_timeout: canopa_notify::NotificationTimeout::Never,
                ..Default::default()
            })
            .await
            .unwrap();
    }
    let before = fixture.daemon.snapshot().await.unwrap();
    for id in [0, 9] {
        assert_dbus_error(
            fixture.notify(id, "Rejected").await,
            "org.freedesktop.DBus.Error.LimitsExceeded",
        );
    }
    assert_eq!(fixture.daemon.snapshot().await.unwrap(), before);
    assert!(fixture.daemon.sender_events().await.is_empty());
    assert_eq!(
        fixture.notify(1, "Replacement at capacity").await.unwrap(),
        1
    );
    fixture.close(1).await;
    assert_eq!(fixture.notify(0, "Retry automatic").await.unwrap(), 2);
    fixture.close(2).await;
    assert_eq!(fixture.notify(9, "Retry caller token").await.unwrap(), 9);
    // Full again, but token 9 is not critical: it is retired instead of refusing.
    assert_eq!(fixture.notify(0, "Retires the oldest").await.unwrap(), 3);
    assert!(
        fixture
            .proxy
            .call::<_, _, ()>("CloseNotification", &(9u32,))
            .await
            .is_err(),
        "the retired token is no longer live"
    );
}

#[tokio::test]
async fn automatic_ids_skip_closed_caller_tokens_that_callers_may_reuse() {
    let fixture = ServerFixture::new("RetiredAllocation", NotificationSenderIds::new()).await;
    assert_eq!(fixture.notify(2, "Caller token").await.unwrap(), 2);
    fixture.close(2).await;
    assert_eq!(fixture.notify(0, "Generated").await.unwrap(), 1);
    fixture.close(1).await;
    assert_eq!(fixture.notify(0, "Unrelated").await.unwrap(), 3);
    assert!(
        fixture
            .proxy
            .call::<_, _, ()>("CloseNotification", &(2u32,))
            .await
            .is_err(),
        "a closed token is not live until it is reused"
    );
    assert_eq!(fixture.notify(2, "Reused").await.unwrap(), 2);
    let snapshot = fixture.daemon.snapshot().await.unwrap();
    let mut summaries: Vec<_> = snapshot
        .active
        .iter()
        .map(|thread| thread.accepted_notification.summary.as_str())
        .collect();
    summaries.sort_unstable();
    assert_eq!(summaries, ["Reused", "Unrelated"]);
    assert!(
        snapshot.history.iter().any(|thread| {
            thread.accepted_notification.summary == "Caller token"
                && thread.status == canopa_notify::NotificationStatus::Closed
        }),
        "reuse starts a new thread instead of reviving closed history"
    );
    assert_eq!(fixture.notify(0, "Next generated").await.unwrap(), 4);
    fixture.close(2).await;
    fixture.close(3).await;
}

// Mirrors `notify-send -r 4242` OSD scripts: the fixed token keeps working
// after the previous notification expired, and replaces while it is live.
#[tokio::test]
async fn notify_send_replace_reuses_an_expired_fixed_token() {
    let temp = tempfile::tempdir().unwrap();
    let bus_name = test_bus_name("ExpiredToken");
    let presenter = RecordingBannerPresenter::default();
    let daemon = Daemon::open(DaemonOptions::graphical(
        temp.path().join("history.db"),
        presenter.clone(),
    ))
    .await
    .unwrap();
    let _server_connection = start_notification_server(bus_name.clone(), daemon.clone())
        .await
        .unwrap();
    let connection = zbus::Connection::session().await.unwrap();
    let proxy = zbus::Proxy::new(
        &connection,
        bus_name.as_str(),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    .unwrap();
    let mut closed_signals = proxy.receive_signal("NotificationClosed").await.unwrap();
    let notify = |body: &'static str, timeout: i32| {
        let proxy = proxy.clone();
        async move {
            proxy
                .call::<_, _, u32>(
                    "Notify",
                    &(
                        "notify-send",
                        4242u32,
                        "",
                        "Volume",
                        body,
                        Vec::<String>::new(),
                        HashMap::<String, OwnedValue>::new(),
                        timeout,
                    ),
                )
                .await
        }
    };

    assert_eq!(notify("10%", 100).await.unwrap(), 4242);
    let signal = tokio::time::timeout(std::time::Duration::from_secs(1), closed_signals.next())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        signal.body().deserialize::<(u32, u32)>().unwrap(),
        (4242, 1),
        "the first OSD notification expired"
    );

    assert_eq!(notify("20%", -1).await.unwrap(), 4242);
    assert_eq!(notify("30%", -1).await.unwrap(), 4242);
    let snapshot = daemon.snapshot().await.unwrap();
    assert_eq!(snapshot.active.len(), 1, "a live reuse replaces in place");
    assert_eq!(snapshot.active[0].accepted_notification.body, "30%");
    assert_eq!(snapshot.active[0].revision, 2);
    assert!(snapshot.history.iter().any(|thread| {
        thread.accepted_notification.body == "10%"
            && thread.status == canopa_notify::NotificationStatus::Expired
    }));
    proxy
        .call::<_, _, ()>("CloseNotification", &(4242u32,))
        .await
        .unwrap();
}

#[tokio::test]
async fn exhausted_id_space_fails_promptly_without_wrapping_or_blocking_live_replacement() {
    let fixture = ServerFixture::new("IdExhaustion", NotificationSenderIds::for_test(3, 2)).await;
    assert_eq!(fixture.notify(0, "First").await.unwrap(), 1);
    fixture.close(1).await;
    assert_eq!(fixture.notify(0, "Live").await.unwrap(), 2);
    assert_eq!(fixture.notify(0, "Last").await.unwrap(), 3);
    fixture.close(3).await;
    let before = fixture.daemon.snapshot().await.unwrap();
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        fixture.notify(0, "Overflow"),
    )
    .await
    .expect("allocator did not terminate");
    assert_dbus_error(result, "org.freedesktop.DBus.Error.LimitsExceeded");
    assert_eq!(fixture.daemon.snapshot().await.unwrap(), before);
    assert_eq!(fixture.notify(2, "Still live").await.unwrap(), 2);
    let snapshot = fixture.daemon.snapshot().await.unwrap();
    assert_eq!(snapshot.active.len(), 1);
    assert_eq!(snapshot.active[0].revision, 2);
    fixture.close(2).await;
    assert_eq!(
        fixture.notify(2, "Reused").await.unwrap(),
        2,
        "reusing a closed token needs no new ID space"
    );
}

#[tokio::test]
async fn sparse_id_budget_merges_ranges_and_keeps_automatic_allocation_available() {
    let fixture = ServerFixture::new("SparseIds", NotificationSenderIds::for_test(20, 2)).await;
    // Blank requests immediately retire their IDs, so these are not live-map limits.
    for id in [4, 6] {
        assert_eq!(fixture.notify(id, "").await.unwrap(), id);
    }
    assert_dbus_error(
        fixture.notify(9, "Rejected").await,
        "org.freedesktop.DBus.Error.LimitsExceeded",
    );
    assert!(fixture.daemon.snapshot().await.unwrap().history.is_empty());
    assert_eq!(fixture.notify(0, "").await.unwrap(), 1);
    // Joining two sparse intervals frees budget for a previously rejected token.
    assert_eq!(fixture.notify(5, "").await.unwrap(), 5);
    assert_eq!(fixture.notify(9, "").await.unwrap(), 9);
    assert_eq!(fixture.notify(3, "").await.unwrap(), 3);
    assert_eq!(fixture.notify(0, "").await.unwrap(), 2);
    assert_eq!(fixture.notify(0, "").await.unwrap(), 7);
    assert_eq!(fixture.notify(0, "").await.unwrap(), 8);
    // Reusing closed tokens consumes no sparse budget and no automatic IDs.
    for id in 1..=9 {
        assert_eq!(fixture.notify(id, "").await.unwrap(), id);
    }
    assert_eq!(fixture.notify(0, "Next").await.unwrap(), 10);
}

#[tokio::test]
async fn upper_boundary_caller_ids_merge_without_overflow_or_reuse() {
    let fixture = ServerFixture::new("UpperIds", NotificationSenderIds::new()).await;
    assert_eq!(
        fixture.notify(u32::MAX, "Last token").await.unwrap(),
        u32::MAX
    );
    assert_eq!(
        fixture.notify(u32::MAX, "Live replacement").await.unwrap(),
        u32::MAX
    );
    fixture.close(u32::MAX).await;
    for id in [u32::MAX - 2, u32::MAX - 1] {
        assert_eq!(fixture.notify(id, "").await.unwrap(), id);
    }
    for id in [u32::MAX - 2, u32::MAX - 1, u32::MAX] {
        assert_eq!(fixture.notify(id, "").await.unwrap(), id);
    }
    assert_eq!(fixture.notify(0, "First automatic").await.unwrap(), 1);
}

#[tokio::test]
async fn failed_storage_receipts_do_not_consume_generated_or_caller_ids() {
    let fixture = ServerFixture::new("FailedIdReceipt", NotificationSenderIds::new()).await;
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            sqlx::sqlite::SqliteConnectOptions::new()
                .filename(fixture.temp.path().join("history.db")),
        )
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER fail_receipt BEFORE INSERT ON notification_threads BEGIN SELECT RAISE(ABORT, 'injected receipt failure'); END")
        .execute(&pool).await.unwrap();
    for id in [0, 9] {
        assert_dbus_error(
            fixture.notify(id, "Cannot commit").await,
            "org.freedesktop.DBus.Error.Failed",
        );
    }
    let snapshot = fixture.daemon.snapshot().await.unwrap();
    assert!(snapshot.active.is_empty());
    assert!(snapshot.history.is_empty());
    sqlx::query("DROP TRIGGER fail_receipt")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(fixture.notify(9, "Retry token").await.unwrap(), 9);
    assert_eq!(fixture.notify(0, "Retry automatic").await.unwrap(), 1);
    assert_eq!(fixture.daemon.snapshot().await.unwrap().active.len(), 2);
    fixture.close(9).await;
    assert_eq!(fixture.notify(9, "Reused").await.unwrap(), 9);
    pool.close().await;
}

#[tokio::test]
async fn client_disconnect_preserves_session_global_live_replacement() {
    let fixture = ServerFixture::new("DisconnectedSender", NotificationSenderIds::new()).await;
    let id = fixture.notify(0, "Original sender").await.unwrap();
    let thread_id = fixture.daemon.snapshot().await.unwrap().active[0].id;
    let destination = fixture.proxy.destination().to_owned();
    fixture.proxy.connection().clone().close().await.unwrap();
    let proxy = zbus::Proxy::new_owned(
        zbus::Connection::session().await.unwrap(),
        destination,
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    .unwrap();
    let replaced: u32 = proxy
        .call(
            "Notify",
            &(
                "Different claimed app",
                id,
                "",
                "Replacement",
                "",
                Vec::<String>::new(),
                HashMap::<String, OwnedValue>::new(),
                0i32,
            ),
        )
        .await
        .unwrap();
    assert_eq!(replaced, id);
    let snapshot = fixture.daemon.snapshot().await.unwrap();
    assert_eq!(snapshot.active.len(), 1);
    assert_eq!(snapshot.active[0].id, thread_id);
    assert_eq!(snapshot.active[0].revision, 2);
    assert_eq!(
        snapshot.active[0].accepted_notification.app_identity,
        "Different claimed app"
    );
    proxy
        .call::<_, _, ()>("CloseNotification", &(id,))
        .await
        .unwrap();
    assert!(fixture.daemon.snapshot().await.unwrap().active.is_empty());
}

#[tokio::test]
async fn a_program_cannot_pass_for_a_sandboxed_application() {
    let ids = NotificationSenderIds::new();
    let fixture = ServerFixture::new("Impersonation", ids.clone()).await;
    std::fs::create_dir_all(fixture.temp.path().join("flatpak/org.example.Chat")).unwrap();
    fixture
        .daemon
        .upsert_user_rule(canopa_notify::UserRule::for_app(
            "org.example.Chat",
            canopa_notify::DeliveryOutcome::Dropped,
        ))
        .await
        .unwrap();
    // This process claims the name from outside the application's sandbox.
    let hints = HashMap::from([(
        "desktop-entry",
        zbus::zvariant::Value::from("org.example.Chat"),
    )]);
    let none = Vec::<String>::new();
    let id: u32 = fixture
        .proxy
        .call("Notify", &("Chat", 0u32, "", "Hi", "", none, hints, 0i32))
        .await
        .unwrap();
    let thread = fixture.daemon.snapshot().await.unwrap().active.remove(0);
    let notification = &thread.accepted_notification;
    assert_eq!(notification.app_identity, "unverified:org.example.Chat");
    assert_eq!(notification.app_name, "Chat (unverified)");
    let log = fixture.daemon.delivery_decision_logs().await.remove(0);
    assert!(!log.verified && log.app_identity == notification.app_identity);

    // Nor may it replace or close what the application itself sent.
    ids.own(thread.id, "org.example.Chat".into());
    const DENIED: &str = "org.freedesktop.DBus.Error.AccessDenied";
    assert_dbus_error(fixture.notify(id, "Changed").await, DENIED);
    let closed: zbus::Result<()> = fixture.proxy.call("CloseNotification", &(id,)).await;
    assert_dbus_error(closed, DENIED);
    let active = fixture.daemon.snapshot().await.unwrap().active;
    assert_eq!(active[0].accepted_notification.summary, "Hi");
}

#[derive(Clone, Debug)]
struct FakeActivationTokenProvider {
    tokens: Arc<Mutex<VecDeque<String>>>,
}

impl FakeActivationTokenProvider {
    fn new(tokens: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            tokens: Arc::new(Mutex::new(tokens.into_iter().map(Into::into).collect())),
        }
    }
}

impl ActivationTokenProvider for FakeActivationTokenProvider {
    fn available(&self) -> bool {
        true
    }

    fn activation_token(&self, _app_identity: String) -> ActivationTokenFuture {
        let token = self.tokens.lock().unwrap().pop_front();
        Box::pin(async move { token })
    }
}

#[derive(Clone, Debug, Default)]
struct AvailableSoundPresenter {
    played: Arc<std::sync::atomic::AtomicUsize>,
}

impl SoundPresenter for AvailableSoundPresenter {
    fn apply_sound_settings(&self, _settings: NotificationSoundSettings) -> anyhow::Result<()> {
        Ok(())
    }

    fn play_notification_sound(&self, _playback: NotificationSoundPlayback) -> anyhow::Result<()> {
        self.played
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    fn stop_all_sounds(&self) {}

    fn supports_sound(&self) -> bool {
        true
    }
}

#[derive(Clone, Default)]
struct RecordingBannerPresenter {
    updates: Arc<Mutex<Vec<Vec<canopa_notify::BannerView>>>>,
}

impl RecordingBannerPresenter {
    fn displayed(&self, notification_id: canopa_notify::InternalNotificationId) -> bool {
        self.updates.lock().unwrap().iter().any(|banners| {
            banners
                .iter()
                .any(|banner| banner.notification_id == notification_id)
        })
    }
}

impl canopa_notify::BannerPresenter for RecordingBannerPresenter {
    fn replace_visible_banners(
        &self,
        banners: Vec<canopa_notify::BannerView>,
    ) -> anyhow::Result<()> {
        self.updates.lock().unwrap().push(banners);
        Ok(())
    }
}

#[tokio::test]
async fn dbus_bulk_clear_publishes_all_130_closures() {
    let temp = tempfile::tempdir().unwrap();
    let daemon = Daemon::open(DaemonOptions::headless(temp.path().join("history.db")))
        .await
        .unwrap();
    let bus_name = test_bus_name("BulkSignals");
    let _server = start_notification_server(bus_name.clone(), daemon.clone())
        .await
        .unwrap();
    let connection = zbus::Connection::session().await.unwrap();
    let proxy = zbus::Proxy::new(
        &connection,
        bus_name.as_str(),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    .unwrap();
    let mut closures = proxy.receive_signal("NotificationClosed").await.unwrap();
    let mut expected = std::collections::BTreeSet::new();
    for _ in 0..130 {
        let hints = HashMap::from([("transient".to_string(), OwnedValue::from(true))]);
        let id: u32 = proxy
            .call(
                "Notify",
                &(
                    "Burst",
                    0u32,
                    "",
                    "Active",
                    "",
                    Vec::<String>::new(),
                    hints,
                    0i32,
                ),
            )
            .await
            .unwrap();
        expected.insert(id);
    }
    daemon.clear_active_notifications().await.unwrap();
    let mut received = std::collections::BTreeSet::new();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while received.len() < expected.len() {
            let signal = closures.next().await.unwrap();
            let (id, reason): (u32, u32) = signal.body().deserialize().unwrap();
            assert_eq!(reason, 2);
            assert!(received.insert(id), "duplicate closure");
        }
    })
    .await;
    assert_eq!(received, expected, "required sender signals were lost");
}

#[tokio::test]
async fn notification_server_emits_activation_token_before_action_invoked() {
    let temp = tempfile::tempdir().unwrap();
    let bus_name = test_bus_name("ActivationToken");
    let daemon = Daemon::open(
        DaemonOptions::headless(temp.path().join("history.db"))
            .with_activation_token_provider(FakeActivationTokenProvider::new(["token-1"])),
    )
    .await
    .unwrap();
    let _connection = start_notification_server(bus_name.clone(), daemon.clone())
        .await
        .unwrap();
    let connection = zbus::Connection::session().await.unwrap();
    let proxy = zbus::Proxy::new(
        &connection,
        bus_name.as_str(),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    .unwrap();
    let capabilities: Vec<String> = proxy.call("GetCapabilities", &()).await.unwrap();
    assert_eq!(
        capabilities,
        vec![
            "actions",
            "action-icons",
            "body",
            "body-images",
            "body-markup",
            "icon-static",
            "persistence",
            "activation-token",
        ]
    );
    // Separate streams prove presence but cannot detect cross-signal reordering.
    let mut signals = proxy.receive_all_signals().await.unwrap();

    let sender_id: u32 = proxy
        .call(
            "Notify",
            &(
                "Calendar",
                0u32,
                "",
                "Meeting",
                "Starting soon",
                vec!["open".to_string(), "Open".to_string()],
                HashMap::<String, OwnedValue>::new(),
                -1i32,
            ),
        )
        .await
        .unwrap();
    let notification_id = daemon.snapshot().await.unwrap().active[0].id;

    daemon.invoke_action(notification_id, "open").await.unwrap();

    for (member, value) in [
        ("ActivationToken", "token-1"),
        ("ActionInvoked", "open"),
        ("NotificationClosed", ""),
    ] {
        let signal = tokio::time::timeout(std::time::Duration::from_secs(1), signals.next())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(signal.header().message_type(), zbus::message::Type::Signal);
        assert_eq!(signal.header().member().unwrap().as_str(), member);
        assert_eq!(
            signal.header().interface().unwrap().as_str(),
            "org.freedesktop.Notifications"
        );
        assert_eq!(
            signal.header().path().unwrap().as_str(),
            "/org/freedesktop/Notifications"
        );
        assert_eq!(
            signal.header().sender().unwrap().as_str(),
            _connection.unique_name().unwrap().as_str()
        );
        if member == "NotificationClosed" {
            assert_eq!(signal.body().signature(), "uu");
            assert_eq!(
                signal.body().deserialize::<(u32, u32)>().unwrap(),
                (sender_id, 2)
            );
        } else {
            assert_eq!(signal.body().signature(), "us");
            assert_eq!(
                signal.body().deserialize::<(u32, String)>().unwrap(),
                (sender_id, value.into())
            );
        }
    }
}

/// A graphical daemon served on its own bus name, with a client proxy.
async fn graphical_server(
    suffix: &str,
    options: impl FnOnce(DaemonOptions) -> DaemonOptions,
) -> (
    tempfile::TempDir,
    Daemon,
    zbus::Connection,
    zbus::Proxy<'static>,
) {
    let temp = tempfile::tempdir().unwrap();
    let bus_name = test_bus_name(suffix);
    let daemon = Daemon::open(options(DaemonOptions::graphical(
        temp.path().join("history.db"),
        canopa_notify::NoopBannerPresenter,
    )))
    .await
    .unwrap();
    let server = start_notification_server(bus_name.clone(), daemon.clone())
        .await
        .unwrap();
    let proxy = zbus::Proxy::new_owned(
        zbus::Connection::session().await.unwrap(),
        bus_name,
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    .unwrap();
    (temp, daemon, server, proxy)
}

#[tokio::test]
async fn inline_replies_reach_the_sender_as_one_signal() {
    let (_temp, daemon, _server, proxy) = graphical_server("InlineReply", |options| options).await;
    let mut signals = proxy.receive_all_signals().await.unwrap();
    let hints = HashMap::from([(
        "x-kde-reply-placeholder-text".to_string(),
        OwnedValue::try_from(zbus::zvariant::Value::from("Message Alice")).unwrap(),
    )]);
    let sender_id: u32 = proxy
        .call(
            "Notify",
            &(
                "Chat",
                0u32,
                "",
                "Alice",
                "Lunch?",
                vec!["inline-reply", "", "read", "Mark as read"],
                hints,
                -1i32,
            ),
        )
        .await
        .unwrap();

    let banner = daemon.visible_banners().await.remove(0);
    let reply = banner.reply.clone().unwrap();
    assert_eq!(reply.action_key, "inline-reply");
    assert_eq!(reply.placeholder.as_deref(), Some("Message Alice"));
    let labels = |banner: &canopa_notify::BannerView| {
        banner
            .actions
            .iter()
            .map(|action| action.label.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(labels(&banner), ["Reply", "Mark as read"]);
    // While the screen is shared there is no text field, so no button for it.
    assert_eq!(
        labels(&banner.clone().with_hidden_content()),
        ["Mark as read"]
    );

    daemon
        .handle_banner_interaction(canopa_notify::BannerInteraction::Reply {
            target: canopa_notify::BannerTarget {
                notification_id: banner.notification_id,
                revision: banner.revision,
            },
            text: "On my way".into(),
            activation_token: None,
        })
        .await
        .unwrap();
    for (member, body) in [
        ("NotificationReplied", Some("On my way")),
        ("NotificationClosed", None),
    ] {
        let signal = tokio::time::timeout(std::time::Duration::from_secs(3), signals.next())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(signal.header().member().unwrap().as_str(), member);
        if let Some(text) = body {
            assert_eq!(
                signal.body().deserialize::<(u32, String)>().unwrap(),
                (sender_id, text.into())
            );
        }
    }
}

#[tokio::test]
async fn an_update_chimes_only_with_its_own_sound() {
    let sound = AvailableSoundPresenter::default();
    let (_temp, _daemon, _server, proxy) = graphical_server("UpdateSound", |options| {
        options.with_sound_presenter(sound.clone())
    })
    .await;
    let notify = async |replaces_id: u32, hints: HashMap<&str, zbus::zvariant::Value<'_>>| {
        proxy
            .call::<_, _, u32>(
                "Notify",
                &(
                    "Copy",
                    replaces_id,
                    "",
                    "Copying",
                    "",
                    Vec::<String>::new(),
                    hints,
                    0i32,
                ),
            )
            .await
            .unwrap()
    };
    let played = || sound.played.load(std::sync::atomic::Ordering::Relaxed);

    let id = notify(0, HashMap::new()).await;
    assert_eq!(played(), 1);
    for _ in 0..3 {
        assert_eq!(notify(id, HashMap::new()).await, id);
    }
    assert_eq!(played(), 1);
    notify(id, HashMap::from([("sound-name", "complete".into())])).await;
    assert_eq!(played(), 2);

    // An ID that is no longer live starts a new notification.
    proxy
        .call::<_, _, ()>("CloseNotification", &(id,))
        .await
        .unwrap();
    notify(id, HashMap::new()).await;
    assert_eq!(played(), 3);
}

#[tokio::test]
async fn notification_server_expires_notification_after_banner_display() {
    let temp = tempfile::tempdir().unwrap();
    let bus_name = test_bus_name("DisplayedTimeout");
    let presenter = RecordingBannerPresenter::default();
    let daemon = Daemon::open(DaemonOptions::graphical(
        temp.path().join("history.db"),
        presenter.clone(),
    ))
    .await
    .unwrap();
    let _server_connection = start_notification_server(bus_name.clone(), daemon.clone())
        .await
        .unwrap();
    let connection = zbus::Connection::session().await.unwrap();
    let proxy = zbus::Proxy::new(
        &connection,
        bus_name.as_str(),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    .unwrap();
    let mut closed_signals = proxy.receive_signal("NotificationClosed").await.unwrap();

    let sender_id: u32 = proxy
        .call(
            "Notify",
            &(
                "Calendar",
                0u32,
                "",
                "Displayed timeout",
                "Starting soon",
                Vec::<String>::new(),
                HashMap::<String, OwnedValue>::new(),
                100i32,
            ),
        )
        .await
        .unwrap();
    let internal_id = daemon.snapshot().await.unwrap().active[0].id;
    assert!(presenter.displayed(internal_id));

    let signal = tokio::time::timeout(std::time::Duration::from_secs(1), closed_signals.next())
        .await
        .unwrap()
        .unwrap();
    let (closed_id, reason): (u32, u32) = signal.body().deserialize().unwrap();
    assert_eq!((closed_id, reason), (sender_id, 1));
    assert!(daemon.visible_banners().await.is_empty());

    let snapshot = daemon.snapshot().await.unwrap();
    assert!(snapshot.active.is_empty());
    assert!(snapshot.history.iter().any(|thread| {
        thread.id == internal_id && thread.status == canopa_notify::NotificationStatus::Expired
    }));
    let close_result: zbus::Result<()> = proxy.call("CloseNotification", &(sender_id,)).await;
    assert!(close_result.is_err());
}

#[tokio::test]
async fn notification_server_advertises_available_sound_and_body_links() {
    let temp = tempfile::tempdir().unwrap();
    let bus_name = test_bus_name("SoundCapability");
    let daemon = Daemon::open(
        DaemonOptions::graphical(
            temp.path().join("history.db"),
            canopa_notify::NoopBannerPresenter,
        )
        .with_sound_presenter(AvailableSoundPresenter::default())
        .with_link_opener(AvailableLinkOpener),
    )
    .await
    .unwrap();
    let _connection = start_notification_server(bus_name.clone(), daemon)
        .await
        .unwrap();
    let connection = zbus::Connection::session().await.unwrap();
    let proxy = zbus::Proxy::new(
        &connection,
        bus_name.as_str(),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    .unwrap();

    let capabilities: Vec<String> = proxy.call("GetCapabilities", &()).await.unwrap();

    assert_eq!(
        capabilities,
        vec![
            "actions",
            "action-icons",
            "body",
            "body-images",
            "body-markup",
            "icon-static",
            "persistence",
            "body-hyperlinks",
            "sound",
            "inline-reply",
        ]
    );
}

#[tokio::test]
async fn capability_classification_is_exact_for_each_runtime_mode() {
    let temp = tempfile::tempdir().unwrap();
    let headless = Daemon::open(DaemonOptions::headless(temp.path().join("headless.db")))
        .await
        .unwrap();
    let graphical = Daemon::open(DaemonOptions::graphical(
        temp.path().join("graphical.db"),
        canopa_notify::NoopBannerPresenter,
    ))
    .await
    .unwrap();
    let sound_enabled = Daemon::open(
        DaemonOptions::graphical(
            temp.path().join("sound.db"),
            canopa_notify::NoopBannerPresenter,
        )
        .with_sound_presenter(AvailableSoundPresenter::default()),
    )
    .await
    .unwrap();
    let activation_token_capable = Daemon::open(
        DaemonOptions::headless(temp.path().join("activation.db"))
            .with_activation_token_provider(FakeActivationTokenProvider::new(["token"])),
    )
    .await
    .unwrap();
    let base = CapabilityAdvertisement {
        specification: vec![
            "actions",
            "action-icons",
            "body",
            "body-images",
            "body-markup",
            "icon-static",
            "persistence",
        ],
        extensions: vec![],
    };

    assert_eq!(capability_advertisement(&headless), base);
    assert_eq!(
        capability_advertisement(&graphical),
        CapabilityAdvertisement {
            extensions: vec!["inline-reply"],
            ..base.clone()
        }
    );
    assert_eq!(
        capability_advertisement(&sound_enabled),
        CapabilityAdvertisement {
            specification: vec![
                "actions",
                "action-icons",
                "body",
                "body-images",
                "body-markup",
                "icon-static",
                "persistence",
                "sound",
            ],
            extensions: vec!["inline-reply"],
        }
    );
    assert_eq!(
        capability_advertisement(&activation_token_capable),
        CapabilityAdvertisement {
            specification: base.specification,
            extensions: vec!["activation-token"],
        }
    );
}

fn test_bus_name(suffix: &str) -> String {
    format!("org.canopa.NotifyUnitTest{}{}", std::process::id(), suffix)
}

struct AvailableLinkOpener;
impl canopa_notify::NotificationLinkOpener for AvailableLinkOpener {
    fn available(&self) -> bool {
        true
    }
    fn open(
        &self,
        _: canopa_notify::NotificationLink,
        _: Option<String>,
    ) -> canopa_notify::LinkOpeningFuture {
        Box::pin(async { canopa_notify::LinkOpeningResult::Opened })
    }
}
