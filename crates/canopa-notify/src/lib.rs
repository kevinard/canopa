#[macro_use]
pub mod i18n;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

mod activation;
mod center;
mod clock;
mod configuration;
pub mod control;
mod cooldown;
mod delivery_policy;
mod domain;
mod input_limits;
mod intake;
mod lifecycle;
mod link_opening;
#[cfg(any(feature = "gui", feature = "audio"))]
use canopa_file as local_file;
mod notification_id;
mod notification_link;
mod notification_server_intake;
mod preferences;
mod presentation;
mod runtime;
mod runtime_resources;
mod runtime_timeouts;
mod sender_events;
mod snooze;
mod sound;
mod sqlite_persisted_state;
#[doc(hidden)]
pub mod startup_trace;

#[cfg(feature = "gui")]
pub use activation::WaylandActivationTokenProvider;
pub use activation::{ActivationTokenFuture, ActivationTokenProvider, NoopActivationTokenProvider};
pub use center::{NotificationCenterReader, NotificationCenterRow};
pub use configuration::{ConfigurationStatus, check_configuration, check_configuration_document};
pub use control::{
    AppPermissionControl, AppPreferencesEntry, CategoryPermissionControl, ControlCommand,
    ControlReply, ControlStatus, NotificationCenterAction, NotificationCenterBatch,
    NotificationCenterCursor, NotificationCenterGroup, NotificationCenterItem,
    NotificationCenterProjection, NotificationCenterTarget, NotificationPreferences, NotifyControl,
    PreferenceSource, SnoozedNotification,
};
pub use delivery_policy::{
    DeliveryDecision, DeliveryDecisionLog, DeliveryDecisionReason, DeliveryPolicy,
    DeliveryPolicyRule, LoadedDeliveryPolicyState,
};
pub use domain::{
    AcceptedNotification, DEFAULT_NOTIFICATION_SOUND_NAME, DEFAULT_NOTIFICATION_SOUND_THEME,
    DeliveryOutcome, MAX_REPLY_BYTES, NotificationAction, NotificationBodyContent,
    NotificationBodyFormat, NotificationBodyImage, NotificationBodyImageSource,
    NotificationBodyRun, NotificationBodySegment, NotificationBodyStyle, NotificationImageData,
    NotificationInput, NotificationPosition, NotificationReceipt, NotificationSnapshot,
    NotificationSound, NotificationSoundPlayback, NotificationSoundRequest,
    NotificationSoundSettings, NotificationStatus, NotificationThread, NotificationTimeout,
    NotificationTimeoutDefaults, NotificationVisualReference, PresentationHints, ReplyRequest,
    SenderCloseReason, SenderEvent, Urgency, UserRule, normalize_notification_category,
};
pub use input_limits::NotificationLimitExceeded;
pub use lifecycle::{
    BannerLifecycleChange, LifecycleBatch, LifecycleDelivery, LifecycleEffect, LifecycleEffects,
    NewNotificationThread, NotificationHistory, NotificationLifecycle, NotificationTimeoutChange,
    PartialClearError, PersistPrecondition,
};
pub use link_opening::{
    LinkOpeningFuture, LinkOpeningResult, LinkOpeningStatus, NoopNotificationLinkOpener,
    NotificationLinkOpener, PortalNotificationLinkOpener,
};
pub use notification_id::InternalNotificationId;
pub use notification_link::NotificationLink;
pub use notification_server_intake::{INLINE_REPLY_ACTION, NotificationServerRequest};
pub use preferences::{
    AppPreferences, BreakThrough, ClockTime, DoNotDisturbPreferences, DoNotDisturbReason,
    DoNotDisturbRequest, DoNotDisturbSchedule, DoNotDisturbStatus, LockScreenVisibility,
    MAX_APP_PREFERENCES, Suppression, SuppressionState, Weekdays,
};
#[cfg(feature = "gui")]
pub use presentation::IcedLayerShellBannerPresenter;
pub use presentation::{
    BannerAction, BannerBodySegment, BannerFocusBehavior, BannerIconSettings, BannerInteraction,
    BannerKeyboardInteractivity, BannerLayer, BannerOutputSelection, BannerPlacement,
    BannerPosition, BannerPresentation, BannerPresentationAcknowledgement, BannerPresenter,
    BannerRendererState, BannerReply, BannerSurfaceSpec, BannerTarget, BannerView, BannerVisual,
    NoopBannerPresenter, NotificationBannerState, StructuredLogBannerPresenter,
    app_identity_icon_name_candidates, hidden_content_summary,
};
pub use runtime::NotificationStateSubscription;
pub use sender_events::{SenderEventPublication, SenderEventPublisher};
pub use snooze::SnoozeRequest;
#[cfg(feature = "audio")]
pub use sound::RodioSoundPresenter;
pub use sound::{NoopSoundPresenter, SoundPresenter};

