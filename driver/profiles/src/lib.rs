//! What Fire Remote knows about each remote. Supporting another one means adding a [`Profile`] to
//! [`PROFILES`] and its hardware ID to the setup file.

/// Everything the driver needs to know about one model.
#[derive(Debug)]
pub struct Profile {
    pub name: &'static str,
    pub vendor: u16,
    pub product: u16,
    /// Mistakes to correct in the remote's description of itself.
    pub patches: &'static [Patch],
    /// Button reports to hand to the app instead of Windows.
    pub buttons: &'static [Buttons],
    /// The same, for remotes that use one bit per button.
    pub bits: &'static [Bits],
    /// The remote's own report that carries them. Windows ignores it, so only the app reacts.
    pub app_report: u8,
}

/// Changes one byte in the description, but only if `find` is in it exactly once.
#[derive(Debug)]
pub struct Patch {
    pub find: &'static [u8],
    /// Which byte of `find` to change.
    pub at: usize,
    pub to: u8,
}

/// A report that lists the pressed buttons as `slots` numbers of `width` bytes, 0 meaning none.
#[derive(Debug)]
pub struct Buttons {
    pub report: u8,
    /// How many bytes come before the list, not counting the report number.
    pub skip: usize,
    pub slots: usize,
    /// 1 or 2.
    pub width: usize,
    /// Tells the app which kind of button number this is.
    pub kind: u8,
}

/// A run of buttons in a report that are one bit each, lowest bit first.
#[derive(Debug)]
pub struct Bits {
    pub report: u8,
    /// How many bits come before the first button, not counting the report number.
    pub skip: usize,
    /// The number of each button, in order.
    pub codes: &'static [u16],
    /// Tells the app which kind of button number this is.
    pub kind: u8,
}

/// `kind` for keyboard keys.
pub const KEYBOARD: u8 = 1;
/// `kind` for media keys.
pub const MEDIA: u8 = 2;

pub static PROFILES: &[Profile] = &[Profile {
    name: "Amazon Fire TV remote",
    vendor: 0x0171,
    product: 0x042F,
    patches: &[Patch {
        find: &[
            0x06, 0xFF, 0x00, 0x09, 0x00, 0xA1, 0x01, // vendor collection
            0x85, 0xF0, 0x95, 0x50, 0x75, 0x08, 0x15, 0x00, 0x25, 0xFF, // report F0
            0x81, 0x00, // Input with no usage, so Windows rejects the whole description
            0x85, 0xF1,
        ],
        at: 18, // the 00 after 81: marks the field "constant"
        to: 0x01,
    }],
    buttons: &[
        Buttons {
            report: 0x01,
            skip: 0,
            slots: 3,
            width: 1,
            kind: KEYBOARD,
        },
        Buttons {
            report: 0x02,
            skip: 0,
            slots: 2,
            width: 2,
            kind: MEDIA,
        },
    ],
    bits: &[],
    app_report: 0xEF,
}];

impl Profile {
    /// The profile for a device with these hardware IDs.
    pub fn find<'a>(ids: impl IntoIterator<Item = &'a str>) -> Option<&'static Self> {
        ids.into_iter().find_map(|id| {
            let (vendor, product) = vendor_product(id)?;
            PROFILES
                .iter()
                .find(|p| (p.vendor, p.product) == (vendor, product))
        })
    }

    /// For when Windows won't say what the device is. The setup file only matches remotes that have a
    /// profile, so if there is just one profile, that must be it.
    pub fn if_only_one() -> Option<&'static Self> {
        match PROFILES {
            [only] => Some(only),
            _ => None,
        }
    }

    /// Applies every patch that fits. Returns whether anything changed.
    pub fn fix_description(&self, description: &mut [u8]) -> bool {
        let mut changed = false;
        for patch in self.patches {
            let mut hits = description
                .windows(patch.find.len())
                .enumerate()
                .filter(|(_, w)| *w == patch.find);
            if let (Some((start, _)), None) = (hits.next(), hits.next()) {
                description[start + patch.at] = patch.to;
                changed = true;
            }
        }
        changed
    }

    /// The app report that replaces a button report, or `None` to leave the report alone. If several
    /// buttons are down, the app gets the first one: lists before bits, in the order given here.
    /// From a list of keyboard keys it also gets the second one, in the last byte.
    pub fn route(&self, report: &[u8]) -> Option<[u8; 4]> {
        let (id, data) = report.split_first()?;
        let mut pressed = None;
        let mut known = false;
        for b in self.buttons.iter().filter(|b| b.report == *id) {
            known = true;
            let mut slots = data
                .get(b.skip..b.skip + b.slots * b.width)?
                .chunks_exact(b.width)
                .filter(|slot| slot.iter().any(|n| *n != 0));
            let first = slots.next();
            // Keyboard numbers fit in one byte, which leaves room for a second key.
            let second = slots.next().filter(|_| b.kind == KEYBOARD && b.width == 1);
            let number = first.map(|n| {
                let last = n.get(1).or(second.map(|s| &s[0]));
                [b.kind, n[0], last.copied().unwrap_or(0)]
            });
            pressed = pressed.or(number);
        }
        for b in self.bits.iter().filter(|b| b.report == *id) {
            known = true;
            for (bit, code) in (b.skip..).zip(b.codes) {
                if data.get(bit / 8)? >> (bit % 8) & 1 != 0 {
                    let [low, high] = code.to_le_bytes();
                    pressed = pressed.or(Some([b.kind, low, high]));
                }
            }
        }
        let [kind, low, high] = pressed.unwrap_or([0; 3]);
        known.then_some([self.app_report, kind, low, high])
    }
}

