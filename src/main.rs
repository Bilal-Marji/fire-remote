#![windows_subsystem = "windows"]
//! The part that is always running: a hidden window that listens to the remote, and the tray icon.
//! The set-up window (ui.rs) exists only while it is open.
mod mic;
mod sys;
mod ui;

use fire_remote::{actions::{self, Action}, config::{self, Config}, engine::{self, Engine}, remote::{self, BUTTONS}};
use std::{cell::RefCell, collections::HashMap, mem::{size_of, zeroed}, ptr::{null, null_mut}};
use sys::wide;
use windows_sys::Win32::{
    Foundation::*, System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64, Threading::CreateMutexW},
    UI::{Input::*, Shell::*, WindowsAndMessaging::*},
};

const WM_TRAY: u32 = WM_APP + 1;
const WM_OPEN_FAILED: u32 = WM_APP + 2;
const WM_MIC: u32 = WM_APP + 3;
const HOLD_TIMER: usize = 1;

#[derive(Clone, Copy, PartialEq)]
pub enum Tone { Quiet, Good, Bad }

pub struct App {
    pub host: HWND,
    pub ui: HWND,
    pub config: Config,
    pub actions: Vec<Action>,
    pub status: (String, Tone),
    /// Button last pressed on the remote.
    pub lit: Option<usize>,
    pub selected: usize,
    pub test_mode: bool,
    pub tried: [bool; BUTTONS.len()],
    pub paused: bool,
    mouse: bool,
    engine: Engine,
    /// Key held down right now because its button is.
    down: Option<u16>,
    /// Device path of our remote, or `None` for any other device.
    devices: HashMap<usize, Option<String>>,
    /// Only while voice typing uses the remote's microphone.
    mic: Option<mic::Mic>,
    show_msg: u32,
    taskbar_msg: u32,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });
/// Keep these short: never show a menu or send a message from inside, or a nested call would find it borrowed.
pub fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

impl App {
    pub fn say(&mut self, text: impl Into<String>, tone: Tone) { self.status = (text.into(), tone); }

    pub fn set_action(&mut self, i: usize, text: &str) {
        let text = text.trim();
        match actions::parse(text) {
            Err(e) => { let old = self.label(i).to_string(); self.say(format!("{}: {e}. It still does: {old}.", BUTTONS[i].name), Tone::Bad); }
            Ok(a) => {
                let old = std::mem::replace(&mut self.config.text[i], text.into());
                match self.config.save() {
                    Ok(()) => { self.actions[i] = a; self.say(format!("{} saved.", BUTTONS[i].name), Tone::Good); }
                    Err(e) => { self.config.text[i] = old; self.say(format!("Could not save: {e}"), Tone::Bad); }
                }
            }
        }
    }

    pub fn label(&self, i: usize) -> &str {
        let t = self.config.text[i].as_str();
        if t.is_empty() { "Nothing" } else { t }
    }

    /// Off as soon as no button is set to Mouse mode, so nobody can get stuck in it.
    fn mouse_on(&self) -> bool { self.mouse && self.actions.contains(&Action::MouseMode) }

    pub fn set_test_mode(&mut self, on: bool) {
        self.test_mode = on;
        self.tried = [false; BUTTONS.len()];
        self.lit = None;
        self.say(if on { "Test mode: press every button once. Your layout is kept." } else { "Test mode is off. Your layout is back." }, Tone::Good);
    }

    fn let_go(&mut self) { if let Some(k) = self.down.take() { let _ = sys::key(k, true); } }

    /// What a button does in mouse mode, together with a second one held down.
    fn pointer(&self, code: u32, second: u32) -> Option<Action> {
        if !self.mouse_on() || self.test_mode || self.paused { return None; }
        let alone = |c| remote::index_of(c).and_then(|i| actions::in_mouse_mode(BUTTONS[i].id));
        actions::both(alone(code), alone(second))
    }

