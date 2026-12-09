//! Windows layer: layered windows, tray icon, native menu, timer, sound, registry autostart.
//! All game logic is in game.rs; this file only connects it to Win32.

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::game::{Game, MenuItem, Platform, Sound, Surface};
use crate::save::Save;

const WM_TRAY: u32 = WM_APP + 1;
const TIMER_ID: usize = 1;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_wide(dst: &mut [u16], s: &str) {
    let mut n = 0;
    for (d, c) in dst.iter_mut().zip(s.encode_utf16()) {
        *d = c;
        n += 1;
    }
    let n = n.min(dst.len() - 1);
    dst[n] = 0;
}

/// A per-pixel-alpha topmost window that we draw into with a DIB.
struct Layer {
    hwnd: HWND,
    hdc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
    scale: i32,
    last: Vec<u32>,
    pos: (i32, i32),
    visible: bool,
    /// current z-order band: Some(true) = topmost, Some(false) = behind the active window
    on_top: Option<bool>,
}

impl Layer {
    fn new(hwnd: HWND, w: i32, h: i32) -> Layer {
        Layer {
            hwnd,
            hdc: unsafe { CreateCompatibleDC(null_mut()) },
            bmp: null_mut(),
            old: null_mut(),
            bits: null_mut(),
            w,
            h,
            scale: 0,
            last: vec![1; (w * h) as usize],
            pos: (i32::MIN, i32::MIN),
            visible: false,
            on_top: None,
        }
    }

