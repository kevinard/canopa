//! Repeats a held editing or movement key. It keeps which key is held and never
//! text: a repeated character in a hidden response is a mistake anyway.
use calloop::{
    LoopHandle, RegistrationToken,
    timer::{TimeoutAction, Timer},
};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, RepeatInfo};
use std::time::Duration;
use xkbcommon::xkb::Keysym;

pub struct Repeat {
    /// The compositor's delay and interval; None when repeating is off.
    pace: Option<(Duration, Duration)>,
    held: Option<(u32, RegistrationToken)>,
}
impl Default for Repeat {
    fn default() -> Self {
        Self {
            pace: Some((Duration::from_millis(500), Duration::from_millis(33))),
            held: None,
        }
    }
}
impl Repeat {
    pub fn pace(&mut self, info: RepeatInfo) {
        self.pace = match info {
            RepeatInfo::Repeat { rate, delay } => Some((
                Duration::from_millis(delay.into()),
                Duration::from_secs(1) / rate.get(),
            )),
            RepeatInfo::Disable => None,
        };
    }
    /// Note a pressed key; `again` receives it for as long as it is held.
    pub fn press<App: 'static>(
        &mut self,
        handle: &LoopHandle<'static, App>,
        event: &KeyEvent,
        again: fn(&mut App, KeyEvent),
    ) {
        self.stop(handle);
        let (raw_code, keysym) = (event.raw_code, event.keysym);
        let Some((delay, interval)) = self.pace.filter(|_| repeats(keysym)) else {
            return;
        };
        self.held = handle
            .insert_source(Timer::from_duration(delay), move |_, _, app| {
                again(
                    app,
                    KeyEvent {
                        time: 0,
                        raw_code,
                        keysym,
                        utf8: None,
                    },
                );
                TimeoutAction::ToDuration(interval)
            })
            .ok()
            .map(|timer| (raw_code, timer));
    }
    pub fn release<App: 'static>(&mut self, handle: &LoopHandle<'static, App>, event: &KeyEvent) {
        if self.held.is_some_and(|(code, _)| code == event.raw_code) {
            self.stop(handle);
        }
    }
    /// The keyboard went elsewhere, or another key took over.
    pub fn stop<App: 'static>(&mut self, handle: &LoopHandle<'static, App>) {
        if let Some((_, timer)) = self.held.take() {
            handle.remove(timer);
        }
    }
}

/// Whether holding a key does it again.
pub fn repeats(key: Keysym) -> bool {
    crate::input::edit_key(key, false, false).is_some() || matches!(key, Keysym::Up | Keysym::Down)
}
