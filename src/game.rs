//! Platform-independent game: ties Toast, the timer, the garden and the save together.
//! Each OS layer (win.rs, mac.rs) implements `Platform`, forwards mouse events, shows the
//! menu built by `Game::menu`, and pushes the three `Surface`s to the screen after `tick`.
//!
//! Coordinates are screen pixels (Windows) or points (macOS), origin top-left, y down.

use crate::garden::{self, GH, GW, LABEL_BOTTOM, LABEL_TOP, MH, MW};
use crate::gfx::Canvas;
use crate::pet::{Bubble, Ctx, Out, Pet, State, CH, CW};
use crate::pomodoro::{Event, Phase, Pomodoro};
use crate::save::{self, Hat, Save, Toy, BOND_BEST, BOND_LEVELS, BOND_SOULMATE, HATS, TOYS, TRINKETS};
use crate::toy::{Plaything, TH, TW};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Honk,
    HonkAngry,
    Done,
}

pub static HONK_WAV: &[u8] = include_bytes!("../assets/honk.wav");
pub static HONK_ANGRY_WAV: &[u8] = include_bytes!("../assets/honk_angry.wav");
pub static DONE_WAV: &[u8] = include_bytes!("../assets/done.wav");

impl Sound {
    pub fn wav(self) -> &'static [u8] {
        match self {
            Sound::Honk => HONK_WAV,
            Sound::HonkAngry => HONK_ANGRY_WAV,
            Sound::Done => DONE_WAV,
        }
    }
}

pub trait Platform {
    /// Monotonic milliseconds.
    fn now_ms(&self) -> u64;
    fn cursor(&self) -> (i32, i32);
    /// Usable area above the taskbar / Dock: left, top, right, bottom.
    fn work_area(&self) -> (i32, i32, i32, i32);
    /// Whole screen (including the taskbar): left, top, right, bottom.
    fn screen(&self) -> (i32, i32, i32, i32) {
        self.work_area()
    }
    /// (yyyymmdd, hour) in local time.
    fn local_time(&self) -> (u32, u32);
    fn fullscreen_busy(&self) -> bool {
        false
    }
    /// Is Toast's own window the one you can see at this screen point? (false = something
    /// covers him there, or we can't tell)
    fn shows_toast_at(&self, _x: i32, _y: i32) -> bool {
        false
    }
    fn play(&self, s: Sound);
    fn notify(&self, title: &str, text: &str);
    fn autostart(&self) -> bool;
    fn set_autostart(&self, on: bool);
    fn save_path(&self) -> Option<std::path::PathBuf>;
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// A see-through window's content and where it should be.
pub struct Surface {
    pub canvas: Canvas,
    pub x: i32,
    pub y: i32,
    pub visible: bool,
    /// above all windows (false = tucked behind the window you're using)
    pub on_top: bool,
}

impl Surface {
    fn new(w: i32, h: i32) -> Surface {
        Surface { canvas: Canvas::new(w, h), x: 0, y: 0, visible: false, on_top: true }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuItem {
    Item { id: usize, label: String, checked: bool, enabled: bool },
    Sep,
    Sub { label: String, items: Vec<MenuItem> },
}

fn item(id: usize, label: impl Into<String>, checked: bool, enabled: bool) -> MenuItem {
    MenuItem::Item { id, label: label.into(), checked, enabled }
}

fn info(label: impl Into<String>) -> MenuItem {
    item(0, label, false, false)
}

pub const ID_START: usize = 100;
pub const ID_PAUSE: usize = 101;
pub const ID_RESUME: usize = 102;
pub const ID_SKIP: usize = 103;
pub const ID_STOP: usize = 104;
pub const ID_FEED: usize = 105;
pub const ID_CALL: usize = 106;
pub const ID_HIDE: usize = 107;
pub const ID_SOUND: usize = 108;
pub const ID_AUTOSTART: usize = 109;
pub const ID_AUTOBREAK: usize = 110;
pub const ID_AUTOFOCUS: usize = 111;
pub const ID_QUIT: usize = 112;
pub const ID_DISCREET: usize = 113;
pub const ID_MINI: usize = 114;
const ID_FOCUS_BASE: usize = 200; // + minutes
const ID_BREAK_BASE: usize = 300;
const ID_LONG_BASE: usize = 400;
const ID_HAT_BASE: usize = 500;
const ID_SIZE_BASE: usize = 600;
const ID_TOY_BASE: usize = 800;
const ID_GOAL_BASE: usize = 900;

const FOCUS_CHOICES: [u32; 9] = [10, 15, 20, 25, 30, 35, 45, 50, 60];
const BREAK_CHOICES: [u32; 5] = [3, 5, 10, 15, 20];
const LONG_CHOICES: [u32; 4] = [0, 15, 20, 30];
const GOAL_CHOICES: [u32; 6] = [2, 3, 4, 5, 6, 8];

/// Discreet mode: canvas rows (from the top) that show when Toast pokes his head up.
const PEEK_ROWS: i32 = 38;
/// Seconds to rise up or sink back down.
const PEEK_RISE: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    None,
    GoosePress { sx: i32, sy: i32, ox: f32, oy: f32 },
    Goose { ox: f32, oy: f32 },
    GardenPress { sx: i32, sy: i32, ox: i32 },
    Garden { ox: i32 },
    Tomato { golden: bool, sx: i32, sy: i32 },
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    MiniPress { sx: i32, sy: i32, ox: i32, oy: i32 },
    Mini { ox: i32, oy: i32 },
}

/// Discreet mode: Toast poking his head up over the windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peek {
    pub t: f32,
    pub dur: f32,
    /// covered by a window: duck down and rise up from behind the taskbar. If you can
    /// already see him he just stands up tall and looks around where he is.
    pub rise: bool,
}

pub struct Game {
    pub goose: Surface,
    pub garden: Surface,
    pub tomato: Surface,
    /// small always-visible timer (discreet mode)
    pub mini: Surface,
    /// the toy lying on the taskbar
    pub toy: Surface,
    pub plaything: Option<Plaything>,
    pub pet: Pet,
    pub pomo: Pomodoro,
    pub save: Save,
    pub harvested: bool,
    drag: Drag,
    last_tick: u64,
    clock: f32,
    since_save: f32,
    since_slow: f32,
    area: (i32, i32, i32, i32),
    screen: (i32, i32, i32, i32),
    fullscreen: bool,
    rng: u64,
    pub peek: Option<Peek>,
    /// what the pot and mini timer last drew (skip redrawing when nothing changed)
    garden_key: u64,
    mini_key: u64,
    /// seconds until the next unprompted peek
    peek_wait: f32,
    /// seconds until Toast may peek again to say he's hungry
    hungry_wait: f32,
    /// set when the user picks Quit; the OS layer should exit
    pub quit: bool,
}

impl Game {
    /// `fresh` = no save file existed (first run).
    pub fn new(p: &dyn Platform, mut save: Save, fresh: bool) -> Game {
        save.apply_absence(now_unix());
        save.roll_day(p.local_time().0);
        let scale = save.size as i32;
        let area = p.work_area();
        let seed = p.now_ms() ^ (now_unix() << 20);
        let (pw, ph) = (CW * scale, CH * scale);
        let pet = Pet::new(((area.0 + area.2) / 2 - pw / 2) as f32, (area.3 - ph) as f32, scale, save.hunger, save.annoy, seed);
        let mut g = Game {
            goose: Surface::new(CW, CH),
            garden: Surface::new(GW, GH),
            tomato: Surface::new(11, 11),
            mini: Surface::new(MW, MH),
            toy: Surface::new(TW, TH),
            plaything: None,
            pet,
            pomo: Pomodoro::new(save.settings),
            save,
            harvested: false,
            drag: Drag::None,
            last_tick: p.now_ms(),
            clock: 0.0,
            since_save: 0.0,
            since_slow: 10.0,
            area,
            screen: p.screen(),
            fullscreen: false,
            rng: seed | 1,
            peek: None,
            garden_key: u64::MAX,
            mini_key: u64::MAX,
            peek_wait: 120.0,
            hungry_wait: 600.0,
            quit: false,
        };
        let toy = g.save.toy;
        g.set_toy(toy);
        if fresh {
            p.notify(
                "Toast has arrived!",
                "Click his pot to start a focus session. Each one grows a tomato. Drag a tomato from the pot onto Toast to feed him. Right-click for more.",
            );
        }
        g
    }

