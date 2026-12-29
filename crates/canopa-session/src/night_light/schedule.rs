//! When Night light is on: the schedule's periods and the person's own switch.
use canopa_config::night_light::{NightLight, Schedule, Time};
use canopa_services::geoclue::Place;
use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, TimeDelta, TimeZone};
use serde::{Deserialize, Serialize};

/// Start and end in Unix seconds.
pub type Period = (i64, i64);

/// A choice that holds against the schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Switch {
    pub active: bool,
    /// The schedule's next change ends it; `None` without a schedule.
    pub until: Option<i64>,
}

/// The first period that has not ended. `None` without a schedule, without a
/// place for sunset, and while the sun does not set.
pub fn period<Tz: TimeZone>(
    config: &NightLight,
    place: Option<Place>,
    now: &DateTime<Tz>,
) -> Option<Period> {
    let zone = now.timezone();
    let today = now.date_naive();
    let evenings = [today.pred_opt()?, today, today.succ_opt()?];
    evenings
        .into_iter()
        .filter_map(|evening| match config.schedule {
            Schedule::Off => None,
            Schedule::Sunset => night(evening, place?),
            Schedule::Times => {
                let morning = if hours(config.to) > hours(config.from) {
                    evening
                } else {
                    evening.succ_opt()?
                };
                Some((
                    instant(&zone, evening, config.from)?,
                    instant(&zone, morning, config.to)?,
                ))
            }
        })
        .find(|(_, end)| *end > now.timestamp())
}

fn hours(time: Time) -> (u16, u16) {
    (time.hour(), time.minute())
}

/// A local time as Unix seconds; one that a clock change skips is an hour later.
fn instant<Tz: TimeZone>(zone: &Tz, date: NaiveDate, time: Time) -> Option<i64> {
    let time = NaiveTime::from_hms_opt(time.hour().into(), time.minute().into(), 0)?;
    let local = date.and_time(time);
    zone.from_local_datetime(&local)
        .earliest()
        .or_else(|| {
            zone.from_local_datetime(&(local + TimeDelta::hours(1)))
                .earliest()
        })
        .map(|at| at.timestamp())
}

enum Day {
    Sun {
        rise: i64,
        set: i64,
    },
    /// The sun stays up, or down. `noon` is when it is highest.
    Up,
    Down {
        noon: i64,
    },
}

/// From the sunset of `evening` to the next sunrise.
fn night(evening: NaiveDate, place: Place) -> Option<Period> {
    let start = match day(evening, place) {
        Day::Sun { set, .. } => set,
        Day::Up => return None,
        Day::Down { noon } => noon,
    };
    let end = match day(evening.checked_add_days(Days::new(1))?, place) {
        Day::Sun { rise, .. } => rise,
        // The sun rises around midnight and does not set again.
        Day::Up => start + 12 * 3600,
        Day::Down { noon } => noon,
    };
    Some((start, end))
}

/// The sunrise equation, accurate to a minute or two below the polar circles.
fn day(date: NaiveDate, place: Place) -> Day {
    /// The altitude of the sun's center when its upper edge touches the horizon.
    const HORIZON: f64 = -0.833;
    const TILT: f64 = 23.4397;
    const J2000: NaiveDate = NaiveDate::from_ymd_opt(2000, 1, 1).unwrap();
    /// 2000-01-01 12:00 UTC.
    const J2000_NOON: f64 = 946_728_000.0;
    let sin = |degrees: f64| degrees.to_radians().sin();
    let cos = |degrees: f64| degrees.to_radians().cos();

    let days = f64::from(date.num_days_from_ce() - J2000.num_days_from_ce());
    let mean_noon = days - place.longitude / 360.0;
    let anomaly = (357.5291 + 0.985_600_28 * mean_noon).rem_euclid(360.0);
    let center = 1.9148 * sin(anomaly) + 0.02 * sin(2.0 * anomaly) + 0.0003 * sin(3.0 * anomaly);
    let longitude = (anomaly + center + 180.0 + 102.9372).rem_euclid(360.0);
    let noon = mean_noon + 0.0053 * sin(anomaly) - 0.0069 * sin(2.0 * longitude);
    let declination = (sin(longitude) * sin(TILT)).asin().to_degrees();
    let hour_angle = (sin(HORIZON) - sin(place.latitude) * sin(declination))
        / (cos(place.latitude) * cos(declination));
    let unix = |days: f64| (J2000_NOON + days * 86_400.0).round() as i64;
    if hour_angle <= -1.0 {
        Day::Up
    } else if hour_angle >= 1.0 {
        Day::Down { noon: unix(noon) }
    } else {
        let half = hour_angle.acos().to_degrees() / 360.0;
        Day::Sun {
            rise: unix(noon - half),
            set: unix(noon + half),
        }
    }
}

/// What applies at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    pub active: bool,
    pub until: Option<i64>,
    pub period: Option<Period>,
    /// When this may change by itself.
    pub change: Option<i64>,
}

