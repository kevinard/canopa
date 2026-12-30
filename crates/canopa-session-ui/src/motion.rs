//! Short, purposeful motion for the session surfaces.
//!
//! The surfaces stay event driven: a surface only asks for further frames
//! while one of these effects is running (or while it waits on the system,
//! when a spinner turns). Each effect is a pure function of the time since it
//! started, so previews can render any moment of it.
use std::cell::Cell;
use std::time::{Duration, Instant};

/// How the content first appears.
const ENTRANCE: Duration = Duration::from_millis(520);
/// A new step (chooser, power options, details) replacing the previous one.
const STAGE: Duration = Duration::from_millis(320);
/// The field shaking after a rejected response.
const SHAKE: Duration = Duration::from_millis(560);
/// The lock screen settling into its glance view, or waking to the form.
const REST: Duration = Duration::from_millis(460);
/// The accepted surface giving way to what lies behind it.
const LEAVE: Duration = Duration::from_millis(280);
/// A typed character's bullet springing in.
const TYPED: Duration = Duration::from_millis(150);
/// The caret's half period, and how long it blinks once typing stops.
const BLINK: Duration = Duration::from_millis(530);
const BLINKING: Duration = Duration::from_secs(12);
const SPINNER_TURN: f32 = 0.95;

fn ease_out_cubic(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

/// Past its size a little, then back: a small spring.
fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0., 1.) - 1.;
    1. + 2.7 * t.powi(3) + 1.7 * t.powi(2)
}

#[derive(Default)]
pub struct Motion {
    /// Hosts that present continuously enable motion; one-off renders
    /// (previews, tests, accessibility snapshots) show the settled state.
    enabled: Cell<bool>,
    /// A fixed time for previews and tests; otherwise the real clock.
    clock: Cell<Option<Instant>>,
    reduced: Cell<bool>,
    entered: Cell<Option<Instant>>,
    stage: Cell<Option<(u64, Instant)>>,
    failed: Cell<bool>,
    shake: Cell<Option<Instant>>,
    busy: Cell<Option<Instant>>,
    /// Whether the surface rests, and when that last changed.
    rest: Cell<Option<(bool, Instant)>>,
    /// The response field while it takes input: its content's revision and
    /// length, when that last changed and whether it grew.
    input: Cell<Option<Input>>,
    left: Cell<Option<Instant>>,
}

#[derive(Clone, Copy)]
struct Input {
    revision: u64,
    length: usize,
    changed: Instant,
    grew: bool,
}

/// The values a scene applies at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// Opacity of the whole surface (entrance).
    pub opacity: f32,
    /// Downward offset of the whole surface, in logical pixels.
    pub rise: f32,
    /// Opacity and offset of the authentication content (a new step).
    pub stage_opacity: f32,
    pub stage_rise: f32,
    /// How far the new step has replaced the previous one, 1 once it has.
    pub stage: f32,
    /// Horizontal offset of the field and its message.
    pub shake: f32,
    /// Spinner angle in radians, while waiting.
    pub spinner: Option<f32>,
    /// From 0 (the form) to 1 (the glance view of a resting lock screen).
    pub rest: f32,
    /// Opacity of the desktop's own picture: what the surface appears from
    /// and gives way to.
    pub clear: f32,
    /// Size of the newest bullet, 1 once it settled.
    pub typed: f32,
    pub caret: bool,
}

impl Motion {
    pub fn now(&self) -> Instant {
        self.clock.get().unwrap_or_else(Instant::now)
    }

    /// Render a fixed moment (previews, recordings and tests).
    pub fn set_clock(&self, now: Option<Instant>) {
        self.clock.set(now);
    }

    /// Animate from now on, starting with the entrance.
    pub fn enable(&self) {
        if !self.enabled.replace(true) {
            self.entered.set(None);
        }
    }

    pub fn set_reduced(&self, reduced: bool) {
        self.reduced.set(reduced);
    }

    /// Restart the entrance, as when a surface is shown again.
    pub fn enter(&self) {
        self.entered.set(Some(self.now()));
    }

    /// When the current step began.
    pub(crate) fn step(&self) -> Option<Instant> {
        self.stage.get().map(|(_, at)| at)
    }