    pub fn scale(&self) -> i32 {
        self.save.size as i32
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Pixel scale of the mini timer: a notch smaller than Toast.
    pub fn mini_scale(&self) -> i32 {
        (self.scale() - 1).max(2)
    }

    fn play(&self, p: &dyn Platform, s: Sound) {
        if self.save.sound && !self.fullscreen {
            p.play(s);
        }
    }

    /// Discreet Toast is out of sight behind your windows: his idle honks stay quiet.
    fn quiet(&self) -> bool {
        self.save.discreet && self.peek.is_none()
    }

    fn handle(&mut self, p: &dyn Platform, outs: Vec<Out>) {
        self.handle_as(p, outs, false);
    }

    fn handle_as(&mut self, p: &dyn Platform, outs: Vec<Out>, muted: bool) {
        for o in outs {
            match o {
                Out::Honk { angry } => {
                    if !muted {
                        self.play(p, if angry { Sound::HonkAngry } else { Sound::Honk })
                    }
                }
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
                Out::Kick { dir, big } => {
                    let s = self.scale();
                    if let Some(t) = self.plaything.as_mut() {
                        t.kick(dir as f32, if big { 1.6 } else { 1.0 }, s);
                    }
                }
            }
        }
    }

    pub fn mini_pos(&self) -> (i32, i32) {
        let s = self.mini_scale();
        let (w, h) = (MW * s, MH * s);
        let (l, t, r, b) = self.area;
        let (_, _, _, sb) = self.screen;
        if self.save.mini_y == i32::MIN {
            (r - w - 12, b - h - 8)
        } else {
            (self.save.mini_x.clamp(l, (r - w).max(l)), self.save.mini_y.clamp(t, (sb.max(b) - h).max(t)))
        }
    }

    pub fn garden_pos(&self) -> (i32, i32) {
        let s = self.scale();
        let (gw, gh) = (GW * s, GH * s);
        let (l, t, r, b) = self.area;
        let y = (b - gh).max(t);
        if self.save.garden_x == i32::MIN {
            (r - gw - 24, y)
        } else {
            (self.save.garden_x.clamp(l - gw / 2, r - gw / 2), y)
        }
    }

    /// One-line status for a tray tooltip.
    pub fn tooltip(&self) -> String {
        let t = match (self.pomo.phase, self.pomo.running) {
            (Phase::Idle, _) => "Toast".to_string(),
            (Phase::Focus, true) => format!("Toast - focus {} left", self.pomo.clock()),
            (Phase::Focus, false) => format!("Toast - focus paused ({})", self.pomo.clock()),
            (_, true) => format!("Toast - break {} left", self.pomo.clock()),
            (_, false) => "Toast - break ready, click to start".to_string(),
        };
        format!("{}\nMood: {}", t, self.pet.mood())
    }

    /// Short text for a menu-bar title ("" when idle).
    #[cfg_attr(windows, allow(dead_code))]
    pub fn status_text(&self) -> String {
        match (self.pomo.phase, self.pomo.running) {
            (Phase::Idle, _) => String::new(),
            (Phase::Focus, true) => self.pomo.clock(),
            (Phase::Focus, false) => format!("{} paused", self.pomo.clock()),
            (_, true) => format!("break {}", self.pomo.clock()),
            (_, false) => "break?".to_string(),
        }
    }

    fn session_done(&mut self, p: &dyn Platform) {
        let bond_before = self.save.bond_level();
        let goal_met = self.save.record_session(p.local_time().0);
        self.harvested = true;
        let golden_odds = if bond_before >= BOND_SOULMATE { 0.3 } else { 0.2 };
        let golden = self.save.sessions_total >= save::GOLDEN_UNLOCK && self.rand() < golden_odds;
        if golden {
            self.save.golden += 1;
        } else {
            self.save.tomatoes += 1;
        }
        self.save.add_bond(2);
        let mut news = Vec::new();
        if let Some(u) = save::unlocked_now(self.save.sessions_total) {
            news.push(format!("You unlocked: {}!", u));
            if let Some(h) = HATS.iter().find(|h| h.name() == u) {
                self.save.hat = *h;
            }
            if let Some(t) = TOYS.iter().find(|t| t.name() == u) {
                self.set_toy(*t);
            }
        }
        news.push(format!(
            "A {} tomato is ripe. Drag it from the pot to Toast. Sessions today: {}/{}.",
            if golden { "golden" } else { "juicy" },
            self.save.sessions_today,
            self.save.goal
        ));
        if goal_met {
            self.save.golden += 1;
            self.save.add_bond(5);
            let days = if self.save.streak == 1 { "1 day".to_string() } else { format!("{} days", self.save.streak) };
            news.push(format!("Daily goal reached! Bonus golden tomato. Streak: {}.", days));
        }
        let gift = self.find_trinket(bond_before);
        if let Some(i) = gift {
            news.push(format!("Toast found you a {}! ({}/{})", TRINKETS[i].to_lowercase(), self.save.trinkets_found(), TRINKETS.len()));
            if self.save.collection_complete() {
                news.push("Collection complete: Toast got his very own slice of toast!".into());
                self.set_toy(Toy::Toast);
            }
        }
        let bond_now = self.save.bond_level();
        if bond_now > bond_before {
            news.push(format!("Toast now thinks of you as his {}.", BOND_LEVELS[bond_now].1.to_lowercase()));
        }

        if self.save.discreet {
            // pop up to deliver the news, then duck back down
            if self.start_peek(p, 6.0) {
                self.pet.hearts = 2.0;
            }
        } else {
            let outs = self.pet.celebrate();
            self.handle(p, outs);
        }
        if gift.is_some() {
            self.pet.show(Bubble::Gift, 6.0);
        }
        self.play(p, Sound::Done);
        let title = if goal_met { "Daily goal reached!" } else { "Focus session complete!" };
        p.notify(title, &news.join(" "));
        self.write_save(p);
    }

    /// Maybe bring back a trinket from the pond. Returns its index.
    fn find_trinket(&mut self, bond: usize) -> Option<usize> {
        let odds = if bond >= BOND_BEST { 0.4 } else { 0.25 };
        let missing: Vec<usize> = (0..TRINKETS.len()).filter(|&i| self.save.trinkets & (1 << i) == 0).collect();
        if missing.is_empty() || self.rand() >= odds {
            return None;
        }
        // the golden egg is the rarest find
        let pick = (self.rand() * missing.len() as f32) as usize % missing.len();
        let mut i = missing[pick];
        if i == TRINKETS.len() - 1 && missing.len() > 1 && self.rand() < 0.7 {
            i = missing[(pick + 1) % missing.len()];
        }
        self.save.trinkets |= 1 << i;
        Some(i)
    }

    /// Discreet mode: poke his head up over the windows for `dur` seconds.
    fn start_peek(&mut self, p: &dyn Platform, dur: f32) -> bool {
        if !self.save.discreet || self.save.hidden || self.fullscreen || self.drag != Drag::None {
            return false;
        }
        if self.peek.is_some() || self.pet.peek(dur) {
            if self.peek.is_none() {
                let (hx, hy) = self.pet.head_point();
                let rise = !p.shows_toast_at(hx, hy);
                self.peek = Some(Peek { t: 0.0, dur, rise });
            }
            return true;
        }
        false
    }

    /// Pixels to push the goose window down while peeking (0 when not peeking).
    fn peek_offset(&self) -> i32 {
        let Some(pk) = self.peek.filter(|pk| pk.rise) else { return 0 };
        let s = self.scale();
        let (hidden, up) = (CH * s, (CH - PEEK_ROWS) * s);
        let k = (pk.t / PEEK_RISE).min((pk.dur - pk.t) / PEEK_RISE).clamp(0.0, 1.0);
        let k = k * k * (3.0 - 2.0 * k);
        hidden - ((hidden - up) as f32 * k) as i32
    }

    pub fn write_save(&mut self, p: &dyn Platform) {
        self.save.hunger = self.pet.hunger;
        self.save.annoy = self.pet.annoy;
        self.save.last_seen = now_unix();
        self.save.settings = self.pomo.settings;
        if let Some(path) = p.save_path() {
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, self.save.serialize()).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
        self.since_save = 0.0;
    }

    /// Advance the world and redraw the surfaces.
    pub fn tick(&mut self, p: &dyn Platform) {
        let now = p.now_ms();
        let dt_ms = now.saturating_sub(self.last_tick);
        self.last_tick = now;
        let dt = dt_ms as f32 / 1000.0;
        self.clock += dt;
        self.since_slow += dt;
        self.since_save += dt;

        if self.since_slow >= 2.0 {
            self.since_slow = 0.0;
            self.area = p.work_area();
            self.screen = p.screen();
            self.fullscreen = p.fullscreen_busy();
            self.save.roll_day(p.local_time().0);
        }

        match self.pomo.tick(dt_ms) {
            Some(Event::FocusDone) => self.session_done(p),
            Some(Event::BreakDone) => {
                self.play(p, Sound::Honk);
                if self.start_peek(p, 4.0) {
                    self.pet.show(Bubble::Honk, 1.5);
                }
                p.notify("Break's over", "Ready for another focus session? Toast is.");
            }
            None => {}
        }
        if self.pomo.phase == Phase::Focus {
            self.harvested = false;
        }

        let (gx, gy) = self.garden_pos();
        let s = self.scale();
        let hour = p.local_time().1;
        if let Some(t) = self.plaything.as_mut() {
            t.update(dt, self.area, s);
        }
        let cursor = p.cursor();
        let ctx = Ctx {
            area: self.area,
            cursor,
            garden: (gx, gy, gx + GW * s, gy + GH * s),
            focus: self.pomo.is_focus(),
            night: !(6..23).contains(&hour),
            tomatoes: self.save.tomatoes + self.save.golden,
            discreet: self.save.discreet,
            bond: self.save.bond_level(),
            toy: self.plaything.map(|t| (t.x, t.moving())),
        };
        if let Drag::Goose { ox, oy } = self.drag {
            self.pet.x = cursor.0 as f32 - ox;
            self.pet.y = cursor.1 as f32 - oy;
        }
        let outs = self.pet.update(dt, &ctx);
        let muted = self.quiet();
        self.handle_as(p, outs, muted);
        self.update_peek(p, dt, &ctx);

        let show = !self.save.hidden && !self.fullscreen;
        self.goose.visible = show;
        self.garden.visible = show;
        let discreet = self.save.discreet;
        self.goose.on_top = !discreet || self.peek.is_some() || matches!(self.pet.state, State::Held | State::Fall { .. });
        self.garden.on_top = !discreet;

        if show {
            self.pet.draw(&mut self.goose.canvas, self.save.hat);
        }
        let offset = self.peek_offset();
        (self.goose.x, self.goose.y) = (self.pet.x as i32, self.pet.y as i32 + offset);
        if offset > 0 {
            // only the part above the taskbar shows: he's peeking up from behind it
            let visible_rows = ((self.area.3 - self.goose.y) / s).clamp(0, CH);
            let w = self.goose.canvas.w;
            self.goose.canvas.fill(0, visible_rows, w, CH - visible_rows, 0);
        }
        let key = garden::key(&self.pomo, self.harvested, self.save.tomatoes, self.save.golden);
        if show && key != self.garden_key {
            self.garden_key = key;
            garden::draw(&mut self.garden.canvas, &self.pomo, self.harvested, self.save.tomatoes, self.save.golden);
        }
        (self.garden.x, self.garden.y) = (gx, gy);

        self.toy.visible = show && self.plaything.is_some();
        self.toy.on_top = !discreet;
        if let Some(t) = self.plaything.as_ref().filter(|_| show) {
            t.draw(&mut self.toy.canvas);
            (self.toy.x, self.toy.y) = t.pos(self.area, s);
        }

        self.mini.visible = cfg!(not(target_os = "macos")) && self.save.mini && (discreet || self.save.hidden) && !self.fullscreen;
        if self.mini.visible {
            if key != self.mini_key {
                self.mini_key = key;
                garden::draw_mini(&mut self.mini.canvas, &self.pomo, self.save.tomatoes, self.save.golden);
            }
            (self.mini.x, self.mini.y) = self.mini_pos();
        }
        if let Drag::Tomato { .. } = self.drag {
            let half = 11 * s / 2;
            (self.tomato.x, self.tomato.y) = (cursor.0 - half, cursor.1 - half);
        }

        if self.since_save > 60.0 {
            self.write_save(p);
        }
    }

    /// Discreet mode: run the current peek, and start new ones now and then.
    fn update_peek(&mut self, p: &dyn Platform, dt: f32, ctx: &Ctx) {
        if let Some(pk) = self.peek.as_mut() {
            pk.t += dt;
            if pk.t >= pk.dur || !matches!(self.pet.state, State::Peek { .. }) {
                self.peek = None;
            }
            return;
        }
        if !self.save.discreet || self.save.hidden || self.fullscreen {
            return;
        }
        self.peek_wait -= dt;
        self.hungry_wait -= dt;
        let calm = matches!(self.pet.state, State::Idle { .. } | State::Sit { .. } | State::Walk { .. });
        if !calm {
            return;
        }
        if self.pet.hunger >= 75.0 && self.hungry_wait <= 0.0 && !ctx.focus {
            self.hungry_wait = 900.0;
            if self.start_peek(p, 5.0) {
                self.pet.show(Bubble::Hungry, 4.0);
                self.peek_wait = self.peek_wait.max(120.0);
            }
        } else if self.peek_wait <= 0.0 {
            // a quick look around: rarely while you focus, more often otherwise
            self.peek_wait = if ctx.focus { 900.0 + self.rand() * 900.0 } else { 240.0 + self.rand() * 300.0 };
            let d = 3.0 + self.rand() * 2.5;
            self.start_peek(p, d);
        }
    }

    /// How long until the next tick is useful, in ms.
    pub fn interval_ms(&self) -> u32 {
        if !self.goose.visible {
            1000
        } else if self.drag != Drag::None {
            16
        } else if self.peek.is_some() || self.plaything.map(|t| t.moving()).unwrap_or(false) {
            33
        } else {
            self.pet.tick_hint()
        }
    }

    fn set_scale(&mut self, s: i32) {
        self.save.size = s as u32;
        self.pet.scale = s;
        let (l, _, r, b) = self.area;
        let (w, h) = self.pet.size();
        self.pet.x = self.pet.x.min((r - w) as f32).max(l as f32);
        self.pet.y = self.pet.y.min((b - h) as f32);
    }

    fn toggle_timer(&mut self) {
        match (self.pomo.phase, self.pomo.running) {
            (Phase::Idle, _) => self.pomo.start_focus(),
            (_, true) => self.pomo.pause(),
            (_, false) => self.pomo.resume(),
        }
    }

    // ------------------------------------------------------------ mouse
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    /// Click the toy: knock it away from the cursor, and Toast bounds after it.
    pub fn toy_down(&mut self, p: &dyn Platform) {
        let s = self.scale();
        let (cx, _) = p.cursor();
        if let Some(t) = self.plaything.as_mut() {
            let edge = 60.0 * s as f32;
            let dir = if t.x < self.area.0 as f32 + edge {
                1.0
            } else if t.x > self.area.2 as f32 - edge {
                -1.0
            } else if (cx as f32) < t.x {
                1.0
            } else {
                -1.0
            };
            t.kick(dir, 1.4, s);
        }
        let calm = matches!(self.pet.state, State::Idle { .. } | State::Sit { .. } | State::Walk { .. } | State::Happy { .. });
        if calm && !self.pomo.is_focus() {
            self.pet.play();
        }
        self.tick(p);
    }

    /// Put a toy out on the taskbar (Toy::None puts it away).
    fn set_toy(&mut self, t: Toy) {
        self.save.toy = t;
        if t == Toy::None {
            self.plaything = None;
            return;
        }
        let (w, _) = self.pet.size();
        let s = self.scale() as f32;
        let mid = self.pet.x + w as f32 / 2.0;
        let (l, r) = (self.area.0 as f32 + 40.0, self.area.2 as f32 - 40.0);
        let x = if mid + 120.0 * s < r { mid + 120.0 * s } else { mid - 120.0 * s };
        self.plaything = Some(Plaything::new(t, x.clamp(l, r.max(l))));
    }

    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn mini_down(&mut self, p: &dyn Platform) {
        let (cx, cy) = p.cursor();
        let (mx, my) = self.mini_pos();
        self.drag = Drag::MiniPress { sx: cx, sy: cy, ox: cx - mx, oy: cy - my };
    }

    pub fn goose_down(&mut self, p: &dyn Platform) {
        let (cx, cy) = p.cursor();
        self.drag = Drag::GoosePress { sx: cx, sy: cy, ox: cx as f32 - self.pet.x, oy: cy as f32 - self.pet.y };
    }

    /// `ly` = logical (canvas) row that was pressed.
    pub fn garden_down(&mut self, p: &dyn Platform, ly: i32) {
        let (cx, cy) = p.cursor();
        let on_label = (LABEL_TOP..LABEL_BOTTOM).contains(&ly);
        if !on_label && self.save.tomatoes + self.save.golden > 0 {
            let golden = self.save.tomatoes == 0;
            self.tomato.canvas.clear();
            self.tomato.canvas.blit(if golden { crate::atlas::GOLDEN } else { crate::atlas::TOMATO }, 0, 0, false);
            self.tomato.visible = true;
            self.drag = Drag::Tomato { golden, sx: cx, sy: cy };
        } else {
            let (gx, _) = self.garden_pos();
            self.drag = Drag::GardenPress { sx: cx, sy: cy, ox: cx - gx };
        }
        self.tick(p);
    }

    pub fn mouse_move(&mut self, p: &dyn Platform) {
        let (cx, cy) = p.cursor();
        match self.drag {
            Drag::GoosePress { sx, sy, ox, oy } if (cx - sx).abs() + (cy - sy).abs() > 6 => {
                self.pet.pick_up();
                self.drag = Drag::Goose { ox, oy };
            }
            Drag::GardenPress { sx, sy, ox } if (cx - sx).abs() + (cy - sy).abs() > 6 => {
                self.drag = Drag::Garden { ox };
            }
            Drag::Garden { ox } => {
                self.save.garden_x = cx - ox;
                (self.garden.x, self.garden.y) = self.garden_pos();
            }
            Drag::MiniPress { sx, sy, ox, oy } if (cx - sx).abs() + (cy - sy).abs() > 6 => {
                self.drag = Drag::Mini { ox, oy };
                (self.save.mini_x, self.save.mini_y) = (cx - ox, cy - oy);
                (self.mini.x, self.mini.y) = self.mini_pos();
            }
            Drag::Mini { ox, oy } => {
                (self.save.mini_x, self.save.mini_y) = (cx - ox, cy - oy);
                (self.mini.x, self.mini.y) = self.mini_pos();
            }
            _ => {}
        }
        if matches!(self.drag, Drag::Goose { .. } | Drag::Tomato { .. }) {
            self.tick(p);
        }
    }

    pub fn mouse_up(&mut self, p: &dyn Platform) {
        let drag = std::mem::replace(&mut self.drag, Drag::None);
        match drag {
            Drag::GoosePress { .. } => {
                let outs = self.pet.click(self.clock);
                if matches!(self.pet.state, State::Happy { .. }) {
                    self.save.pet();
                }
                self.handle(p, outs);
            }
            Drag::Goose { .. } => {
                let outs = self.pet.drop_down(self.clock);
                self.handle(p, outs);
            }
            Drag::GardenPress { .. } | Drag::MiniPress { .. } => self.toggle_timer(),
            Drag::Garden { .. } | Drag::Mini { .. } => self.write_save(p),
            Drag::Tomato { golden, sx, sy } => {
                self.tomato.visible = false;
                let (cx, cy) = p.cursor();
                if (cx - sx).abs() + (cy - sy).abs() <= 6 {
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
                    self.save.add_bond(if golden { 6 } else { 3 });
                    self.pet.feed(golden);
                    self.write_save(p);
                }
            }
            Drag::None => {}
        }
        self.tick(p);
    }

    // ------------------------------------------------------------ menu
    pub fn menu(&self, p: &dyn Platform) -> Vec<MenuItem> {
        let s = &self.save;
        let st = &self.pomo.settings;
        let lvl = s.bond_level();
        let bond = match BOND_LEVELS.get(lvl + 1) {
            Some(&(next, _)) => format!("Friendship: {}  ({}/{})", BOND_LEVELS[lvl].1, s.bond, next),
            None => format!("Friendship: {}  \u{2665}", BOND_LEVELS[lvl].1),
        };
        let mut m = vec![
            info(format!("Toast is {}  (hunger {:.0}%)", self.pet.mood().to_lowercase(), self.pet.hunger)),
            info(bond),
            MenuItem::Sep,
        ];
        match (self.pomo.phase, self.pomo.running) {
            (Phase::Idle, _) => m.push(item(ID_START, format!("Start focus ({} min)", st.focus_min), false, true)),
            (ph, running) => {
                let what = if ph == Phase::Focus { "focus" } else { "break" };
                m.push(info(format!("{} {} left", if ph == Phase::Focus { "Focus" } else { "Break" }, self.pomo.clock())));
                if running {
                    m.push(item(ID_PAUSE, format!("Pause {}", what), false, true));
                } else {
                    m.push(item(ID_RESUME, format!("Start {}", what), false, true));
                }
                m.push(item(ID_SKIP, format!("Skip {}", what), false, true));
                m.push(item(ID_STOP, "Stop timer", false, true));
            }
        }
        let focus = FOCUS_CHOICES.iter().map(|&v| item(ID_FOCUS_BASE + v as usize, format!("{} min", v), st.focus_min == v, true)).collect();
        let brk = BREAK_CHOICES.iter().map(|&v| item(ID_BREAK_BASE + v as usize, format!("{} min", v), st.break_min == v, true)).collect();
        let long = LONG_CHOICES
            .iter()
            .map(|&v| {
                let label = if v == 0 { "Off".to_string() } else { format!("{} min (every 4 sessions)", v) };
                item(ID_LONG_BASE + v as usize, label, st.long_break_min == v, true)
            })
            .collect();
        m.push(MenuItem::Sub {
            label: "Timer settings".into(),
            items: vec![
                MenuItem::Sub { label: "Focus length".into(), items: focus },
                MenuItem::Sub { label: "Break length".into(), items: brk },
                MenuItem::Sub { label: "Long break".into(), items: long },
                MenuItem::Sub {
                    label: "Daily goal".into(),
                    items: GOAL_CHOICES.iter().map(|&v| item(ID_GOAL_BASE + v as usize, format!("{} sessions", v), s.goal == v, true)).collect(),
                },
                item(ID_AUTOBREAK, "Start breaks automatically", st.auto_break, true),
                item(ID_AUTOFOCUS, "Start next focus automatically", st.auto_focus, true),
            ],
        });
        m.push(MenuItem::Sep);
        let n = s.tomatoes + s.golden;
        m.push(item(ID_FEED, format!("Let Toast have a tomato ({} in basket)", n), false, n > 0));
        let locked = |name: &str, at: u32| format!("{}  (locked: {} sessions)", name, at);
        let hats = HATS
            .iter()
            .map(|&h| {
                let unlocked = s.hat_unlocked(h);
                let label = if unlocked { h.name().to_string() } else { locked(h.name(), h.unlock_at()) };
                item(ID_HAT_BASE + h as usize, label, s.hat == h, unlocked)
            })
            .collect();
        m.push(MenuItem::Sub { label: "Wardrobe".into(), items: hats });
        let toys = TOYS
            .iter()
            .map(|&t| {
                let unlocked = s.toy_unlocked(t);
                let label = match (unlocked, t.unlock_at()) {
                    (true, _) => t.name().to_string(),
                    (false, Some(at)) => locked(t.name(), at),
                    (false, None) => format!("{}  (locked: find all {} treasures)", t.name(), TRINKETS.len()),
                };
                item(ID_TOY_BASE + t as usize, label, s.toy == t, unlocked)
            })
            .collect();
        m.push(MenuItem::Sub { label: "Toys".into(), items: toys });
        let mut found: Vec<MenuItem> = TRINKETS
            .iter()
            .enumerate()
            .map(|(i, name)| info(if s.trinkets & (1 << i) != 0 { name.to_string() } else { "???".to_string() }))
            .collect();
        found.push(MenuItem::Sep);
        found.push(info(if s.collection_complete() {
            "Complete! Toast has his own slice of toast.".to_string()
        } else {
            "Toast sometimes finds these after a focus session.".to_string()
        }));
        m.push(MenuItem::Sub { label: format!("Toast's treasures ({}/{})", s.trinkets_found(), TRINKETS.len()), items: found });
        let next = match save::next_unlock(s.sessions_total) {
            Some((at, what)) => format!("Next unlock: {} in {} sessions", what, at - s.sessions_total),
            None => "Every session unlock is yours!".to_string(),
        };
        let streak = if s.streak > 0 && s.goal_day != 0 { s.streak } else { 0 };
        m.push(MenuItem::Sub {
            label: "Stats".into(),
            items: vec![
                info(format!("Focus sessions: {}", s.sessions_total)),
                info(format!("Today: {} of {}   Best day: {}", s.sessions_today, s.goal, s.best_day)),
                info(format!("Goal streak: {} days   Best: {}", streak, s.best_streak)),
                info(format!("Tomatoes eaten: {}", s.eaten)),
                info(next),
            ],
        });
        let sizes = [(2, "Small"), (3, "Medium"), (4, "Large"), (5, "Huge")]
            .iter()
            .map(|&(v, name)| item(ID_SIZE_BASE + v as usize, name, s.size == v, true))
            .collect();
        m.push(MenuItem::Sub { label: "Size".into(), items: sizes });
        m.push(MenuItem::Sep);
        m.push(item(ID_DISCREET, "Discreet mode (stay behind windows)", s.discreet, true));
        if cfg!(not(target_os = "macos")) {
            m.push(item(ID_MINI, "Mini timer when discreet or hidden", s.mini, true));
        }
        m.push(item(ID_CALL, "Call Toast over", false, true));
        m.push(item(ID_HIDE, "Hide Toast", s.hidden, true));
        m.push(item(ID_SOUND, "Sounds", s.sound, true));
        m.push(item(ID_AUTOSTART, if cfg!(target_os = "macos") { "Open at login" } else { "Start with Windows" }, p.autostart(), true));
        m.push(MenuItem::Sep);
        m.push(item(ID_QUIT, "Quit", false, true));
        m
    }

    pub fn command(&mut self, p: &dyn Platform, id: usize) {
        let st = &mut self.pomo.settings;
        match id {
            ID_START => self.pomo.start_focus(),
            ID_PAUSE => self.pomo.pause(),
            ID_RESUME => self.pomo.resume(),
            ID_SKIP => self.pomo.skip(),
            ID_STOP => self.pomo.stop(),
            ID_FEED => self.pet.go_eat(),
            ID_CALL => {
                let (cx, cy) = p.cursor();
                let (w, h) = self.pet.size();
                self.pet.x = (cx - w / 2) as f32;
                self.pet.y = (cy - h / 2) as f32;
                self.save.hidden = false;
                let outs = self.pet.drop_down(-100.0);
                self.handle(p, outs);
            }
            ID_HIDE => self.save.hidden = !self.save.hidden,
            ID_DISCREET => {
                self.save.discreet = !self.save.discreet;
                self.peek_wait = 90.0;
                if self.save.discreet {
                    let timer = if cfg!(target_os = "macos") {
                        "Your timer stays in the menu bar."
                    } else {
                        "The mini timer keeps time in the corner: click it to start or pause, drag it anywhere."
                    };
                    p.notify("Discreet mode", &format!("Toast will stay behind your windows and poke his head up now and then. {}", timer));
                }
            }
            ID_MINI => self.save.mini = !self.save.mini,
            ID_SOUND => self.save.sound = !self.save.sound,
            ID_AUTOSTART => p.set_autostart(!p.autostart()),
            ID_AUTOBREAK => st.auto_break = !st.auto_break,
            ID_AUTOFOCUS => st.auto_focus = !st.auto_focus,
            ID_QUIT => {
                self.write_save(p);
                self.quit = true;
                return;
            }
            x if (ID_FOCUS_BASE..ID_BREAK_BASE).contains(&x) => st.focus_min = (x - ID_FOCUS_BASE) as u32,
            x if (ID_BREAK_BASE..ID_LONG_BASE).contains(&x) => st.break_min = (x - ID_BREAK_BASE) as u32,
            x if (ID_LONG_BASE..ID_HAT_BASE).contains(&x) => st.long_break_min = (x - ID_LONG_BASE) as u32,
            x if (ID_HAT_BASE..ID_SIZE_BASE).contains(&x) => {
                let h = Hat::from_u32((x - ID_HAT_BASE) as u32);
                if self.save.hat_unlocked(h) {
                    self.save.hat = h;
                }
            }
            x if (ID_SIZE_BASE..ID_SIZE_BASE + 10).contains(&x) => self.set_scale((x - ID_SIZE_BASE) as i32),
            x if (ID_TOY_BASE..ID_TOY_BASE + 10).contains(&x) => {
                let t = Toy::from_u32((x - ID_TOY_BASE) as u32);
                if self.save.toy_unlocked(t) {
                    self.set_toy(t);
                }
            }
            x if (ID_GOAL_BASE..ID_GOAL_BASE + 21).contains(&x) => self.save.goal = ((x - ID_GOAL_BASE) as u32).max(1),
            _ => return,
        }
        self.write_save(p);
        self.tick(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    struct Fake {
        t: Cell<u64>,
        cursor: Cell<(i32, i32)>,
        sounds: RefCell<Vec<Sound>>,
        notes: RefCell<Vec<String>>,
        auto: Cell<bool>,
        visible: Cell<bool>,
    }

    impl Fake {
        fn new() -> Fake {
            Fake { t: Cell::new(1000), cursor: Cell::new((100, 100)), sounds: RefCell::default(), notes: RefCell::default(), auto: Cell::new(false), visible: Cell::new(false) }
        }
        fn advance(&self, ms: u64) {
            self.t.set(self.t.get() + ms);
        }
    }

    impl Platform for Fake {
        fn now_ms(&self) -> u64 {
            self.t.get()
        }
        fn cursor(&self) -> (i32, i32) {
            self.cursor.get()
        }
        fn work_area(&self) -> (i32, i32, i32, i32) {
            (0, 0, 1920, 1040)
        }
        fn local_time(&self) -> (u32, u32) {
            (20261206, 14)
        }
        fn play(&self, s: Sound) {
            self.sounds.borrow_mut().push(s);
        }
        fn notify(&self, title: &str, _text: &str) {
            self.notes.borrow_mut().push(title.to_string());
        }
        fn autostart(&self) -> bool {
            self.auto.get()
        }
        fn set_autostart(&self, on: bool) {
            self.auto.set(on);
        }
        fn save_path(&self) -> Option<std::path::PathBuf> {
            None
        }
        fn shows_toast_at(&self, _x: i32, _y: i32) -> bool {
            self.visible.get()
        }
    }

    fn game(p: &Fake) -> Game {
        let mut s = Save::default();
        s.size = 3;
        s.settings.focus_min = 1;
        Game::new(p, s, true)
    }

    #[test]
    fn full_session_grows_a_tomato_and_feeding_works() {
        let p = Fake::new();
        let mut g = game(&p);
        assert_eq!(p.notes.borrow().len(), 1, "welcome note");
        g.tick(&p);
        let start = g.save.tomatoes;
        // click the pot's label to start the timer
        g.garden_down(&p, LABEL_TOP + 1);
        g.mouse_up(&p);
        assert_eq!(g.pomo.phase, Phase::Focus);
        for _ in 0..70 {
            p.advance(1000);
            g.tick(&p);
        }
        assert_eq!(g.save.sessions_total, 1);
        assert_eq!(g.save.tomatoes, start + 1);
        assert!(p.sounds.borrow().contains(&Sound::Done));
        // drag a tomato from the plant onto Toast
        g.garden_down(&p, 10);
        let (l, t, r, b) = g.pet.hit_rect();
        p.cursor.set(((l + r) / 2, (t + b) / 2));
        g.mouse_move(&p);
        g.mouse_up(&p);
        assert_eq!(g.save.tomatoes, start);
        assert!(matches!(g.pet.state, State::Eat { .. }));
    }

    #[test]
    fn dropping_tomato_elsewhere_keeps_it() {
        let p = Fake::new();
        let mut g = game(&p);
        g.tick(&p);
        let n = g.save.tomatoes;
        assert!(n > 0);
        g.garden_down(&p, 10);
        p.cursor.set((5, 5));
        g.mouse_move(&p);
        g.mouse_up(&p);
        assert_eq!(g.save.tomatoes, n);
        assert!(!g.tomato.visible);
    }

    #[test]
    fn surfaces_sit_on_the_work_area_floor() {
        let p = Fake::new();
        let mut g = game(&p);
        for _ in 0..50 {
            p.advance(100);
            g.tick(&p);
        }
        assert_eq!(g.goose.y + CH * 3, 1040);
        assert_eq!(g.garden.y + GH * 3, 1040);
        assert!(g.goose.visible && g.garden.visible);
    }

    #[test]
    fn menu_commands() {
        let p = Fake::new();
        let mut g = game(&p);
        let m = g.menu(&p);
        assert!(m.iter().any(|i| matches!(i, MenuItem::Item { id: ID_START, .. })));
        g.command(&p, ID_FOCUS_BASE + 45);
        assert_eq!(g.pomo.settings.focus_min, 45);
        g.command(&p, ID_AUTOSTART);
        assert!(p.auto.get());
        g.command(&p, ID_SIZE_BASE + 4);
        assert_eq!(g.scale(), 4);
        g.command(&p, ID_HAT_BASE + Hat::Crown as usize);
        assert_eq!(g.save.hat, Hat::None, "crown is locked");
        g.command(&p, ID_TOY_BASE + Toy::Pig as usize);
        assert!(g.plaything.is_none(), "the pig is locked");
        g.save.sessions_total = 12;
        g.command(&p, ID_TOY_BASE + Toy::Pig as usize);
        assert_eq!(g.save.toy, Toy::Pig);
        assert!(g.plaything.is_some());
        g.command(&p, ID_TOY_BASE + Toy::None as usize);
        assert!(g.plaything.is_none() && !g.toy.visible);
        g.command(&p, ID_GOAL_BASE + 6);
        assert_eq!(g.save.goal, 6);
        g.command(&p, ID_DISCREET);
        assert!(g.save.discreet);
        g.command(&p, ID_QUIT);
        assert!(g.quit);
    }

    fn run(p: &Fake, g: &mut Game, secs: u32) {
        for _ in 0..secs * 10 {
            p.advance(100);
            g.tick(p);
        }
    }

    #[test]
    fn discreet_toast_hides_behind_windows_and_peeks() {
        let p = Fake::new();
        let mut g = game(&p);
        g.tick(&p);
        assert!(g.goose.on_top && g.garden.on_top && !g.mini.visible);
        g.command(&p, ID_DISCREET);
        assert!(!g.goose.on_top && !g.garden.on_top, "tucked behind windows");
        // the Mac's timer lives in the menu bar instead
        assert_eq!(g.mini.visible, cfg!(not(target_os = "macos")), "mini timer stays in view");
        assert!(g.mini.on_top);
        let mut peeked = false;
        let mut quiet_until_peek = true;
        for _ in 0..(12 * 60 * 10) {
            p.advance(100);
            let honks = p.sounds.borrow().len();
            g.tick(&p);
            if g.peek.is_some() {
                peeked = true;
                assert!(g.goose.on_top);
                let ground = g.pet.ground(g.area) as i32;
                assert!(g.goose.y > ground, "peeks up from behind the taskbar, never above his usual spot");
                break;
            } else if p.sounds.borrow().len() > honks {
                quiet_until_peek = false;
            }
        }
        assert!(peeked, "Toast should poke his head up within 12 minutes");
        assert!(quiet_until_peek, "no honks while hidden");
        run(&p, &mut g, 8);
        assert!(g.peek.is_none() && !g.goose.on_top, "ducks back down");
    }

    #[test]
    fn peek_does_not_duck_when_you_can_already_see_him() {
        let p = Fake::new();
        p.visible.set(true);
        let mut g = game(&p);
        g.command(&p, ID_DISCREET);
        g.command(&p, ID_START);
        let ground = g.pet.ground(g.area) as i32;
        for _ in 0..620 {
            p.advance(100);
            g.tick(&p);
            if g.peek.is_some() {
                assert_eq!(g.goose.y, ground, "stays where he is, no vanishing");
            }
        }
        assert_eq!(g.save.sessions_total, 1);
    }

    #[test]
    fn discreet_session_end_peeks_with_the_news() {
        let p = Fake::new();
        let mut g = game(&p);
        g.command(&p, ID_DISCREET);
        g.command(&p, ID_START);
        run(&p, &mut g, 61);
        assert_eq!(g.save.sessions_total, 1);
        assert!(g.peek.is_some() || matches!(g.pet.state, State::Held | State::Fall { .. } | State::Chase | State::Eat { .. } | State::GoEat));
    }

    #[test]
    fn mini_timer_click_and_drag() {
        let p = Fake::new();
        let mut g = game(&p);
        g.command(&p, ID_DISCREET);
        let (mx, my) = g.mini_pos();
        p.cursor.set((mx + 5, my + 5));
        g.mini_down(&p);
        g.mouse_up(&p);
        assert_eq!(g.pomo.phase, Phase::Focus, "click starts the timer");
        g.mini_down(&p);
        p.cursor.set((300, 200));
        g.mouse_move(&p);
        g.mouse_up(&p);
        assert!(g.pomo.running, "dragging doesn't pause");
        assert_eq!(g.mini_pos(), (295, 195));
        g.command(&p, ID_MINI);
        assert!(!g.mini.visible);
    }

    #[test]
    fn goal_streak_and_bond_from_sessions() {
        let p = Fake::new();
        let mut g = game(&p);
        g.save.goal = 2;
        for _ in 0..2 {
            g.command(&p, ID_START);
            run(&p, &mut g, 61);
            g.command(&p, ID_STOP);
        }
        assert_eq!(g.save.streak, 1);
        assert!(g.save.golden >= 1, "bonus golden tomato");
        assert!(g.save.bond >= 2 * 2 + 5);
        assert!(p.notes.borrow().iter().any(|n| n == "Daily goal reached!"));
    }

    #[test]
    fn toast_plays_with_the_toy_and_you_can_kick_it() {
        let p = Fake::new();
        let mut g = game(&p);
        g.save.sessions_total = 8;
        g.command(&p, ID_TOY_BASE + Toy::Pig as usize);
        let start = g.plaything.unwrap().x;
        assert!(g.toy.visible);
        // click the pig: it flies off and Toast goes after it
        let (tx, ty) = (g.toy.x, g.toy.y);
        p.cursor.set((tx, ty + 10));
        g.toy_down(&p);
        g.mouse_up(&p);
        assert!(g.plaything.unwrap().moving());
        assert!(matches!(g.pet.state, State::Play { .. }));
        let mut kicked = false;
        let mut last = start;
        for _ in 0..400 {
            p.advance(50);
            g.tick(&p);
            let t = g.plaything.unwrap();
            let (x, y) = t.pos(g.area, g.scale());
            assert_eq!((g.toy.x, g.toy.y), (x, y));
            assert!(g.toy.y + TH * g.scale() <= 1040, "toy stays above the taskbar");
            if !t.moving() && (t.x - last).abs() > 1.0 {
                kicked = true;
            }
            last = t.x;
        }
        assert!(kicked || g.plaything.unwrap().x != start, "the pig got moved around");
        assert_eq!(Save::parse(&g.save.serialize()).toy, Toy::Pig);
    }

    #[test]
    fn unlocking_a_toy_puts_it_out() {
        let p = Fake::new();
        let mut g = game(&p);
        g.save.sessions_total = 7;
        g.command(&p, ID_START);
        run(&p, &mut g, 61);
        assert_eq!(g.save.toy, Toy::Pig);
        assert!(g.plaything.is_some());
    }

    #[test]
    #[ignore]
    fn bench_ticks() {
        for (label, discreet, toy) in [("normal", false, false), ("discreet", true, false), ("toy out", false, true)] {
            let p = Fake::new();
            let mut g = game(&p);
            g.save.sessions_total = 40;
            g.save.discreet = discreet;
            if toy { g.command(&p, ID_TOY_BASE + Toy::Pig as usize); }
            g.command(&p, ID_START);
            let n = 200_000;
            let t0 = std::time::Instant::now();
            for _ in 0..n {
                p.advance(100);
                g.tick(&p);
            }
            let ns = t0.elapsed().as_nanos() as f64 / n as f64;
            eprintln!("{label}: {:.2} us per tick", ns / 1000.0);
        }
    }

    #[test]
    fn trinkets_get_collected() {
        let p = Fake::new();
        let mut g = game(&p);
        for _ in 0..400 {
            g.find_trinket(0);
        }
        assert_eq!(g.save.trinkets_found() as usize, TRINKETS.len());
        assert!(g.save.toy_unlocked(Toy::Toast));
        assert_eq!(g.find_trinket(0), None);
    }
}