/// Apply the schedule and the person's switch, which ends when it is over.
pub fn now(period: Option<Period>, switch: &mut Option<Switch>, now: i64) -> Now {
    if switch.is_some_and(|switch| switch.until.is_some_and(|until| until <= now)) {
        *switch = None;
    }
    let scheduled = period.is_some_and(|(start, _)| start <= now);
    let active = switch.map_or(scheduled, |switch| switch.active);
    Now {
        active,
        // A period that starts while Night light is on keeps it on.
        until: period.map(|(_, end)| end).filter(|_| active),
        period,
        change: period.map(|(start, end)| if scheduled { end } else { start }),
    }
}

/// The switch that makes Night light `active`, or `None` when the schedule does.
pub fn switch(period: Option<Period>, active: bool, now: i64) -> Option<Switch> {
    let scheduled = period.is_some_and(|(start, _)| start <= now);
    (active != scheduled).then(|| Switch {
        active,
        until: period.map(|(start, end)| if scheduled { end } else { start }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn at(offset: i32, date: (i32, u32, u32), time: (u32, u32)) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(offset * 3600)
            .unwrap()
            .with_ymd_and_hms(date.0, date.1, date.2, time.0, time.1, 0)
            .unwrap()
    }
    fn place(latitude: f64, longitude: f64) -> Option<Place> {
        Some(Place {
            latitude,
            longitude,
            accuracy: 0.0,
        })
    }

    #[test]
    fn set_times_make_the_current_or_next_period() {
        let day = (2026, 12, 29);
        let stamp = |date, time| at(1, date, time).timestamp();
        let mut config = NightLight {
            schedule: Schedule::Times,
            ..Default::default()
        };
        let tonight = (stamp(day, (21, 0)), stamp((2026, 12, 30), (7, 0)));
        let period = |config: &NightLight, now| super::period(config, None, &at(1, day, now));
        assert_eq!(period(&config, (14, 0)), Some(tonight));
        assert_eq!(period(&config, (23, 0)), Some(tonight));
        assert_eq!(
            period(&config, (6, 59)),
            Some((stamp((2026, 12, 28), (21, 0)), stamp(day, (7, 0))))
        );
        assert_eq!(period(&config, (7, 0)), Some(tonight));
        config.from = Time::new(1, 0).unwrap();
        assert_eq!(
            period(&config, (3, 0)),
            Some((stamp(day, (1, 0)), stamp(day, (7, 0)))),
            "within one day"
        );
        config.schedule = Schedule::Off;
        assert_eq!(period(&config, (3, 0)), None);
    }

    #[test]
    fn sunset_follows_the_place_and_the_season() {
        let config = NightLight {
            schedule: Schedule::Sunset,
            ..Default::default()
        };
        let near = |seconds: i64, expected: DateTime<FixedOffset>| {
            let minutes = (seconds - expected.timestamp()).abs() / 60;
            assert!(minutes <= 3, "{minutes} minutes from {expected}");
        };
        // Times of the Paris observatory and of Sydney.
        let paris = place(48.8566, 2.3522);
        let (start, end) = period(&config, paris, &at(1, (2026, 12, 21), (12, 0))).unwrap();
        near(start, at(1, (2026, 12, 21), (16, 56)));
        near(end, at(1, (2026, 12, 22), (8, 42)));
        let (start, end) = period(&config, paris, &at(2, (2026, 6, 21), (12, 0))).unwrap();
        near(start, at(2, (2026, 6, 21), (21, 58)));
        near(end, at(2, (2026, 6, 22), (5, 47)));
        let sydney = place(-33.8688, 151.2093);
        let (start, _) = period(&config, sydney, &at(11, (2026, 12, 21), (12, 0))).unwrap();
        near(start, at(11, (2026, 12, 21), (20, 5)));
        let tromso = place(69.65, 18.96);
        assert_eq!(
            period(&config, tromso, &at(2, (2026, 6, 21), (12, 0))),
            None,
            "the sun does not set"
        );
        let (start, end) = period(&config, tromso, &at(1, (2026, 12, 21), (18, 0))).unwrap();
        near(end - start, at(0, (1970, 1, 2), (0, 0)));
        assert_eq!(period(&config, None, &at(1, (2026, 12, 21), (18, 0))), None);
    }

    #[test]
    fn a_switch_holds_until_the_schedule_changes() {
        let night = Some((100, 200));
        // On early: the night then continues it.
        let mut early = switch(night, true, 50);
        assert_eq!(
            now(night, &mut early, 50),
            Now {
                active: true,
                until: Some(200),
                period: night,
                change: Some(100),
            }
        );
        assert!(now(night, &mut early, 100).active);
        assert_eq!(early, None);
        // Off during the night, and on again the next one.
        let mut off = switch(night, false, 150);
        let state = now(night, &mut off, 150);
        assert_eq!((state.active, state.until), (false, None));
        let next = Some((300, 400));
        assert!(!now(next, &mut off, 200).active);
        assert!(now(next, &mut off, 300).active);
        // Following the schedule needs no switch.
        assert_eq!(switch(night, true, 150), None);
        assert_eq!(switch(night, false, 50), None);
        // Without a schedule nothing ends it.
        let mut manual = switch(None, true, 50);
        let state = now(None, &mut manual, i64::MAX);
        assert_eq!(
            (state.active, state.until, state.change),
            (true, None, None)
        );
        assert_eq!(switch(None, false, 50), None);
    }
}