    fn set_scale(&mut self, scale: i32) {
        if scale == self.scale {
            return;
        }
        unsafe {
            if !self.bmp.is_null() {
                SelectObject(self.hdc, self.old);
                DeleteObject(self.bmp);
            }
            let mut bi: BITMAPINFO = zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = self.w * scale;
            bi.bmiHeader.biHeight = -(self.h * scale); // top-down
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = null_mut();
            self.bmp = CreateDIBSection(self.hdc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            self.bits = bits as *mut u32;
            self.old = SelectObject(self.hdc, self.bmp);
        }
        self.scale = scale;
        self.last.iter_mut().for_each(|p| *p = 1); // force redraw
    }

    /// Push a surface to the screen if anything changed.
    fn present(&mut self, s: &Surface, scale: i32) {
        if s.visible != self.visible {
            self.visible = s.visible;
            unsafe { ShowWindow(self.hwnd, if s.visible { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
            self.last.iter_mut().for_each(|p| *p = 1);
        }
        if !s.visible {
            return;
        }
        if self.on_top != Some(s.on_top) {
            self.on_top = Some(s.on_top);
            self.restack();
        }
        self.set_scale(scale);
        let (w, h) = (self.w * scale, self.h * scale);
        if s.canvas.px != self.last {
            self.last.copy_from_slice(&s.canvas.px);
            let out = unsafe { std::slice::from_raw_parts_mut(self.bits, (w * h) as usize) };
            s.canvas.scale_into(scale, out);
            unsafe {
                GdiFlush();
                let pt = POINT { x: s.x, y: s.y };
                let sz = SIZE { cx: w, cy: h };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                UpdateLayeredWindow(self.hwnd, null_mut(), &pt, &sz, self.hdc, &src, 0, &blend, ULW_ALPHA);
            }
            self.pos = (s.x, s.y);
        } else if self.pos != (s.x, s.y) {
            unsafe { SetWindowPos(self.hwnd, null_mut(), s.x, s.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
            self.pos = (s.x, s.y);
        }
    }

    /// Re-apply the z-order: above everything, or just behind the window you're using.
    fn restack(&self) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        unsafe {
            if self.on_top != Some(false) {
                SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
                return;
            }
            SetWindowPos(self.hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
            let fg = GetForegroundWindow();
            if is_work_window(fg) {
                SetWindowPos(self.hwnd, fg, 0, 0, 0, 0, flags);
            }
        }
    }
}

/// A normal app window we can tuck Toast behind (not the desktop, taskbar, a topmost window or Toast).
fn is_work_window(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    unsafe {
        if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 {
            return false;
        }
        let mut buf = [0u16; 32];
        let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&buf[..n]);
        !matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "ToastMain" | "ToastSprite")
    }
}

struct Win {
    main: HWND,
    icon: HICON,
    /// Toast's own window, for checking whether you can see him
    goose: std::cell::Cell<HWND>,
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

impl Platform for Win {
    fn now_ms(&self) -> u64 {
        unsafe { GetTickCount64() }
    }
    fn cursor(&self) -> (i32, i32) {
        let mut p = POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut p) };
        (p.x, p.y)
    }
    fn work_area(&self) -> (i32, i32, i32, i32) {
        let mut r: RECT = unsafe { zeroed() };
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut _ as *mut c_void, 0) };
        (r.left, r.top, r.right, r.bottom)
    }
    fn screen(&self) -> (i32, i32, i32, i32) {
        unsafe { (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
    }
    fn local_time(&self) -> (u32, u32) {
        let mut st = unsafe { zeroed() };
        unsafe { GetLocalTime(&mut st) };
        (st.wYear as u32 * 10000 + st.wMonth as u32 * 100 + st.wDay as u32, st.wHour as u32)
    }
    fn shows_toast_at(&self, x: i32, y: i32) -> bool {
        let g = self.goose.get();
        !g.is_null() && unsafe { WindowFromPoint(POINT { x, y }) } == g
    }
    fn fullscreen_busy(&self) -> bool {
        let mut s: QUERY_USER_NOTIFICATION_STATE = 0;
        let hr = unsafe { SHQueryUserNotificationState(&mut s) };
        hr == 0 && (s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE)
    }
    fn play(&self, s: Sound) {
        unsafe { PlaySoundW(s.wav().as_ptr() as *const u16, null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
    }
    fn notify(&self, title: &str, text: &str) {
        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.main;
            nid.uID = 1;
            nid.uFlags = NIF_INFO;
            copy_wide(&mut nid.szInfoTitle, title);
            copy_wide(&mut nid.szInfo, text);
            nid.dwInfoFlags = NIIF_USER | NIIF_NOSOUND;
            nid.hBalloonIcon = self.icon;
            Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }
    fn autostart(&self) -> bool {
        unsafe {
            let mut key: HKEY = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_READ, &mut key) != 0 {
                return false;
            }
            let r = RegQueryValueExW(key, wide("Toast").as_ptr(), null(), null_mut(), null_mut(), null_mut());
            RegCloseKey(key);
            r == 0
        }
    }
    fn set_autostart(&self, on: bool) {
        unsafe {
            let mut key: HKEY = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_SET_VALUE, &mut key) != 0 {
                return;
            }
            if on {
                if let Ok(exe) = std::env::current_exe() {
                    let v = wide(&format!("\"{}\"", exe.display()));
                    RegSetValueExW(key, wide("Toast").as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32);
                }
            } else {
                RegDeleteValueW(key, wide("Toast").as_ptr());
            }
            RegCloseKey(key);
        }
    }
    fn save_path(&self) -> Option<std::path::PathBuf> {
        let dir = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("Toast");
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir.join("toast.ini"))
    }
}

impl Win {
    fn tray(&self, msg: NOTIFY_ICON_MESSAGE, tip: &str) {
        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.main;
            nid.uID = 1;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAY;
            nid.hIcon = self.icon;
            copy_wide(&mut nid.szTip, tip);
            Shell_NotifyIconW(msg, &nid);
        }
    }
}

struct App {
    os: Win,
    game: Game,
    goose: Layer,
    garden: Layer,
    tomato: Layer,
    mini: Layer,
    toy: Layer,
    interval: u32,
    since_top: u64,
    since_fg: u64,
    last_fg: HWND,
    since_tray: u64,
    last_tip: String,
    tray_msg: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None, // re-entrant message while we're busy: let Windows handle it
    })
}

