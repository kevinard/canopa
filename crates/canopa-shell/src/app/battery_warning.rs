//! The low-battery warning: one notification when UPower's warning level
//! reaches low, and one when it reaches critical, each once per discharge.
use crate::modules::battery::{BatteryPowerState, BatteryState, WarningLevel, time_text};
use crate::notice::{Notice, NoticeAction, NoticeSlot, Outbox};

/// The highest level already told during this discharge.
#[derive(Debug, Default)]
pub(super) struct BatteryWarning(WarningLevel);

impl BatteryWarning {
    pub(super) fn follow(&mut self, battery: &BatteryState, notices: &mut Outbox) {
        let plugged_in = matches!(
            battery.power_state,
            BatteryPowerState::Charging
                | BatteryPowerState::FullyCharged
                | BatteryPowerState::PendingCharge
        );
        if plugged_in || !battery.present {
            if self.0 != WarningLevel::None {
                notices.clear(NoticeSlot::Battery);
            }
            self.0 = WarningLevel::None;
            return;
        }
        // UPower's critical action follows the critical level at once.
        let level = battery.warning.min(WarningLevel::Critical);
        if level > self.0 {
            self.0 = level;
            notices.show(NoticeSlot::Battery, notice(battery, level));
        }
    }
}

fn notice(battery: &BatteryState, level: WarningLevel) -> Notice {
    let critical = level == WarningLevel::Critical;
    let percent = canopa_i18n::format::percent(battery.percentage.round());
    let charge = match time_text(battery) {
        Some(time) => fl!("shell-battery-charge-time", percent = percent, time = time),
        None => percent,
    };
    Notice {
        summary: if critical {
            fl!("shell-battery-critical")
        } else {
            fl!("shell-battery-low")
        },
        body: if critical {
            fl!("shell-battery-critical-body", charge = charge)
        } else {
            fl!("shell-battery-low-body", charge = charge)
        },
        persistent: critical,
        source: None,
        actions: vec![NoticeAction::OpenSettings(Some("power"))],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notice::Command;

    fn reading(power_state: BatteryPowerState, warning: WarningLevel) -> BatteryState {
        BatteryState {
            percentage: 9.6,
            power_state,
            present: true,
            warning,
            time_left: Some(25 * 60),
        }
    }

    #[test]
    fn each_level_warns_once_until_the_battery_charges() {
        use BatteryPowerState::{Charging, Discharging};
        use WarningLevel::{Action, Critical, Low, None};
        let mut warning = BatteryWarning::default();
        let mut notices = Outbox::default();
        for level in [None, Low, None, Low, Critical, Low, Critical, Action] {
            warning.follow(&reading(Discharging, level), &mut notices);
        }
        let [
            Command::Show(NoticeSlot::Battery, low),
            Command::Show(NoticeSlot::Battery, critical),
        ] = notices.sent.as_slice()
        else {
            panic!("one notice per level, got {:?}", notices.sent);
        };
        assert_eq!(low.summary, "Battery low");
        assert!(low.body.contains("10%") && low.body.contains("left"));
        assert!(!low.persistent && critical.persistent);

        // Plugging in takes the notice away; the next discharge warns again.
        warning.follow(&reading(Charging, None), &mut notices);
        warning.follow(&reading(Charging, None), &mut notices);
        warning.follow(&reading(Discharging, Low), &mut notices);
        assert_eq!(notices.sent[2], Command::Clear(NoticeSlot::Battery));
        assert!(matches!(notices.sent[3], Command::Show(..)));
        assert_eq!(notices.sent.len(), 4);
    }
}
