//! Everything the app does to the PC: key presses, clicks, opening things, start-up setting.
use fire_remote::actions::{Action, Mouse};
use std::{mem::{size_of, zeroed}, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::*, System::{Com::*, Diagnostics::ToolHelp::*, Registry::*},
    UI::{Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL}},
};

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

/// Runs an action. Failures while opening something arrive later as `failed_msg` posted to `host`.
pub fn run(action: &Action, host: HWND, failed_msg: u32) -> Result<(), &'static str> {
    match action {
        Action::Nothing => Ok(()),
        Action::Keys(k) => keys(k),
        Action::Click(m) => click(*m),
        Action::Open(target) => { open(target.clone(), host, failed_msg); Ok(()) }
        Action::VoiceControl if process_running("voiceaccess.exe") => keys(&[VK_MENU, VK_SHIFT, b'B' as u16]),
        Action::VoiceControl => { open("voiceaccess.exe".into(), host, failed_msg); Ok(()) }
    }
}

fn send(inputs: &[INPUT]) -> bool {
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) == inputs.len() as u32 }
}

fn keys(codes: &[u16]) -> Result<(), &'static str> {
    let one = |vk: u16, up: bool| unsafe {
        let extended = matches!(vk, 0x21..=0x2E | 0x5B | 0xA6..=0xB7);
        let mut i: INPUT = zeroed();
        i.r#type = INPUT_KEYBOARD;
        i.Anonymous.ki = KEYBDINPUT {
            wVk: vk, wScan: MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16,
            dwFlags: if extended { KEYEVENTF_EXTENDEDKEY } else { 0 } | if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0,
        };
        i
    };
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