/// Lock-screen hints are bounded like the pending-attention store.
pub(crate) fn runtime_resources_lock_hint_limit() -> usize {
    4096
}

use configuration::LoadedNotificationConfiguration;
use intake::{NotificationIntakeResult, intake_notification};
use runtime::NotificationRuntime;
use sqlite_persisted_state::SqlitePersistedState;

#[derive(Clone)]
pub struct DaemonOptions {
    pub database_path: PathBuf,
    pub headless: bool,
    pub retention_days: i64,
    pub history_limit: i64,
    pub notification_timeout_defaults: NotificationTimeoutDefaults,
    banner_presenter: Arc<dyn BannerPresenter>,
    activation_token_provider: Arc<dyn ActivationTokenProvider>,
    sound_presenter: Arc<dyn SoundPresenter>,
    link_opener: Arc<dyn NotificationLinkOpener>,
    configuration_source: Option<canopa_config::Request>,
}

impl DaemonOptions {
    pub fn headless(database_path: PathBuf) -> Self {
        Self {
            database_path,
            headless: true,
            retention_days: 30,
            history_limit: 1_000,
            notification_timeout_defaults: NotificationTimeoutDefaults::default(),
            banner_presenter: Arc::new(NoopBannerPresenter),
            activation_token_provider: Arc::new(NoopActivationTokenProvider),
            sound_presenter: Arc::new(NoopSoundPresenter),
            link_opener: Arc::new(NoopNotificationLinkOpener),
            configuration_source: None,
        }
    }

    pub fn graphical(
        database_path: PathBuf,
        banner_presenter: impl BannerPresenter + 'static,
    ) -> Self {
        Self {
            database_path,
            headless: false,
            retention_days: 30,
            history_limit: 1_000,
            notification_timeout_defaults: NotificationTimeoutDefaults::default(),
            banner_presenter: Arc::new(banner_presenter),
            activation_token_provider: Arc::new(NoopActivationTokenProvider),
            sound_presenter: Arc::new(NoopSoundPresenter),
            link_opener: Arc::new(NoopNotificationLinkOpener),
            configuration_source: None,
        }
    }

    pub fn with_history_limit(mut self, history_limit: i64) -> Self {
        self.history_limit = history_limit;
        self
    }

    pub fn with_configuration_file(mut self, path: PathBuf) -> Self {
        self.configuration_source = Some(canopa_config::Request::legacy(path));
        self
    }

    pub fn with_configuration_source(mut self, source: canopa_config::Request) -> Self {
        self.configuration_source = Some(source);
        self
    }

    pub fn with_notification_timeout_defaults(
        mut self,
        notification_timeout_defaults: NotificationTimeoutDefaults,
    ) -> Self {
        self.notification_timeout_defaults = notification_timeout_defaults;
        self
    }

    pub fn with_banner_presenter(
        mut self,
        banner_presenter: impl BannerPresenter + 'static,
    ) -> Self {
        self.banner_presenter = Arc::new(banner_presenter);
        self
    }

