//! macOS layer: borderless see-through panels above the Dock, a menu-bar item with the timer,
//! NSSound honks and a LaunchAgent for "Open at login". All game logic is in game.rs.
//!
//! Game coordinates are points with the origin at the top-left of the primary screen
//! (y down). Cocoa uses bottom-left (y up), so we flip with the primary screen height.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBitmapImageRep, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSDeviceRGBColorSpace, NSEvent, NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSPanel, NSScreen,
    NSSound, NSStatusBar, NSStatusItem, NSVariableStatusItemLength, NSView, NSWindowCollectionBehavior, NSWindowOcclusionState, NSWindowStyleMask,
};
use objc2_foundation::{ns_string, NSData, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSTimer};

use crate::game::{Game, MenuItem, Platform, Sound, Surface};
use crate::save::Save;

const LAUNCH_AGENT: &str = "com.toast.desktopgoose";

/// NSStatusWindowLevel: above the Dock and every app window.
const LEVEL_ON_TOP: isize = 25;
/// kCGDesktopIconWindowLevelKey
const DESKTOP_ICON_LEVEL_KEY: i32 = 18;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGWindowLevelForKey(key: i32) -> i32;
}

/// Just above the desktop icons: behind every app window (discreet mode).
fn level_behind() -> isize {
    unsafe { CGWindowLevelForKey(DESKTOP_ICON_LEVEL_KEY) as isize + 1 }
}

struct Mac {
    start: Instant,
    mtm: MainThreadMarker,
    /// keep playing sounds alive
    sounds: RefCell<Vec<Retained<NSSound>>>,
    /// Toast's own panel, for checking whether you can see him
    goose: RefCell<Option<Retained<NSPanel>>>,
}

impl Mac {
    fn primary_height(&self) -> f64 {
        let screens = NSScreen::screens(self.mtm);
        if screens.count() > 0 {
            screens.objectAtIndex(0).frame().size.height
        } else {
            900.0
        }
    }

    fn agent_path() -> Option<std::path::PathBuf> {
        Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join("Library/LaunchAgents").join(format!("{}.plist", LAUNCH_AGENT)))
    }
}

impl Platform for Mac {
    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn cursor(&self) -> (i32, i32) {
        let p = NSEvent::mouseLocation();
        (p.x as i32, (self.primary_height() - p.y) as i32)
    }

    fn work_area(&self) -> (i32, i32, i32, i32) {
        let screens = NSScreen::screens(self.mtm);
        if screens.count() == 0 {
            return (0, 0, 1440, 900);
        }
        let h = self.primary_height();
        let r = screens.objectAtIndex(0).visibleFrame();
        let (l, rt) = (r.origin.x, r.origin.x + r.size.width);
        let top = h - (r.origin.y + r.size.height);
        let bottom = h - r.origin.y;
        (l as i32, top as i32, rt as i32, bottom as i32)
    }

    fn local_time(&self) -> (u32, u32) {
        unsafe {
            let t = libc::time(std::ptr::null_mut());
            let mut tm: libc::tm = std::mem::zeroed();
            libc::localtime_r(&t, &mut tm);
            ((tm.tm_year as u32 + 1900) * 10000 + (tm.tm_mon as u32 + 1) * 100 + tm.tm_mday as u32, tm.tm_hour as u32)
        }
    }

    fn play(&self, s: Sound) {
        let data = NSData::with_bytes(s.wav());
        if let Some(snd) = NSSound::initWithData(NSSound::alloc(), &data) {
            snd.play();
            let mut v = self.sounds.borrow_mut();
            if v.len() >= 4 {
                v.remove(0);
            }
            v.push(snd);
        }
    }

    fn shows_toast_at(&self, _x: i32, _y: i32) -> bool {
        // macOS only says whether any of the panel is showing, which is close enough
        self.goose.borrow().as_ref().map(|p| p.occlusionState().contains(NSWindowOcclusionState::Visible)).unwrap_or(false)
    }

