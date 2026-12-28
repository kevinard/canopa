//! When a snoozed notification comes back (ADR 0059).
use crate::preferences::next_morning;
use chrono::{DateTime, TimeZone};
use rustix::time::{
    Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, timerfd_create,
    timerfd_settime,
};
use serde::{Deserialize, Serialize};
use tokio::io::{Interest, unix::AsyncFd};

const TOMORROW_HOUR: u32 = 9;
const MAX_SNOOZE_MINUTES: u32 = 7 * 24 * 60;

/// Snoozed notifications kept at once. It bounds the Center's snoozed list.
pub(crate) const MAX_SNOOZED: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SnoozeRequest {
    /// For 1 to 10,080 minutes.
    For { minutes: u32 },
    /// Until 09:00 local time on the next morning.
    UntilTomorrow,
}

impl SnoozeRequest {
    /// The choices the Notification Center offers.
    pub const CHOICES: [Self; 3] = [
        Self::For { minutes: 30 },
        Self::For { minutes: 180 },
        Self::UntilTomorrow,
    ];

    /// The Unix-millisecond instant a snooze made at `now` ends.
    pub fn until<Tz: TimeZone>(self, now: &DateTime<Tz>) -> anyhow::Result<i64> {
        match self {
            Self::For { minutes } => {
                anyhow::ensure!(
                    (1..=MAX_SNOOZE_MINUTES).contains(&minutes),
                    "snooze duration must be 1 to {MAX_SNOOZE_MINUTES} minutes"
                );
                Ok(now.timestamp_millis() + i64::from(minutes) * 60_000)
            }
            Self::UntilTomorrow => Ok(next_morning(now, TOMORROW_HOUR)),
        }
    }
}

/// Wait until the wall clock reads `millis`. Unlike a Tokio sleep, this also
/// ends on time after a suspend or when the clock is set.
pub(crate) async fn wait_until(millis: i64) -> std::io::Result<()> {
    let timer = timerfd_create(
        TimerfdClockId::Realtime,
        TimerfdFlags::NONBLOCK | TimerfdFlags::CLOEXEC,
    )?;
    // An all-zero expiry would disarm the timer.
    let millis = millis.max(1);
    timerfd_settime(
        &timer,
        TimerfdTimerFlags::ABSTIME,
        &Itimerspec {
            it_interval: Timespec {
                tv_sec: 0,
                tv_nsec: 0,
            },
            it_value: Timespec {
                tv_sec: millis / 1000,
                tv_nsec: (millis % 1000) * 1_000_000,
            },
        },
    )?;
    // SAFETY: the OwnedFd keeps the timer open until the AsyncFd is dropped.
    let timer = unsafe { AsyncFd::register_with_interest(timer, Interest::READABLE) }?;
    timer.readable().await?.retain_ready();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::now_millis;
    use chrono::{FixedOffset, NaiveDate};

    #[test]
    fn choices_end_after_their_duration_or_at_nine_the_next_morning() {
        let zone = FixedOffset::east_opt(2 * 3600).unwrap();
        let at = |day, hour, minute| {
            NaiveDate::from_ymd_opt(2026, 12, day)
                .unwrap()
                .and_hms_opt(hour, minute, 0)
                .unwrap()
                .and_local_timezone(zone)
                .unwrap()
        };
        let afternoon = at(28, 14, 0);
        let ends = SnoozeRequest::CHOICES.map(|choice| choice.until(&afternoon).unwrap());
        assert_eq!(
            ends,
            [at(28, 14, 30), at(28, 17, 0), at(29, 9, 0)].map(|end| end.timestamp_millis())
        );
        assert_eq!(
            SnoozeRequest::UntilTomorrow.until(&at(29, 1, 0)).unwrap(),
            at(29, 9, 0).timestamp_millis(),
            "after midnight, the coming morning"
        );
        for minutes in [0, MAX_SNOOZE_MINUTES + 1] {
            assert!(SnoozeRequest::For { minutes }.until(&afternoon).is_err());
        }
    }

    #[tokio::test]
    async fn waiting_ends_at_the_wall_clock_time() {
        wait_until(now_millis() - 1_000).await.unwrap();
        let end = now_millis() + 60;
        wait_until(end).await.unwrap();
        assert!(now_millis() >= end);
    }
}