    pub fn with_activation_token_provider(
        mut self,
        activation_token_provider: impl ActivationTokenProvider + 'static,
    ) -> Self {
        self.activation_token_provider = Arc::new(activation_token_provider);
        self
    }

    pub fn with_sound_presenter(mut self, sound_presenter: impl SoundPresenter + 'static) -> Self {
        self.sound_presenter = Arc::new(sound_presenter);
        self
    }

    pub fn with_link_opener(mut self, opener: impl NotificationLinkOpener + 'static) -> Self {
        self.link_opener = Arc::new(opener);
        self
    }
}

#[derive(Clone)]
pub struct Daemon {
    pub(crate) runtime: NotificationRuntime,
    configuration: Arc<Mutex<LoadedNotificationConfiguration>>,
    configuration_reloads: Arc<tokio::sync::Mutex<()>>,
}

impl Daemon {
    pub async fn open(options: DaemonOptions) -> anyhow::Result<Self> {
        if !options.headless {
            presentation::await_banner_renderer(options.banner_presenter.as_ref()).await?;
        }
        let mut configuration = LoadedNotificationConfiguration::empty();
        if let Some(source) = options.configuration_source.clone() {
            configuration = tokio::task::spawn_blocking(move || {
                configuration.reload_source(source)?;
                Ok::<_, anyhow::Error>(configuration)
            })
            .await
            .map_err(|_| anyhow::anyhow!("Notification Configuration preparation failed"))??;
            if !options.headless {
                options
                    .sound_presenter
                    .apply_sound_settings(configuration.sound_settings())
                    .map_err(|_| {
                        anyhow::anyhow!(
                            "Notification Configuration presentation installation failed"
                        )
                    })?;
            }
        }
        startup_trace::phase("configuration-loaded");
        let storage = SqlitePersistedState::open(
            options.database_path,
            options.retention_days,
            options.history_limit,
        )
        .await?;
        startup_trace::phase("history-opened");
        let runtime = NotificationRuntime::new(
            storage,
            options.headless,
            options.notification_timeout_defaults,
            options.banner_presenter,
            options.activation_token_provider,
            options.sound_presenter,
            options.link_opener,
            configuration.delivery_policy_rules(),
            configuration.configured_preferences(),
        )
        .await?;
        runtime.set_icon_settings(configuration.icon_settings());
        runtime.set_appearance(configuration.appearance());
        runtime.set_banner_position(configuration.banner_position());
        Ok(Self {
            runtime,
            configuration: Arc::new(Mutex::new(configuration)),
            configuration_reloads: Arc::new(tokio::sync::Mutex::new(())),
        })
    }

    pub async fn receive_notification(
        &self,
        input: NotificationInput,
    ) -> anyhow::Result<NotificationReceipt> {
        self.receive_notification_with_receipt_hook(input, |_| {})
            .await
    }

    pub async fn receive_notification_with_receipt_hook(
        &self,
        input: NotificationInput,
        on_receipt: impl FnOnce(&NotificationReceipt) + Send + 'static,
    ) -> anyhow::Result<NotificationReceipt> {
        self.receive_notification_with_preparation(|| Ok(input), on_receipt)
            .await
    }

    /// Resolves transport-local identity while holding the receipt mutation boundary.
    /// Hooks must be synchronous and nonblocking; receipt registration precedes effects.
    pub async fn receive_notification_with_preparation(
        &self,
        prepare: impl FnOnce() -> anyhow::Result<NotificationInput>,
        on_receipt: impl FnOnce(&NotificationReceipt) + Send + 'static,
    ) -> anyhow::Result<NotificationReceipt> {
        let command = self.runtime.begin_receipt().await?;
        let input = prepare()?;
        let runtime = self.runtime.clone();
        NotificationRuntime::complete_mutation(command, async move {
            input_limits::validate_input(&input)?;
            let expire_timeout = input.expire_timeout;
            let presentation = input.presentation.clone();
            let accepted = match intake_notification(input) {
                NotificationIntakeResult::Accepted(accepted) => *accepted,
                NotificationIntakeResult::NoOpDropped {
                    app_identity,
                    replaces_id,
                } => {
                    return runtime
                        .drop_notification(app_identity, replaces_id, on_receipt)
                        .await;
                }
            };

            runtime
                .receive_notification_with_receipt_hook(
                    accepted.notification,
                    accepted.image_data,
                    expire_timeout,
                    accepted.sound,
                    presentation,
                    on_receipt,
                )
                .await
        })
        .await
    }

