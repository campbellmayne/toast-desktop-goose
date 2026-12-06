//! Windows shell: layered windows, tray icon, menu, timers, sound, saving.
//! All game logic lives in pet.rs / pomodoro.rs / save.rs; this file only wires it to Win32.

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

use crate::garden::{self, GH, GW, LABEL_BOTTOM, LABEL_TOP};
use crate::gfx::Canvas;
use crate::pet::{Ctx, Out, Pet, State, CH, CW};
use crate::pomodoro::{Event, Phase, Pomodoro};
use crate::save::{self, Hat, Save, HATS};

static HONK: &[u8] = include_bytes!("../assets/honk.wav");
static HONK_ANGRY: &[u8] = include_bytes!("../assets/honk_angry.wav");
static DONE: &[u8] = include_bytes!("../assets/done.wav");

const WM_TRAY: u32 = WM_APP + 1;
const TIMER_ID: usize = 1;

// menu ids
const ID_START: usize = 100;
const ID_PAUSE: usize = 101;
const ID_RESUME: usize = 102;
const ID_SKIP: usize = 103;
const ID_STOP: usize = 104;
const ID_FEED: usize = 105;
const ID_CALL: usize = 106;
const ID_HIDE: usize = 107;
const ID_SOUND: usize = 108;
const ID_AUTOSTART: usize = 109;
const ID_AUTOBREAK: usize = 110;
const ID_AUTOFOCUS: usize = 111;
const ID_QUIT: usize = 112;
const ID_FOCUS_BASE: usize = 200; // + minutes
const ID_BREAK_BASE: usize = 300;
const ID_LONG_BASE: usize = 400;
const ID_HAT_BASE: usize = 500;
const ID_SIZE_BASE: usize = 600;

const FOCUS_CHOICES: [u32; 9] = [10, 15, 20, 25, 30, 35, 45, 50, 60];
const BREAK_CHOICES: [u32; 5] = [3, 5, 10, 15, 20];
const LONG_CHOICES: [u32; 4] = [0, 15, 20, 30];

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
    scale: i32,
    canvas: Canvas,
    last: Vec<u32>,
    pos: (i32, i32),
    visible: bool,
}

