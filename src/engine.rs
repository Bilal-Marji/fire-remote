//! Press, hold and release timing. Knows nothing about Windows, so it can be tested.
use crate::actions::Action;

pub const FIRST_REPEAT_MS: u64 = 400;
pub const REPEAT_MS: u64 = 90;
/// If the release never arrives (remote out of range), stop repeating anyway.
const GIVE_UP_MS: u64 = 15_000;

#[derive(Default)]
pub struct Engine {
    held: u32,
    repeating: Option<(Action, u64)>,
}

impl Engine {
    /// Returns true when this report is a new press.
    pub fn report(&mut self, code: u32) -> bool {
        if code == self.held { return false; }
        self.held = code;
        self.repeating = None;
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
    fn switching_buttons_without_a_release() {
        let mut e = Engine::default();
        e.report(1);
        e.hold(parse("Volume up").unwrap(), 0);
        assert!(e.report(2));
        assert!(e.tick(400).is_none());
    }
}
