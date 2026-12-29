//! Press, hold and release timing. Knows nothing about Windows, so it can be tested.
use crate::actions::Action;

pub const FIRST_REPEAT_MS: u64 = 400;
pub const REPEAT_MS: u64 = 90;
/// How often the pointer moves while an arrow is held in mouse mode.
pub const GLIDE_MS: u64 = 15;
/// How far one tap moves the pointer. Distances are in pixels on a 1080p screen.
pub const TAP: i32 = 12;
/// If the release never arrives (remote out of range), stop repeating anyway.
const GIVE_UP_MS: u64 = 15_000;

#[derive(Default)]
pub struct Engine {
    held: u32,
    repeating: Option<(Action, u64)>,
    /// How far the pointer has moved during this press.
    moved: i32,
}

/// Distance after holding an arrow for `ms`: a short pause, then speeding up from 200 to 1500 pixels a second.
fn travel(ms: u64) -> i32 {
    let t = ms.saturating_sub(150) as f64 / 1000.0;
    let ramp = t.min(1.0);
    TAP + (200.0 * ramp + 650.0 * ramp * ramp + 1500.0 * (t - ramp)) as i32
}

pub fn first_delay(action: &Action) -> u64 { if matches!(action, Action::Move(..)) { GLIDE_MS } else { FIRST_REPEAT_MS } }
pub fn next_delay(action: &Action) -> u64 { if matches!(action, Action::Move(..)) { GLIDE_MS } else { REPEAT_MS } }

impl Engine {
    /// Returns true when this report is a new press.
    pub fn report(&mut self, code: u32) -> bool {
        if code == self.held { return false; }
        self.held = code;
        self.repeating = None;
        self.moved = TAP;
        code != 0
    }
    /// Call after an action ran successfully. Returns true if a repeat timer is needed.
    pub fn hold(&mut self, action: Action, now: u64) -> bool {
        if self.held != 0 && action.repeats() { self.repeating = Some((action, now + GIVE_UP_MS)); }
        self.repeating.is_some()
    }
    /// Timer fired. `None` means the timer should stop.
    pub fn tick(&mut self, now: u64) -> Option<Action> {
        if self.repeating.as_ref().is_some_and(|(_, end)| now >= *end) { self.repeating = None; }
        self.repeating.as_ref().map(|(a, _)| a.clone())
    }
    /// How far to move the pointer now, to be where this press should have taken it.
    pub fn glide(&mut self, now: u64) -> i32 {
        let Some((_, end)) = self.repeating else { return 0 };
        let step = travel((now + GIVE_UP_MS).saturating_sub(end)) - self.moved;
        self.moved += step;
        step
    }
    pub fn reset(&mut self) { *self = Self::default(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::parse;

    #[test]
    fn tap_hold_release() {
        let mut e = Engine::default();
        assert!(e.report(1));
        assert!(!e.report(1), "a repeated report is not a new press");
        assert!(e.hold(parse("Volume up").unwrap(), 0));
        assert!(e.tick(400).is_some());
        assert!(!e.report(0));
        assert!(e.tick(500).is_none(), "release stops the repeat");
    }

    #[test]
    fn one_shot_actions_do_not_repeat() {
        let mut e = Engine::default();
        e.report(2);
        assert!(!e.hold(parse("Mute").unwrap(), 0));
        assert!(e.tick(5000).is_none());
    }

    #[test]
    fn lost_release_gives_up() {
        let mut e = Engine::default();
        e.report(1);
        e.hold(parse("Volume up").unwrap(), 0);
        assert!(e.tick(14_999).is_some());
        assert!(e.tick(15_000).is_none());
    }

    #[test]
    fn pointer_nudges_then_speeds_up() {
        let hold = |every: usize| {
            let mut e = Engine::default();
            e.report(1);
            assert!(e.hold(Action::Move(1, 0), 1000));
            let mut at = vec![TAP];
            for t in (1000..=3150).step_by(every) { let d = e.glide(t); assert!(d >= 0); at.push(at.last().unwrap() + d); }
            (at[100 / every], *at.last().unwrap())
        };
        assert_eq!(hold(10), (TAP, TAP + 2350), "a tap is one nudge, and 2 seconds crosses a 1080p screen");
        assert_eq!(hold(50), hold(10), "a slow timer covers the same distance");
    }

    #[test]
    fn switching_buttons_without_a_release() {
        let mut e = Engine::default();
        e.report(1);
        e.hold(parse("Volume up").unwrap(), 0);
        assert!(e.report(2));
        assert!(e.tick(400).is_none());
    }
}
