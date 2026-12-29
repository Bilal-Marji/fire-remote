//! The set-up window: a picture of the remote, and what each button does. Drawn by hand, so it stays small.
use crate::{app_icon, sys, sys::wide, with, App, Tone};
use fire_remote::{actions::PRESETS, remote::BUTTONS};
use std::{cell::RefCell, mem::zeroed, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::*, Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*, GdiPlus::*},
    System::{LibraryLoader::GetModuleHandleW, Threading::{GetCurrentProcess, SetProcessWorkingSetSize}},
    UI::{Controls::EM_SETSEL, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

const W: i32 = 780;
const H: i32 = 640;
const ROW_X: i32 = 232;
const ROW_W: i32 = 524;
const ROW_Y: i32 = 92;
const ROW_H: i32 = 24;
const ACTION_X: i32 = 396;
const PAGE: u32 = 0x14171D;
const BODY: u32 = 0x262B36;
const KEY: u32 = 0x3A4150;
const HOVER: u32 = 0x1F242D;
const INK: u32 = 0xE9ECF1;
const SOFT: u32 = 0x9AA3B2;
const ACCENT: u32 = 0xFF9933;
const GOOD: u32 = 0x4CC38A;
const BAD: u32 = 0xFF7B72;
const FINISH_EDIT: u32 = WM_APP + 10;

/// Round buttons: index, x, y, radius, symbol in the Windows icon font (or plain text).
const ROUND: [(usize, i32, i32, i32, &str); 17] = [
    (0, 72, 122, 13, "\u{E7E8}"), (1, 116, 134, 17, "\u{E720}"), (2, 116, 176, 13, "\u{E70E}"), (3, 116, 258, 13, "\u{E70D}"),
    (4, 75, 217, 13, "\u{E76B}"), (5, 157, 217, 13, "\u{E76C}"), (6, 116, 217, 22, ""), (7, 72, 302, 15, "\u{E72B}"),
    (8, 116, 302, 15, "\u{E80F}"), (9, 160, 302, 15, "\u{E700}"), (10, 72, 344, 15, "\u{EB9E}"), (11, 116, 344, 15, "\u{E768}"),
    (12, 160, 344, 15, "\u{EB9D}"), (13, 116, 386, 15, "+"), (14, 116, 422, 15, "\u{2212}"), (15, 72, 404, 15, "\u{E74F}"), (16, 160, 404, 15, "\u{E7F4}"),
];
/// App buttons: index, left, top.
const PILLS: [(usize, i32, i32); 4] = [(17, 56, 456), (18, 120, 456), (19, 56, 486), (20, 120, 486)];
const PILL: (i32, i32) = (56, 22);
/// Switches under the remote: top, text.
const SWITCHES: [(i32, &str); 2] = [(558, "Start with Windows"), (586, "Test mode")];

struct Ui { edit: HWND, edit_font: HFONT, row: usize, gdip: usize, auto_start: bool, closing_edit: bool }
thread_local!(static UI: RefCell<Option<Ui>> = const { RefCell::new(None) });
fn ui<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> { UI.with(|u| u.try_borrow_mut().ok().and_then(|mut u| u.as_mut().map(f))) }

fn window() -> HWND { with(|a| a.ui).unwrap_or(null_mut()) }
pub fn refresh() { let h = window(); if !h.is_null() { unsafe { InvalidateRect(h, null(), 0); } } }
pub fn close() { let h = window(); if !h.is_null() { unsafe { DestroyWindow(h); } } }

fn start_drawing() -> usize {
    let (mut token, input) = (0usize, GdiplusStartupInput { GdiplusVersion: 1, DebugEventCallback: 0, SuppressBackgroundThread: 0, SuppressExternalCodecs: 0 });
    unsafe { GdiplusStartup(&mut token, &input, null_mut()); }
    token
}

pub fn show() {
    unsafe {
        let old = window();
        if !old.is_null() { ShowWindow(old, SW_RESTORE); SetForegroundWindow(old); return; }
        let class = wide("FireRemoteWindow");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: GetModuleHandleW(null()), lpszClassName: class.as_ptr(), hCursor: LoadCursorW(null_mut(), IDC_ARROW), hIcon: app_icon(32), ..zeroed() };
        RegisterClassW(&wc); // fails harmlessly the second time
        UI.with(|u| *u.borrow_mut() = Some(Ui { edit: null_mut(), edit_font: null_mut(), row: 0, gdip: start_drawing(), auto_start: sys::starts_with_windows(), closing_edit: false }));
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RECT).cast(), 0);
        let h = CreateWindowExW(0, class.as_ptr(), wide("Fire Remote").as_ptr(), style, r.left, r.top, 100, 100, null_mut(), null_mut(), wc.hInstance, null());
        with(|a| a.ui = h);
        let dark = 1i32;
        DwmSetWindowAttribute(h, 20, (&dark as *const i32).cast(), 4); // dark title bar
        let dpi = GetDpiForWindow(h);
        let mut want = RECT { left: 0, top: 0, right: px(W, dpi), bottom: px(H, dpi) };
        AdjustWindowRectExForDpi(&mut want, style, 0, 0, dpi);
        let (w, t) = (want.right - want.left, want.bottom - want.top);
        SetWindowPos(h, null_mut(), r.left + (r.right - r.left - w) / 2, r.top + ((r.bottom - r.top - t) / 2).max(0), w, t, SWP_NOZORDER);
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
    }
}

