//! Toast's brain: needs, moods and behaviour. Pure logic, no OS calls.

use crate::atlas::{self, *};
use crate::gfx::{Canvas, Spr};
use crate::save::{Hat, BOND_BUDDY, BOND_SOULMATE};

/// Goose window canvas size (logical pixels) and where the 40x40 goose frame sits in it.
pub const CW: i32 = 64;
pub const CH: i32 = 60;
pub const GX: i32 = 12;
pub const GY: i32 = 20;

/// Beak tip position inside the canvas when facing right.
const BEAK_X: i32 = GX + 36;
const BEAK_Y: i32 = GY + 11;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Idle { dur: f32 },
    Walk { tx: f32, ty: f32 },
    Sit { dur: f32 },
    Sleep { dur: f32 },
    Honk { dur: f32, angry: bool },
    Eat { dur: f32, golden: bool },
    Happy { dur: f32 },
    Chase,
    Held,
    /// dropped from up high: flapping and floating back down to the taskbar
    Fall { vx: f32 },
    /// waddling to the garden to help himself to a tomato
    GoEat,
    /// discreet mode: head poking up over the windows, looking around
    Peek { dur: f32 },
    /// playing with his toy: chase it, flick it with his beak, `kicks` more times
    Play { kicks: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bubble {
    Honk,
    Hungry,
    Zzz,
    /// found a trinket for you
    Gift,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    /// play a honk sound
    Honk { angry: bool },
    /// Toast reached the garden and wants a tomato (app decides if there is one)
    Steal,
    /// caught the mouse cursor
    Caught,
    /// flicked the toy with his beak (-1 left, 1 right); `big` = a proper wallop
    Kick { dir: i8, big: bool },
}

/// What Toast can see of the world this tick (screen pixels).
#[derive(Clone, Copy, Debug)]
pub struct Ctx {
    /// work area: left, top, right, bottom
    pub area: (i32, i32, i32, i32),
    pub cursor: (i32, i32),
    pub garden: (i32, i32, i32, i32),
    pub focus: bool,
    pub night: bool,
    pub tomatoes: u32,
    /// discreet mode: no grumpy chasing, he keeps out of your way
    pub discreet: bool,
    /// friendship level (index into save::BOND_LEVELS)
    pub bond: usize,
    /// the toy that's out: (centre x, still rolling?)
    pub toy: Option<(f32, bool)>,
}

pub struct Pet {
    pub x: f32,
    pub y: f32,
    pub right: bool,
    pub state: State,
    pub t: f32,
    pub anim: f32,
    pub hunger: f32,
    pub annoy: f32,
    pub scale: i32,
    pub bubble: Option<(Bubble, f32)>,
    pub hearts: f32,
    clicks: [f32; 6],
    drops: [f32; 3],
    /// chase the mouse as soon as he lands
    angry_landing: bool,
    /// moved this tick (for the walk animation while playing)
    stepping: bool,
    rng: u64,
}

impl Pet {
    pub fn new(x: f32, y: f32, scale: i32, hunger: f32, annoy: f32, seed: u64) -> Pet {
        Pet {
            x,
            y,
            right: true,
            state: State::Idle { dur: 2.0 },
            t: 0.0,
            anim: 0.0,
            hunger,
            annoy,
            scale,
            bubble: None,
            hearts: 0.0,
            clicks: [-100.0; 6],
            drops: [-100.0; 3],
            angry_landing: false,
            stepping: false,
            rng: seed | 1,
        }
    }

    pub fn size(&self) -> (i32, i32) {
        (CW * self.scale, CH * self.scale)
    }

    /// Screen point in the middle of Toast's head.
    pub fn head_point(&self) -> (i32, i32) {
        let s = self.scale;
        let hx = if self.right { GX + 27 } else { CW - 1 - (GX + 27) };
        (self.x as i32 + hx * s, self.y as i32 + (GY + 10) * s)
    }

    /// Screen rectangle of the goose body (for dropping tomatoes on him).
    pub fn hit_rect(&self) -> (i32, i32, i32, i32) {
        let s = self.scale;
        let (x, y) = (self.x as i32, self.y as i32);
        (x + (GX - 4) * s, y + (GY - 4) * s, x + (GX + 44) * s, y + (GY + 42) * s)
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.rand()
    }

    fn set(&mut self, s: State) {
        self.state = s;
        self.t = 0.0;
    }

    fn say(&mut self, b: Bubble, secs: f32) {
        self.bubble = Some((b, secs));
    }

    pub fn mood(&self) -> &'static str {
        match self.state {
            State::Sleep { .. } => return "Sleeping",
            State::Chase => return "Furious!",
            State::Eat { .. } => return "Munching",
            _ => {}
        }
        if self.annoy >= 60.0 {
            "Grumpy"
        } else if self.hunger >= 75.0 {
            "Starving"
        } else if self.hunger >= 55.0 {
            "Hungry"
        } else if self.annoy < 15.0 && self.hunger < 30.0 {
            "Happy"
        } else {
            "Content"
        }
    }

    /// Position the window so the beak tip lands on screen point (px, py).
    fn beak_target(&self, px: i32, py: i32, right: bool) -> (f32, f32) {
        let bx = if right { BEAK_X } else { CW - 1 - BEAK_X };
        ((px - bx * self.scale) as f32, (py - BEAK_Y * self.scale) as f32)
    }

    /// Window y at which Toast's feet rest on top of the taskbar.
    pub fn ground(&self, area: (i32, i32, i32, i32)) -> f32 {
        let (_, t, _, b) = area;
        (b - self.size().1).max(t) as f32
    }

    fn clamp_x(&self, x: f32, area: (i32, i32, i32, i32)) -> f32 {
        let w = self.size().0;
        let (l, _, r, _) = area;
        x.clamp((l - w / 4) as f32, ((r - 3 * w / 4).max(l)) as f32)
    }

    /// Toast lives on the taskbar: any point maps to the ground.
    fn clamp_xy(&self, x: f32, _y: f32, area: (i32, i32, i32, i32)) -> (f32, f32) {
        (self.clamp_x(x, area), self.ground(area))
    }

    fn clamp_to(&mut self, area: (i32, i32, i32, i32)) {
        (self.x, self.y) = self.clamp_xy(self.x, self.y, area);
    }

    fn random_spot(&mut self, area: (i32, i32, i32, i32), near: Option<f32>) -> (f32, f32) {
        let w = self.size().0;
        let (l, _, r, _) = area;
        let (minx, maxx) = (l as f32, (r - w).max(l) as f32);
        let x = match near {
            Some(d) => (self.x + self.range(-d, d)).clamp(minx, maxx),
            None => self.range(minx, maxx),
        };
        (x, self.ground(area))
    }

    fn choose(&mut self, ctx: &Ctx, out: &mut Vec<Out>) {
        let r = self.rand();
        if !ctx.focus && !ctx.discreet && self.annoy >= 70.0 {
            self.say(Bubble::Honk, 1.2);
            out.push(Out::Honk { angry: true });
            self.set(State::Chase);
            return;
        }
        if self.hunger >= 85.0 && ctx.tomatoes > 0 && r < 0.35 {
            self.set(State::GoEat);
            return;
        }
        if self.hunger >= 60.0 && r < 0.25 {
            self.say(Bubble::Hungry, 3.0);
            out.push(Out::Honk { angry: false });
            self.set(State::Honk { dur: 1.0, angry: false });
            return;
        }
        let s = self.scale as f32;
        if ctx.focus {
            // Toast respects your focus: mostly sits quietly nearby
            if ctx.bond >= BOND_BUDDY && r < 0.15 {
                // a good friend keeps you company by the pot
                let (gl, _, _, _) = ctx.garden;
                let x = gl as f32 - (CW - 8) as f32 * s + self.range(-20.0, 0.0) * s;
                let (tx, ty) = self.clamp_xy(x, 0.0, ctx.area);
                self.set(State::Walk { tx, ty });
                return;
            }
            let st = if r < 0.55 {
                State::Sit { dur: self.range(10.0, 25.0) }
            } else if r < 0.8 {
                State::Idle { dur: self.range(3.0, 7.0) }
            } else {
                let (tx, ty) = self.random_spot(ctx.area, Some(80.0 * s));
                State::Walk { tx, ty }
            };
            self.set(st);
            return;
        }
        if ctx.night && r < 0.6 {
            let d = self.range(40.0, 120.0);
            self.set(State::Sleep { dur: d });
            return;
        }
        if ctx.toy.is_some() && self.hunger < 70.0 && self.annoy < 50.0 && self.rand() < 0.2 {
            self.play();
            return;
        }
        let st = if r < 0.45 {
            let near = if self.rand() < 0.6 { Some(150.0 * s) } else { None };
            let (tx, ty) = self.random_spot(ctx.area, near);
            State::Walk { tx, ty }
        } else if r < 0.67 {
            State::Idle { dur: self.range(2.0, 6.0) }
        } else if r < 0.80 {
            State::Sit { dur: self.range(6.0, 15.0) }
        } else if r < 0.87 {
            self.say(Bubble::Honk, 1.0);
            out.push(Out::Honk { angry: false });
            State::Honk { dur: 0.8, angry: false }
        } else if r < 0.95 && self.hunger < 60.0 && self.annoy < 40.0 {
            State::Sleep { dur: self.range(20.0, 60.0) }
        } else if self.hunger < 35.0 && self.annoy < 20.0 {
            self.hearts = 1.2;
            State::Happy { dur: 1.2 }
        } else {
            State::Idle { dur: 2.0 }
        };
        self.set(st);
    }

    fn walk_to(&mut self, tx: f32, ty: f32, speed: f32, dt: f32) -> bool {
        let (dx, dy) = (tx - self.x, ty - self.y);
        let d = (dx * dx + dy * dy).sqrt();
        if dx.abs() > 2.0 {
            self.right = dx > 0.0;
        }
        let step = speed * dt;
        if d <= step || d < 1.0 {
            self.x = tx;
            self.y = ty;
            true
        } else {
            self.x += dx / d * step;
            self.y += dy / d * step;
            false
        }
    }

    pub fn update(&mut self, dt: f32, ctx: &Ctx) -> Vec<Out> {
        let mut out = Vec::new();
        let dt = dt.min(0.5);
        self.t += dt;
        self.anim += dt;
        let sleeping = matches!(self.state, State::Sleep { .. });

        // needs: fully hungry in roughly 4 hours, slower while asleep
        self.hunger = (self.hunger + dt * 100.0 / (4.0 * 3600.0) * if sleeping { 0.5 } else { 1.0 }).min(100.0);
        if self.hunger > 60.0 {
            let patience = if ctx.bond >= BOND_SOULMATE {
                0.5
            } else if ctx.bond >= BOND_BUDDY {
                0.7
            } else {
                1.0
            };
            self.annoy += (self.hunger - 60.0) / 20.0 / 60.0 * dt * patience;
        } else {
            self.annoy -= 0.5 / 60.0 * dt;
        }
        self.annoy = self.annoy.clamp(0.0, 100.0);

        if let Some((b, left)) = self.bubble {
            self.bubble = if left - dt > 0.0 { Some((b, left - dt)) } else { None };
        }
        self.hearts = (self.hearts - dt).max(0.0);

        let s = self.scale as f32;
        match self.state {
            State::Idle { dur } | State::Sit { dur } => {
                if self.t >= dur {
                    self.choose(ctx, &mut out);
                }
            }
            State::Sleep { dur } => {
                if self.bubble.is_none() && self.rand() < dt * 0.1 {
                    self.say(Bubble::Zzz, 2.5);
                }
                if self.t >= dur || (ctx.focus && !ctx.night && self.t > 20.0) {
                    self.set(State::Idle { dur: 1.5 });
                }
            }
            State::Honk { dur, .. } | State::Happy { dur } => {
                if self.t >= dur {
                    let d = self.range(1.0, 3.0);
                    self.set(State::Idle { dur: d });
                }
            }
            State::Eat { dur, .. } => {
                if self.t >= dur {
                    self.hearts = 1.5;
                    self.set(State::Happy { dur: 1.5 });
                }
            }
            State::Walk { tx, ty } => {
                if self.walk_to(tx, ty, 45.0 * s, dt) {
                    let d = self.range(1.0, 4.0);
                    self.set(State::Idle { dur: d });
                }
            }
            State::GoEat => {
                let (gl, _, _, gb) = ctx.garden;
                let (tx, ty) = self.beak_target(gl + 6 * self.scale, gb - 16 * self.scale, true);
                let (tx, ty) = self.clamp_xy(tx, ty, ctx.area);
                if self.walk_to(tx, ty, 55.0 * s, dt) {
                    self.right = true;
                    out.push(Out::Steal);
                    self.set(State::Idle { dur: 1.0 });
                } else if self.t > 60.0 {
                    self.set(State::Idle { dur: 1.0 });
                }
            }
            State::Chase => {
                // runs along the taskbar under the cursor; catches it when it's within reach
                let right = ctx.cursor.0 as f32 > self.x + (CW * self.scale) as f32 / 2.0;
                let (tx, ty) = self.beak_target(ctx.cursor.0, ctx.cursor.1, right);
                let (tx, ty) = self.clamp_xy(tx, ty, ctx.area);
                let under = self.walk_to(tx, ty, 150.0 * s, dt);
                self.right = right;
                let beak_y = ty + (BEAK_Y * self.scale) as f32;
                let reach = ctx.cursor.1 as f32 >= beak_y - 30.0 * s;
                if under && !reach && self.bubble.is_none() && self.rand() < dt * 0.8 {
                    self.say(Bubble::Honk, 0.8);
                    out.push(Out::Honk { angry: true });
                }
                if under && reach {
                    self.annoy = (self.annoy - 35.0).max(0.0);
                    self.say(Bubble::Honk, 1.5);
                    out.push(Out::Honk { angry: true });
                    out.push(Out::Caught);
                    self.set(State::Honk { dur: 1.2, angry: true });
                } else if self.t > 12.0 {
                    // gave up, out of breath
                    self.annoy = (self.annoy - 10.0).max(0.0);
                    self.set(State::Idle { dur: 2.0 });
                }
            }
            State::Held => {}
            State::Peek { dur } => {
                // look towards the cursor
                let mid = self.x + (CW * self.scale) as f32 / 2.0;
                if (ctx.cursor.0 as f32 - mid).abs() > 20.0 * s {
                    self.right = ctx.cursor.0 as f32 > mid;
                }
                if self.t >= dur {
                    self.set(State::Idle { dur: 2.0 });
                }
            }
            State::Play { kicks } => {
                let Some((toy_x, rolling)) = ctx.toy else {
                    self.set(State::Idle { dur: 1.0 });
                    return out;
                };
                // stand with his beak just behind the toy, facing it
                let mid = self.x + (CW * self.scale) as f32 / 2.0;
                let right = if (toy_x - mid).abs() > 4.0 * s { toy_x > mid } else { self.right };
                let reach = if right { -5.0 } else { 5.0 } * s;
                let (tx, ty) = self.beak_target((toy_x + reach) as i32, 0, right);
                let (tx, ty) = self.clamp_xy(tx, ty, ctx.area);
                let before = self.x;
                let there = self.walk_to(tx, ty, if rolling { 110.0 } else { 70.0 } * s, dt);
                self.stepping = (self.x - before).abs() > 0.01;
                self.right = right;
                if there && !rolling && self.t > 0.5 {
                    // flick it the way he's facing while there's plenty of room ahead; once
                    // it's in the outer part of the screen, always send it back towards the
                    // middle so it never ends up pinned in a corner
                    let (l, r) = (ctx.area.0 as f32, ctx.area.2 as f32);
                    let pos = (toy_x - l) / (r - l).max(1.0);
                    let forward = if right { 1 } else { -1 };
                    let (dir, big) = if pos < 0.35 {
                        (1, pos < 0.2)
                    } else if pos > 0.65 {
                        (-1, pos > 0.8)
                    } else {
                        (forward, false)
                    };
                    out.push(Out::Kick { dir, big });
                    if kicks <= 1 {
                        self.hearts = 1.2;
                        self.set(State::Happy { dur: 1.2 });
                    } else {
                        self.set(State::Play { kicks: kicks - 1 });
                    }
                } else if self.t > 12.0 {
                    // can't get to it: lose interest
                    self.set(State::Idle { dur: 2.0 });
                }
            }
            State::Fall { vx } => {
                // gentle flapping descent with a little sideways drift
                let ground = self.ground(ctx.area);
                self.y += 70.0 * s * dt;
                self.x = self.clamp_x(self.x + (vx + (self.t * 5.0).sin() * 10.0) * s * dt, ctx.area);
                if vx.abs() > 1.0 {
                    self.right = vx > 0.0;
                }
                if self.y >= ground {
                    self.y = ground;
                    if self.angry_landing {
                        self.angry_landing = false;
                        self.say(Bubble::Honk, 1.5);
                        out.push(Out::Honk { angry: true });
                        self.set(State::Chase);
                    } else {
                        self.set(State::Idle { dur: 1.5 });
                    }
                }
            }
        }
        if !matches!(self.state, State::Held | State::Fall { .. }) {
            self.clamp_to(ctx.area);
        }
        out
    }

    /// A quick click on Toast. `now` is a running clock in seconds.
    pub fn click(&mut self, now: f32) -> Vec<Out> {
        self.clicks.rotate_left(1);
        self.clicks[5] = now;
        let recent = self.clicks.iter().filter(|&&c| now - c < 3.0).count();
        if matches!(self.state, State::Sleep { .. }) {
            self.annoy = (self.annoy + 8.0).min(100.0);
            self.say(Bubble::Honk, 1.2);
            self.set(State::Honk { dur: 1.0, angry: true });
            return vec![Out::Honk { angry: true }];
        }
        if recent >= 5 {
            self.annoy = (self.annoy + 20.0).min(100.0);
            self.say(Bubble::Honk, 1.2);
            self.set(State::Honk { dur: 1.0, angry: true });
            return vec![Out::Honk { angry: true }];
        }
        if matches!(self.state, State::Chase | State::Eat { .. }) {
            return vec![];
        }
        self.annoy = (self.annoy - 12.0).max(0.0);
        if self.hunger >= 70.0 {
            self.say(Bubble::Hungry, 2.0);
            self.set(State::Honk { dur: 0.8, angry: false });
            vec![Out::Honk { angry: false }]
        } else {
            self.hearts = 1.2;
            self.set(State::Happy { dur: 1.0 });
            vec![]
        }
    }

    pub fn feed(&mut self, golden: bool) {
        self.hunger = (self.hunger - if golden { 70.0 } else { 35.0 }).max(0.0);
        self.annoy = if golden { 0.0 } else { (self.annoy - 40.0).max(0.0) };
        self.bubble = None;
        self.set(State::Eat { dur: 2.2, golden });
    }

    /// Ask Toast to walk to the garden for a snack.
    pub fn go_eat(&mut self) {
        if !matches!(self.state, State::Eat { .. } | State::Held) {
            self.set(State::GoEat);
        }
    }

    /// Discreet mode: stop and poke his head up for `dur` seconds. False if he's busy.
    pub fn peek(&mut self, dur: f32) -> bool {
        if matches!(self.state, State::Held | State::Fall { .. } | State::Eat { .. } | State::Chase | State::GoEat) {
            return false;
        }
        self.set(State::Peek { dur });
        true
    }

    /// Go and play with the toy for a few kicks.
    pub fn play(&mut self) {
        let kicks = 2 + (self.rand() * 4.0) as u8;
        self.set(State::Play { kicks });
    }

    /// Show a thought bubble for a while.
    pub fn show(&mut self, b: Bubble, secs: f32) {
        self.say(b, secs);
    }

    pub fn pick_up(&mut self) {
        self.set(State::Held);
    }

    /// Let go of Toast. `now` is a running clock in seconds. If he's above the taskbar he
    /// flaps back down; being picked up three times in a short while makes him furious.
    pub fn drop_down(&mut self, now: f32) -> Vec<Out> {
        self.drops.rotate_left(1);
        self.drops[2] = now;
        let furious = self.drops.iter().all(|&d| now - d < 20.0);
        let vx = if self.right { 12.0 } else { -12.0 };
        if furious {
            self.drops = [-100.0; 3];
            self.annoy = self.annoy.max(70.0);
            self.angry_landing = true;
            self.say(Bubble::Honk, 1.5);
            self.set(State::Fall { vx });
            return vec![Out::Honk { angry: true }];
        }
        self.annoy = (self.annoy + 4.0).min(100.0);
        self.say(Bubble::Honk, 1.0);
        self.set(State::Fall { vx });
        vec![Out::Honk { angry: false }]
    }

    /// Celebrate a finished focus session.
    pub fn celebrate(&mut self) -> Vec<Out> {
        self.hearts = 2.0;
        self.say(Bubble::Honk, 1.5);
        self.set(State::Happy { dur: 2.0 });
        vec![Out::Honk { angry: false }]
    }

    /// Seconds until the next update is worth doing (lets the app sleep longer when calm).
    pub fn tick_hint(&self) -> u32 {
        match self.state {
            State::Walk { .. } | State::Chase | State::GoEat | State::Held | State::Fall { .. } | State::Happy { .. } | State::Peek { .. } | State::Play { .. } => 33,
            State::Honk { .. } | State::Eat { .. } => 60,
            State::Sleep { .. } => 250,
            _ => 100,
        }
    }

    fn frame(&self) -> Spr {
        let a = self.anim;
        let pick = |fr: &[Spr], per: f32| fr[((a / per) as usize) % fr.len()];
        match self.state {
            State::Idle { .. } | State::Sit { .. } | State::Peek { .. } => {
                let blink = (a % 3.7) < 0.15;
                if matches!(self.state, State::Sit { .. }) {
                    SIT[blink as usize]
                } else if blink {
                    IDLE_2
                } else {
                    pick(&IDLE[..2], 0.8)
                }
            }
            State::Walk { .. } | State::GoEat => pick(WALK, 0.13),
            State::Play { .. } if self.stepping => pick(WALK, 0.1),
            State::Play { .. } => pick(&IDLE[..2], 0.4),
            State::Chase => pick(RUN, 0.07),
            State::Sleep { .. } => pick(SLEEP, 1.2),
            State::Honk { angry, .. } => HONK[angry as usize],
            State::Eat { .. } => pick(EAT, 0.25),
            State::Happy { .. } => pick(HAPPY, 0.2),
            State::Held => pick(HELD, 0.12),
            State::Fall { .. } => pick(HELD, 0.09),
        }
    }

    /// Draw Toast (and his hat, bubbles, hearts...) into a CW x CH canvas.
    pub fn draw(&self, c: &mut Canvas, hat: Hat) {
        c.clear();
        let f = self.frame();
        let flip = !self.right;
        let dir = if self.right { 1 } else { -1 };
        c.blit(f, GX, GY, flip);
        let hx = GX + if flip { 39 - f.ax as i32 } else { f.ax as i32 };
        let hy = GY + f.ay as i32;

        if let State::Eat { golden, .. } = self.state {
            if self.t < 1.6 {
                let t = if golden { GOLDEN } else { TOMATO };
                let bx = GX + if flip { 1 } else { 38 - t.w as i32 + 4 };
                c.blit(t, bx, GY + 29, false);
            }
        }

        let mut top = hy;
        if let Some(h) = hat_sprite(hat) {
            let y = hy - h.h as i32 + 3;
            c.blit(h, hx - h.w as i32 / 2, y, flip);
            top = y;
        }

        if self.hunger >= 75.0 && !matches!(self.state, State::Sleep { .. } | State::Eat { .. }) {
            let sw = atlas::SWEAT;
            let phase = (self.anim % 1.6) / 1.6;
            c.blit(sw, hx - 6 * dir - 3, hy + 2 + (phase * 4.0) as i32, false);
        }
        if self.annoy >= 50.0 || matches!(self.state, State::Chase) {
            let a = atlas::ANGER;
            if (self.anim % 0.8) < 0.55 {
                c.blit(a, hx + 2 * dir - 4, hy - 4, false);
            }
        }
        if matches!(self.state, State::Sleep { .. }) {
            let p = (self.anim % 2.0) / 2.0;
            let zx = hx + 5 * dir;
            c.blit(ZSMALL, zx - 2, hy - 2 - (p * 8.0) as i32, false);
            let p2 = ((self.anim + 1.0) % 2.0) / 2.0;
            c.blit(ZBIG, zx + 2 * dir - 3, hy - 4 - (p2 * 10.0) as i32, false);
        }
        if self.hearts > 0.0 {
            let rise = ((1.5 - self.hearts).max(0.0) * 8.0) as i32;
            c.blit(HEART, hx - 10, top - 8 - rise, false);
            if self.hearts > 0.4 {
                c.blit(HEART, hx + 3, top - 4 - rise / 2, false);
            }
        }
        if let Some((b, _)) = self.bubble {
            let s = match b {
                Bubble::Honk => BUBBLE_HONK,
                Bubble::Hungry => BUBBLE_HUNGRY,
                Bubble::Zzz => BUBBLE_ZZZ,
                Bubble::Gift => BUBBLE_GIFT,
            };
            let w = s.w as i32;
            let x = if self.right { hx - 2 } else { hx - w + 2 };
            c.blit(s, x.clamp(0, CW - w), (top - s.h as i32 - 1).max(0), false);
        }
    }
}

