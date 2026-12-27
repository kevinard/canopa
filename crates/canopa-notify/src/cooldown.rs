use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// Applications remembered at once; the longest quiet one is forgotten first.
const MAX_APPS: usize = 256;
pub(crate) const MAX_LIMIT: usize = 100;
pub(crate) const MAX_SECONDS: u64 = 3600;

/// `cooldown enabled=#true limit=5 seconds=10`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CooldownSettings {
    pub(crate) enabled: bool,
    /// Notifications one application may present within the window.
    pub(crate) limit: usize,
    pub(crate) window: Duration,
}

impl Default for CooldownSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            limit: 5,
            window: Duration::from_secs(10),
        }
    }
}

/// Recent notifications per App Identity, kept only in memory. An application
/// that sent `limit` of them within the window is cooling down: its next ones
/// go to the Center without a banner or sound until it slows down.
#[derive(Debug)]
pub(crate) struct BurstCooldown {
    settings: CooldownSettings,
    /// At most `limit` arrival times each, oldest first.
    apps: HashMap<String, VecDeque<Instant>>,
}

impl BurstCooldown {
    pub(crate) fn new(settings: CooldownSettings) -> Self {
        Self {
            settings,
            apps: HashMap::new(),
        }
    }

    pub(crate) fn is_cooling(&self, app_identity: &str, now: Instant) -> bool {
        self.settings.enabled
            && self.apps.get(app_identity).is_some_and(|recent| {
                recent.len() == self.settings.limit
                    && recent
                        .front()
                        .is_some_and(|oldest| now.duration_since(*oldest) < self.settings.window)
            })
    }

    /// Count one notification, whether or not it is presented, so an
    /// application that never pauses stays quiet.
    pub(crate) fn count(&mut self, app_identity: &str, now: Instant) {
        if !self.settings.enabled {
            return;
        }
        if !self.apps.contains_key(app_identity) && self.apps.len() >= MAX_APPS {
            self.forget_quiet_apps(now);
        }
        let recent = self.apps.entry(app_identity.to_owned()).or_default();
        if recent.len() == self.settings.limit {
            recent.pop_front();
        }
        recent.push_back(now);
    }

    fn forget_quiet_apps(&mut self, now: Instant) {
        let window = self.settings.window;
        self.apps.retain(|_, recent| {
            recent
                .back()
                .is_some_and(|latest| now.duration_since(*latest) < window)
        });
        if self.apps.len() >= MAX_APPS
            && let Some(quietest) = self
                .apps
                .iter()
                .min_by_key(|(_, recent)| recent.back())
                .map(|(app, _)| app.clone())
        {
            self.apps.remove(&quietest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cooldown(limit: usize) -> BurstCooldown {
        BurstCooldown::new(CooldownSettings {
            enabled: true,
            limit,
            window: Duration::from_secs(10),
        })
    }

    #[test]
    fn an_app_cools_down_at_the_limit_until_it_slows_down() {
        let mut cooldown = cooldown(2);
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);

        cooldown.count("Chat", at(0));
        assert!(!cooldown.is_cooling("Chat", at(1)));
        cooldown.count("Chat", at(4));
        assert!(cooldown.is_cooling("Chat", at(9)));
        assert!(!cooldown.is_cooling("Mail", at(9)));
        assert!(!cooldown.is_cooling("Chat", at(10)));

        // Quiet notifications count too, so a steady stream never presents again.
        for second in 5..60 {
            assert!(cooldown.is_cooling("Chat", at(second)));
            cooldown.count("Chat", at(second));
        }
        assert!(!cooldown.is_cooling("Chat", at(70)));
    }

    #[test]
    fn remembered_apps_stay_bounded_and_keep_the_most_recent() {
        let mut cooldown = cooldown(1);
        let start = Instant::now();
        for index in 0..MAX_APPS as u64 + 10 {
            cooldown.count(
                &format!("app-{index}"),
                start + Duration::from_millis(index),
            );
        }
        let now = start + Duration::from_secs(1);
        assert_eq!(cooldown.apps.len(), MAX_APPS);
        assert!(!cooldown.is_cooling("app-0", now));
        assert!(cooldown.is_cooling("app-10", now));

        cooldown.count("later", start + Duration::from_secs(60));
        assert_eq!(cooldown.apps.len(), 1);
    }

    #[test]
    fn a_disabled_cooldown_remembers_nothing() {
        let mut cooldown = BurstCooldown::new(CooldownSettings {
            enabled: false,
            ..CooldownSettings::default()
        });
        let now = Instant::now();
        for _ in 0..20 {
            cooldown.count("Chat", now);
        }
        assert!(!cooldown.is_cooling("Chat", now));
        assert!(cooldown.apps.is_empty());
    }
}