fn px(v: i32, dpi: u32) -> i32 { (v * dpi as i32 + 48) / 96 }
fn colorref(c: u32) -> u32 { (c & 0xFF) << 16 | c & 0xFF00 | c >> 16 }

struct Canvas { dc: HDC, g: *mut GpGraphics, dpi: u32 }
impl Canvas {
    fn s(&self, v: i32) -> f32 { v as f32 * self.dpi as f32 / 96.0 }
    unsafe fn shape(&self, x: i32, y: i32, w: i32, h: i32, radius: i32, fill: u32, line: Option<u32>) {
        let (mut path, d) = (null_mut(), self.s(radius * 2));
        let (x0, y0, x1, y1) = (self.s(x), self.s(y), self.s(x + w) - d, self.s(y + h) - d);
        GdipCreatePath(FillModeAlternate, &mut path);
        for (ax, ay, start) in [(x0, y0, 180.0), (x1, y0, 270.0), (x1, y1, 0.0), (x0, y1, 90.0)] { GdipAddPathArc(path, ax, ay, d, d, start, 90.0); }
        GdipClosePathFigure(path);
        let mut brush = null_mut();
        GdipCreateSolidFill(0xFF00_0000 | fill, &mut brush);
        GdipFillPath(self.g, brush.cast(), path);
        GdipDeleteBrush(brush.cast());
        if let Some(c) = line {
            let mut pen = null_mut();
            GdipCreatePen1(0xFF00_0000 | c, self.s(2), UnitPixel, &mut pen);
            GdipDrawPath(self.g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
    }
    unsafe fn text(&self, s: &str, r: [i32; 4], size: i32, bold: bool, face: &str, color: u32, flags: u32) {
        let f = font(size, bold, face, self.dpi);
        let old = SelectObject(self.dc, f);
        SetTextColor(self.dc, colorref(color));
        let mut rc = RECT { left: px(r[0], self.dpi), top: px(r[1], self.dpi), right: px(r[0] + r[2], self.dpi), bottom: px(r[1] + r[3], self.dpi) };
        DrawTextW(self.dc, wide(s).as_ptr(), -1, &mut rc, flags | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
        SelectObject(self.dc, old);
        DeleteObject(f);
    }
}

unsafe fn font(size: i32, bold: bool, face: &str, dpi: u32) -> HFONT {
    CreateFontW(-px(size, dpi), 0, 0, 0, if bold { 600 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, wide(face).as_ptr())
}

unsafe fn paint(dc: HDC, dpi: u32, a: &App, auto_start: bool) {
    let mut c = Canvas { dc, g: null_mut(), dpi };
    let page = CreateSolidBrush(colorref(PAGE));
    FillRect(dc, &RECT { left: 0, top: 0, right: px(W, dpi), bottom: px(H, dpi) }, page);
    DeleteObject(page);
    SetBkMode(dc, TRANSPARENT as _);
    GdipCreateFromHDC(dc, &mut c.g);
    GdipSetSmoothingMode(c.g, SmoothingModeAntiAlias);
    const UI_FONT: &str = "Segoe UI";

    c.text("What should each button do?", [24, 16, 700, 32], 22, true, UI_FONT, INK, 0);
    c.text("Click a button to change it, or press it on the remote to find it.", [24, 50, 730, 22], 14, false, UI_FONT, SOFT, 0);

    let color = |i: usize| -> (u32, u32) {
        if a.test_mode && a.tried[i] || a.lit == Some(i) { (GOOD, 0x0B1A12) } else { (KEY, INK) }
    };
    let outline = |i: usize| (a.selected == i).then_some(ACCENT);
    c.shape(36, ROW_Y, 160, 440, 44, BODY, Some(0x3A4150));
    c.shape(56, 157, 120, 120, 60, 0x1B1F28, None);
    for (i, x, y, r, symbol) in ROUND {
        let (fill, ink) = color(i);
        let ring = (2..=5).contains(&i) && fill == KEY;
        c.shape(x - r, y - r, r * 2, r * 2, r, if ring { 0x1B1F28 } else { fill }, outline(i));
        let plain = symbol.chars().all(|ch| (ch as u32) < 0xE000);
        c.text(symbol, [x - r, y - r, r * 2, r * 2], if plain { 18 } else { 12 }, false, if plain { UI_FONT } else { "Segoe Fluent Icons" }, ink, DT_CENTER);
    }
    for (i, x, y) in PILLS {
        let (fill, ink) = color(i);
        c.shape(x, y, PILL.0, PILL.1, 10, fill, outline(i));
        c.text(["1", "2", "3", "4"][i - 17], [x, y, PILL.0, PILL.1], 12, true, UI_FONT, ink, DT_CENTER);
    }
    for (n, (y, text)) in SWITCHES.into_iter().enumerate() {
        let on = if n == 0 { auto_start } else { a.test_mode };
        c.shape(36, y + 2, 34, 18, 9, if on { ACCENT } else { KEY }, None);
        c.shape(if on { 54 } else { 38 }, y + 4, 14, 14, 7, INK, None);
        c.text(text, [80, y, 150, 22], 14, false, UI_FONT, INK, 0);
    }
    for (i, b) in BUTTONS.iter().enumerate() {
        let y = ROW_Y + i as i32 * ROW_H;
        if a.selected == i { c.shape(ROW_X, y, ROW_W, ROW_H - 1, 6, HOVER, None); }
        let (fill, _) = color(i);
        if fill == GOOD { c.shape(ROW_X + 9, y + 8, 8, 8, 4, GOOD, None); }
        c.text(b.name, [ROW_X + 26, y, 136, ROW_H], 14, false, UI_FONT, INK, 0);
        let label = if a.test_mode { "Volume up (test)" } else { a.label(i) };
        c.text(label, [ACTION_X, y, ROW_X + ROW_W - ACTION_X - 30, ROW_H], 14, false, UI_FONT, if a.test_mode || label == "Nothing" { SOFT } else { 0xFFC48A }, 0);
        if !a.test_mode { c.text("\u{E70D}", [ROW_X + ROW_W - 28, y, 20, ROW_H], 10, false, "Segoe Fluent Icons", SOFT, DT_CENTER); }
    }
    let tone = match a.status.1 { Tone::Quiet => SOFT, Tone::Good => GOOD, Tone::Bad => BAD };
    c.text(&a.status.0, [ROW_X + 10, 602, ROW_W - 10, 26], 14, true, UI_FONT, tone, 0);
    GdipDeleteGraphics(c.g);
}

enum Hit { Button(usize), Switch(usize) }
fn hit(x: i32, y: i32) -> Option<Hit> {
    if (ROW_X..ROW_X + ROW_W).contains(&x) && (ROW_Y..ROW_Y + ROW_H * BUTTONS.len() as i32).contains(&y) { return Some(Hit::Button(((y - ROW_Y) / ROW_H) as usize)); }
    if let Some(b) = ROUND.iter().find(|(_, bx, by, r, _)| (x - bx).pow(2) + (y - by).pow(2) <= (r + 2) * (r + 2)) { return Some(Hit::Button(b.0)); }
    if let Some(p) = PILLS.iter().find(|(_, px, py)| (*px..px + PILL.0).contains(&x) && (*py..py + PILL.1).contains(&y)) { return Some(Hit::Button(p.0)); }
    SWITCHES.iter().position(|(sy, _)| (36..220).contains(&x) && (*sy..sy + 22).contains(&y)).map(Hit::Switch)
}

unsafe fn choose(h: HWND, i: usize) {
    if with(|a| { a.selected = i; a.test_mode }) != Some(false) { with(|a| a.say("Turn off test mode to change what a button does.", Tone::Quiet)); refresh(); return; }
    refresh();
    let current = with(|a| a.label(i).to_string()).unwrap_or_default();
    let menu = CreatePopupMenu();
    AppendMenuW(menu, 0, 1000, wide("Type your own...").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    for (n, (name, _)) in PRESETS.iter().enumerate() {
        AppendMenuW(menu, if name.eq_ignore_ascii_case(&current) { MF_CHECKED } else { 0 }, n + 1, wide(name).as_ptr());
    }
    let dpi = GetDpiForWindow(h);
    let mut p = POINT { x: px(ACTION_X, dpi), y: px(ROW_Y + (i as i32 + 1) * ROW_H, dpi) };
    ClientToScreen(h, &mut p);
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD, p.x, p.y, 0, h, null()) as usize;
    DestroyMenu(menu);
    match picked {
        0 => {}
        1000 => begin_edit(h, i, if PRESETS.iter().any(|(n, _)| n.eq_ignore_ascii_case(&current)) { "" } else { &current }),
        n => { with(|a| a.set_action(i, PRESETS[n - 1].0)); refresh(); }
    }
}

unsafe fn begin_edit(h: HWND, i: usize, text: &str) {
    let dpi = GetDpiForWindow(h);
    let e = CreateWindowExW(0, wide("EDIT").as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL as u32,
        px(ACTION_X - 4, dpi), px(ROW_Y + i as i32 * ROW_H, dpi), px(ROW_X + ROW_W - ACTION_X, dpi), px(ROW_H, dpi), h, null_mut(), GetModuleHandleW(null()), null());
    let f = font(14, false, "Segoe UI", dpi);
    SendMessageW(e, WM_SETFONT, f as usize, 1);
    SetWindowSubclass(e, Some(edit_proc), 1, 0);
    ui(|u| { u.edit = e; u.edit_font = f; u.row = i; });
    with(|a| a.say("A shortcut like ctrl+shift+t, or open followed by a website, file or app. Enter saves.", Tone::Quiet));
    refresh();
    SetFocus(e);
    SendMessageW(e, EM_SETSEL, 0, -1);
}

unsafe fn end_edit(save: bool) {
    let Some((e, f, row)) = ui(|u| { if u.edit.is_null() || u.closing_edit { return None; } u.closing_edit = true; Some((u.edit, u.edit_font, u.row)) }).flatten() else { return };
    let mut buf = vec![0u16; GetWindowTextLengthW(e) as usize + 1];
    GetWindowTextW(e, buf.as_mut_ptr(), buf.len() as i32);
    let text = String::from_utf16_lossy(&buf[..buf.len() - 1]);
    DestroyWindow(e);
    DeleteObject(f);
    ui(|u| { u.edit = null_mut(); u.closing_edit = false; });
    with(|a| if save && !text.trim().is_empty() { a.set_action(row, &text) } else { a.say("Not changed.", Tone::Quiet) });
    refresh();
}

unsafe extern "system" fn edit_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    match m {
        WM_KEYDOWN if w == VK_RETURN as usize || w == VK_ESCAPE as usize => { PostMessageW(GetParent(h), FINISH_EDIT, (w == VK_RETURN as usize) as usize, 0); return 0; }
        WM_CHAR if w == 13 || w == 27 => return 0, // no beep
        WM_KILLFOCUS => { PostMessageW(GetParent(h), FINISH_EDIT, 1, 0); }
        _ => {}
    }
    DefSubclassProc(h, m, w, l)
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r: RECT = zeroed();
            GetClientRect(h, &mut r);
            let mem = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, r.right, r.bottom);
            let old = SelectObject(mem, bmp);
            let auto = ui(|u| u.auto_start).unwrap_or(false);
            with(|a| paint(mem, GetDpiForWindow(h), a, auto));
            BitBlt(dc, 0, 0, r.right, r.bottom, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            EndPaint(h, &ps);
            return 0;
        }
        WM_LBUTTONDOWN => {
            SetFocus(h);
            let dpi = GetDpiForWindow(h) as i32;
            let (x, y) = ((l as i16) as i32 * 96 / dpi, ((l >> 16) as i16) as i32 * 96 / dpi);
            match hit(x, y) {
                Some(Hit::Button(i)) => choose(h, i),
                Some(Hit::Switch(0)) => {
                    let on = !sys::starts_with_windows();
                    let ok = sys::set_start_with_windows(on);
                    ui(|u| u.auto_start = sys::starts_with_windows());
                    with(|a| if !ok { a.say("Windows didn't allow that change.", Tone::Bad) } else { a.say(if on { "Fire Remote will start with Windows." } else { "Fire Remote won't start with Windows." }, Tone::Good) });
                    refresh();
                }
                Some(Hit::Switch(_)) => { with(|a| { let on = !a.test_mode; a.set_test_mode(on) }); refresh(); }
                None => {}
            }
            return 0;
        }
        WM_KEYDOWN => {
            let i = with(|a| a.selected).unwrap_or(0);
            match w as u16 {
                VK_UP => { with(|a| a.selected = i.saturating_sub(1)); refresh(); }
                VK_DOWN => { with(|a| a.selected = (i + 1).min(BUTTONS.len() - 1)); refresh(); }
                VK_RETURN | VK_SPACE => choose(h, i),
                _ => {}
            }
        }
        FINISH_EDIT => { end_edit(w != 0); return 0; }
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            refresh();
        }
        WM_CLOSE => end_edit(true),
        WM_DESTROY => {
            with(|a| a.ui = null_mut());
            if let Some(u) = UI.with(|u| u.borrow_mut().take()) { if !u.edit_font.is_null() && !u.edit.is_null() { DeleteObject(u.edit_font); } GdiplusShutdown(u.gdip); }
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); // hand memory back now that only the tray part is left
        }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}

/// Draws the window into a PNG, for the README and for checking the look without a screen.
pub fn screenshot(file: &str) -> bool {
    unsafe {
        let token = start_drawing();
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, W, H);
        let old = SelectObject(mem, bmp);
        with(|a| paint(mem, 96, a, true));
        SelectObject(mem, old);
        let png = windows_sys::core::GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
        let mut image = null_mut();
        let ok = GdipCreateBitmapFromHBITMAP(bmp, null_mut(), &mut image) == Ok && GdipSaveImageToFile(image.cast(), wide(file).as_ptr(), &png, null()) == Ok;
        GdipDisposeImage(image.cast());
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
        GdiplusShutdown(token);
        ok
    }
}
