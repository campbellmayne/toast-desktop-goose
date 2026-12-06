//! Platform-independent game: ties Toast, the timer, the garden and the save together.
//! Each OS layer (win.rs, mac.rs) implements `Platform`, forwards mouse events, shows the
//! menu built by `Game::menu`, and pushes the three `Surface`s to the screen after `tick`.
//!
//! Coordinates are screen pixels (Windows) or points (macOS), origin top-left, y down.

use crate::garden::{self, GH, GW, LABEL_BOTTOM, LABEL_TOP};
use crate::gfx::Canvas;
use crate::pet::{Ctx, Out, Pet, State, CH, CW};
use crate::pomodoro::{Event, Phase, Pomodoro};
use crate::save::{self, Hat, Save, HATS};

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
    /// (yyyymmdd, hour) in local time.
    fn local_time(&self) -> (u32, u32);
    fn fullscreen_busy(&self) -> bool {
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
}

impl Surface {
    fn new(w: i32, h: i32) -> Surface {
        Surface { canvas: Canvas::new(w, h), x: 0, y: 0, visible: false }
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
const ID_FOCUS_BASE: usize = 200; // + minutes
const ID_BREAK_BASE: usize = 300;
const ID_LONG_BASE: usize = 400;
const ID_HAT_BASE: usize = 500;
const ID_SIZE_BASE: usize = 600;

const FOCUS_CHOICES: [u32; 9] = [10, 15, 20, 25, 30, 35, 45, 50, 60];
const BREAK_CHOICES: [u32; 5] = [3, 5, 10, 15, 20];
const LONG_CHOICES: [u32; 4] = [0, 15, 20, 30];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    None,
    GoosePress { sx: i32, sy: i32, ox: f32, oy: f32 },
    Goose { ox: f32, oy: f32 },
    GardenPress { sx: i32, sy: i32, ox: i32 },
    Garden { ox: i32 },
    Tomato { golden: bool, sx: i32, sy: i32 },
}

pub struct Game {
    pub goose: Surface,
    pub garden: Surface,
    pub tomato: Surface,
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
    fullscreen: bool,
    rng: u64,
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
        let g = Game {
            goose: Surface::new(CW, CH),
            garden: Surface::new(GW, GH),
            tomato: Surface::new(11, 11),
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
            fullscreen: false,
            rng: seed | 1,
            quit: false,
        };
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

    fn play(&self, p: &dyn Platform, s: Sound) {
        if self.save.sound && !self.fullscreen {
            p.play(s);
        }
    }

    fn handle(&mut self, p: &dyn Platform, outs: Vec<Out>) {
        for o in outs {
            match o {
                Out::Honk { angry } => self.play(p, if angry { Sound::HonkAngry } else { Sound::Honk }),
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
        self.save.record_session(p.local_time().0);
        self.harvested = true;
        let golden = self.save.sessions_total >= save::GOLDEN_UNLOCK && self.rand() < 0.2;
        if golden {
            self.save.golden += 1;
        } else {
            self.save.tomatoes += 1;
        }
        let outs = self.pet.celebrate();
        self.handle(p, outs);
        self.play(p, Sound::Done);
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
        p.notify("Focus session complete!", &text);
        self.write_save(p);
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
            self.fullscreen = p.fullscreen_busy();
            self.save.roll_day(p.local_time().0);
        }

        match self.pomo.tick(dt_ms) {
            Some(Event::FocusDone) => self.session_done(p),
            Some(Event::BreakDone) => {
                self.play(p, Sound::Honk);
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
        let cursor = p.cursor();
        let ctx = Ctx {
            area: self.area,
            cursor,
            garden: (gx, gy, gx + GW * s, gy + GH * s),
            focus: self.pomo.is_focus(),
            night: !(6..23).contains(&hour),
            tomatoes: self.save.tomatoes + self.save.golden,
        };
        if let Drag::Goose { ox, oy } = self.drag {
            self.pet.x = cursor.0 as f32 - ox;
            self.pet.y = cursor.1 as f32 - oy;
        }
        let outs = self.pet.update(dt, &ctx);
        self.handle(p, outs);

        let show = !self.save.hidden && !self.fullscreen;
        self.goose.visible = show;
        self.garden.visible = show;

        self.pet.draw(&mut self.goose.canvas, self.save.hat);
        (self.goose.x, self.goose.y) = (self.pet.x as i32, self.pet.y as i32);
        garden::draw(&mut self.garden.canvas, &self.pomo, self.harvested, self.save.tomatoes, self.save.golden);
        (self.garden.x, self.garden.y) = (gx, gy);
        if let Drag::Tomato { .. } = self.drag {
            let half = 11 * s / 2;
            (self.tomato.x, self.tomato.y) = (cursor.0 - half, cursor.1 - half);
        }

        if self.since_save > 60.0 {
            self.write_save(p);
        }
    }

    /// How long until the next tick is useful, in ms.
    pub fn interval_ms(&self) -> u32 {
        if !self.goose.visible {
            1000
        } else if self.drag != Drag::None {
            16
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
                self.handle(p, outs);
            }
            Drag::Goose { .. } => {
                let outs = self.pet.drop_down(self.clock);
                self.handle(p, outs);
            }
            Drag::GardenPress { .. } => self.toggle_timer(),
            Drag::Garden { .. } => self.write_save(p),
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
        let mut m = vec![info(format!("Toast is {}  (hunger {:.0}%)", self.pet.mood().to_lowercase(), self.pet.hunger)), MenuItem::Sep];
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
                item(ID_AUTOBREAK, "Start breaks automatically", st.auto_break, true),
                item(ID_AUTOFOCUS, "Start next focus automatically", st.auto_focus, true),
            ],
        });
        m.push(MenuItem::Sep);
        let n = s.tomatoes + s.golden;
        m.push(item(ID_FEED, format!("Let Toast have a tomato ({} in basket)", n), false, n > 0));
        let wardrobe = HATS
            .iter()
            .map(|&h| {
                let unlocked = s.hat_unlocked(h);
                let label = if unlocked { h.name().to_string() } else { format!("{}  (locked: {} sessions)", h.name(), h.unlock_at()) };
                item(ID_HAT_BASE + h as usize, label, s.hat == h, unlocked)
            })
            .collect();
        m.push(MenuItem::Sub { label: "Wardrobe".into(), items: wardrobe });
        let next = match save::next_unlock(s.sessions_total) {
            Some((at, what)) => format!("Next unlock: {} in {} sessions", what, at - s.sessions_total),
            None => "Everything unlocked!".to_string(),
        };
        m.push(MenuItem::Sub {
            label: "Stats".into(),
            items: vec![
                info(format!("Focus sessions: {}", s.sessions_total)),
                info(format!("Today: {}   Best day: {}", s.sessions_today, s.best_day)),
                info(format!("Tomatoes eaten: {}", s.eaten)),
                info(next),
            ],
        });
        let sizes = [(2, "Small"), (3, "Medium"), (4, "Large"), (5, "Huge")]
            .iter()
            .map(|&(v, name)| item(ID_SIZE_BASE + v as usize, name, s.size == v, true))
            .collect();
        m.push(MenuItem::Sub { label: "Size".into(), items: sizes });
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
    }

    impl Fake {
        fn new() -> Fake {
            Fake { t: Cell::new(1000), cursor: Cell::new((100, 100)), sounds: RefCell::default(), notes: RefCell::default(), auto: Cell::new(false) }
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
        g.command(&p, ID_QUIT);
        assert!(g.quit);
    }
}
