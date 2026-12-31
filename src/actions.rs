//! Turns the text a person picks or types into something the app can do.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Nothing,
    Open(String),
    /// Virtual-key codes, pressed in order and released in reverse.
    Keys(Vec<u16>),
    Click(Mouse),
    /// Start Windows Voice access, or wake it / put it to sleep.
    VoiceControl,
    /// Windows voice typing, through the remote's own microphone if VB-CABLE is installed.
    VoiceTyping,
    /// Switch the arrows between their normal job and moving the pointer.
    MouseMode,
    /// Move the pointer: right/left and down/up, each -1, 0 or 1.
    Move(i8, i8),
    /// Turn the wheel: 1 is up, -1 is down.
    Scroll(i8),
}

/// What a button does while mouse mode is on. `None`: the same as always.
pub fn in_mouse_mode(button: &str) -> Option<Action> {
    Some(match button {
        "up" => Action::Move(0, -1),
        "down" => Action::Move(0, 1),
        "left" => Action::Move(-1, 0),
        "right" => Action::Move(1, 0),
        "center" => Action::Click(Mouse::Left),
        "rewind" => Action::Scroll(1),
        "forward" => Action::Scroll(-1),
        _ => return None,
    })
}

/// Where two buttons held together move the pointer: diagonally for two neighbouring arrows. Otherwise the first decides.
pub fn both(first: Option<Action>, second: Option<Action>) -> Option<Action> {
    match (&first, &second) {
        (Some(Action::Move(x, y)), Some(Action::Move(dx, dy))) if x * dx + y * dy == 0 => Some(Action::Move(x + dx, y + dy)),
        _ => first,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse { Left, Right, Middle }

impl Action {
    /// Holding the button repeats only things that make sense to repeat.
    pub fn repeats(&self) -> bool {
        matches!(self, Action::Move(..) | Action::Scroll(_)) || matches!(self, Action::Keys(k) if k.len() == 1 && matches!(k[0], 0x25..=0x28 | 0xAE | 0xAF | 0x21 | 0x22 | 0x08))
    }
}

/// Name shown in the list, and what it means.
pub const PRESETS: &[(&str, &str)] = &[
    ("Nothing", ""), ("Volume up", "volume_up"), ("Volume down", "volume_down"), ("Mute", "volume_mute"), ("Play / pause", "play_pause"),
    ("Next track", "next_track"), ("Previous track", "prev_track"), ("Fullscreen (F)", "f"), ("Fullscreen (F11)", "f11"), ("Escape", "esc"),
    ("Space", "space"), ("Enter", "enter"), ("Up arrow", "up"), ("Down arrow", "down"), ("Left arrow", "left"), ("Right arrow", "right"),
    ("Browser back", "alt+left"), ("Next tab", "ctrl+tab"), ("Previous tab", "ctrl+shift+tab"), ("Close tab", "ctrl+w"),
    ("Switch window", "alt+tab"), ("Show desktop", "win+d"), ("Captions (C)", "c"), ("Windows key", "win"), ("Left click", "left_click"),
    ("Right click", "right_click"), ("Middle click", "middle_click"), ("Voice typing", "voice_typing"),
    ("Mouse mode", "mouse_mode"),
];

const ALIASES: &[(&str, &str)] = &[
    ("next", "next_track"), ("previous", "prev_track"), ("prev", "prev_track"), ("windows", "win"), ("start menu", "win"),
    ("escape key", "esc"), ("vol up", "volume_up"), ("vol down", "volume_down"), ("fullscreen", "f"),
    ("voice control", "voice_control"), // no longer in the list, but older layouts can have it
];

const KEYS: &[(&str, u16)] = &[
    ("ctrl", 0x11), ("control", 0x11), ("shift", 0x10), ("alt", 0x12), ("win", 0x5B), ("enter", 0x0D), ("space", 0x20), ("esc", 0x1B),
    ("escape", 0x1B), ("tab", 0x09), ("backspace", 0x08), ("delete", 0x2E), ("insert", 0x2D), ("home", 0x24), ("end", 0x23), ("pageup", 0x21),
    ("pagedown", 0x22), ("up", 0x26), ("down", 0x28), ("left", 0x25), ("right", 0x27), ("volume_mute", 0xAD), ("volume_down", 0xAE),
    ("volume_up", 0xAF), ("next_track", 0xB0), ("prev_track", 0xB1), ("stop", 0xB2), ("play_pause", 0xB3), ("browser_back", 0xA6),
    ("browser_forward", 0xA7), ("refresh", 0xA8), ("comma", 0xBC), ("period", 0xBE), ("minus", 0xBD), ("equals", 0xBB), ("slash", 0xBF),
    ("printscreen", 0x2C),
];

fn key(name: &str) -> Option<u16> {
    if let Some(&(_, vk)) = KEYS.iter().find(|(n, _)| *n == name) {
        return Some(vk);
    }
    match name.as_bytes() {
        [c] if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase() as u16),
        [b'f', rest @ ..] if !rest.is_empty() && rest.iter().all(u8::is_ascii_digit) => {
            name[1..].parse::<u16>().ok().filter(|n| (1..=24).contains(n)).map(|n| 0x6F + n)
        }
        _ => None,
    }
}

fn starts_with(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(prefix))
}