    pub async fn snapshot(&self) -> anyhow::Result<NotificationSnapshot> {
        self.runtime.snapshot().await
    }

    pub(crate) async fn retained_active_threads(&self) -> anyhow::Result<Vec<NotificationThread>> {
        self.runtime.retained_active_threads().await
    }

    pub(crate) async fn retained_active_count(&self) -> anyhow::Result<u64> {
        self.runtime.retained_active_count().await
    }

    pub async fn visible_banners(&self) -> Vec<BannerView> {
        self.runtime.visible_banners().await
    }

    pub async fn invoke_action(
        &self,
        notification_id: InternalNotificationId,
        action_key: &str,
    ) -> anyhow::Result<()> {
        self.runtime
            .invoke_action(notification_id, action_key)
            .await
    }

    pub async fn invoke_action_with_activation_token(
        &self,
        notification_id: InternalNotificationId,
        action_key: &str,
        activation_token: Option<String>,
    ) -> anyhow::Result<()> {
        self.runtime
            .invoke_action_with_activation_token(notification_id, action_key, activation_token)
            .await
    }

    pub async fn dismiss_notification(
        &self,
        notification_id: InternalNotificationId,
    ) -> anyhow::Result<()> {
        self.runtime.dismiss_notification(notification_id).await
    }

    pub async fn expire_notification(
        &self,
        notification_id: InternalNotificationId,
    ) -> anyhow::Result<()> {
        self.runtime.expire_notification(notification_id).await
    }

    pub async fn close_notification(
        &self,
        notification_id: InternalNotificationId,
    ) -> anyhow::Result<()> {
        self.runtime.close_notification(notification_id).await
    }

    /// Activate current content immediately. Queued UI events must use `handle_banner_interaction`.
    pub async fn activate_banner(
        &self,
        notification_id: InternalNotificationId,
    ) -> anyhow::Result<()> {
        self.runtime.activate_banner(notification_id).await
    }

    /// Apply a queued banner interaction only to the content revision it originated from.
    pub async fn handle_banner_interaction(
        &self,
        interaction: BannerInteraction,
    ) -> anyhow::Result<()> {
        self.runtime.handle_banner_interaction(interaction).await
    }

    /// Current-state convenience; a captured UI callback must retain its `BannerTarget` instead.
    pub async fn activate_banner_with_activation_token(
        &self,
        notification_id: InternalNotificationId,
        activation_token: Option<String>,
    ) -> anyhow::Result<()> {
        self.runtime
            .activate_banner_with_activation_token(notification_id, activation_token)
            .await
    }

    pub async fn activate_notification(
        &self,
        notification_id: InternalNotificationId,
    ) -> anyhow::Result<()> {
        self.runtime.activate_notification(notification_id).await
    }

    pub(crate) async fn handle_notification_center_interaction(
        &self,
        target: NotificationCenterTarget,
        action: NotificationCenterAction,
        activation_token: Option<String>,
    ) -> anyhow::Result<()> {
        self.runtime
            .handle_notification_center_interaction(target, action, activation_token)
            .await
    }

    pub async fn clear_active_notifications(&self) -> anyhow::Result<()> {
        self.runtime.clear_active_notifications().await
    }

    pub async fn delete_notification_history(&self) -> anyhow::Result<()> {
        self.runtime.delete_notification_history().await
    }

    pub async fn set_do_not_disturb(&self, enabled: bool) -> anyhow::Result<()> {
        self.runtime.set_do_not_disturb(enabled).await
    }