    fn on_report(&mut self, code: u32, second: u32, device: HANDLE) {
        let pointer = self.pointer(code, second);
        if pointer.as_ref().is_some_and(|p| self.engine.steer(code, p)) { return; }
        if code != self.engine.held() { self.let_go(); }
        if !self.engine.report(code) { return; }
        let Some(i) = remote::index_of(code) else { self.say(format!("Unknown button (code {code:X})."), Tone::Bad); return };
        self.lit = Some(i);
        self.selected = i;
        if self.paused { self.say(format!("{}: paused.", BUTTONS[i].name), Tone::Quiet); return; }
        if !self.test_mode && self.actions[i] == Action::MouseMode {
            self.mouse = !self.mouse_on();
            if self.mouse { sys::center_pointer(); }
            self.say(if self.mouse { "Mouse mode is on: arrows move the pointer, center clicks, rewind and fast forward scroll." } else { "Mouse mode is off." }, Tone::Good);
            return;
        }
        if !self.test_mode && self.actions[i] == Action::VoiceTyping {
            if let Some(m) = &self.mic { m.stop(); return; }
            let Some(Some(path)) = self.devices.get(&(device as usize)).cloned() else { return };
            let host = self.host as usize;
            self.mic = Some(mic::Mic::start(path, move |e| unsafe { PostMessageW(host as HWND, WM_MIC, e as usize, 0); }));
            return;
        }
        let pointing = pointer.is_some();
        let action = if self.test_mode { Action::Keys(vec![0xAF]) } else { pointer.unwrap_or_else(|| self.actions[i].clone()) };
        let first = engine::first_delay(&action) as u32;
        let result = match &action {
            Action::Keys(k) if action.repeats() => {
                self.down = Some(k[0]);
                let steps = if matches!(k[0], 0xAE | 0xAF) && !self.test_mode { self.engine.volume_steps(now()) } else { 1 };
                (0..steps).try_for_each(|_| sys::key(k[0], false))
            }
            _ => sys::run(&action, self.host, WM_OPEN_FAILED),
        };
        if result.is_ok() && self.engine.hold(action, now()) { unsafe { SetTimer(self.host, HOLD_TIMER, first, None); } }
        if self.test_mode { self.tried[i] = true; }
        match result {
            Err(e) => self.say(format!("{}: {e}.", BUTTONS[i].name), Tone::Bad),
            Ok(()) if self.test_mode => { let s = self.test_progress(); self.say(s, Tone::Good) }
            Ok(()) if pointing => self.say(format!("{}: mouse mode.", BUTTONS[i].name), Tone::Good),
            Ok(()) => { let s = format!("{}: {}", BUTTONS[i].name, self.label(i)); self.say(s, Tone::Good) }
        }
    }

    fn test_progress(&self) -> String {
        let left: Vec<&str> = BUTTONS.iter().zip(self.tried).filter(|(_, t)| !t).map(|(b, _)| b.name).collect();
        match left.len() {
            0 => format!("All {} buttons work. Turn off test mode to use your layout.", BUTTONS.len()),
            1..=4 => format!("{} of {} work. Left: {}", BUTTONS.len() - left.len(), BUTTONS.len(), left.join(", ")),
            n => format!("{} of {} work.", BUTTONS.len() - n, BUTTONS.len()),
        }
    }

    /// A step in using the remote's microphone. Returns true if voice typing has to be opened or closed.
    fn on_mic(&mut self, event: usize) -> bool {
        use mic::Event::*;
        let is = |e: mic::Event| e as usize == event;
        if !is(Ready) { self.mic = None; }
        if is(Ready) { self.say("Voice typing: talk into the remote. Press again to stop.", Tone::Good); }
        else if is(NoCable) { self.say("Voice typing, with the PC's microphone.", Tone::Good); }
        else if is(Silent) { self.say("The remote's microphone sent no sound. Try again.", Tone::Bad); }
        else { self.say("Voice typing stopped.", Tone::Good); }
        is(Ready) || is(NoCable) || is(EndedStillListening)
    }

    fn is_our_remote(&mut self, device: HANDLE) -> bool {
        self.devices.entry(device as usize).or_insert_with(|| unsafe {
            let (mut name, mut n) = ([0u16; 512], 512u32);
            GetRawInputDeviceInfoW(device, RIDI_DEVICENAME, name.as_mut_ptr().cast(), &mut n);
            let path = String::from_utf16_lossy(&name[..name.iter().position(|&c| c == 0).unwrap_or(name.len())]);
            remote::is_supported(&path).then_some(path)
        }).is_some()
    }
}

