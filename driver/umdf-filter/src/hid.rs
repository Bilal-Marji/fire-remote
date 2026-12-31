//! Control codes for HID devices: keyboards, remotes, controllers and so on.
//!
//! Microsoft's Rust bindings leave these out for user-mode drivers.

/// `IOCTL_HID_GET_REPORT_DESCRIPTOR`: the device's description of its own buttons.
pub const GET_REPORT_DESCRIPTOR: u32 = code(1);
/// `IOCTL_HID_READ_REPORT`: input from the device, such as a button press.
pub const READ_REPORT: u32 = code(2);

/// The C macro `HID_CTL_CODE`.
const fn code(id: u32) -> u32 {
    const FILE_DEVICE_KEYBOARD: u32 = 0x0b;
    const METHOD_NEITHER: u32 = 3;
    (FILE_DEVICE_KEYBOARD << 16) | (id << 2) | METHOD_NEITHER
}

#[cfg(test)]
mod tests {
    #[test]
    fn match_the_c_headers() {
        assert_eq!(super::GET_REPORT_DESCRIPTOR, 0xB0007);
        assert_eq!(super::READ_REPORT, 0xB000B);
    }
}