    pub async fn change_do_not_disturb(&self, enabled: Option<bool>) -> anyhow::Result<bool> {
        self.runtime.change_do_not_disturb(enabled).await
    }

    pub async fn do_not_disturb(&self) -> anyhow::Result<bool> {
        self.runtime.do_not_disturb().await
    }

    /// Apply a Do Not Disturb request: on, off, toggle, a duration or an end time.
    pub async fn request_do_not_disturb(
        &self,
        request: DoNotDisturbRequest,
    ) -> anyhow::Result<DoNotDisturbStatus> {
        self.runtime.request_do_not_disturb(request).await
    }

    pub fn do_not_disturb_status(&self) -> DoNotDisturbStatus {
        self.runtime.do_not_disturb_status()
    }

    /// Replace the UI-managed Do Not Disturb preferences; None returns to configuration.
    pub async fn set_do_not_disturb_preferences(
        &self,
        preferences: Option<DoNotDisturbPreferences>,
    ) -> anyhow::Result<()> {
        self.runtime
            .set_do_not_disturb_preferences(preferences)
            .await
    }

    /// Replace one application's UI-managed sound and lock-screen preferences.
    pub async fn set_app_preferences(
        &self,
        app_identity: impl Into<String>,
        preferences: AppPreferences,
    ) -> anyhow::Result<()> {
        self.runtime
            .set_app_preferences(app_identity.into(), preferences)
            .await
    }

    /// Feed compositor fullscreen/screencast state. Service mode uses Niri IPC.
    /// The current lock-screen feed; see `canopa_notify_client::LockScreenSnapshot`.
    pub async fn lock_screen_snapshot(
        &self,
    ) -> anyhow::Result<canopa_notify_client::LockScreenSnapshot> {
        self.runtime.lock_screen_snapshot().await
    }

    pub fn set_suppression(&self, suppression: SuppressionState) {
        self.runtime.set_suppression(suppression);
    }

    pub async fn upsert_user_rule(&self, rule: UserRule) -> anyhow::Result<()> {
        self.runtime.upsert_user_rule(rule).await
    }

    pub async fn user_rules(&self) -> anyhow::Result<Vec<UserRule>> {
        self.runtime.user_rules().await
    }

    pub async fn remove_user_rule(
        &self,
        app_identity: &str,
        urgency: Option<Urgency>,
    ) -> anyhow::Result<()> {
        self.runtime.remove_user_rule(app_identity, urgency).await
    }

    pub async fn remove_category_user_rule(
        &self,
        app_identity: &str,
        category: &str,
        urgency: Option<Urgency>,
    ) -> anyhow::Result<()> {
        let category = normalize_notification_category(category)
            .ok_or_else(|| anyhow::anyhow!("invalid Notification Category"))?;
        self.runtime
            .remove_category_user_rule(app_identity, &category, urgency)
            .await
    }

    pub async fn reload_configuration_file(&self, path: &std::path::Path) -> anyhow::Result<()> {
        self.reload_configuration_source(Some(canopa_config::Request::legacy(path)))
            .await
    }