fn now() -> u64 { unsafe { GetTickCount64() } }

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let shot = args.iter().position(|a| a == "--shot").and_then(|i| args.get(i + 1)).cloned();
    // For development: runs beside the installed app, paused, with settings from FIRE_REMOTE_CONFIG.
    let dev = std::env::var_os("FIRE_REMOTE_CONFIG").filter(|_| has("--dev"));
    let suffix = if dev.is_some() { ".Dev" } else { "" };
    unsafe {
        let show_msg = RegisterWindowMessageW(wide(&format!("FireRemote.Show{suffix}")).as_ptr());
        if shot.is_none() {
            CreateMutexW(null(), 1, wide(&format!("FireRemote.Single{suffix}")).as_ptr());
            if GetLastError() == ERROR_ALREADY_EXISTS { PostMessageW(HWND_BROADCAST, show_msg, 0, 0); return; }
        }
        let path = if shot.is_some() { std::env::temp_dir().join("fire_remote_no_such_file.json") } else { dev.as_ref().map(Into::into).unwrap_or_else(config::default_path) };
        let (config, warning) = Config::load(&path);
        let (mut actions, mut status) = (Vec::new(), ("Press a button on the remote to find it here.".to_string(), Tone::Quiet));
        for (b, text) in BUTTONS.iter().zip(&config.text) {
            actions.push(actions::parse(text).unwrap_or_else(|e| { status = (format!("{}: {e}. It does nothing for now.", b.name), Tone::Bad); Action::Nothing }));
        }
        if let Some(w) = warning { status = (w, Tone::Bad); }
        APP.with(|a| *a.borrow_mut() = Some(App {
            host: null_mut(), ui: null_mut(), config, actions, status, lit: None, selected: 0, test_mode: false, tried: [false; BUTTONS.len()], paused: dev.is_some(), mouse: false,
            engine: Engine::default(), down: None, devices: HashMap::new(), mic: None, show_msg, taskbar_msg: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        }));
        if let Some(file) = shot {
            with(|a| if has("--test") { a.set_test_mode(true); a.tried[..18].fill(true); let s = a.test_progress(); a.say(s, Tone::Good) } else { a.lit = Some(13); a.selected = 13; a.say("Volume up: Volume up", Tone::Good) });
            std::process::exit(!ui::screenshot(&file) as i32);
        }
        let class = wide("FireRemoteHost");
        let wc = WNDCLASSW { lpfnWndProc: Some(host_proc), hInstance: GetModuleHandleW(null()), lpszClassName: class.as_ptr(), ..zeroed() };
        RegisterClassW(&wc);
        let host = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), wc.hInstance, null());
        with(|a| a.host = host);
        let rid = RAWINPUTDEVICE { usUsagePage: 0xFF, usUsage: 0, dwFlags: RIDEV_PAGEONLY | RIDEV_INPUTSINK | RIDEV_DEVNOTIFY, hwndTarget: host };
        if RegisterRawInputDevices(&rid, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0 {
            with(|a| a.say(format!("Could not listen for the remote (error {}).", GetLastError()), Tone::Bad));
        }
        tray(host, NIM_ADD);
        if has("--test") { with(|a| a.set_test_mode(true)); }
        if !has("--tray") { ui::show(); }
        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); }
        with(|a| a.let_go());
        drop(with(|a| a.mic.take())); // the remote's microphone goes off, the PC's comes back
        tray(host, NIM_DELETE);
    }
}

pub fn app_icon(size: i32) -> HICON {
    unsafe { LoadImageW(GetModuleHandleW(null()), 1 as *const u16, IMAGE_ICON, size, size, LR_SHARED) as HICON }
}

unsafe fn tray(host: HWND, what: NOTIFY_ICON_MESSAGE) {
    let mut n: NOTIFYICONDATAW = zeroed();
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = host;
    n.uID = 1;
    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    n.uCallbackMessage = WM_TRAY;
    n.hIcon = app_icon(GetSystemMetrics(SM_CXSMICON));
    let tip = match with(|a| (a.paused, a.mouse_on())) { Some((true, _)) => "Fire Remote (paused)", Some((_, true)) => "Fire Remote (mouse mode)", _ => "Fire Remote" };
    for (d, s) in n.szTip.iter_mut().zip(wide(tip)) { *d = s; }
    Shell_NotifyIconW(what, &n);
}

