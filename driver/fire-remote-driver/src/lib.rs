//! Sits on top of Windows' Bluetooth driver, corrects the remote's description of itself, and hands
//! button presses to the app instead of Windows. What to correct is in the remote's profile.

use profiles::Profile;
use umdf_filter::{Action, Answer, Device, Filter, filter_driver, hid};

struct FireRemote {
    /// `None` for a remote we don't know, which is left alone.
    profile: Option<&'static Profile>,
}

impl Filter for FireRemote {
    fn new(device: &Device) -> Self {
        let profile = if device.is_identified() {
            Profile::find(device.hardware_ids())
        } else {
            Profile::if_only_one()
        };
        Self { profile }
    }

    fn on_request(&self, code: u32) -> Action {
        match code {
            hid::GET_REPORT_DESCRIPTOR | hid::READ_REPORT if self.profile.is_some() => {
                Action::ForwardAndEdit
            }
            _ => Action::Forward,
        }
    }

    fn on_answer(&self, code: u32, answer: &mut Answer<'_>) {
        let Some(profile) = self.profile else { return };
        if code == hid::GET_REPORT_DESCRIPTOR {
            profile.fix_description(answer.bytes_mut());
        } else if !answer.is_truncated()
            && let Some(report) = profile.route(answer.bytes())
        {
            // A buffer too small for the new report is left alone.
            let _ = answer.replace(&report);
        }
    }
}

filter_driver!(FireRemote);
