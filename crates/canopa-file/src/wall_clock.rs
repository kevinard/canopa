//! Waiting for a time of day rather than for a duration.
use rustix::time::{
    Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, timerfd_create,
    timerfd_settime,
};
use std::{io, os::fd::OwnedFd};

/// A descriptor that becomes readable when the wall clock reads `millis` (Unix
/// time). Unlike a sleep, it also fires on time after a suspend or when the
/// clock is set.
pub fn timer(millis: i64) -> io::Result<OwnedFd> {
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
    Ok(timer)
}