    /// None reloads the last committed selection (including discovery), under the same lock.
    pub async fn reload_configuration_source(
        &self,
        source: Option<canopa_config::Request>,
    ) -> anyhow::Result<()> {
        // Preparation remains cancellable. Both the waiter and file job retain
        // serialization until that job exits, even if the waiter disappears.
        let reload = Arc::new(self.configuration_reloads.clone().lock_owned().await);
        let mut candidate = self.configuration.lock().unwrap().clone();
        let source = source.unwrap_or_else(|| candidate.request());
        let preparation = tokio::task::spawn_blocking({
            let reload = reload.clone();
            move || {
                let _reload = reload;
                candidate.reload_source(source)?;
                Ok::<_, anyhow::Error>(candidate)
            }
        })
        .await
        .map_err(|_| anyhow::anyhow!("Notification Configuration preparation failed"))
        .and_then(|result| result);
        let candidate = match preparation {
            Ok(candidate) => candidate,
            Err(error) => {
                self.configuration.lock().unwrap().record_error(&error);
                return Err(error);
            }
        };
        // Once installation is admitted, its runtime projection and the public
        // configuration status must finish together despite a disconnected caller.
        let daemon = self.clone();
        tokio::spawn(async move {
            let _reload = reload;
            if let Err(error) = daemon
                .runtime
                .install_configuration(
                    candidate.delivery_policy_rules(),
                    candidate.sound_settings(),
                    candidate.icon_settings(),
                    candidate.appearance(),
                    candidate.banner_position(),
                    candidate.configured_preferences(),
                )
                .await
                .map_err(|_| {
                    anyhow::anyhow!("Notification Configuration presentation installation failed")
                })
            {
                daemon.configuration.lock().unwrap().record_error(&error);
                return Err(error);
            }
            *daemon.configuration.lock().unwrap() = candidate;
            Ok(())
        })
        .await?
    }

    pub fn configuration_status(&self) -> ConfigurationStatus {
        self.configuration.lock().unwrap().status()
    }

    pub async fn configuration_error(&self) -> Option<String> {
        self.configuration.lock().unwrap().error()
    }

    pub async fn delivery_decision_logs(&self) -> Vec<DeliveryDecisionLog> {
        self.runtime.delivery_decision_logs().await
    }

    pub async fn sender_events(&self) -> Vec<SenderEvent> {
        self.runtime.sender_events().await
    }

    pub fn subscribe_sender_events(&self) -> tokio::sync::broadcast::Receiver<SenderEvent> {
        self.runtime.subscribe_sender_events()
    }

    /// Installs the single authoritative transport, before exposing its request interface.
    pub fn install_sender_event_publisher(
        &self,
        publisher: impl SenderEventPublisher + 'static,
    ) -> anyhow::Result<()> {
        self.runtime
            .install_sender_event_publisher(Arc::new(publisher))
    }

    pub fn sender_publication_error(&self) -> Option<String> {
        self.runtime.sender_publication_error()
    }

    pub fn supports_activation_tokens(&self) -> bool {
        self.runtime.supports_activation_tokens()
    }

    pub fn supports_sound(&self) -> bool {
        self.runtime.supports_sound()
    }

    /// Whether banners can offer a reply field.
    pub fn supports_replies(&self) -> bool {
        self.runtime.supports_replies()
    }

    pub fn presentation_error(&self) -> Option<String> {
        self.runtime.presentation_error()
    }

    /// Resolves when the banner renderer stops. Never resolves without a renderer.
    pub async fn banner_renderer_stopped(&self) {
        self.runtime.banner_renderer_stopped().await;
    }

    pub fn link_opening_status(&self) -> LinkOpeningStatus {
        self.runtime.link_opening_status()
    }

    pub async fn shutdown_link_opening(&self) -> anyhow::Result<()> {
        self.runtime.shutdown_link_opening().await
    }

    /// Stop mutations and presentation, then drain committed sender publications.
    pub async fn shutdown(&self) -> anyhow::Result<()> {
        self.runtime.shutdown().await
    }

    pub(crate) fn timeout_record_count(&self) -> usize {
        self.runtime.timeout_record_count()
    }

    pub(crate) fn timeout_failure_counts(&self) -> (usize, usize) {
        self.runtime.timeout_failure_counts()
    }

    pub(crate) async fn notification_center_projection(
        &self,
    ) -> anyhow::Result<NotificationCenterProjection> {
        self.runtime.notification_center_projection().await
    }

    pub(crate) async fn notification_center_batch(
        &self,
        after: Option<NotificationCenterCursor>,
        limit: u8,
    ) -> anyhow::Result<NotificationCenterBatch> {
        self.runtime.notification_center_batch(after, limit).await
    }

    pub(crate) fn subscribe_notification_state(&self) -> NotificationStateSubscription {
        self.runtime.subscribe_notification_state()
    }
}
