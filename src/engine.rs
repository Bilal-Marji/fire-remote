//! Press, hold and release timing. Knows nothing about Windows, so it can be tested.
use crate::actions::Action;

pub const FIRST_REPEAT_MS: u64 = 400;
pub const REPEAT_MS: u64 = 90;
/// How often a held key or the moving pointer is looked after.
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
    /// Key repeats sent during this press.
    sent: u64,
    /// Button, time and count of the latest quick taps.
    taps: (u32, u64, u64),
}

/// Taps closer together than this count as quick.
const QUICK_MS: u64 = 400;

/// Distance after holding an arrow for `ms`: a short pause, then speeding up from 200 to 1500 pixels a second.
fn travel(ms: u64) -> i32 {
    let t = ms.saturating_sub(150) as f64 / 1000.0;
    let ramp = t.min(1.0);
    TAP + (200.0 * ramp + 650.0 * ramp * ramp + 1500.0 * (t - ramp)) as i32
}

/// How far to go each way, to cover `distance` at 45 degrees.
pub fn diagonal(distance: i32) -> i32 { (distance as f64 * std::f64::consts::FRAC_1_SQRT_2).round() as i32 }

pub fn first_delay(action: &Action) -> u64 { if !matches!(action, Action::Scroll(_)) { GLIDE_MS } else { FIRST_REPEAT_MS } }
pub fn next_delay(action: &Action) -> u64 { if !matches!(action, Action::Scroll(_)) { GLIDE_MS } else { REPEAT_MS } }

impl Engine {
    /// Returns true when this report is a new press.
    pub fn report(&mut self, code: u32) -> bool {
        if code == self.held { return false; }
        self.held = code;
        self.repeating = None;
        self.moved = TAP;
        self.sent = 0;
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
        let (from, to) = (self.moved, travel((now + GIVE_UP_MS).saturating_sub(end)).max(self.moved));
        self.moved = to;
        // Moving both ways at once covers more ground, so each way gets less. Same speed in every direction.
        if self.is_diagonal() { diagonal(to) - diagonal(from) } else { to - from }
    }
    fn is_diagonal(&self) -> bool { matches!(self.repeating, Some((Action::Move(x, y), _)) if x != 0 && y != 0) }
    /// The pointer is already moving and the arrows held changed: turn, and keep the speed. False if it wasn't moving.
    pub fn steer(&mut self, code: u32, to: &Action) -> bool {
        match (&mut self.repeating, to) {
            (Some((now @ Action::Move(..), _)), Action::Move(..)) if self.held != 0 && code != 0 => { *now = to.clone(); self.held = code; true }
            _ => false,
        }
    }
    /// How many steps this press of a volume button is worth. The remote reports volume buttons as released
    /// at once, so holding them can't be seen. Quick taps count for more instead: 1, 2, 3, then 4 steps each.
    pub fn volume_steps(&mut self, now: u64) -> u64 {
        let (button, last, count) = self.taps;
        let count = if button == self.held && now.saturating_sub(last) <= QUICK_MS { count + 1 } else { 1 };
        self.taps = (self.held, now, count);
        count.min(4)
    }
    pub fn held(&self) -> u32 { self.held }
    /// How many key repeats to send now, for a keyboard that waits `delay` ms and then repeats every `every` ms.
    pub fn repeats_due(&mut self, now: u64, delay: u64, every: f64) -> u64 {
        let Some((_, end)) = self.repeating else { return 0 };
        let held = (now + GIVE_UP_MS).saturating_sub(end);
        let total = if held < delay { 0 } else { 1 + ((held - delay) as f64 / every) as u64 };
        let due = total.saturating_sub(self.sent);
        self.sent = total.max(self.sent);
        due.min(3) // after a hiccup, don't catch up in one jump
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
    fn turning_keeps_the_speed() {
        let mut e = Engine::default();
        e.report(1);
        e.hold(Action::Move(0, -1), 0);
        let mut up = 0;
        for t in (0..=1000).step_by(10) { up += e.glide(t); }
        assert!(e.steer(1, &Action::Move(1, -1)), "a second arrow joins");
        let (mut each, straight) = (0, travel(2000) - travel(1000));
        for t in (1010..=2000).step_by(10) { each += e.glide(t); }
        assert_eq!(up, travel(1000) - TAP);
        assert!((f64::from(each).hypot(f64::from(each)) - f64::from(straight)).abs() < 3.0, "{each} each way, {straight} straight");
        assert!(e.steer(2, &Action::Move(1, 0)), "the first arrow is let go");
        assert!(!e.report(2), "which is not a new press");
        assert!(!e.report(0) && !e.steer(1, &Action::Move(1, 0)), "after letting go of both, nothing is moving");
    }

    #[test]
    fn held_keys_repeat_like_a_keyboard() {
        for step in [1, 16, 31] {
            let mut e = Engine::default();
            e.report(1);
            e.hold(parse("Volume up").unwrap(), 0);
            let sent: Vec<u64> = (0..=1500u64).step_by(step).map(|t| e.repeats_due(t, 500, 1000.0 / 30.0)).collect();
            assert_eq!(sent.iter().take(499 / step).sum::<u64>(), 0, "nothing before the delay");
            let total: u64 = sent.iter().sum();
            assert!((30..=31).contains(&total), "30 a second, whatever the timer does: {total}");
        }
    }

    #[test]
    fn quick_volume_taps_go_further() {
        let mut e = Engine::default();
        let mut tap = |code, at| { e.report(code); let n = e.volume_steps(at); e.report(0); n };
        assert_eq!([0, 200, 400, 600, 800, 1000].map(|t| tap(1, t)), [1, 2, 3, 4, 4, 4]);
        assert_eq!(tap(1, 1401), 1, "a pause starts over");
        assert_eq!(tap(1, 1600), 2);
        assert_eq!(tap(2, 1700), 1, "so does the other button");
        assert_eq!(tap(1, 1800), 1);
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