/// Reads the vendor and product out of a hardware ID. Bluetooth writes `VID&020171_PID&042f`,
/// where the leading 02 says who assigned the number. USB writes `VID_0171&PID_042F`.
fn vendor_product(id: &str) -> Option<(u16, u16)> {
    let id = id.to_ascii_uppercase();
    let number = |tag: &str| {
        let rest = id.split_once(tag)?.1.get(1..)?;
        let end = rest
            .find(|c: char| !c.is_ascii_hexdigit())
            .unwrap_or(rest.len());
        u16::from_str_radix(rest[..end].get(end.checked_sub(4)?..)?, 16).ok()
    };
    Some((number("VID")?, number("PID")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &str =
        r"BTHLEDevice\{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&020171_PID&042f";

    #[test]
    fn reads_hardware_ids() {
        assert_eq!(vendor_product(REAL), Some((0x0171, 0x042F)));
        assert_eq!(
            vendor_product(&format!("{REAL}_REV&003a")),
            Some((0x0171, 0x042F))
        );
        assert_eq!(
            vendor_product(r"HID\VID_0171&PID_042F&MI_00"),
            Some((0x0171, 0x042F))
        );
        for bad in [
            "",
            "VID",
            "PID&",
            "VID&_PID&",
            "VID&12_PID&042f",
            "VID&020171",
            "VID\u{e9}0171_PID&042f",
        ] {
            assert_eq!(vendor_product(bad), None, "{bad}");
        }
    }

    #[test]
    fn finds_the_right_profile() {
        assert!(Profile::find([r"BTHLEDevice\{00001812}", REAL]).is_some());
        assert!(Profile::find([REAL.replace("042f", "0430").as_str()]).is_none());
        assert!(Profile::find([]).is_none());
    }

    #[test]
    fn a_made_up_remote_works() {
        let p = Profile {
            name: "test",
            vendor: 1,
            product: 2,
            patches: &[
                Patch {
                    find: &[1, 2],
                    at: 0,
                    to: 9,
                },
                Patch {
                    find: &[5],
                    at: 0,
                    to: 6,
                },
            ],
            buttons: &[Buttons {
                report: 7,
                skip: 0,
                slots: 1,
                width: 2,
                kind: MEDIA,
            }],
            bits: &[Bits {
                report: 8,
                skip: 7,
                codes: &[0xE9, 0x0223],
                kind: MEDIA,
            }],
            app_report: 0xAA,
        };
        let mut d = [1, 2, 5, 5];
        assert!(p.fix_description(&mut d));
        assert_eq!(d, [9, 2, 5, 5]);
        assert_eq!(p.route(&[7, 0, 3]), Some([0xAA, MEDIA, 0, 3]));
        assert_eq!(p.route(&[7, 0, 0]), Some([0xAA, 0, 0, 0]));
        // One bit each, across two bytes.
        assert_eq!(p.route(&[8, 0x80, 0]), Some([0xAA, MEDIA, 0xE9, 0]));
        assert_eq!(p.route(&[8, 0, 1]), Some([0xAA, MEDIA, 0x23, 2]));
        assert_eq!(p.route(&[8, 0x7F, 0xFE]), Some([0xAA, 0, 0, 0]));
        assert_eq!(p.route(&[8, 0x80]), None);
        assert_eq!(
            (p.route(&[7, 1]), p.route(&[1, 1, 1]), p.route(&[])),
            (None, None, None)
        );
    }

    #[test]
    fn passes_on_two_keys() {
        let fire = &PROFILES[0];
        assert_eq!(fire.route(&[1, 0x52, 0x4F, 0]), Some([0xEF, 1, 0x52, 0x4F]));
        assert_eq!(fire.route(&[1, 0, 0x52, 0x4F]), Some([0xEF, 1, 0x52, 0x4F]));
        assert_eq!(fire.route(&[1, 0, 0, 0x4F]), Some([0xEF, 1, 0x4F, 0]));
        // Media numbers need both bytes themselves.
        assert_eq!(fire.route(&[2, 0xE9, 0, 0x23, 2]), Some([0xEF, 2, 0xE9, 0]));
    }

    #[test]
    fn profiles_are_valid() {
        let inf = include_str!("../../package/FireRemoteFix.inf").to_lowercase();
        for (i, p) in PROFILES.iter().enumerate() {
            for patch in p.patches {
                assert!(patch.at < patch.find.len(), "{}", p.name);
            }
            for b in p.buttons {
                assert!((1..=2).contains(&b.width) && b.slots > 0, "{}", p.name);
            }
            for b in p.bits {
                assert!(!b.codes.is_empty(), "{}", p.name);
            }
            let same = |q: &&Profile| (q.vendor, q.product) == (p.vendor, p.product);
            assert_eq!(
                PROFILES.iter().filter(same).count(),
                1,
                "profile {i} is listed twice"
            );
            let id = format!("{:04x}_pid&{:04x}", p.vendor, p.product);
            assert!(
                inf.contains(&id),
                "{} is missing from the setup file",
                p.name
            );
        }
    }
}
