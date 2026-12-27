//! The burst cooldown: an application that sends many notifications in a short
//! time keeps its Center entries but loses banners and sound.
use crate::notifications::notification;
use canopa_notify::{
    BannerPresentation, BannerPresenter, BannerView, BreakThrough, Daemon, DaemonOptions,
    DeliveryDecisionReason, DeliveryOutcome, DoNotDisturbPreferences, InternalNotificationId,
    NotificationInput, NotificationReceipt, NotificationSoundPlayback, NotificationSoundSettings,
    NotificationTimeout, SoundPresenter, Urgency, UserRule,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Records the last banner presentation and every sound.
#[derive(Clone, Default)]
struct Recorder {
    presentation: Arc<Mutex<Option<BannerPresentation>>>,
    sounds: Arc<Mutex<Vec<InternalNotificationId>>>,
}

impl BannerPresenter for Recorder {
    fn replace_visible_banners(&self, banners: Vec<BannerView>) -> anyhow::Result<()> {
        self.replace_banner_presentation(BannerPresentation::visible_banners(banners))
    }

    fn replace_banner_presentation(&self, presentation: BannerPresentation) -> anyhow::Result<()> {
        *self.presentation.lock().unwrap() = Some(presentation);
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
}

impl Fixture {
    async fn open(configuration: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let recorder = Recorder::default();
        let options = DaemonOptions::graphical(temp.path().join("history.db"), recorder.clone())
            .with_sound_presenter(recorder.clone())
            .with_configuration_file(Self::write(&temp, configuration));
        let daemon = Daemon::open(options).await.unwrap();
        Self {
            temp,
            recorder,
            daemon,
        }
    }

    fn write(temp: &tempfile::TempDir, configuration: &str) -> PathBuf {
        let path = temp.path().join("config.kdl");
        std::fs::write(&path, configuration).unwrap();
        path
    }

    async fn reload(&self, configuration: &str) {
        let path = Self::write(&self.temp, configuration);
        self.daemon.reload_configuration_file(&path).await.unwrap();
    }

    async fn send(&self, input: NotificationInput) -> NotificationReceipt {
        self.daemon.receive_notification(input).await.unwrap()
    }

    async fn outcome(&self, input: NotificationInput) -> DeliveryOutcome {
        self.send(input).await.delivery_outcome
    }

    async fn last_decision(&self) -> (Option<String>, DeliveryDecisionReason) {
        let log = self.daemon.delivery_decision_logs().await.pop().unwrap();
        (log.rule_reference, log.reason)
    }

    fn sounds(&self) -> usize {
        self.recorder.sounds.lock().unwrap().len()
    }
}

#[tokio::test]
async fn a_burst_stays_in_the_center_without_more_banners_or_sounds() {
    let fixture = Fixture::open("").await;
    for index in 0..5 {
        assert_eq!(
            fixture
                .outcome(notification("Chat", format!("Message {index}")))
                .await,
            DeliveryOutcome::Shown
        );
    }
    let quiet = fixture.send(notification("Chat", "Message 5")).await;
    assert_eq!(quiet.delivery_outcome, DeliveryOutcome::Silenced);
    assert_eq!(
        fixture.last_decision().await,
        (Some("cooldown".into()), DeliveryDecisionReason::Cooldown)
    );

    // Three banners and two more behind them; the quiet one joins neither.
    let presentation = fixture.recorder.presentation.lock().unwrap().clone();
    let presentation = presentation.unwrap();
    assert_eq!(presentation.banners.len(), 3);
    assert_eq!(presentation.overflow_count, 2);
    assert_eq!(fixture.sounds(), 5);

    let snapshot = fixture.daemon.snapshot().await.unwrap();
    assert_eq!(snapshot.active.len(), 6);
    assert!(
        snapshot
            .active
            .iter()
            .any(|thread| thread.id == quiet.notification_id && thread.requires_attention)
    );

    assert_eq!(
        fixture.outcome(notification("Mail", "New mail")).await,
        DeliveryOutcome::Shown
    );
}

#[tokio::test]
async fn critical_and_break_through_notifications_ignore_the_cooldown() {
    let fixture = Fixture::open("cooldown limit=1").await;
    let critical = || NotificationInput {
        urgency: Urgency::Critical,
        ..notification("Chat", "Security alert")
    };
    let call = || NotificationInput {
        category: Some("call.incoming".into()),
        ..notification("Chat", "Incoming call")
    };
    // Neither uses up the application's budget.
    assert_eq!(fixture.outcome(critical()).await, DeliveryOutcome::Shown);
    assert_eq!(
        fixture.outcome(notification("Chat", "First")).await,
        DeliveryOutcome::Shown
    );
    assert_eq!(fixture.outcome(critical()).await, DeliveryOutcome::Shown);
    assert_eq!(fixture.outcome(call()).await, DeliveryOutcome::Silenced);
    fixture
        .daemon
        .set_do_not_disturb_preferences(Some(DoNotDisturbPreferences {
            break_through: BreakThrough {
                calls: true,
                ..Default::default()
            },
            ..Default::default()
        }))
        .await
        .unwrap();
    assert_eq!(fixture.outcome(call()).await, DeliveryOutcome::Shown);
}

#[tokio::test]
async fn replacements_do_not_count_and_only_refresh_a_banner_on_screen() {
    let fixture = Fixture::open("cooldown limit=2").await;
    let progress = fixture.send(notification("Copy", "0%")).await;
    let update = |id, summary: &str| NotificationInput {
        replaces_id: Some(id),
        ..notification("Copy", summary)
    };
    for _ in 0..5 {
        assert_eq!(
            fixture
                .outcome(update(progress.notification_id, "50%"))
                .await,
            DeliveryOutcome::Shown
        );
    }
    assert_eq!(
        fixture.outcome(notification("Copy", "Second")).await,
        DeliveryOutcome::Shown
    );
    let quiet = fixture.send(notification("Copy", "Third")).await;
    assert_eq!(quiet.delivery_outcome, DeliveryOutcome::Silenced);

    assert_eq!(
        fixture
            .outcome(update(progress.notification_id, "100%"))
            .await,
        DeliveryOutcome::Shown
    );
    assert_eq!(
        fixture
            .outcome(update(quiet.notification_id, "Third, edited"))
            .await,
        DeliveryOutcome::Silenced
    );
}

#[tokio::test]
async fn rules_and_do_not_disturb_keep_their_own_reason_and_do_not_count() {
    let fixture = Fixture::open(
        "cooldown limit=1\nrule \"quiet\" app=\"Chat\" category=\"im.received\" outcome=\"silence\"",
    )
    .await;
    let message = || NotificationInput {
        category: Some("im.received".into()),
        ..notification("Chat", "Message")
    };
    for _ in 0..3 {
        fixture.send(message()).await;
        assert_eq!(
            fixture.last_decision().await,
            (Some("quiet".into()), DeliveryDecisionReason::ConfigRule)
        );
    }
    fixture.daemon.set_do_not_disturb(true).await.unwrap();
    for _ in 0..3 {
        fixture.send(notification("Chat", "Status")).await;
        assert_eq!(
            fixture.last_decision().await.1,
            DeliveryDecisionReason::DoNotDisturb
        );
    }
    fixture.daemon.set_do_not_disturb(false).await.unwrap();
    fixture
        .daemon
        .upsert_user_rule(UserRule::for_app("Chat", DeliveryOutcome::Shown))
        .await
        .unwrap();
    assert_eq!(
        fixture.outcome(notification("Chat", "Status")).await,
        DeliveryOutcome::Shown
    );
    // An allowed application still cools down, and the log does not blame the rule.
    fixture.send(notification("Chat", "Status")).await;
    assert_eq!(
        fixture.last_decision().await,
        (Some("cooldown".into()), DeliveryDecisionReason::Cooldown)
    );
}

#[tokio::test]
async fn reloading_starts_over_and_can_turn_the_cooldown_off() {
    let fixture = Fixture::open("cooldown limit=1").await;
    let status = || notification("Build", "Status");
    assert_eq!(fixture.outcome(status()).await, DeliveryOutcome::Shown);
    assert_eq!(fixture.outcome(status()).await, DeliveryOutcome::Silenced);

    fixture.reload("cooldown limit=1").await;
    assert_eq!(fixture.outcome(status()).await, DeliveryOutcome::Shown);
    assert_eq!(fixture.outcome(status()).await, DeliveryOutcome::Silenced);

    fixture.reload("cooldown enabled=#false").await;
    for _ in 0..10 {
        assert_eq!(fixture.outcome(status()).await, DeliveryOutcome::Shown);
    }
}

#[tokio::test]
async fn a_cooled_down_notification_times_out_without_being_displayed() {
    let fixture = Fixture::open("cooldown limit=1").await;
    fixture.send(notification("Chat", "First")).await;
    let quiet = fixture
        .send(NotificationInput {
            expire_timeout: NotificationTimeout::Milliseconds(20),
            ..notification("Chat", "Second")
        })
        .await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = fixture.daemon.snapshot().await.unwrap();
            if snapshot
                .active
                .iter()
                .all(|thread| thread.id != quiet.notification_id)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the quiet notification expired");
}