impl App {
    /// Run a game step, then push everything to the screen.
    fn tick(&mut self) {
        self.game.tick(&self.os);
        self.present();
    }

    fn present(&mut self) {
        if self.game.quit {
            self.os.tray(NIM_DELETE, "");
            unsafe { PostQuitMessage(0) };
            return;
        }
        let s = self.game.scale();
        self.goose.present(&self.game.goose, s);
        self.garden.present(&self.game.garden, s);
        self.tomato.present(&self.game.tomato, s);
        self.mini.present(&self.game.mini, self.game.mini_scale());
        self.toy.present(&self.game.toy, s);

        let now = self.os.now_ms();
        let layers = [&self.goose, &self.garden, &self.mini, &self.toy];
        if now - self.since_top > 5000 {
            // other apps can push themselves above us: stay on top where we should be
            self.since_top = now;
            for l in layers.iter().filter(|l| l.visible && l.on_top == Some(true)) {
                l.restack();
            }
        }
        if now - self.since_fg > 500 {
            // discreet: when you switch windows, slip in behind the new one
            self.since_fg = now;
            let fg = unsafe { GetForegroundWindow() };
            if fg != self.last_fg {
                self.last_fg = fg;
                for l in layers.iter().filter(|l| l.visible && l.on_top == Some(false)) {
                    l.restack();
                }
            }
        }
        if now - self.since_tray > 1000 {
            self.since_tray = now;
            let tip = self.game.tooltip();
            if tip != self.last_tip {
                self.os.tray(NIM_MODIFY, &tip);
                self.last_tip = tip;
            }
        }
        let want = self.game.interval_ms();
        if want != self.interval {
            self.interval = want;
            unsafe { SetTimer(self.os.main, TIMER_ID, want, None) };
        }
    }
}

unsafe fn build_menu(items: &[MenuItem]) -> HMENU {
    let m = CreatePopupMenu();
    for it in items {
        match it {
            MenuItem::Sep => {
                AppendMenuW(m, MF_SEPARATOR, 0, null());
            }
            MenuItem::Item { id, label, checked, enabled } => {
                let flags = MF_STRING | if *checked { MF_CHECKED } else { 0 } | if *enabled { 0 } else { MF_GRAYED };
                AppendMenuW(m, flags, *id, wide(label).as_ptr());
            }
            MenuItem::Sub { label, items } => {
                AppendMenuW(m, MF_POPUP, build_menu(items) as usize, wide(label).as_ptr());
            }
        }
    }
    m
}