    fn notify(&self, _title: &str, _text: &str) {
        // The menu-bar timer, the honk and Toast's celebration carry the news on macOS.
    }

    fn autostart(&self) -> bool {
        Mac::agent_path().map(|p| p.exists()).unwrap_or(false)
    }

    fn set_autostart(&self, on: bool) {
        let Some(path) = Mac::agent_path() else { return };
        if !on {
            let _ = std::fs::remove_file(path);
            return;
        }
        // Launch the .app bundle if we're inside one, else the binary itself.
        let Ok(exe) = std::env::current_exe() else { return };
        let app = exe.ancestors().find(|p| p.extension().map(|e| e == "app").unwrap_or(false)).map(|p| p.to_path_buf());
        let args = match app {
            Some(a) => format!("<string>/usr/bin/open</string><string>{}</string>", xml(&a.display().to_string())),
            None => format!("<string>{}</string>", xml(&exe.display().to_string())),
        };
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\"><dict><key>Label</key><string>{}</string><key>ProgramArguments</key><array>{}</array>\
             <key>RunAtLoad</key><true/></dict></plist>\n",
            LAUNCH_AGENT, args
        );
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, plist);
    }

    fn save_path(&self) -> Option<std::path::PathBuf> {
        let dir = std::path::PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/Toast");
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir.join("toast.ini"))
    }
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

// ---------------------------------------------------------------- Cocoa classes

pub struct ViewIvars {
    /// 0 = goose, 1 = garden, 2 = tomato, 3 = toy
    kind: u8,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; SpriteView does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ViewIvars]
    struct SpriteView;

    impl SpriteView {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let kind = self.ivars().kind;
            let y = self.frame().size.height - event.locationInWindow().y;
            with_state(|s| {
                if kind == 0 {
                    s.game.goose_down(&s.os);
                } else if kind == 3 {
                    s.game.toy_down(&s.os);
                } else {
                    let ly = (y / s.game.scale().max(1) as f64) as i32;
                    s.game.garden_down(&s.os, ly);
                }
                s.present();
            });
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, _event: &NSEvent) {
            with_state(|s| {
                s.game.mouse_move(&s.os);
                s.present();
            });
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            with_state(|s| {
                s.game.mouse_up(&s.os);
                s.present();
            });
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            let menu = with_state(|s| s.build_menu());
            if let Some(menu) = menu {
                let p = event.locationInWindow();
                menu.popUpMenuPositioningItem_atLocation_inView(None, p, Some(self));
            }
        }
    }
);

impl SpriteView {
    fn new(mtm: MainThreadMarker, kind: u8, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ViewIvars { kind });
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; Handler does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Handler;

    impl Handler {
        #[unsafe(method(menuAction:))]
        fn menu_action(&self, sender: &NSMenuItem) {
            let id = sender.tag() as usize;
            with_state(|s| {
                s.game.command(&s.os, id);
                s.present();
            });
        }

        #[unsafe(method(tick:))]
        fn tick(&self, _timer: &NSTimer) {
            with_state(|s| {
                s.game.tick(&s.os);
                s.present();
            });
        }
    }

    unsafe impl NSObjectProtocol for Handler {}

    unsafe impl NSMenuDelegate for Handler {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            with_state(|s| {
                let items = s.game.menu(&s.os);
                menu.removeAllItems();
                fill_menu(s.os.mtm, menu, &items, &s.handler);
            });
        }
    }
);