impl Layer {
    fn new(hwnd: HWND, w: i32, h: i32, scale: i32) -> Layer {
        let mut l = Layer {
            hwnd,
            hdc: unsafe { CreateCompatibleDC(null_mut()) },
            bmp: null_mut(),
            old: null_mut(),
            bits: null_mut(),
            scale: 0,
            canvas: Canvas::new(w, h),
            last: vec![1; (w * h) as usize],
            pos: (i32::MIN, i32::MIN),
            visible: false,
        };
        l.set_scale(scale);
        l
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
            bi.bmiHeader.biWidth = self.canvas.w * scale;
            bi.bmiHeader.biHeight = -(self.canvas.h * scale); // top-down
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

    fn size(&self) -> (i32, i32) {
        (self.canvas.w * self.scale, self.canvas.h * self.scale)
    }

    /// Push the canvas to the screen if anything changed.
    fn present(&mut self, x: i32, y: i32) {
        if !self.visible {
            return;
        }
        let (w, h) = self.size();
        if self.canvas.px != self.last {
            self.last.copy_from_slice(&self.canvas.px);
            let out = unsafe { std::slice::from_raw_parts_mut(self.bits, (w * h) as usize) };
            self.canvas.scale_into(self.scale, out);
            unsafe {
                GdiFlush();
                let pt = POINT { x, y };
                let sz = SIZE { cx: w, cy: h };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                UpdateLayeredWindow(self.hwnd, null_mut(), &pt, &sz, self.hdc, &src, 0, &blend, ULW_ALPHA);
            }
            self.pos = (x, y);
        } else if self.pos != (x, y) {
            unsafe {
                SetWindowPos(self.hwnd, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            self.pos = (x, y);
        }
    }

    fn show(&mut self, on: bool) {
        if self.visible == on {
            return;
        }
        self.visible = on;
        unsafe {
            ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        self.last.iter_mut().for_each(|p| *p = 1);
    }

    fn topmost(&self) {
        unsafe {
            SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

#[derive(PartialEq)]
enum Drag {
    None,
    /// pressed on the goose, not moved yet
    GoosePress { sx: i32, sy: i32, ox: f32, oy: f32 },
    Goose { ox: f32, oy: f32 },
    GardenPress { sx: i32, sy: i32, ox: i32, oy: i32 },
    Garden { ox: i32, oy: i32 },
    Tomato { golden: bool, sx: i32, sy: i32 },
}

struct App {
    main: HWND,
    goose: Layer,
    garden: Layer,
    tomato: Layer,
    pet: Pet,
    pomo: Pomodoro,
    save: Save,
    harvested: bool,
    drag: Drag,
    last_tick: u64,
    clock: f32,
    interval: u32,
    since_save: f32,
    since_slow: f32,
    since_top: f32,
    area: (i32, i32, i32, i32),
    fullscreen: bool,
    icon: HICON,
    tray_msg: u32,
    rng: u64,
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

fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn local() -> (u32, u32) {
    let mut st = unsafe { zeroed() };
    unsafe { GetLocalTime(&mut st) };
    (st.wYear as u32 * 10000 + st.wMonth as u32 * 100 + st.wDay as u32, st.wHour as u32)
}

fn save_path() -> Option<std::path::PathBuf> {
    let dir = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("Toast");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("toast.ini"))
}

fn work_area() -> (i32, i32, i32, i32) {
    let mut r: RECT = unsafe { zeroed() };
    unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut _ as *mut c_void, 0) };
    (r.left, r.top, r.right, r.bottom)
}

fn cursor() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

fn is_fullscreen_busy() -> bool {
    let mut s: QUERY_USER_NOTIFICATION_STATE = 0;
    let hr = unsafe { SHQueryUserNotificationState(&mut s) };
    hr == 0 && (s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE)
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn autostart_enabled() -> bool {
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

fn set_autostart(on: bool) {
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

impl App {
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    fn play(&self, wav: &'static [u8]) {
        if self.save.sound && !self.fullscreen {
            unsafe { PlaySoundW(wav.as_ptr() as *const u16, null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
        }
    }

    fn handle(&mut self, outs: Vec<Out>) {
        for o in outs {
            match o {
                Out::Honk { angry } => self.play(if angry { HONK_ANGRY } else { HONK }),
                Out::Steal => {
                    if self.save.tomatoes > 0 {
                        self.save.tomatoes -= 1;
                        self.save.eaten += 1;
                        self.pet.feed(false);
                    } else if self.save.golden > 0 {
                        self.save.golden -= 1;
                        self.save.eaten += 1;
                        self.pet.feed(true);
                    }
                }
                Out::Caught => {}
            }
        }
    }

    fn garden_pos(&self) -> (i32, i32) {
        let (gw, gh) = self.garden.size();
        let (l, t, r, b) = self.area;
        if self.save.garden_x == i32::MIN {
            (r - gw - 24, (b - gh).max(t))
        } else {
            (self.save.garden_x.clamp(l - gw / 2, r - gw / 2), (b - gh).max(t))
        }
    }

    fn balloon(&self, title: &str, text: &str) {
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

    fn tray(&self, msg: NOTIFY_ICON_MESSAGE) {
        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.main;
            nid.uID = 1;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAY;
            nid.hIcon = self.icon;
            copy_wide(&mut nid.szTip, &self.tooltip());
            Shell_NotifyIconW(msg, &nid);
        }
    }

    fn tooltip(&self) -> String {
        let t = match (self.pomo.phase, self.pomo.running) {
            (Phase::Idle, _) => "Toast".to_string(),
            (Phase::Focus, true) => format!("Toast - focus {} left", self.pomo.clock()),
            (Phase::Focus, false) => format!("Toast - focus paused ({})", self.pomo.clock()),
            (_, true) => format!("Toast - break {} left", self.pomo.clock()),
            (_, false) => "Toast - break ready, click to start".to_string(),
        };
        format!("{}\nMood: {}", t, self.pet.mood())
    }

    fn session_done(&mut self) {
        let (date, _) = local();
        self.save.record_session(date);
        self.harvested = true;
        let golden = self.save.sessions_total >= save::GOLDEN_UNLOCK && self.rand() < 0.2;
        if golden {
            self.save.golden += 1;
        } else {
            self.save.tomatoes += 1;
        }
        let outs = self.pet.celebrate();
        self.handle(outs);
        self.play(DONE);
        let mut text = format!(
            "A {} tomato is ripe. Drag it from the pot to Toast. Sessions today: {}.",
            if golden { "golden" } else { "juicy" },
            self.save.sessions_today
        );
        if let Some(u) = save::unlocked_now(self.save.sessions_total) {
            text = format!("You unlocked: {}! {}", u, text);
            if let Some(h) = HATS.iter().find(|h| h.name() == u) {
                self.save.hat = *h;
            }
        }
        self.balloon("Focus session complete!", &text);
        self.write_save();
    }

    fn write_save(&mut self) {
        self.save.hunger = self.pet.hunger;
        self.save.annoy = self.pet.annoy;
        self.save.last_seen = now_unix();
        self.save.settings = self.pomo.settings;
        if let Some(p) = save_path() {
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, self.save.serialize()).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        }
        self.since_save = 0.0;
    }

    fn tick(&mut self) {
        let now = unsafe { GetTickCount64() };
        let dt_ms = now.saturating_sub(self.last_tick);
        self.last_tick = now;
        let dt = dt_ms as f32 / 1000.0;
        self.clock += dt;
        self.since_slow += dt;
        self.since_save += dt;
        self.since_top += dt;

        // slow housekeeping every 2 s
        if self.since_slow >= 2.0 {
            self.since_slow = 0.0;
            self.area = work_area();
            let fs = is_fullscreen_busy();
            if fs != self.fullscreen {
                self.fullscreen = fs;
            }
            let (date, _) = local();
            self.save.roll_day(date);
            self.tray(NIM_MODIFY);
        }

        match self.pomo.tick(dt_ms) {
            Some(Event::FocusDone) => self.session_done(),
            Some(Event::BreakDone) => {
                self.play(HONK);
                self.balloon("Break's over", "Ready for another focus session? Toast is.");
            }
            None => {}
        }
        if self.pomo.phase == Phase::Focus {
            self.harvested = false;
        }

        let (gx, gy) = self.garden_pos();
        let (gw, gh) = self.garden.size();
        let (_, hour) = local();
        let ctx = Ctx {
            area: self.area,
            cursor: cursor(),
            garden: (gx, gy, gx + gw, gy + gh),
            focus: self.pomo.is_focus(),
            night: !(6..23).contains(&hour),
            tomatoes: self.save.tomatoes + self.save.golden,
        };
        if let Drag::Goose { ox, oy } = self.drag {
            let (cx, cy) = cursor();
            self.pet.x = cx as f32 - ox;
            self.pet.y = cy as f32 - oy;
        }
        let outs = self.pet.update(dt, &ctx);
        self.handle(outs);

        let show = !self.save.hidden && !self.fullscreen;
        self.goose.show(show);
        self.garden.show(show);
        if self.since_top > 5.0 && show {
            self.since_top = 0.0;
            self.goose.topmost();
            self.garden.topmost();
        }

        // draw
        self.pet.draw(&mut self.goose.canvas, self.save.hat);
        self.goose.present(self.pet.x as i32, self.pet.y as i32);
        garden::draw(&mut self.garden.canvas, &self.pomo, self.harvested, self.save.tomatoes, self.save.golden);
        self.garden.present(gx, gy);
        if let Drag::Tomato { .. } = self.drag {
            let (cx, cy) = cursor();
            let (tw, th) = self.tomato.size();
            self.tomato.present(cx - tw / 2, cy - th / 2);
        }

        if self.since_save > 60.0 {
            self.write_save();
        }

        let want = match self.drag {
            Drag::None => self.pet.tick_hint(),
            _ => 16,
        };
        let want = if !show { 1000 } else { want };
        if want != self.interval {
            self.interval = want;
            unsafe { SetTimer(self.main, TIMER_ID, want, None) };
        }
    }

    fn set_scale(&mut self, s: i32) {
        self.save.size = s as u32;
        self.pet.scale = s;
        self.goose.set_scale(s);
        self.garden.set_scale(s);
        self.tomato.set_scale(s);
        let (l, _, r, b) = self.area;
        let (w, h) = self.pet.size();
        self.pet.x = self.pet.x.min((r - w) as f32).max(l as f32);
        self.pet.y = self.pet.y.min((b - h) as f32);
    }

    // ------------------------------------------------------------ mouse
    fn goose_down(&mut self) {
        let (cx, cy) = cursor();
        self.drag = Drag::GoosePress { sx: cx, sy: cy, ox: cx as f32 - self.pet.x, oy: cy as f32 - self.pet.y };
        unsafe { SetCapture(self.goose.hwnd) };
    }

    fn garden_down(&mut self, ly: i32) {
        let (cx, cy) = cursor();
        // the timer label always moves the pot / toggles the timer; anywhere else grabs a tomato
        let on_label = (LABEL_TOP..LABEL_BOTTOM).contains(&ly);
        if !on_label && self.save.tomatoes + self.save.golden > 0 {
            let golden = self.save.tomatoes == 0;
            self.tomato.canvas.clear();
            self.tomato.canvas.blit(if golden { crate::atlas::GOLDEN } else { crate::atlas::TOMATO }, 0, 0, false);
            self.tomato.show(true);
            self.drag = Drag::Tomato { golden, sx: cx, sy: cy };
        } else {
            let (gx, gy) = self.garden_pos();
            self.drag = Drag::GardenPress { sx: cx, sy: cy, ox: cx - gx, oy: cy - gy };
        }
        unsafe { SetCapture(self.garden.hwnd) };
        self.tick();
    }

    fn toggle_timer(&mut self) {
        match (self.pomo.phase, self.pomo.running) {
            (Phase::Idle, _) => self.pomo.start_focus(),
            (_, true) => self.pomo.pause(),
            (_, false) => self.pomo.resume(),
        }
    }

    fn mouse_move(&mut self) {
        let (cx, cy) = cursor();
        match self.drag {
            Drag::GoosePress { sx, sy, ox, oy } if (cx - sx).abs() + (cy - sy).abs() > 6 => {
                self.pet.pick_up();
                self.drag = Drag::Goose { ox, oy };
            }
            Drag::GardenPress { sx, sy, ox, oy } if (cx - sx).abs() + (cy - sy).abs() > 6 => {
                self.drag = Drag::Garden { ox, oy };
            }
            Drag::Garden { ox, oy } => {
                self.save.garden_x = cx - ox;
                self.save.garden_y = cy - oy; // ignored: the pot always sits on the taskbar
                let (gx, gy) = self.garden_pos();
                self.garden.present(gx, gy);
            }
            Drag::Goose { .. } | Drag::Tomato { .. } => self.tick(),
            _ => {}
        }
    }

    fn mouse_up(&mut self) {
        let drag = std::mem::replace(&mut self.drag, Drag::None);
        unsafe { ReleaseCapture() };
        match drag {
            Drag::GoosePress { .. } => {
                let outs = self.pet.click(self.clock);
                self.handle(outs);
            }
            Drag::Goose { .. } => {
                let outs = self.pet.drop_down(self.clock);
                self.handle(outs);
            }
            Drag::GardenPress { .. } => self.toggle_timer(),
            Drag::Garden { .. } => self.write_save(),
            Drag::Tomato { golden, sx, sy } => {
                self.tomato.show(false);
                let (cx, cy) = cursor();
                if (cx - sx).abs() + (cy - sy).abs() <= 6 {
                    // just a click on the pot
                    self.toggle_timer();
                }
                let (l, t, r, b) = self.pet.hit_rect();
                let fed = cx >= l && cx < r && cy >= t && cy < b && !matches!(self.pet.state, State::Eat { .. });
                if fed {
                    if golden {
                        self.save.golden -= 1;
                    } else {
                        self.save.tomatoes -= 1;
                    }
                    self.save.eaten += 1;
                    self.pet.feed(golden);
                    self.write_save();
                }
            }
            Drag::None => {}
        }
        self.tick();
    }

    // ------------------------------------------------------------ menu
    fn build_menu(&self) -> HMENU {
        unsafe {
            let m = CreatePopupMenu();
            let add = |menu: HMENU, flags: u32, id: usize, text: &str| {
                AppendMenuW(menu, flags, id, wide(text).as_ptr());
            };
            let chk = |b: bool| if b { MF_CHECKED } else { MF_UNCHECKED };
            let s = &self.save;
            add(m, MF_STRING | MF_DISABLED, 0, &format!("Toast is {}  (hunger {:.0}%)", self.pet.mood().to_lowercase(), self.pet.hunger));
            add(m, MF_SEPARATOR, 0, "");
            match (self.pomo.phase, self.pomo.running) {
                (Phase::Idle, _) => add(m, MF_STRING, ID_START, &format!("Start focus ({} min)", self.pomo.settings.focus_min)),
                (ph, running) => {
                    let what = if ph == Phase::Focus { "focus" } else { "break" };
                    add(m, MF_STRING | MF_DISABLED, 0, &format!("{} {} left", if ph == Phase::Focus { "Focus" } else { "Break" }, self.pomo.clock()));
                    if running {
                        add(m, MF_STRING, ID_PAUSE, &format!("Pause {}", what));
                    } else {
                        add(m, MF_STRING, ID_RESUME, &format!("Start {}", what));
                    }
                    add(m, MF_STRING, ID_SKIP, &format!("Skip {}", what));
                    add(m, MF_STRING, ID_STOP, "Stop timer");
                }
            }
            let timer = CreatePopupMenu();
            let fm = CreatePopupMenu();
            for v in FOCUS_CHOICES {
                add(fm, MF_STRING | chk(self.pomo.settings.focus_min == v), ID_FOCUS_BASE + v as usize, &format!("{} min", v));
            }
            let bm = CreatePopupMenu();
            for v in BREAK_CHOICES {
                add(bm, MF_STRING | chk(self.pomo.settings.break_min == v), ID_BREAK_BASE + v as usize, &format!("{} min", v));
            }
            let lm = CreatePopupMenu();
            for v in LONG_CHOICES {
                let label = if v == 0 { "Off".to_string() } else { format!("{} min (every 4 sessions)", v) };
                add(lm, MF_STRING | chk(self.pomo.settings.long_break_min == v), ID_LONG_BASE + v as usize, &label);
            }
            add(timer, MF_POPUP, fm as usize, "Focus length");
            add(timer, MF_POPUP, bm as usize, "Break length");
            add(timer, MF_POPUP, lm as usize, "Long break");
            add(timer, MF_STRING | chk(self.pomo.settings.auto_break), ID_AUTOBREAK, "Start breaks automatically");
            add(timer, MF_STRING | chk(self.pomo.settings.auto_focus), ID_AUTOFOCUS, "Start next focus automatically");
            add(m, MF_POPUP, timer as usize, "Timer settings");
            add(m, MF_SEPARATOR, 0, "");

            let n = s.tomatoes + s.golden;
            add(m, MF_STRING | if n == 0 { MF_GRAYED } else { 0 }, ID_FEED, &format!("Let Toast have a tomato ({} in basket)", n));
            let wardrobe = CreatePopupMenu();
            for h in HATS {
                let unlocked = s.hat_unlocked(h);
                let label = if unlocked { h.name().to_string() } else { format!("{}  (locked: {} sessions)", h.name(), h.unlock_at()) };
                add(wardrobe, MF_STRING | chk(s.hat == h) | if unlocked { 0 } else { MF_GRAYED }, ID_HAT_BASE + h as usize, &label);
            }
            add(m, MF_POPUP, wardrobe as usize, "Wardrobe");
            let stats = CreatePopupMenu();
            add(stats, MF_STRING | MF_DISABLED, 0, &format!("Focus sessions: {}", s.sessions_total));
            add(stats, MF_STRING | MF_DISABLED, 0, &format!("Today: {}   Best day: {}", s.sessions_today, s.best_day));
            add(stats, MF_STRING | MF_DISABLED, 0, &format!("Tomatoes eaten: {}", s.eaten));
            match save::next_unlock(s.sessions_total) {
                Some((at, what)) => add(stats, MF_STRING | MF_DISABLED, 0, &format!("Next unlock: {} in {} sessions", what, at - s.sessions_total)),
                None => add(stats, MF_STRING | MF_DISABLED, 0, "Everything unlocked!"),
            }
            add(m, MF_POPUP, stats as usize, "Stats");
            let size = CreatePopupMenu();
            for (v, name) in [(2, "Small"), (3, "Medium"), (4, "Large"), (5, "Huge")] {
                add(size, MF_STRING | chk(s.size == v), ID_SIZE_BASE + v as usize, name);
            }
            add(m, MF_POPUP, size as usize, "Size");
            add(m, MF_STRING, ID_CALL, "Call Toast over");
            add(m, MF_STRING | chk(s.hidden), ID_HIDE, "Hide Toast");
            add(m, MF_STRING | chk(s.sound), ID_SOUND, "Sounds");
            add(m, MF_STRING | chk(autostart_enabled()), ID_AUTOSTART, "Start with Windows");
            add(m, MF_SEPARATOR, 0, "");
            add(m, MF_STRING, ID_QUIT, "Quit");
            m
        }
    }

    fn command(&mut self, id: usize) {
        let st = &mut self.pomo.settings;
        match id {
            ID_START => self.pomo.start_focus(),
            ID_PAUSE => self.pomo.pause(),
            ID_RESUME => self.pomo.resume(),
            ID_SKIP => self.pomo.skip(),
            ID_STOP => self.pomo.stop(),
            ID_FEED => self.pet.go_eat(),
            ID_CALL => {
                let (cx, cy) = cursor();
                let (w, h) = self.pet.size();
                self.pet.x = (cx - w / 2) as f32;
                self.pet.y = (cy - h / 2) as f32;
                self.save.hidden = false;
                let outs = self.pet.drop_down(-100.0);
                self.handle(outs);
            }
            ID_HIDE => self.save.hidden = !self.save.hidden,
            ID_SOUND => self.save.sound = !self.save.sound,
            ID_AUTOSTART => set_autostart(!autostart_enabled()),
            ID_AUTOBREAK => st.auto_break = !st.auto_break,
            ID_AUTOFOCUS => st.auto_focus = !st.auto_focus,
            ID_QUIT => {
                self.write_save();
                self.tray(NIM_DELETE);
                unsafe { PostQuitMessage(0) };
                return;
            }
            x if (ID_FOCUS_BASE..ID_BREAK_BASE).contains(&x) => {
                st.focus_min = (x - ID_FOCUS_BASE) as u32;
                if self.pomo.phase == Phase::Idle {
                    self.pomo.stop();
                }
            }
            x if (ID_BREAK_BASE..ID_LONG_BASE).contains(&x) => st.break_min = (x - ID_BREAK_BASE) as u32,
            x if (ID_LONG_BASE..ID_HAT_BASE).contains(&x) => st.long_break_min = (x - ID_LONG_BASE) as u32,
            x if (ID_HAT_BASE..ID_SIZE_BASE).contains(&x) => {
                let h = Hat::from_u32((x - ID_HAT_BASE) as u32);
                if self.save.hat_unlocked(h) {
                    self.save.hat = h;
                }
            }
            x if (ID_SIZE_BASE..ID_SIZE_BASE + 10).contains(&x) => self.set_scale((x - ID_SIZE_BASE) as i32),
            _ => return,
        }
        self.write_save();
        self.tick();
    }
}

fn show_menu(hwnd: HWND) {
    let menu = match with_app(|a| a.build_menu()) {
        Some(m) => m,
        None => return,
    };
    let (x, y) = cursor();
    let cmd = unsafe {
        SetForegroundWindow(hwnd);
        let c = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, x, y, 0, hwnd, null());
        DestroyMenu(menu); // destroys submenus too
        PostMessageW(hwnd, WM_NULL, 0, 0);
        c
    };
    if cmd > 0 {
        with_app(|a| a.command(cmd as usize));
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
            with_app(|a| a.write_save());
            1
        }
        WM_DESTROY => {
            with_app(|a| {
                a.write_save();
                a.tray(NIM_DELETE);
            });
            PostQuitMessage(0);
            0
        }
        _ => {
            let taskbar = with_app(|a| a.tray_msg).unwrap_or(0);
            if taskbar != 0 && msg == taskbar {
                // Explorer restarted: put the tray icon back
                with_app(|a| a.tray(NIM_ADD));
                return 0;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

unsafe extern "system" fn goose_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN => {
            with_app(|a| a.goose_down());
            0
        }
        WM_MOUSEMOVE => {
            with_app(|a| a.mouse_move());
            0
        }
        WM_LBUTTONUP => {
            with_app(|a| a.mouse_up());
            0
        }
        WM_RBUTTONUP => {
            if let Some(main) = with_app(|a| a.main) {
                show_menu(main);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn garden_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN => {
            let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
            with_app(|a| {
                let ly = y / a.garden.scale.max(1);
                a.garden_down(ly)
            });
            0
        }
        WM_MOUSEMOVE => {
            with_app(|a| a.mouse_move());
            0
        }
        WM_LBUTTONUP => {
            with_app(|a| a.mouse_up());
            0
        }
        WM_RBUTTONUP => {
            if let Some(main) = with_app(|a| a.main) {
                show_menu(main);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn make_class(name: &[u16], proc_: WNDPROC, icon: HICON) {
    let hinst = GetModuleHandleW(null());
    let mut wc: WNDCLASSEXW = zeroed();
    wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
    wc.lpfnWndProc = proc_;
    wc.hInstance = hinst;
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

        let (main_c, goose_c, garden_c, tomato_c) = (wide("ToastMain"), wide("ToastGoose"), wide("ToastGarden"), wide("ToastTomato"));
        make_class(&main_c, Some(main_proc), icon);
        make_class(&goose_c, Some(goose_proc), icon);
        make_class(&garden_c, Some(garden_proc), icon);
        make_class(&tomato_c, Some(goose_proc), icon);

        let main = CreateWindowExW(0, main_c.as_ptr(), wide("Toast").as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), hinst, null());

        // load save
        let path = save_path();
        let existing = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
        let mut save = existing.as_deref().map(Save::parse).unwrap_or_default();
        if existing.is_none() {
            let dpi = GetDpiForSystem().max(96) as i32;
            save.size = ((3 * dpi + 48) / 96).clamp(2, 5) as u32;
        }
        save.apply_absence(now_unix());
        let (date, _) = local();
        save.roll_day(date);

        let scale = save.size as i32;
        let area = work_area();
        let seed = GetTickCount64() ^ (now_unix() << 20);
        let (pw, ph) = (CW * scale, CH * scale);
        let pet = Pet::new(((area.0 + area.2) / 2 - pw / 2) as f32, (area.3 - ph) as f32, scale, save.hunger, save.annoy, seed);

        let app = App {
            main,
            goose: Layer::new(make_layered(&goose_c, false), CW, CH, scale),
            garden: Layer::new(make_layered(&garden_c, false), GW, GH, scale),
            tomato: Layer::new(make_layered(&tomato_c, true), 11, 11, scale),
            pet,
            pomo: Pomodoro::new(save.settings),
            save,
            harvested: false,
            drag: Drag::None,
            last_tick: GetTickCount64(),
            clock: 0.0,
            interval: 100,
            since_save: 0.0,
            since_slow: 10.0,
            since_top: 0.0,
            area,
            fullscreen: false,
            icon,
            tray_msg: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            rng: seed | 1,
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        with_app(|a| {
            a.tray(NIM_ADD);
            if existing.is_none() {
                a.balloon(
                    "Toast has arrived!",
                    "Click his pot to start a focus session. Each one grows a tomato. Drag a tomato from the pot onto Toast to feed him. Right-click for more.",
                );
            }
            a.tick();
        });
        SetTimer(main, TIMER_ID, 100, None);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