fn show_menu(hwnd: HWND) {
    let items = match with_app(|a| a.game.menu(&a.os)) {
        Some(m) => m,
        None => return,
    };
    let (x, y) = with_app(|a| a.os.cursor()).unwrap_or((0, 0));
    let cmd = unsafe {
        let menu = build_menu(&items);
        SetForegroundWindow(hwnd);
        let c = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, x, y, 0, hwnd, null());
        DestroyMenu(menu); // destroys submenus too
        PostMessageW(hwnd, WM_NULL, 0, 0);
        c
    };
    if cmd > 0 {
        with_app(|a| {
            a.game.command(&a.os, cmd as usize);
            a.present();
        });
    }
}

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            with_app(|a| a.tick());
            0
        }
        WM_TRAY => {
            let ev = (lp & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP || ev == WM_CONTEXTMENU {
                show_menu(hwnd);
            }
            0
        }
        WM_QUERYENDSESSION => {
            with_app(|a| a.game.write_save(&a.os));
            1
        }
        _ => {
            let taskbar = with_app(|a| a.tray_msg).unwrap_or(0);
            if taskbar != 0 && msg == taskbar {
                // Explorer restarted: put the tray icon back
                with_app(|a| {
                    let tip = a.game.tooltip();
                    a.os.tray(NIM_ADD, &tip);
                });
                return 0;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

/// Mouse handling shared by the goose and garden windows.
unsafe extern "system" fn sprite_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_CLOSE => {
            // asked to close (e.g. the installer updating Toast): save, then quit cleanly
            with_app(|a| a.game.write_save(&a.os));
            PostQuitMessage(0);
            0
        }
        WM_LBUTTONDOWN => {
            let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
            SetCapture(hwnd);
            with_app(|a| {
                if hwnd == a.goose.hwnd {
                    a.game.goose_down(&a.os);
                } else if hwnd == a.mini.hwnd {
                    a.game.mini_down(&a.os);
                } else if hwnd == a.toy.hwnd {
                    a.game.toy_down(&a.os);
                } else {
                    let ly = y / a.game.scale().max(1);
                    a.game.garden_down(&a.os, ly);
                }
                a.present();
            });
            0
        }
        WM_MOUSEMOVE => {
            with_app(|a| {
                a.game.mouse_move(&a.os);
                a.present();
            });
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            with_app(|a| {
                a.game.mouse_up(&a.os);
                a.present();
            });
            0
        }
        WM_RBUTTONUP => {
            if let Some(main) = with_app(|a| a.os.main) {
                show_menu(main);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn make_class(name: &[u16], proc_: WNDPROC, icon: HICON) {
    let mut wc: WNDCLASSEXW = zeroed();
    wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
    wc.lpfnWndProc = proc_;
    wc.hInstance = GetModuleHandleW(null());
    wc.hIcon = icon;
    wc.hCursor = LoadCursorW(null_mut(), IDC_HAND);
    wc.lpszClassName = name.as_ptr();
    RegisterClassExW(&wc);
}

unsafe fn make_layered(class: &[u16], click_through: bool) -> HWND {
    let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
    if click_through {
        ex |= WS_EX_TRANSPARENT;
    }
    CreateWindowExW(ex, class.as_ptr(), wide("Toast").as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), GetModuleHandleW(null()), null())
}

pub fn run() {
    unsafe {
        // one Toast at a time
        let _mutex = CreateMutexW(null(), 1, wide("Local\\ToastDesktopGoose").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinst = GetModuleHandleW(null());
        let icon = LoadIconW(hinst, 1 as *const u16);

        let (main_c, sprite_c) = (wide("ToastMain"), wide("ToastSprite"));
        make_class(&main_c, Some(main_proc), icon);
        make_class(&sprite_c, Some(sprite_proc), icon);
        let main = CreateWindowExW(0, main_c.as_ptr(), wide("Toast").as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), hinst, null());

        let os = Win { main, icon, goose: std::cell::Cell::new(null_mut()) };
        let existing = os.save_path().and_then(|p| std::fs::read_to_string(p).ok());
        let mut save = existing.as_deref().map(Save::parse).unwrap_or_default();
        if existing.is_none() {
            let dpi = GetDpiForSystem().max(96) as i32;
            save.size = ((3 * dpi + 48) / 96).clamp(2, 5) as u32;
        }
        os.tray(NIM_ADD, "Toast");
        let game = Game::new(&os, save, existing.is_none());
        let app = App {
            game,
            goose: Layer::new(make_layered(&sprite_c, false), crate::pet::CW, crate::pet::CH),
            garden: Layer::new(make_layered(&sprite_c, false), crate::garden::GW, crate::garden::GH),
            tomato: Layer::new(make_layered(&sprite_c, true), 11, 11),
            mini: Layer::new(make_layered(&sprite_c, false), crate::garden::MW, crate::garden::MH),
            toy: Layer::new(make_layered(&sprite_c, false), crate::toy::TW, crate::toy::TH),
            interval: 0,
            since_top: 0,
            since_fg: 0,
            last_fg: null_mut(),
            since_tray: 0,
            last_tip: String::new(),
            tray_msg: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            os,
        };
        app.os.goose.set(app.goose.hwnd);
        APP.with(|a| *a.borrow_mut() = Some(app));
        with_app(|a| a.tick());

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        with_app(|a| {
            a.game.write_save(&a.os);
            a.os.tray(NIM_DELETE, "");
        });
    }
}