    /// Note whether the surface rests; the first state applies at once.
    pub fn observe_rest(&self, resting: bool) {
        let now = self.now();
        match self.rest.get() {
            Some((previous, _)) if previous == resting => {}
            Some(_) => self.rest.set(Some((resting, now))),
            None => self.rest.set(Some((resting, now - REST))),
        }
    }

    /// Rest, or wake, at once.
    pub fn settle_rest(&self, resting: bool) {
        self.rest.set(Some((resting, self.now() - REST)));
    }

    /// Give way to what lies behind the surface. Returns how long that takes;
    /// nothing with motion off.
    pub fn leave(&self) -> Duration {
        if !self.enabled.get() || self.reduced.get() {
            return Duration::ZERO;
        }
        self.left.set(Some(self.now()));
        LEAVE
    }
    pub fn leaving(&self) -> bool {
        self.left.get().is_some()
    }

    /// Note the response field: its content's revision and length while it
    /// takes input.
    pub fn observe_input(&self, input: Option<(u64, usize)>) {
        let now = self.now();
        self.input.set(match (input, self.input.get()) {
            (Some((revision, _)), Some(old)) if old.revision == revision => Some(old),
            (Some((revision, length)), old) => Some(Input {
                revision,
                length,
                changed: now,
                // Only typing springs in; a paste or a kept response is there at once.
                grew: old.is_some_and(|old| length == old.length + 1),
            }),
            (None, _) => None,
        });
    }

    /// When the caret next appears or disappears; None while it is steady.
    pub fn next_blink(&self) -> Option<Instant> {
        let input = self.input.get()?;
        let since = self.now().saturating_duration_since(input.changed);
        let phase = (since.as_millis() / BLINK.as_millis()) as u32;
        (self.enabled.get() && !self.reduced.get() && since < BLINKING)
            .then(|| input.changed + BLINK * (phase + 1))
    }

    fn caret(&self, now: Instant) -> bool {
        self.input.get().is_none_or(|input| {
            let since = now.saturating_duration_since(input.changed);
            !self.enabled.get()
                || self.reduced.get()
                || since >= BLINKING
                || (since.as_millis() / BLINK.as_millis()).is_multiple_of(2)
        })
    }

    fn rest_progress(&self, now: Instant) -> (f32, bool) {
        let Some((resting, since)) = self.rest.get() else {
            return (0., false);
        };
        let target = if resting { 1. } else { 0. };
        if !self.enabled.get() || self.reduced.get() {
            return (target, false);
        }
        let t =
            (now.saturating_duration_since(since).as_secs_f32() / REST.as_secs_f32()).clamp(0., 1.);
        // Waking is quick; settling eases in and out.
        let eased = if resting {
            t * t * (3. - 2. * t)
        } else {
            ease_out_cubic((t * 1.35).min(1.))
        };
        let value = if resting { eased } else { 1. - eased };
        (value, t < 1.)
    }

    /// Note the presented state; starts effects on its transitions.
    pub fn observe(&self, stage: u64, failed: bool, busy: bool) {
        let now = self.now();
        if self.entered.get().is_none() {
            self.entered.set(Some(now));
        }
        match self.stage.get() {
            Some((previous, _)) if previous == stage => {}
            Some(_) => self.stage.set(Some((stage, now))),
            // The first step arrives with the entrance.
            None => self.stage.set(Some((stage, now - STAGE))),
        }
        if failed && !self.failed.get() {
            self.shake.set(Some(now));
        }
        self.failed.set(failed);
        match (busy, self.busy.get()) {
            (true, None) => self.busy.set(Some(now)),
            (false, Some(_)) => self.busy.set(None),
            _ => {}
        }
    }

