/// The device a [`Filter`](crate::Filter) was made for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    /// `None` if Windows would not say.
    hardware_ids: Option<Vec<String>>,
}

impl Device {
    /// Splits Windows' list format: strings that each end in 0, with an empty one at the end.
    pub(crate) fn from_id_list(list: &[u16]) -> Self {
        let hardware_ids = list
            .split(|c| *c == 0)
            .take_while(|id| !id.is_empty())
            .map(String::from_utf16_lossy)
            .collect();
        Self {
            hardware_ids: Some(hardware_ids),
        }
    }

    /// Whether Windows said what the device is. If not, [`hardware_ids`](Self::hardware_ids) is
    /// empty, and the only thing known is that the setup file matched this device.
    #[must_use]
    pub fn is_identified(&self) -> bool {
        self.hardware_ids.is_some()
    }

    /// The names Windows matches drivers by, most specific first.
    pub fn hardware_ids(&self) -> impl Iterator<Item = &str> {
        self.hardware_ids.iter().flatten().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::Device;

    fn ids(list: &str) -> Vec<String> {
        let list: Vec<u16> = list.encode_utf16().collect();
        Device::from_id_list(&list)
            .hardware_ids()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn splits_id_lists() {
        assert_eq!(ids("a\0bc\0\0"), ["a", "bc"]);
        assert_eq!(ids("a\0\0junk\0"), ["a"]);
        assert_eq!(ids("no end"), ["no end"]);
        assert!(Device::from_id_list(&[]).is_identified() && !Device::default().is_identified());
        assert!(ids("").is_empty() && ids("\0\0").is_empty());
    }
}
