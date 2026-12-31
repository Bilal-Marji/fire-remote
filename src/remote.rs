//! The remote's buttons and the report format sent by the FireRemoteFix driver.

/// Vendor and product of every supported remote. The driver's setup file must list the same ones.
pub const REMOTES: [(u16, u16); 1] = [(0x0171, 0x042F)];

/// Whether an input device path belongs to a supported remote.
pub fn is_supported(path: &str) -> bool {
    let path = path.to_ascii_uppercase();
    REMOTES.iter().any(|(v, p)| path.contains(&format!("VID&02{v:04X}_PID&{p:04X}")))
}

pub struct Button {
    pub code: u32,
    /// Key used in config.json.
    pub id: &'static str,
    pub name: &'static str,
    pub default: &'static str,
}

const fn b(code: u32, id: &'static str, name: &'static str, default: &'static str) -> Button {
    Button { code, id, name, default }
}

pub const BUTTONS: [Button; 21] = [
    b(0x01_66, "power", "Power", "Nothing"),
    b(0x02_0221, "alexa", "Alexa (mic)", "Voice typing"),
    b(0x01_52, "up", "Up", "Up arrow"),
    b(0x01_51, "down", "Down", "Down arrow"),
    b(0x01_50, "left", "Left", "Left arrow"),
    b(0x01_4F, "right", "Right", "Right arrow"),
    b(0x01_58, "center", "Center", "Enter"),
    b(0x01_F1, "back", "Back", "Browser back"),
    b(0x02_0223, "home", "Home", "Show desktop"),
    b(0x02_0040, "menu", "Menu", "Fullscreen (F)"),
    b(0x02_00B4, "rewind", "Rewind", "Left arrow"),
    b(0x02_00CD, "play", "Play / pause", "Play / pause"),
    b(0x02_00B3, "forward", "Fast forward", "Right arrow"),
    b(0x02_00E9, "volup", "Volume up", "Volume up"),
    b(0x02_00EA, "voldown", "Volume down", "Volume down"),
    b(0x02_00E2, "mute", "Mute", "Mute"),
    b(0x02_008D, "guide", "Channel / guide", "Mouse mode"),
    b(0xA1, "app1", "App: top left", "open https://www.primevideo.com"),
    b(0xA2, "app2", "App: top right", "open https://www.netflix.com"),
    b(0xA3, "app3", "App: bottom left", "open https://www.disneyplus.com"),
    b(0xA4, "app4", "App: bottom right", "open https://music.amazon.com"),
];

pub fn index_of(code: u32) -> Option<usize> {
    BUTTONS.iter().position(|b| b.code == code)
}

/// `None`: not a button report. `Some(0)`: released. Otherwise the button code.
/// The driver sends `EF 01 kk 00` for keys, `EF 02 lo hi` for media keys and `EF A1..A4` for app buttons.
pub fn decode(r: &[u8]) -> Option<u32> {
    if r.len() < 4 || r[0] != 0xEF {
        return None;
    }
    Some(match r[1] {
        0 => 0,
        1 => 0x0100 | r[2] as u32,
        2 => 0x02_0000 | (r[3] as u32) << 8 | r[2] as u32,
        app => app as u32,
    })
}

/// The second key held down at the same time, or 0. The Rust driver puts it in the last byte.
pub fn second(r: &[u8]) -> u32 {
    match r { [0xEF, 1, _, key, ..] if *key != 0 => 0x0100 | *key as u32, _ => 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_decodes() {
        // Bytes recorded from a real remote (VID 0171, PID 042F).
        let seen: [([u8; 4], &str); 21] = [
            ([0xEF, 1, 0x52, 0], "up"), ([0xEF, 1, 0x51, 0], "down"), ([0xEF, 1, 0x50, 0], "left"), ([0xEF, 1, 0x4F, 0], "right"),
            ([0xEF, 1, 0x58, 0], "center"), ([0xEF, 1, 0xF1, 0], "back"), ([0xEF, 1, 0x66, 0], "power"), ([0xEF, 2, 0x23, 2], "home"),
            ([0xEF, 2, 0x40, 0], "menu"), ([0xEF, 2, 0xB4, 0], "rewind"), ([0xEF, 2, 0xCD, 0], "play"), ([0xEF, 2, 0xB3, 0], "forward"),
            ([0xEF, 2, 0xE9, 0], "volup"), ([0xEF, 2, 0xEA, 0], "voldown"), ([0xEF, 2, 0xE2, 0], "mute"), ([0xEF, 2, 0x21, 2], "alexa"), ([0xEF, 2, 0x8D, 0], "guide"),
            ([0xEF, 0xA1, 0, 0], "app1"), ([0xEF, 0xA2, 0, 0], "app2"), ([0xEF, 0xA3, 0, 0], "app3"), ([0xEF, 0xA4, 0, 0], "app4"),
        ];
        for (bytes, id) in seen {
            assert_eq!(BUTTONS[index_of(decode(&bytes).unwrap()).unwrap()].id, id);
        }
    }

    #[test]
    fn supports_what_the_setup_file_lists() {
        let inf = include_str!("../driver/package/FireRemoteFix.inf");
        let listed: Vec<_> = inf.lines().filter(|l| l.contains("= Fix, BTHLEDevice")).collect();
        assert_eq!(listed.len(), REMOTES.len());
        assert!(listed.iter().all(|l| is_supported(l)), "{listed:?}");
        assert!(!is_supported(r"\\?\HID#VID&020171_PID&0430"));
    }

    #[test]
    fn other_reports_are_ignored() {
        assert_eq!(decode(&[0xEF, 0, 0, 0]), Some(0));
        assert_eq!(decode(&[0xF0, 1, 2, 3]), None);
        assert_eq!(decode(&[0xEF, 1]), None);
        assert_eq!([second(&[0xEF, 1, 0x52, 0x4F]), second(&[0xEF, 1, 0x52, 0]), second(&[0xEF, 2, 0x23, 2]), second(&[])], [0x01_4F, 0, 0, 0]);
    }
}