impl Handler {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn fill_menu(mtm: MainThreadMarker, menu: &NSMenu, items: &[MenuItem], handler: &Handler) {
    menu.setAutoenablesItems(false);
    for it in items {
        match it {
            MenuItem::Sep => menu.addItem(&NSMenuItem::separatorItem(mtm)),
            MenuItem::Item { id, label, checked, enabled } => {
                let mi = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(label), Some(sel!(menuAction:)), ns_string!(""))
                };
                unsafe { mi.setTarget(Some(handler)) };
                mi.setTag(*id as isize);
                mi.setState(if *checked { NSControlStateValueOn } else { NSControlStateValueOff });
                mi.setEnabled(*enabled);
                menu.addItem(&mi);
            }
            MenuItem::Sub { label, items } => {
                let title = NSString::from_str(label);
                let mi = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &title, None, ns_string!("")) };
                let sub = NSMenu::initWithTitle(NSMenu::alloc(mtm), &title);
                fill_menu(mtm, &sub, items, handler);
                mi.setSubmenu(Some(&sub));
                menu.addItem(&mi);
            }
        }
    }
}

/// One see-through panel showing a game surface.
struct Sprite {
    panel: Retained<NSPanel>,
    view: Retained<SpriteView>,
    w: i32,
    h: i32,
    scale: i32,
    last: Vec<u32>,
    pos: (i32, i32),
    visible: bool,
    on_top: Option<bool>,
}

impl Sprite {
    fn new(mtm: MainThreadMarker, kind: u8, w: i32, h: i32) -> Sprite {
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w as f64, h as f64));
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(false);
        panel.setLevel(LEVEL_ON_TOP);
        panel.setFloatingPanel(true);
        panel.setHidesOnDeactivate(false);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        if kind == 2 {
            panel.setIgnoresMouseEvents(true);
        }
        let view = SpriteView::new(mtm, kind, rect);
        view.setWantsLayer(true);
        if let Some(layer) = view.layer() {
            unsafe { layer.setMagnificationFilter(objc2_quartz_core::kCAFilterNearest) };
        }
        panel.setContentView(Some(&view));
        Sprite { panel, view, w, h, scale: 0, last: vec![1; (w * h) as usize], pos: (i32::MIN, i32::MIN), visible: false, on_top: None }
    }

    fn present(&mut self, s: &Surface, scale: i32, screen_h: f64) {
        if s.visible != self.visible {
            self.visible = s.visible;
            if s.visible {
                self.panel.orderFrontRegardless();
            } else {
                self.panel.orderOut(None);
            }
        }
        if !s.visible {
            return;
        }
        if self.on_top != Some(s.on_top) {
            self.on_top = Some(s.on_top);
            self.panel.setLevel(if s.on_top { LEVEL_ON_TOP } else { level_behind() });
            self.panel.orderFrontRegardless();
        }
        let (pw, ph) = ((self.w * scale) as f64, (self.h * scale) as f64);
        if scale != self.scale || self.pos != (s.x, s.y) {
            let frame = NSRect::new(NSPoint::new(s.x as f64, screen_h - s.y as f64 - ph), NSSize::new(pw, ph));
            self.panel.setFrame_display(frame, false);
            self.scale = scale;
            self.pos = (s.x, s.y);
        }
        if s.canvas.px != self.last {
            self.last.copy_from_slice(&s.canvas.px);
            if let Some(img) = image_from(&s.canvas.px, self.w, self.h) {
                if let Some(layer) = self.view.layer() {
                    let obj: &AnyObject = &img;
                    unsafe { layer.setContents(Some(obj)) };
                }
            }
        }
    }
}

/// Canvas pixels (0xAARRGGBB) -> NSImage at logical resolution; the layer scales it up with
/// nearest-neighbour filtering so the pixel art stays crisp on Retina screens.
fn image_from(px: &[u32], w: i32, h: i32) -> Option<Retained<NSImage>> {
    unsafe {
        let rep = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            w as isize,
            h as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            (w * 4) as isize,
            32,
        )?;
        let data = rep.bitmapData();
        if data.is_null() {
            return None;
        }
        let out = std::slice::from_raw_parts_mut(data, (w * h * 4) as usize);
        for (i, &p) in px.iter().enumerate() {
            let a = (p >> 24) as u8;
            let (r, g, b) = if a == 0 { (0, 0, 0) } else { ((p >> 16) as u8, (p >> 8) as u8, p as u8) };
            out[i * 4..i * 4 + 4].copy_from_slice(&[r, g, b, a]);
        }
        let img = NSImage::initWithSize(NSImage::alloc(), NSSize::new(w as f64, h as f64));
        img.addRepresentation(&rep);
        Some(img)
    }
}