    pub fn frame(&self) -> Frame {
        if !self.enabled.get() {
            return Frame {
                opacity: 1.,
                rise: 0.,
                stage_opacity: 1.,
                stage_rise: 0.,
                stage: 1.,
                shake: 0.,
                // A still frame still shows that the system is working.
                spinner: self.busy.get().map(|_| -std::f32::consts::FRAC_PI_4),
                rest: self.rest_progress(self.now()).0,
                clear: 0.,
                typed: 1.,
                caret: true,
            };
        }
        let now = self.now();
        let reduced = self.reduced.get();
        let since =
            |start: Option<Instant>| start.map(|start| now.saturating_duration_since(start));
        let progress = |start: Option<Instant>, length: Duration| {
            since(start).map_or(1., |elapsed| {
                (elapsed.as_secs_f32() / length.as_secs_f32()).clamp(0., 1.)
            })
        };
        let entrance = ease_out_cubic(progress(self.entered.get(), ENTRANCE));
        let stage = ease_out_cubic(progress(self.stage.get().map(|(_, at)| at), STAGE));
        let shake = progress(self.shake.get(), SHAKE);
        let left = self
            .left
            .get()
            .map_or(0., |at| ease_out_cubic(progress(Some(at), LEAVE)));
        let typed = self.input.get().filter(|input| input.grew && !reduced);
        Frame {
            opacity: if reduced {
                1.
            } else {
                // The content leaves before the picture has fully cleared.
                entrance * (1. - left * 1.4).max(0.)
            },
            rise: if reduced {
                0.
            } else {
                (1. - entrance) * 22. - left * 14.
            },
            clear: if reduced {
                0.
            } else {
                (1. - entrance).max(left)
            },
            typed: typed.map_or(1., |input| {
                // Visible from its first frame, so the caret never leads a gap.
                0.6 + 0.4 * ease_out_back(progress(Some(input.changed), TYPED))
            }),
            caret: self.caret(now),
            // A new step starts partly visible. Between two cards, the card
            // itself stays (see `SessionView::carry_card`).
            stage_opacity: if reduced { 1. } else { 0.35 + 0.65 * stage },
            stage: if reduced { 1. } else { stage },
            stage_rise: if reduced { 0. } else { (1. - stage) * 12. },
            shake: if reduced || shake >= 1. {
                0.
            } else {
                13. * (shake * std::f32::consts::TAU * 3.).sin() * (1. - shake).powi(2)
            },
            spinner: since(self.busy.get())
                .map(|elapsed| elapsed.as_secs_f32() / SPINNER_TURN * std::f32::consts::TAU),
            rest: self.rest_progress(now).0,
        }
    }

    /// Whether another frame would differ from this one.
    pub fn animating(&self) -> bool {
        if !self.enabled.get() {
            return false;
        }
        if self.reduced.get() {
            // Only the spinner still moves.
            return self.busy.get().is_some();
        }
        let now = self.now();
        let running = |start: Option<Instant>, length: Duration| {
            start.is_some_and(|start| now.saturating_duration_since(start) < length)
        };
        running(self.entered.get(), ENTRANCE)
            || running(self.stage.get().map(|(_, at)| at), STAGE)
            || running(self.shake.get(), SHAKE)
            || running(self.left.get(), LEAVE)
            || running(
                self.input
                    .get()
                    .filter(|input| input.grew)
                    .map(|input| input.changed),
                TYPED,
            )
            || self.busy.get().is_some()
            || self.rest_progress(now).1
    }

