//! Toast's toys: a little physics object that rolls and hops along the taskbar.

use crate::atlas::{TOY_DUCK, TOY_PIG, TOY_TOAST, TOY_YARN};
use crate::gfx::Canvas;
use crate::save::Toy;

/// Toy window canvas size (logical pixels).
pub const TW: i32 = 12;
pub const TH: i32 = 12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plaything {
    pub kind: Toy,
    /// centre, screen pixels
    pub x: f32,
    pub vx: f32,
    /// height above the ground, screen pixels
    pub hop: f32,
    pub vy: f32,
    /// distance rolled, for the spin animation
    pub roll: f32,
    anim: f32,
}

impl Plaything {
    pub fn new(kind: Toy, x: f32) -> Plaything {
        Plaything { kind, x, vx: 0.0, hop: 0.0, vy: 0.0, roll: 0.0, anim: 0.0 }
    }

    pub fn moving(&self) -> bool {
        self.vx != 0.0 || self.hop > 0.0 || self.vy > 0.0
    }

    /// Give it a nudge. `dir` is -1 (left) or 1 (right); `power` 1.0 is a beak flick.
    pub fn kick(&mut self, dir: f32, power: f32, scale: i32) {
        let s = scale as f32 * power;
        let (vx, vy) = match self.kind {
            Toy::Pig => (150.0, 90.0),
            Toy::Duck => (110.0, 150.0),
            Toy::Yarn => (190.0, 0.0),
            Toy::Toast => (100.0, 210.0),
            Toy::None => (0.0, 0.0),
        };
        self.vx = dir.signum() * vx * s;
        self.vy = self.vy.max(vy * s);
    }

    /// Advance the physics. `area` is the work area (the toy rests on its bottom edge).
    pub fn update(&mut self, dt: f32, area: (i32, i32, i32, i32), scale: i32) {
        let dt = dt.min(0.1);
        let s = scale as f32;
        self.anim += dt;
        // gravity and bounces
        if self.hop > 0.0 || self.vy > 0.0 {
            self.vy -= 700.0 * s * dt;
            self.hop += self.vy * dt;
            if self.hop <= 0.0 {
                self.hop = 0.0;
                let bounce = -self.vy * if self.kind == Toy::Duck { 0.25 } else { 0.45 };
                self.vy = if bounce > 40.0 * s { bounce } else { 0.0 };
            }
        }
        // rolling and friction (only drags while on the ground)
        if self.hop == 0.0 {
            let drag = match self.kind {
                Toy::Yarn => 1.2,
                Toy::Pig => 2.5,
                _ => 3.5,
            };
            self.vx *= (-drag * dt).exp();
            if self.vx.abs() < 6.0 * s {
                self.vx = 0.0;
            }
        }
        self.x += self.vx * dt;
        self.roll += self.vx * dt;
        // walls: the edges of the screen
        let half = (TW * scale) as f32 / 2.0;
        let (l, r) = (area.0 as f32 + half, (area.2 as f32 - half).max(area.0 as f32 + half));
        if self.x < l {
            self.x = l;
            self.vx = self.vx.abs() * 0.6;
        } else if self.x > r {
            self.x = r;
            self.vx = -self.vx.abs() * 0.6;
        }
    }

    /// Top-left of the toy window.
    pub fn pos(&self, area: (i32, i32, i32, i32), scale: i32) -> (i32, i32) {
        (self.x as i32 - TW * scale / 2, area.3 - TH * scale - self.hop as i32)
    }

    pub fn draw(&self, c: &mut Canvas) {
        c.clear();
        let frames = match self.kind {
            Toy::Pig => TOY_PIG,
            Toy::Duck => TOY_DUCK,
            Toy::Yarn => TOY_YARN,
            Toy::Toast => TOY_TOAST,
            Toy::None => return,
        };
        let f = match self.kind {
            // rolls
            Toy::Yarn => ((self.roll / 12.0).floor() as i64).rem_euclid(2) as usize,
            // tumbles end over end in the air, lands butter side up (it's a toy)
            Toy::Toast if self.hop > 0.0 => ((self.anim / 0.08) as usize) % 2,
            Toy::Toast => 0,
            // trots / waddles while it slides
            _ if self.moving() => ((self.anim / 0.12) as usize) % 2,
            _ => 0,
        };
        // the pig and the duck face the way they're going
        let flip = matches!(self.kind, Toy::Pig | Toy::Duck) && self.vx < 0.0;
        c.blit(frames[f], 0, 1, flip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: (i32, i32, i32, i32) = (0, 0, 1920, 1040);

    fn settle(t: &mut Plaything, secs: f32) {
        let mut e = 0.0;
        while e < secs {
            t.update(0.033, AREA, 3);
            e += 0.033;
        }
    }

    #[test]
    fn kicked_toys_roll_then_stop_on_screen() {
        for kind in [Toy::Pig, Toy::Duck, Toy::Yarn, Toy::Toast] {
            let mut t = Plaything::new(kind, 900.0);
            t.kick(1.0, 1.0, 3);
            assert!(t.moving());
            settle(&mut t, 0.5);
            assert!(t.x > 900.0, "{:?} should move right", kind);
            settle(&mut t, 30.0);
            assert!(!t.moving(), "{:?} should come to rest", kind);
            assert!(t.x >= 18.0 && t.x <= 1902.0);
            assert_eq!(t.hop, 0.0);
        }
    }

    #[test]
    fn bounces_off_the_screen_edge() {
        let mut t = Plaything::new(Toy::Yarn, 40.0);
        t.kick(-1.0, 2.0, 3);
        settle(&mut t, 1.0);
        assert!(t.vx >= 0.0 && t.x >= 18.0);
    }

    #[test]
    fn draws_something() {
        let mut c = Canvas::new(TW, TH);
        for kind in [Toy::Pig, Toy::Duck, Toy::Yarn, Toy::Toast] {
            let mut t = Plaything::new(kind, 100.0);
            t.roll = 13.0;
            t.vx = -5.0;
            t.hop = 2.0;
            t.draw(&mut c);
            assert!(c.px.iter().any(|&p| p != 0));
        }
    }
}