struct State {
    os: Mac,
    game: Game,
    goose: Sprite,
    garden: Sprite,
    tomato: Sprite,
    toy: Sprite,
    status: Retained<NSStatusItem>,
    handler: Retained<Handler>,
    timer: Option<Retained<NSTimer>>,
    interval: u32,
    last_title: String,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static QUITTING: Cell<bool> = const { Cell::new(false) };
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| match s.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

impl State {
    fn build_menu(&self) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.os.mtm);
        fill_menu(self.os.mtm, &menu, &self.game.menu(&self.os), &self.handler);
        menu
    }

    fn present(&mut self) {
        if self.game.quit {
            if !QUITTING.with(|q| q.replace(true)) {
                let app = NSApplication::sharedApplication(self.os.mtm);
                app.terminate(None);
            }
            return;
        }
        let s = self.game.scale();
        let h = self.os.primary_height();
        self.goose.present(&self.game.goose, s, h);
        self.garden.present(&self.game.garden, s, h);
        self.tomato.present(&self.game.tomato, s, h);
        self.toy.present(&self.game.toy, s, h);

        let t = self.game.status_text();
        let title = if t.is_empty() { "🪿".to_string() } else { format!("🍅 {}", t) };
        if title != self.last_title {
            if let Some(button) = self.status.button(self.os.mtm) {
                button.setTitle(&NSString::from_str(&title));
                button.setToolTip(Some(&NSString::from_str(&self.game.tooltip())));
            }
            self.last_title = title;
        }

        let want = self.game.interval_ms();
        if want != self.interval {
            self.interval = want;
            if let Some(t) = self.timer.take() {
                t.invalidate();
            }
            self.timer = Some(unsafe {
                NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(want as f64 / 1000.0, &self.handler, sel!(tick:), None, true)
            });
        }
    }
}

pub fn run() {
    let mtm = MainThreadMarker::new().expect("Toast must start on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let os = Mac { start: Instant::now(), mtm, sounds: RefCell::new(Vec::new()), goose: RefCell::new(None) };
    let existing = os.save_path().and_then(|p| std::fs::read_to_string(p).ok());
    let mut save = existing.as_deref().map(Save::parse).unwrap_or_default();
    if existing.is_none() {
        save.size = 2; // points, so this is already doubled on Retina
    }
    let fresh = existing.is_none();
    let game = Game::new(&os, save, fresh);

    let handler = Handler::new(mtm);
    let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    let menu = NSMenu::new(mtm);
    menu.setDelegate(Some(ProtocolObject::from_ref(&*handler)));
    status.setMenu(Some(&menu));

    let state = State {
        goose: Sprite::new(mtm, 0, crate::pet::CW, crate::pet::CH),
        garden: Sprite::new(mtm, 1, crate::garden::GW, crate::garden::GH),
        tomato: Sprite::new(mtm, 2, 11, 11),
        toy: Sprite::new(mtm, 3, crate::toy::TW, crate::toy::TH),
        os,
        game,
        status,
        handler,
        timer: None,
        interval: 0,
        last_title: String::new(),
    };
    state.os.goose.replace(Some(state.goose.panel.clone()));
    STATE.with(|s| *s.borrow_mut() = Some(state));
    with_state(|s| {
        if fresh {
            s.os.set_autostart(true);
        }
        s.game.tick(&s.os);
        s.present();
    });
    app.run();
    with_state(|s| s.game.write_save(&s.os));
}
