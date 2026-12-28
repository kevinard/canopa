//! Snoozed notifications (ADR 0059): set aside without telling the sender,
//! kept across replacement and restart, and back with one banner.
use crate::notifications::notification;
use canopa_notify::{
    BannerPresentation, BannerPresenter, BannerView, ControlCommand, ControlReply, Daemon,
    DaemonOptions, InternalNotificationId, NotificationAction, NotificationCenterAction,
    NotificationCenterProjection, NotificationCenterTarget, NotificationInput,
    NotificationSoundPlayback, NotificationSoundSettings, NotificationStatus, NotificationTimeout,
    NotifyControl, SenderCloseReason, SenderEvent, SnoozeRequest, SnoozedNotification,
    SoundPresenter, Urgency, UserRule,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Counts how often a banner appears, not how often it is redrawn.
#[derive(Clone, Default)]
struct Recorder {
    visible: Arc<Mutex<Vec<BannerView>>>,
    appearances: Arc<Mutex<Vec<String>>>,
    sounds: Arc<Mutex<Vec<InternalNotificationId>>>,
}

impl BannerPresenter for Recorder {
    fn replace_visible_banners(&self, banners: Vec<BannerView>) -> anyhow::Result<()> {
        self.replace_banner_presentation(BannerPresentation::visible_banners(banners))
    }

    fn replace_banner_presentation(&self, presentation: BannerPresentation) -> anyhow::Result<()> {
        let mut visible = self.visible.lock().unwrap();
        for banner in &presentation.banners {
            if !visible
                .iter()
                .any(|shown| shown.notification_id == banner.notification_id)
            {
                self.appearances
                    .lock()
                    .unwrap()
                    .push(banner.summary.clone());
            }
        }
        *visible = presentation.banners;
        Ok(())
    }
}

impl SoundPresenter for Recorder {
    fn apply_sound_settings(&self, _: NotificationSoundSettings) -> anyhow::Result<()> {
        Ok(())
    }

    fn play_notification_sound(&self, playback: NotificationSoundPlayback) -> anyhow::Result<()> {
        self.sounds.lock().unwrap().push(playback.notification_id);
        Ok(())
    }

    fn stop_all_sounds(&self) {}

    fn supports_sound(&self) -> bool {
        true
    }
}

struct Fixture {
    temp: tempfile::TempDir,
    recorder: Recorder,
    daemon: Daemon,
    control: NotifyControl,
}

impl Fixture {
    async fn open() -> Self {
        let temp = tempfile::tempdir().unwrap();
        Self::open_in(temp).await
    }

    async fn open_in(temp: tempfile::TempDir) -> Self {
        let recorder = Recorder::default();
        let daemon = Daemon::open(
            DaemonOptions::graphical(temp.path().join("history.db"), recorder.clone())
                .with_sound_presenter(recorder.clone()),
        )
        .await
        .unwrap();
        Self {
            temp,
            recorder,
            control: NotifyControl::new(daemon.clone()),
            daemon,
        }
    }

    /// Stop the daemon, end every snooze meanwhile if `due`, and start a new one.
    async fn restart(self, due: bool) -> Self {
        self.daemon.shutdown().await.unwrap();
        let Self {
            temp,
            daemon,
            control,
            ..
        } = self;
        drop((daemon, control));
        if due {
            execute(
                temp.path().join("history.db"),
                "UPDATE notification_threads SET snoozed_until = 1 WHERE snoozed_until NOT NULL",
            )
            .await;
        }
        Self::open_in(temp).await
    }

    async fn receive(&self, input: NotificationInput) -> InternalNotificationId {
        self.daemon
            .receive_notification(input)
            .await
            .unwrap()
            .notification_id
    }

    async fn center(&self) -> NotificationCenterProjection {
        let ControlReply::NotificationCenterProjection(projection) = self
            .control
            .execute(ControlCommand::NotificationCenterProjection)
            .await
            .unwrap()
        else {
            panic!("unexpected reply")
        };
        projection
    }

    async fn titles(&self) -> Vec<String> {
        let groups = self.center().await.groups;
        let items = groups.into_iter().flat_map(|group| group.items);
        items.map(|item| item.summary).collect()
    }

    async fn snoozed(&self) -> Vec<SnoozedNotification> {
        self.center().await.snoozed
    }

    async fn unread(&self) -> u64 {
        let mut state = self.control.subscribe_notification_state();
        state
            .next_summary()
            .await
            .unwrap()
            .unwrap()
            .requires_attention
    }

    async fn act(
        &self,
        target: NotificationCenterTarget,
        action: NotificationCenterAction,
    ) -> anyhow::Result<()> {
        let command = ControlCommand::InteractWithNotificationCenter {
            target,
            action,
            activation_token: None,
        };
        self.control.execute(command).await.map(|_| ())
    }

    async fn snooze(&self, id: InternalNotificationId) -> anyhow::Result<()> {
        let groups = self.center().await.groups;
        let mut items = groups.into_iter().flat_map(|group| group.items);
        let target = items
            .find(|item| item.notification_id == id)
            .expect("in the Center")
            .target;
        self.act(target, snooze()).await
    }

    async fn wake(&self) {
        let target = self.snoozed().await.remove(0).target;
        self.act(target, NotificationCenterAction::Wake)
            .await
            .unwrap();
    }

    /// Banner timeouts the daemon holds, waiting or running.
    async fn timeouts(&self) -> usize {
        let ControlReply::Status(status) =
            self.control.execute(ControlCommand::Status).await.unwrap()
        else {
            panic!("unexpected reply")
        };
        status.timeout_records
    }

    fn appearances(&self) -> Vec<String> {
        self.recorder.appearances.lock().unwrap().clone()
    }

    fn sounds(&self) -> usize {
        self.recorder.sounds.lock().unwrap().len()
    }

    async fn wait_for_banner(&self) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while self.recorder.visible.lock().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the snooze ended");
    }
}