pub fn parse(input: &str) -> Result<Action, String> {
    let mut text = input.trim();
    for table in [PRESETS, ALIASES] {
        if let Some(&(_, meaning)) = table.iter().find(|(n, _)| n.eq_ignore_ascii_case(text)) {
            text = meaning;
            break;
        }
    }
    if starts_with(text, "open ") {
        let target = text[5..].trim().trim_matches('"');
        return if target.is_empty() { Err("add a website or file after \"open\"".into()) } else { Ok(Action::Open(target.into())) };
    }
    if starts_with(text, "https://") || starts_with(text, "http://") {
        return Ok(Action::Open(text.into()));
    }
    match text.to_ascii_lowercase().as_str() {
        "" => Ok(Action::Nothing),
        "left_click" => Ok(Action::Click(Mouse::Left)),
        "right_click" => Ok(Action::Click(Mouse::Right)),
        "middle_click" => Ok(Action::Click(Mouse::Middle)),
        "voice_control" => Ok(Action::VoiceControl),
        "voice_typing" => Ok(Action::VoiceTyping),
        "mouse_mode" => Ok(Action::MouseMode),
        combo => combo.split('+').map(str::trim).map(|k| key(k).ok_or_else(|| format!("don't know the key \"{k}\""))).collect::<Result<_, _>>().map(Action::Keys),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_and_defaults_parse() {
        for (name, _) in PRESETS { assert!(parse(name).is_ok(), "{name}"); }
        for b in &crate::remote::BUTTONS { assert!(parse(b.default).is_ok(), "{}", b.default); }
    }

    #[test]
    fn typed_actions() {
        assert_eq!(parse("Ctrl + Shift+T"), Ok(Action::Keys(vec![0x11, 0x10, 0x54])));
        assert_eq!(parse("https://x.com"), Ok(Action::Open("https://x.com".into())));
        assert_eq!(parse(r#"open "C:\a b.exe""#), Ok(Action::Open(r"C:\a b.exe".into())));
        assert_eq!(parse("RIGHT CLICK"), Ok(Action::Click(Mouse::Right)));
        assert_eq!(parse("previous"), parse("Previous track"));
        assert_eq!(parse("f24"), Ok(Action::Keys(vec![0x87])));
        assert_eq!(parse(""), Ok(Action::Nothing));
        assert_eq!(parse("Voice control"), Ok(Action::VoiceControl), "from a 2.0 layout");
    }

    #[test]
    fn mistakes_are_explained() {
        assert!(parse("ctrl+banana").unwrap_err().contains("banana"));
        for bad in ["open ", "??", "f25", "f0", "ctrl+", "é", "naïve key"] { assert!(parse(bad).is_err(), "{bad}"); }
    }

    #[test]
    fn mouse_mode_changes_only_the_navigation_buttons() {
        let changed: Vec<&str> = crate::remote::BUTTONS.iter().map(|b| b.id).filter(|id| in_mouse_mode(id).is_some()).collect();
        assert_eq!(changed, ["up", "down", "left", "right", "center", "rewind", "forward"]);
        assert_eq!(parse("Mouse mode"), Ok(Action::MouseMode));
        assert!(!Action::MouseMode.repeats());
        assert!(!in_mouse_mode("center").unwrap().repeats());
    }

    #[test]
    fn two_arrows_go_diagonally() {
        let go = |a, b| both(in_mouse_mode(a), in_mouse_mode(b));
        assert_eq!([go("up", "right"), go("right", "up")], [Some(Action::Move(1, -1)), Some(Action::Move(1, -1))]);
        assert_eq!(go("down", "left"), Some(Action::Move(-1, 1)));
        assert_eq!(go("up", "down"), in_mouse_mode("up"), "opposite arrows");
        assert_eq!(go("up", "center"), in_mouse_mode("up"));
        assert_eq!(go("center", "up"), in_mouse_mode("center"));
        assert_eq!(go("menu", "up"), None);
    }

    #[test]
    fn only_simple_keys_repeat() {
        assert!(parse("Volume up").unwrap().repeats());
        assert!(!parse("Mute").unwrap().repeats());
        assert!(!parse("alt+left").unwrap().repeats());
    }
}
