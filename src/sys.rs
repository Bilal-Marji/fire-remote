//! Everything the app does to the PC: key presses, clicks, opening things, start-up setting.
use fire_remote::{actions::{Action, Mouse}, engine};
use std::{mem::{size_of, zeroed}, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::*, System::{Com::*, Diagnostics::ToolHelp::*, Registry::*},
    UI::{Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
};

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

/// Runs an action. Failures while opening something arrive later as `failed_msg` posted to `host`.
pub fn run(action: &Action, host: HWND, failed_msg: u32) -> Result<(), &'static str> {
    match action {
        Action::Nothing => Ok(()),
        Action::Keys(k) => keys(k),
        Action::Click(m) => click(*m),
        Action::Open(target) => { open(target.clone(), host, failed_msg); Ok(()) }
        Action::MouseMode | Action::VoiceTyping => Ok(()), // the app keeps track of these
        Action::Move(x, y) => glide(action, if x * y != 0 { engine::diagonal(engine::TAP) } else { engine::TAP }),
        Action::Scroll(way) => mouse(MOUSEEVENTF_WHEEL, 0, 0, *way as i32 * 120),
        Action::VoiceControl if process_running("voiceaccess.exe") => keys(&[VK_MENU, VK_SHIFT, b'B' as u16]),
        Action::VoiceControl => { open("voiceaccess.exe".into(), host, failed_msg); Ok(()) }
    }
}

/// Opens Windows voice typing, or stops it if it's listening.
pub fn voice_typing() -> Result<(), &'static str> { keys(&[VK_LWIN, b'H' as u16]) }

fn send(inputs: &[INPUT]) -> bool {
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) == inputs.len() as u32 }
}

/// Presses a key without letting go, or lets go of it.
pub fn key(vk: u16, up: bool) -> Result<(), &'static str> {
    if send(&[key_input(vk, up)]) { Ok(()) } else { Err("Windows blocked the key press") }
}

/// The keyboard settings in Windows: milliseconds before a held key repeats, and between repeats.
pub fn key_repeat() -> (u64, f64) {
    let (mut delay, mut speed) = (1u32, 31u32);
    unsafe {
        SystemParametersInfoW(SPI_GETKEYBOARDDELAY, 0, (&raw mut delay).cast(), 0);
        SystemParametersInfoW(SPI_GETKEYBOARDSPEED, 0, (&raw mut speed).cast(), 0);
    }
    ((delay.min(3) as u64 + 1) * 250, 1000.0 / (2.5 + speed.min(31) as f64 * 27.5 / 31.0))
}

fn key_input(vk: u16, up: bool) -> INPUT {
    unsafe {
        let extended = matches!(vk, 0x21..=0x2E | 0x5B | 0xA6..=0xB7);
        let mut i: INPUT = zeroed();
        i.r#type = INPUT_KEYBOARD;
        i.Anonymous.ki = KEYBDINPUT {
            wVk: vk, wScan: MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16,
            dwFlags: if extended { KEYEVENTF_EXTENDEDKEY } else { 0 } | if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0,
        };
        i
    }
}

fn keys(codes: &[u16]) -> Result<(), &'static str> {
    let one = key_input;
    let all: Vec<INPUT> = codes.iter().map(|&k| one(k, false)).chain(codes.iter().rev().map(|&k| one(k, true))).collect();
    if send(&all) { Ok(()) } else { Err("Windows blocked the key press") }
}

fn click(button: Mouse) -> Result<(), &'static str> {
    let (down, up) = match button {
        Mouse::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Mouse::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        Mouse::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    };
    let one = |flags| unsafe { let mut i: INPUT = zeroed(); i.r#type = INPUT_MOUSE; i.Anonymous.mi.dwFlags = flags; i };
    if send(&[one(down), one(up)]) { Ok(()) } else { Err("Windows blocked the click") }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> Result<(), &'static str> {
    let mut i: INPUT = unsafe { zeroed() };
    i.r#type = INPUT_MOUSE;
    i.Anonymous.mi = MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    if send(&[i]) { Ok(()) } else { Err("Windows blocked the pointer") }
}