    /// A key that changes with every distinct animated frame.
    pub fn revision(&self) -> u64 {
        if self.animating() {
            self.now()
                .saturating_duration_since(self.entered.get().unwrap_or_else(|| self.now()))
                .as_millis() as u64
                | 1 << 63
        } else {
            u64::from(self.caret(self.now()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_start_on_transitions_and_settle() {
        let motion = Motion::default();
        let start = Instant::now();
        motion.set_clock(Some(start));
        motion.observe(1, false, false);
        assert_eq!(motion.frame().opacity, 1., "disabled motion is settled");
        motion.enable();
        motion.observe(1, false, false);
        let first = motion.frame();
        assert_eq!(first.opacity, 0.);
        assert!(first.rise > 20.);
        assert_eq!(
            first.stage_opacity, 1.,
            "the first step arrives with the entrance"
        );
        motion.set_clock(Some(start + Duration::from_secs(1)));
        assert!(!motion.animating());
        assert_eq!(motion.frame().opacity, 1.);
        // A failure shakes once; staying failed does not shake again.
        motion.observe(1, true, false);
        motion.set_clock(Some(start + Duration::from_millis(1060)));
        assert!(motion.frame().shake.abs() > 1.);
        motion.observe(1, true, false);
        motion.set_clock(Some(start + Duration::from_secs(2)));
        assert_eq!(motion.frame().shake, 0.);
        // A new step fades in.
        motion.observe(2, true, false);
        assert!(motion.frame().stage_opacity < 0.4);
        // Waiting turns a spinner until the answer arrives.
        motion.observe(2, false, true);
        motion.set_clock(Some(start + Duration::from_millis(2500)));
        assert!(motion.frame().spinner.is_some());
        assert!(motion.animating());
        motion.observe(2, false, false);
        motion.set_clock(Some(start + Duration::from_secs(3)));
        assert!(!motion.animating());
    }

    #[test]
    fn reduced_motion_keeps_state_feedback_without_movement() {
        let motion = Motion::default();
        let start = Instant::now();
        motion.enable();
        motion.set_reduced(true);
        motion.set_clock(Some(start));
        motion.observe(1, false, false);
        motion.observe(1, true, false);
        motion.set_clock(Some(start + Duration::from_millis(100)));
        let frame = motion.frame();
        assert_eq!((frame.opacity, frame.rise, frame.shake), (1., 0., 0.));
        motion.observe_rest(true);
        motion.observe_rest(false);
        assert_eq!(motion.frame().rest, 0., "reduced motion wakes at once");
    }

    #[test]
    fn typing_springs_in_then_the_caret_blinks_until_it_is_left_alone() {
        let motion = Motion::default();
        let start = Instant::now();
        let at = |ms| motion.set_clock(Some(start + Duration::from_millis(ms)));
        at(0);
        motion.enable();
        motion.observe(1, false, false);
        at(1000);
        motion.observe_input(Some((1, 0)));
        assert!(!motion.animating(), "an empty field alone does not animate");
        motion.observe_input(Some((2, 1)));
        assert!(motion.frame().typed < 0.7 && motion.animating());
        at(1200);
        assert!(motion.frame().typed == 1. && !motion.animating());
        assert!(motion.frame().caret);
        let shown = motion.revision();
        at(1600);
        assert!(!motion.frame().caret);
        assert_ne!(motion.revision(), shown);
        assert_eq!(
            motion.next_blink(),
            Some(start + Duration::from_millis(2060))
        );
        at(20_000);
        assert!(motion.frame().caret && motion.next_blink().is_none());
    }

    #[test]
    fn an_accepted_surface_gives_way_unless_motion_is_reduced() {
        let motion = Motion::default();
        let start = Instant::now();
        motion.set_clock(Some(start));
        assert_eq!(
            motion.leave(),
            Duration::ZERO,
            "a still surface leaves at once"
        );
        motion.enable();
        motion.observe(1, false, false);
        motion.set_clock(Some(start + Duration::from_secs(1)));
        let length = motion.leave();
        assert!(motion.animating() && motion.frame().clear == 0.);
        motion.set_clock(Some(start + Duration::from_secs(1) + length));
        let frame = motion.frame();
        assert_eq!((frame.opacity, frame.clear), (0., 1.));
        motion.set_reduced(true);
        assert_eq!(motion.leave(), Duration::ZERO);
    }

    #[test]
    fn resting_starts_settled_then_wakes_quickly_and_settles_slowly() {
        let motion = Motion::default();
        let start = Instant::now();
        motion.set_clock(Some(start));
        motion.enable();
        motion.observe_rest(true);
        assert_eq!(motion.frame().rest, 1., "a lock screen opens resting");
        motion.observe_rest(false);
        motion.set_clock(Some(start + Duration::from_millis(150)));
        let waking = motion.frame().rest;
        assert!(waking > 0. && waking < 0.5, "{waking}");
        motion.set_clock(Some(start + Duration::from_millis(400)));
        assert_eq!(motion.frame().rest, 0.);
        motion.observe_rest(true);
        motion.set_clock(Some(start + Duration::from_millis(550)));
        assert!(motion.frame().rest < 0.6);
        assert!(motion.animating());
        motion.set_clock(Some(start + Duration::from_millis(900)));
        assert_eq!(motion.frame().rest, 1.);
        assert!(!motion.animating());
    }
}
