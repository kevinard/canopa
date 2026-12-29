//! The Night light section of the Displays page. Its changes apply at once,
//! unlike the display layout above it.
use super::{
    Message, State, adjust, direction, kit, live_page::LivePage, pick, settings_group, sized_pick,
};
use crate::{
    live::{Event, Status},
    night_light::{NightLightService, Preview},
    storage::Snapshot,
};
use canopa_config::night_light::{NightLight as Policy, Schedule, Time};
use canopa_i18n::chrono::{Local, NaiveTime, TimeZone};
use iced::{Element, Task, widget::text};

pub(super) type NightLightPage = LivePage<NightLightService>;

/// The slider's range: warmer than this is hard to read by.
const TEMPERATURES: std::ops::RangeInclusive<f64> = 2000.0..=5500.0;

pub(super) fn message(event: Event<NightLightService>) -> Message {
    Message::NightLight(event)
}

fn time_label(time: Time) -> String {
    NaiveTime::from_hms_opt(time.hour().into(), time.minute().into(), 0)
        .map(canopa_i18n::format::time)
        .unwrap_or_default()
}

/// Every half hour, and the saved time when it is between two.
fn times(current: Time, other: Time) -> Vec<(Time, String)> {
    let mut times: Vec<Time> = (0..48)
        .filter_map(|half| Time::new(half / 2, half % 2 * 30))
        .filter(|time| *time != other)
        .collect();
    if !times.contains(&current) {
        times.push(current);
        times.sort_by_key(|time| (time.hour(), time.minute()));
    }
    times
        .into_iter()
        .map(|time| (time, time_label(time)))
        .collect()
}

impl State {
    pub(super) fn read_night_light(&mut self) {
        if !self.night_light_saving {
            self.night_light_policy = Snapshot::load(self.paths.common())
                .ok()
                .and_then(|source| crate::night_light::policy(&source.text).ok());
        }
    }

    /// Show a choice and save it. While the slider is dragged, only the last
    /// value is saved after the save that is running.
    pub(super) fn set_night_light(&mut self, policy: Policy) -> Task<Message> {
        let previous = self.night_light_policy.replace(policy);
        let preview = if previous.map(|previous| previous.temperature) == Some(policy.temperature) {
            Task::none()
        } else {
            self.night_light
                .update(Event::Apply(Preview(policy.temperature)), message)
        };
        if self.night_light_saving {
            return preview;
        }
        Task::batch([preview, self.save_night_light(policy)])
    }

    fn save_night_light(&mut self, policy: Policy) -> Task<Message> {
        self.busy = true;
        self.night_light_saving = true;
        self.notice.clear();
        let paths = self.paths.clone();
        super::task(
            move || crate::night_light::set_policy(&paths, policy),
            Message::NightLightStored,
        )
    }

    pub(super) fn night_light_stored(
        &mut self,
        result: Result<(Snapshot, Snapshot), String>,
    ) -> Task<Message> {
        self.busy = false;
        self.night_light_saving = false;
        match result {
            Ok((previous, saved)) => {
                self.document_saved(
                    crate::Page::Displays,
                    crate::registry::Document::Common,
                    Some((&previous, &saved)),
                );
                let wanted = self.night_light_policy;
                if let Some(wanted) =
                    wanted.filter(|_| wanted != crate::night_light::policy(&saved.text).ok())
                {
                    return self.save_night_light(wanted);
                }
            }
            Err(error) => {
                self.notice = error;
                self.read_night_light();
            }
        }
        Task::none()
    }