async fn execute(database: PathBuf, sql: &str) {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(database))
        .await
        .unwrap();
    sqlx::raw_sql(sql).execute(&pool).await.unwrap();
    pool.close().await;
}

fn snooze() -> NotificationCenterAction {
    NotificationCenterAction::Snooze {
        request: SnoozeRequest::For { minutes: 30 },
    }
}

/// A live notification with an action, until someone ends it.
fn live(summary: &str) -> NotificationInput {
    NotificationInput {
        actions: vec![NotificationAction::new("join", "Join")],
        expire_timeout: NotificationTimeout::Never,
        ..notification("Calendar", summary)
    }
}

#[tokio::test]
async fn snoozing_is_silent_and_waking_shows_one_banner() {
    let fixture = Fixture::open().await;
    let id = fixture.receive(live("Review")).await;
    assert_eq!((fixture.appearances().len(), fixture.sounds()), (1, 1));
    let before = chrono::Utc::now().timestamp_millis();
    fixture.snooze(id).await.unwrap();

    assert!(fixture.daemon.visible_banners().await.is_empty());
    assert!(fixture.titles().await.is_empty());
    assert_eq!(fixture.unread().await, 0);
    let snoozed = fixture.snoozed().await;
    assert_eq!(snoozed.len(), 1);
    assert_eq!(snoozed[0].summary, "Review");
    let duration = snoozed[0].until - before;
    assert!((30 * 60_000..31 * 60_000).contains(&duration));
    let thread = fixture.daemon.snapshot().await.unwrap().active.remove(0);
    assert_eq!(thread.status, NotificationStatus::Active);

    fixture.wake().await;
    assert_eq!(fixture.titles().await, ["Review"]);
    assert_eq!(fixture.unread().await, 1);
    assert_eq!(fixture.appearances(), ["Review", "Review"]);
    assert_eq!(fixture.sounds(), 2);
    assert_eq!(
        fixture.daemon.sender_events().await,
        [],
        "the sender hears nothing of either"
    );
    // Its sender still listens, so its action still works.
    fixture.daemon.invoke_action(id, "join").await.unwrap();
    assert!(matches!(
        fixture.daemon.sender_events().await.as_slice(),
        [SenderEvent::ActionInvoked { action_key, .. }, SenderEvent::NotificationClosed { .. }]
            if action_key == "join"
    ));
    fixture.daemon.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_replacement_updates_quietly_and_a_withdrawal_ends_the_snooze() {
    let fixture = Fixture::open().await;
    let id = fixture.receive(live("Review at 10")).await;
    fixture.snooze(id).await.unwrap();
    let until = fixture.snoozed().await[0].until;
    fixture
        .receive(NotificationInput {
            replaces_id: Some(id),
            ..live("Review at 11")
        })
        .await;
    let snoozed = fixture.snoozed().await;
    assert_eq!(snoozed[0].summary, "Review at 11");
    assert_eq!(snoozed[0].until, until);
    assert_eq!((fixture.appearances().len(), fixture.sounds()), (1, 1));
    assert_eq!(fixture.timeouts().await, 0);

    fixture.daemon.close_notification(id).await.unwrap();
    assert!(fixture.snoozed().await.is_empty());
    assert_eq!(
        fixture.daemon.sender_events().await,
        [SenderEvent::NotificationClosed {
            notification_id: id,
            reason: SenderCloseReason::Closed
        }]
    );
    let fixture = fixture.restart(true).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        fixture.appearances().is_empty(),
        "withdrawn content stays away"
    );
    fixture.daemon.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_snooze_survives_restart_and_ends_on_time() {
    let fixture = Fixture::open().await;
    let id = fixture.receive(live("Review")).await;
    fixture.snooze(id).await.unwrap();
    let until = fixture.snoozed().await[0].until;

    let fixture = fixture.restart(false).await;
    assert_eq!(fixture.snoozed().await[0].until, until);
    assert!(fixture.appearances().is_empty());

    // Its time passes while no daemon runs: the next one shows it at once.
    let fixture = fixture.restart(true).await;
    fixture.wait_for_banner().await;
    assert_eq!(fixture.appearances(), ["Review"]);
    assert!(fixture.snoozed().await.is_empty());
    let banner = fixture.daemon.visible_banners().await.remove(0);
    assert!(
        banner.actions.is_empty(),
        "the sender's earlier connection is gone"
    );
    fixture.daemon.dismiss_notification(id).await.unwrap();
    assert!(fixture.daemon.visible_banners().await.is_empty());
    assert_eq!(fixture.daemon.sender_events().await, []);
    let fixture = fixture.restart(false).await;
    assert!(fixture.appearances().is_empty(), "it woke only once");
    fixture.daemon.shutdown().await.unwrap();
}

#[tokio::test]
async fn an_expired_unread_notification_can_be_snoozed() {
    let fixture = Fixture::open().await;
    let id = fixture.receive(live("Missed")).await;
    fixture.daemon.expire_notification(id).await.unwrap();
    fixture.snooze(id).await.unwrap();
    fixture.wake().await;
    assert_eq!(fixture.appearances(), ["Missed", "Missed"]);
    fixture.daemon.expire_notification(id).await.unwrap();
    assert_eq!(fixture.unread().await, 1);
    let closed = fixture.daemon.sender_events().await;
    assert_eq!(closed.len(), 1, "one lifecycle ends once: {closed:?}");

    // Read history has nothing left to come back for.
    let target = fixture.center().await.groups[0].items[0].target.clone();
    fixture
        .act(target.clone(), NotificationCenterAction::Acknowledge)
        .await
        .unwrap();
    assert!(fixture.act(target, snooze()).await.is_err());
    fixture.daemon.shutdown().await.unwrap();
}

#[tokio::test]
async fn transient_and_replaced_notifications_are_refused() {
    let fixture = Fixture::open().await;
    let transient = fixture
        .receive(NotificationInput {
            transient: true,
            ..live("Volume")
        })
        .await;
    assert!(fixture.snooze(transient).await.is_err());
    fixture
        .daemon
        .dismiss_notification(transient)
        .await
        .unwrap();
    let id = fixture.receive(live("First")).await;
    let stale = fixture.center().await.groups[0].items[0].target.clone();
    fixture
        .receive(NotificationInput {
            replaces_id: Some(id),
            ..live("Second")
        })
        .await;
    assert!(fixture.act(stale, snooze()).await.is_err());
    assert!(fixture.snoozed().await.is_empty());
    fixture.daemon.shutdown().await.unwrap();
}

#[tokio::test]
async fn bulk_commands_leave_snoozed_notifications_alone() {
    let fixture = Fixture::open().await;
    let live_one = fixture.receive(live("Live")).await;
    let finished = fixture.receive(live("Finished")).await;
    fixture.daemon.expire_notification(finished).await.unwrap();
    for id in [live_one, finished] {
        fixture.snooze(id).await.unwrap();
    }
    fixture.receive(live("Other")).await;
    for command in [
        ControlCommand::MarkAllRead,
        ControlCommand::ClearActiveNotifications,
        ControlCommand::ClearAll,
        ControlCommand::DeleteNotificationHistory,
    ] {
        fixture.control.execute(command).await.unwrap();
    }
    assert!(fixture.titles().await.is_empty());
    assert_eq!(fixture.snoozed().await.len(), 2);
    fixture.wake().await;
    fixture.wake().await;
    assert_eq!(fixture.unread().await, 2);
    fixture.daemon.shutdown().await.unwrap();
}

#[tokio::test]
async fn waking_follows_the_policy_of_that_moment() {
    let fixture = Fixture::open().await;
    fixture.daemon.set_do_not_disturb(true).await.unwrap();
    let id = fixture.receive(live("Quiet")).await;
    fixture.snooze(id).await.unwrap();
    fixture.wake().await;
    assert!(
        fixture.appearances().is_empty(),
        "Do Not Disturb holds the banner"
    );
    assert_eq!(fixture.unread().await, 1);

    fixture.daemon.set_do_not_disturb(false).await.unwrap();
    fixture.snooze(id).await.unwrap();
    fixture
        .daemon
        .upsert_user_rule(UserRule::for_app(
            "Calendar",
            canopa_notify::DeliveryOutcome::Dropped,
        ))
        .await
        .unwrap();
    fixture.wake().await;
    assert_eq!(fixture.titles().await, ["Quiet"], "kept, without a banner");
    assert!(fixture.appearances().is_empty());
    fixture.daemon.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_woken_banner_keeps_the_timeout_its_sender_asked_for() {
    let fixture = Fixture::open().await;
    let lasting = fixture.receive(live("Stays")).await;
    let timed = fixture
        .receive(NotificationInput {
            expire_timeout: NotificationTimeout::Milliseconds(60_000),
            urgency: Urgency::Normal,
            ..live("Leaves")
        })
        .await;
    for id in [lasting, timed] {
        fixture.snooze(id).await.unwrap();
    }
    assert_eq!(fixture.timeouts().await, 0);
    fixture.wake().await;
    fixture.wake().await;
    assert_eq!(fixture.timeouts().await, 1);
    fixture.daemon.shutdown().await.unwrap();
}