pub fn hat_sprite(h: Hat) -> Option<Spr> {
    Some(match h {
        Hat::None => return None,
        Hat::Party => HAT_PARTY,
        Hat::Flower => HAT_FLOWER,
        Hat::Beanie => HAT_BEANIE,
        Hat::Chef => HAT_CHEF,
        Hat::TopHat => HAT_TOPHAT,
        Hat::Crown => HAT_CROWN,
        Hat::Wizard => HAT_WIZARD,
        Hat::Cowboy => HAT_COWBOY,
        Hat::Halo => HAT_HALO,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> Ctx {
        Ctx {
            area: (0, 0, 1920, 1040),
            cursor: (500, 500),
            garden: (1700, 860, 1820, 1040),
            focus: false,
            night: false,
            tomatoes: 0,
            discreet: false,
            bond: 0,
            toy: None,
        }
    }

    fn run(p: &mut Pet, c: &Ctx, secs: f32) -> Vec<Out> {
        let mut all = vec![];
        let mut t = 0.0;
        while t < secs {
            all.extend(p.update(0.05, c));
            t += 0.05;
        }
        all
    }

    #[test]
    fn stays_on_screen_for_an_hour() {
        let mut p = Pet::new(800.0, 800.0, 3, 10.0, 0.0, 42);
        let c = ctx();
        let (w, h) = p.size();
        for _ in 0..(3600 * 4) {
            p.update(0.25, &c);
            assert!(p.x >= -(w as f32) / 4.0 - 0.5 && p.x <= (1920 - 3 * w / 4) as f32 + 0.5, "x={}", p.x);
            assert_eq!(p.y, (1040 - h) as f32, "Toast left the taskbar");
        }
    }

    #[test]
    fn gets_hungry_over_hours() {
        let mut p = Pet::new(800.0, 800.0, 3, 0.0, 0.0, 1);
        run(&mut p, &ctx(), 2.0 * 3600.0);
        assert!(p.hunger > 30.0 && p.hunger < 60.0, "hunger={}", p.hunger);
    }

    #[test]
    fn annoyed_goose_chases_and_catches_cursor() {
        let mut p = Pet::new(100.0, 800.0, 3, 50.0, 90.0, 7);
        p.state = State::Idle { dur: 0.0 };
        let c = Ctx { cursor: (500, 1000), ..ctx() };
        let out = p.update(0.05, &c);
        assert_eq!(p.state, State::Chase);
        assert!(out.contains(&Out::Honk { angry: true }));
        let out = run(&mut p, &c, 8.0);
        assert!(out.contains(&Out::Caught), "never caught the cursor");
        assert!(p.annoy < 90.0);
    }

    #[test]
    fn no_chasing_during_focus() {
        let mut p = Pet::new(100.0, 800.0, 3, 50.0, 95.0, 9);
        let c = Ctx { focus: true, ..ctx() };
        for _ in 0..2000 {
            p.update(0.1, &c);
            assert_ne!(p.state, State::Chase);
        }
    }

    #[test]
    fn feeding_calms_him() {
        let mut p = Pet::new(100.0, 800.0, 3, 90.0, 80.0, 3);
        p.feed(false);
        assert!(p.hunger <= 55.0);
        assert!(p.annoy <= 40.0);
        assert!(matches!(p.state, State::Eat { .. }));
        run(&mut p, &ctx(), 2.5);
        assert!(matches!(p.state, State::Happy { .. }));
        p.feed(true);
        assert_eq!(p.annoy, 0.0);
    }

    #[test]
    fn poking_too_much_annoys() {
        let mut p = Pet::new(100.0, 800.0, 3, 10.0, 30.0, 3);
        p.click(10.0);
        assert!(p.annoy < 30.0, "a single pet should calm him");
        let before = p.annoy;
        for i in 0..5 {
            p.click(10.5 + i as f32 * 0.2);
        }
        assert!(p.annoy > before + 10.0);
    }

    #[test]
    fn hungry_goose_walks_to_garden_and_steals() {
        let mut p = Pet::new(100.0, 800.0, 3, 95.0, 0.0, 5);
        let c = Ctx { tomatoes: 3, focus: true, ..ctx() };
        p.go_eat();
        let out = run(&mut p, &c, 30.0);
        assert!(out.contains(&Out::Steal));
    }

    #[test]
    fn every_state_draws_inside_canvas() {
        let mut c = Canvas::new(CW, CH);
        let states = [
            State::Idle { dur: 1.0 },
            State::Walk { tx: 0.0, ty: 0.0 },
            State::Sit { dur: 1.0 },
            State::Sleep { dur: 1.0 },
            State::Honk { dur: 1.0, angry: true },
            State::Eat { dur: 1.0, golden: true },
            State::Happy { dur: 1.0 },
            State::Chase,
            State::Held,
            State::GoEat,
            State::Fall { vx: 3.0 },
            State::Peek { dur: 1.0 },
            State::Play { kicks: 2 },
        ];
        for (i, s) in states.iter().enumerate() {
            for right in [true, false] {
                let mut p = Pet::new(0.0, 0.0, 3, 80.0, 60.0, 1);
                p.state = *s;
                p.right = right;
                p.hearts = 1.0;
                p.bubble = Some((Bubble::Honk, 1.0));
                p.anim = i as f32 * 0.37;
                p.draw(&mut c, crate::save::HATS[i % crate::save::HATS.len()]);
                assert!(c.px.iter().any(|&x| x != 0));
            }
        }
    }

    #[test]
    fn dropped_from_high_floats_down_to_taskbar() {
        let c = ctx();
        let mut p = Pet::new(500.0, 860.0, 3, 10.0, 0.0, 11);
        p.pick_up();
        p.y = 100.0;
        p.drop_down(1.0);
        assert!(matches!(p.state, State::Fall { .. }));
        p.update(0.1, &c);
        assert!(p.y > 100.0 && p.y < 200.0, "should float, not teleport: y={}", p.y);
        run(&mut p, &c, 20.0);
        assert_eq!(p.y, p.ground(c.area));
        assert!(!matches!(p.state, State::Fall { .. } | State::Chase));
    }

    #[test]
    fn three_quick_drops_make_him_chase() {
        let c = Ctx { focus: true, ..ctx() };
        let mut p = Pet::new(500.0, 860.0, 3, 10.0, 0.0, 11);
        for i in 0..3 {
            p.pick_up();
            p.y = 300.0;
            let out = p.drop_down(1.0 + i as f32 * 3.0);
            if i == 2 {
                assert!(out.contains(&Out::Honk { angry: true }));
            }
            let mut landed = false;
            for _ in 0..400 {
                p.update(0.05, &c);
                if !matches!(p.state, State::Fall { .. }) {
                    landed = true;
                    break;
                }
            }
            assert!(landed);
        }
        assert_eq!(p.state, State::Chase, "even during focus, three drops in a row means war");
    }

    #[test]
    fn slow_drops_do_not_anger() {
        let c = ctx();
        let mut p = Pet::new(500.0, 860.0, 3, 10.0, 0.0, 11);
        for i in 0..3 {
            p.pick_up();
            p.drop_down(1.0 + i as f32 * 30.0);
            run(&mut p, &c, 0.2);
        }
        assert_ne!(p.state, State::Chase);
    }

    #[test]
    fn chases_along_ground_and_only_catches_low_cursor() {
        let mut p = Pet::new(100.0, 860.0, 3, 10.0, 0.0, 7);
        p.state = State::Chase;
        let high = Ctx { cursor: (900, 100), ..ctx() };
        let out = run(&mut p, &high, 5.0);
        assert!(!out.contains(&Out::Caught), "cursor near the top is out of reach");
        assert_eq!(p.y, p.ground(high.area));
        let low = Ctx { cursor: (900, 1000), ..ctx() };
        p.state = State::Chase;
        p.t = 0.0;
        let out = run(&mut p, &low, 5.0);
        assert!(out.contains(&Out::Caught));
    }

    #[test]
    fn discreet_goose_does_not_chase_on_his_own() {
        let mut p = Pet::new(100.0, 800.0, 3, 95.0, 95.0, 9);
        let c = Ctx { discreet: true, ..ctx() };
        for _ in 0..4000 {
            p.update(0.1, &c);
            assert_ne!(p.state, State::Chase);
        }
    }

    #[test]
    fn peeks_then_goes_back_to_normal() {
        let mut p = Pet::new(100.0, 800.0, 3, 10.0, 0.0, 9);
        assert!(p.peek(3.0));
        let c = Ctx { cursor: (0, 500), ..ctx() };
        p.update(0.1, &c);
        assert!(!p.right, "looks towards the cursor");
        run(&mut p, &c, 3.5);
        assert!(!matches!(p.state, State::Peek { .. }));
        p.pick_up();
        assert!(!p.peek(3.0), "can't peek while held");
    }

    #[test]
    fn good_friends_are_more_patient() {
        let mut a = Pet::new(100.0, 800.0, 3, 90.0, 0.0, 9);
        let mut b = Pet::new(100.0, 800.0, 3, 90.0, 0.0, 9);
        let c = Ctx { focus: true, ..ctx() };
        let friend = Ctx { bond: BOND_SOULMATE, ..c };
        run(&mut a, &c, 60.0);
        run(&mut b, &friend, 60.0);
        assert!(b.annoy < a.annoy * 0.6, "{} vs {}", b.annoy, a.annoy);
    }

    #[test]
    fn plays_with_his_toy() {
        let mut p = Pet::new(100.0, 800.0, 3, 10.0, 0.0, 9);
        let c = Ctx { toy: Some((900.0, false)), ..ctx() };
        p.play();
        let out = run(&mut p, &c, 15.0);
        let kick = out.iter().find_map(|o| if let Out::Kick { dir, .. } = o { Some(*dir) } else { None });
        assert_eq!(kick, Some(1), "walks over and flicks it to the right");
        let beak = p.x + (BEAK_X * 3) as f32;
        assert!((beak - 900.0).abs() < 30.0, "beak at the toy: {}", beak);
    }

    #[test]
    fn plays_on_his_own_sometimes_but_not_during_focus() {
        let mut p = Pet::new(100.0, 800.0, 3, 10.0, 0.0, 4);
        let c = Ctx { toy: Some((900.0, false)), ..ctx() };
        let mut played = false;
        for _ in 0..6000 {
            p.update(0.1, &c);
            played |= matches!(p.state, State::Play { .. });
        }
        assert!(played);
        let mut p = Pet::new(100.0, 800.0, 3, 10.0, 0.0, 4);
        let c = Ctx { focus: true, ..c };
        for _ in 0..6000 {
            p.update(0.1, &c);
            assert!(!matches!(p.state, State::Play { .. }));
        }
    }

    /// Toast and his toy together, like the game runs them. Returns (kicks, toy x at the end).
    fn play_session(toast_x: f32, toy_x: f32, secs: f32, kind: crate::save::Toy, seed: u64) -> (u32, f32, Pet) {
        use crate::toy::Plaything;
        let mut p = Pet::new(toast_x, 800.0, 3, 10.0, 0.0, seed);
        let mut toy = Plaything::new(kind, toy_x);
        p.play();
        let mut kicks = 0;
        let mut t = 0.0;
        while t < secs {
            toy.update(0.033, ctx().area, 3);
            let c = Ctx { toy: Some((toy.x, toy.moving())), ..ctx() };
            for o in p.update(0.033, &c) {
                if let Out::Kick { dir, big } = o {
                    kicks += 1;
                    toy.kick(dir as f32, if big { 1.6 } else { 1.0 }, 3);
                }
            }
            t += 0.033;
        }
        (kicks, toy.x, p)
    }

    #[test]
    fn keeps_toys_away_from_the_corners_over_a_long_game() {
        use crate::save::Toy;
        use crate::toy::Plaything;
        for kind in [Toy::Pig, Toy::Duck, Toy::Yarn, Toy::Toast] {
            let mut p = Pet::new(1500.0, 800.0, 3, 10.0, 0.0, 5);
            let mut toy = Plaything::new(kind, 1850.0);
            let (mut near, mut total) = (0, 0);
            for i in 0..(20 * 60 * 30) {
                if !matches!(p.state, State::Play { .. }) && i % 300 == 0 {
                    p.play();
                }
                toy.update(0.033, ctx().area, 3);
                let c = Ctx { toy: Some((toy.x, toy.moving())), ..ctx() };
                for o in p.update(0.033, &c) {
                    if let Out::Kick { dir, big } = o {
                        toy.kick(dir as f32, if big { 1.6 } else { 1.0 }, 3);
                    }
                }
                total += 1;
                if toy.x < 1920.0 * 0.12 || toy.x > 1920.0 * 0.88 {
                    near += 1;
                }
            }
            let pct = near as f32 * 100.0 / total as f32;
            assert!(pct < 5.0, "{:?} spent {:.0}% of the time in a corner", kind, pct);
        }
    }

    #[test]
    fn does_not_get_stuck_in_a_corner() {
        use crate::save::Toy;
        for kind in [Toy::Pig, Toy::Duck, Toy::Yarn, Toy::Toast] {
            for (i, (toast_x, toy_x)) in [(400.0, 20.0), (1500.0, 1900.0), (1700.0, 1910.0), (10.0, 25.0), (900.0, 1000.0)].into_iter().enumerate() {
                let (kicks, end, p) = play_session(toast_x, toy_x, 30.0, kind, 3 + i as u64 * 7);
                assert!(kicks >= 2, "{:?} from {} / {}: only {} kicks", kind, toast_x, toy_x, kicks);
                assert!(!matches!(p.state, State::Play { .. }), "{:?} still playing after 30 s", kind);
                assert!(end > 100.0 && end < 1820.0, "{:?} from {} / {}: left in the corner at {}", kind, toast_x, toy_x, end);
            }
        }
    }

    #[test]
    fn hit_rect_covers_goose() {
        let p = Pet::new(100.0, 200.0, 3, 0.0, 0.0, 1);
        let (l, t, r, b) = p.hit_rect();
        assert!(l < r && t < b);
        assert!(l >= 100 && r <= 100 + CW * 3 + 12);
    }
}