unsafe fn tray_menu(host: HWND) {
    let (paused, test) = with(|a| (a.paused, a.test_mode)).unwrap_or_default();
    let menu = CreatePopupMenu();
    let check = |on| if on { MF_CHECKED } else { 0 };
    for (id, flags, text) in [(1, 0, "Set up buttons"), (2, check(paused), "Pause remote"), (3, check(test), "Test mode"),
                              (4, check(sys::starts_with_windows()), "Start with Windows"), (0, MF_SEPARATOR, ""), (5, 0, "Exit")] {
        AppendMenuW(menu, flags, id, wide(text).as_ptr());
    }
    SetMenuDefaultItem(menu, 1, 0);
    let mut p = POINT { x: 0, y: 0 };
    GetCursorPos(&mut p);
    SetForegroundWindow(host);
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, host, null());
    DestroyMenu(menu);
    match picked {
        1 => ui::show(),
        2 => { with(|a| { a.paused = !a.paused; a.engine.reset(); a.let_go(); if let Some(m) = &a.mic { m.stop(); } }); tray(host, NIM_MODIFY); }
        3 => { with(|a| { let on = !a.test_mode; a.set_test_mode(on) }); }
        4 => { sys::set_start_with_windows(!sys::starts_with_windows()); }
        5 => { ui::close(); PostQuitMessage(0); }
        _ => {}
    }
    ui::refresh();
}

unsafe fn on_raw_input(l: LPARAM) {
    let mut size = 0u32;
    let header = size_of::<RAWINPUTHEADER>() as u32;
    GetRawInputData(l as HRAWINPUT, RID_INPUT, null_mut(), &mut size, header);
    if size < header + 8 || size > 65536 { return; }
    let mut buf = vec![0u64; size.div_ceil(8) as usize]; // u64 keeps RAWINPUT aligned
    if GetRawInputData(l as HRAWINPUT, RID_INPUT, buf.as_mut_ptr().cast(), &mut size, header) != size { return; }
    let bytes = std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), size as usize);
    let head = &*buf.as_ptr().cast::<RAWINPUTHEADER>();
    if head.dwType != RIM_TYPEHID { return; }
    let at = header as usize;
    let word = |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as usize;
    let (len, count) = (word(at), word(at + 4));
    if len == 0 { return; }
    let device = head.hDevice;
    let before = with(|a| a.mouse_on());
    let mut sound = false;
    with(|a| if a.is_our_remote(device) {
        for r in bytes[at + 8..].chunks_exact(len).take(count) {
            if r[0] == 0xF0 { sound = true; if let Some(m) = &a.mic { m.sound(&r[1..]); } }
            if let Some(code) = remote::decode(r) { a.on_report(code, remote::second(r), device); }
        }
    });
    if with(|a| a.mouse_on()) != before { if let Some(host) = with(|a| a.host) { tray(host, NIM_MODIFY); } }
    if !sound { ui::refresh(); }
}

unsafe extern "system" fn host_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_INPUT => on_raw_input(l),
        WM_INPUT_DEVICE_CHANGE => { with(|a| { a.devices.clear(); a.engine.reset(); a.let_go(); }); }
        WM_TIMER if w == HOLD_TIMER => match with(|a| a.engine.tick(now())).flatten() {
            Some(action) => {
                let _ = if let Action::Keys(k) = &action {
                    let (delay, every) = sys::key_repeat();
                    for _ in 0..with(|a| a.engine.repeats_due(now(), delay, every)).unwrap_or(0) { let _ = sys::key(k[0], false); }
                    Ok(())
                } else if matches!(action, Action::Move(..)) { sys::glide(&action, with(|a| a.engine.glide(now())).unwrap_or(0)) } else { sys::run(&action, h, WM_OPEN_FAILED) };
                SetTimer(h, HOLD_TIMER, engine::next_delay(&action) as u32, None);
            }
            None => { KillTimer(h, HOLD_TIMER); with(|a| a.let_go()); }
        },
        WM_MIC => {
            if with(|a| a.on_mic(w)) == Some(true) { let _ = sys::voice_typing(); }
            ui::refresh();
        }
        WM_OPEN_FAILED => {
            with(|a| a.say(match w { 2 | 3 => "Couldn't find what that button opens. Check the address or path.".into(), n => format!("Windows couldn't open it (error {n}).") }, Tone::Bad));
            ui::refresh();
        }
        WM_TRAY if l as u32 == WM_LBUTTONUP => ui::show(),
        WM_TRAY if l as u32 == WM_RBUTTONUP => tray_menu(h),
        WM_ENDSESSION if w != 0 => tray(h, NIM_DELETE),
        _ => {
            let (show, taskbar) = with(|a| (a.show_msg, a.taskbar_msg)).unwrap_or_default();
            if m != 0 && m == show { ui::show(); } else if m != 0 && m == taskbar { tray(h, NIM_ADD); } // Explorer restarted
        }
    }
    DefWindowProcW(h, m, w, l)
}