/// Puts the pointer on an exact pixel. A relative move would be changed by the user's mouse speed settings.
fn point_at(x: i32, y: i32) -> Result<(), &'static str> {
    let (left, top, w, h) = unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
    let part = |v: i32, size: i32| ((v.clamp(0, size - 1) as i64 * 65536 + 32768) / size.max(1) as i64) as i32;
    mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, part(x - left, w.max(1)), part(y - top, h.max(1)), 0)
}

/// Moves the pointer `distance` (pixels on a 1080p screen, more on a bigger one) the way `action` says.
pub fn glide(action: &Action, distance: i32) -> Result<(), &'static str> {
    let Action::Move(dx, dy) = *action else { return Ok(()) };
    if distance == 0 { return Ok(()); }
    let mut p = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut p) } == 0 { return Err("Windows blocked the pointer"); }
    let px = (distance * unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1080) + 540) / 1080;
    point_at(p.x + dx as i32 * px, p.y + dy as i32 * px)
}

/// Puts the pointer in the middle of the window in use, so it's easy to find.
pub fn center_pointer() {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    if unsafe { GetWindowRect(GetForegroundWindow(), &mut r) } != 0 { let _ = point_at((r.left + r.right) / 2, (r.top + r.bottom) / 2); }
}

/// On its own thread, because opening a website can take a moment and the remote must stay responsive.
fn open(target: String, host: HWND, failed_msg: u32) {
    let host = host as usize;
    std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32 | COINIT_DISABLE_OLE1DDE as u32);
        let r = ShellExecuteW(null_mut(), null(), wide(&target).as_ptr(), null(), null(), SW_SHOWNORMAL) as usize;
        if r <= 32 { PostMessageW(host as HWND, failed_msg, r, 0); }
        if com >= 0 { CoUninitialize(); }
    });
}

fn process_running(name: &str) -> bool {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE { return false; }
        let mut p: PROCESSENTRY32W = zeroed();
        p.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let (mut more, mut found) = (Process32FirstW(snap, &mut p), false);
        while more != 0 && !found {
            let len = p.szExeFile.iter().position(|&c| c == 0).unwrap_or(p.szExeFile.len());
            found = String::from_utf16_lossy(&p.szExeFile[..len]).eq_ignore_ascii_case(name);
            more = Process32NextW(snap, &mut p);
        }
        CloseHandle(snap);
        found
    }
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "FireRemote";

pub fn starts_with_windows() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide(RUN_NAME).as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), null_mut()) == ERROR_SUCCESS }
}

pub fn set_start_with_windows(on: bool) -> bool {
    unsafe {
        if !on { return RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide(RUN_NAME).as_ptr()) == ERROR_SUCCESS; }
        let Ok(exe) = std::env::current_exe() else { return false };
        let v = wide(&format!("\"{}\" --tray", exe.display()));
        RegSetKeyValueW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide(RUN_NAME).as_ptr(), REG_SZ, v.as_ptr().cast(), v.len() as u32 * 2) == ERROR_SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Moves the real pointer for a moment, then puts it back: cargo test -- --ignored
    #[test]
    #[ignore]
    fn pointer_lands_on_the_exact_pixel() {
        let at = || unsafe { let mut p = POINT { x: 0, y: 0 }; GetCursorPos(&mut p); std::thread::sleep(std::time::Duration::from_millis(30)); GetCursorPos(&mut p); (p.x, p.y) };
        let start = at();
        let mut seen = vec![];
        for want in [(300, 300), (301, 300), (777, 555), (1023, 611)] { point_at(want.0, want.1).unwrap(); seen.push((want, at())); }
        let before = at();
        glide(&Action::Move(-1, 0), 100).unwrap();
        let left = at();
        glide(&Action::Move(0, 1), 100).unwrap();
        let down = at();
        point_at(start.0, start.1).unwrap();
        for (want, got) in seen { assert_eq!(want, got); }
        assert!(left.0 <= before.0 - 100 && left.1 == before.1, "{before:?} {left:?}");
        assert!(down.1 >= left.1 + 100 && down.0 == left.0, "{left:?} {down:?}");
    }
}