    pub(super) fn night_light_view(&self) -> Element<'_, Message> {
        let content = match (self.night_light.live.status(), self.night_light_policy) {
            (Status::Loading, _) => kit::loading(fl!("settings-night-light-connecting")),
            (Status::Unavailable(_), _) => {
                kit::status_line(kit::Notice::Info, fl!("settings-night-light-missing"))
            }
            (Status::Ready(state), _) if !state.supported => {
                kit::status_line(kit::Notice::Info, fl!("settings-night-light-unsupported"))
            }
            (Status::Ready(_), None) => {
                kit::status_line(kit::Notice::Warning, fl!("settings-night-light-unreadable"))
            }
            (Status::Ready(state), Some(policy)) => self.night_light_controls(state.period, policy),
        };
        settings_group(fl!("settings-night-light"), content)
    }

    fn night_light_controls(
        &self,
        period: Option<(i64, i64)>,
        policy: Policy,
    ) -> Element<'_, Message> {
        let mut rows = vec![kit::row(
            fl!("settings-night-light-schedule"),
            None,
            pick(
                "night-light-schedule",
                Schedule::ALL
                    .into_iter()
                    .map(|schedule| {
                        let label = match schedule {
                            Schedule::Off => fl!("settings-night-light-by-hand"),
                            Schedule::Sunset => fl!("settings-night-light-sunset"),
                            Schedule::Times => fl!("settings-night-light-times"),
                        };
                        (schedule, label)
                    })
                    .collect(),
                Some(policy.schedule),
                move |schedule| Message::NightLightPolicy(Policy { schedule, ..policy }),
            ),
        )];
        match policy.schedule {
            Schedule::Off => {}
            Schedule::Sunset => {
                let clock = |seconds: i64| {
                    Local
                        .timestamp_opt(seconds, 0)
                        .single()
                        .map(|at| canopa_i18n::format::time(at.time()))
                        .unwrap_or_default()
                };
                rows.push(kit::row(
                    fl!("settings-night-light-tonight"),
                    None,
                    text(match period {
                        Some((start, end)) => fl!(
                            "settings-night-light-period",
                            start = clock(start),
                            end = clock(end)
                        ),
                        None => fl!("settings-night-light-no-sunset"),
                    }),
                ));
            }
            Schedule::Times => {
                let time =
                    |id: &'static str, current, other, change: fn(Policy, Time) -> Policy| {
                        sized_pick(
                            id,
                            times(current, other),
                            Some(current),
                            110.0,
                            move |time| Message::NightLightPolicy(change(policy, time)),
                        )
                    };
                rows.push(kit::row(
                    fl!("settings-night-light-from"),
                    None,
                    direction::row([
                        time(
                            "night-light-from",
                            policy.from,
                            policy.to,
                            |policy, from| Policy { from, ..policy },
                        ),
                        text(fl!("settings-night-light-to")).into(),
                        time("night-light-to", policy.to, policy.from, |policy, to| {
                            Policy { to, ..policy }
                        }),
                    ])
                    .spacing(10)
                    .align_y(iced::Alignment::Center),
                ));
            }
        }
        let kelvin = f64::from(policy.temperature);
        rows.push(kit::slider_row(
            fl!("settings-night-light-temperature"),
            fl!(
                "settings-night-light-kelvin",
                value = policy.temperature.to_string()
            ),
            adjust(
                "night-light-temperature",
                TEMPERATURES.start().min(kelvin)..=TEMPERATURES.end().max(kelvin),
                kelvin,
                100.,
                move |kelvin| {
                    Message::NightLightPolicy(Policy {
                        temperature: kelvin.round() as u16,
                        ..policy
                    })
                },
            ),
        ));
        kit::rows(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_made_during_a_save_is_saved_after_it() {
        let (_directory, mut state) = crate::ui::tests::fresh();
        state.read_night_light();
        let first = Policy {
            temperature: 4000,
            ..Policy::default()
        };
        let last = Policy {
            temperature: 3000,
            ..first
        };
        let _ = state.set_night_light(first);
        let _ = state.set_night_light(last);
        for expected in [first, last] {
            assert!(state.night_light_saving && state.busy);
            // `set_policy` without the installed programs that check the file.
            let previous = Snapshot::load(state.paths.common()).unwrap();
            let kelvin = expected.temperature;
            std::fs::write(
                state.paths.common(),
                format!("schema-version 1\nnight-light {{ temperature {kelvin}; }}\n"),
            )
            .unwrap();
            let stored = (previous, Snapshot::load(state.paths.common()).unwrap());
            assert_eq!(state.night_light_policy, Some(last));
            let _ = state.night_light_stored(Ok(stored));
        }
        assert!(!state.night_light_saving && !state.busy);
        // A failed save shows the file's value again.
        let _ = state.set_night_light(first);
        let _ = state.night_light_stored(Err("no space".into()));
        assert_eq!(state.night_light_policy, Some(last));
        assert_eq!(state.notice, "no space");
    }
}
