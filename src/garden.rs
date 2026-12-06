//! The tomato pot: shows the plant growing with your focus session, the timer and your harvest.

use crate::atlas::*;
use crate::gfx::{text_width, Canvas};
use crate::pomodoro::{Phase, Pomodoro};

pub const GW: i32 = 40;
pub const GH: i32 = 59;
/// Rows of the timer label (logical pixels). Pressing here moves the pot / toggles the timer.
pub const LABEL_TOP: i32 = 40;
pub const LABEL_BOTTOM: i32 = 49;

/// Plant growth stage 0..=5 for the current timer state.
pub fn stage(p: &Pomodoro, harvested: bool) -> usize {
    match p.phase {
        Phase::Focus => 1 + ((p.progress() * 4.0) as usize).min(3),
        _ if harvested => 5,
        _ => 0,
    }
}

const INK: u32 = 0xFF2B2634;
const GREY: u32 = 0xFF8C8794;
const BLUE: u32 = 0xFF3A68C8;
const LABEL: u32 = 0xFFFFFAE1;
const EDGE: u32 = 0xFF2B2634;

pub fn draw(c: &mut Canvas, p: &Pomodoro, harvested: bool, tomatoes: u32, golden: u32) {
    c.clear();
    let st = stage(p, harvested);
    c.blit(PLANT[st], 4, 0, false);

    // timer label
    let text = if p.phase == Phase::Idle { "--:--".to_string() } else { p.clock() };
    let col = match (p.phase, p.running) {
        (Phase::Idle, _) | (_, false) => GREY,
        (Phase::Focus, true) => INK,
        _ => BLUE,
    };
    let lw = 26;
    let lx = (GW - lw) / 2;
    c.fill(lx + 1, 40, lw - 2, 1, EDGE);
    c.fill(lx + 1, 48, lw - 2, 1, EDGE);
    c.fill(lx, 41, 1, 7, EDGE);
    c.fill(lx + lw - 1, 41, 1, 7, EDGE);
    c.fill(lx + 1, 41, lw - 2, 7, LABEL);
    if text.starts_with('-') {
        // idle: draw two dashes per side in grey
        c.fill(lx + 6, 44, 5, 1, GREY);
        c.fill(lx + 15, 44, 5, 1, GREY);
        c.fill(lx + 12, 43, 1, 1, GREY);
        c.fill(lx + 12, 45, 1, 1, GREY);
    } else {
        let tw = text_width(&text);
        c.text(&text, lx + (lw - tw) / 2, 42, col);
    }

    // harvest basket
    let mut x = 1;
    for (n, spr) in [(tomatoes, TOMATO), (golden, GOLDEN)] {
        if n == 0 {
            continue;
        }
        c.blit(spr, x, 48, false);
        x += spr.w as i32;
        let s = format!("x{}", n.min(99));
        c.fill(x - 1, 51, text_width(&s) + 2, 7, LABEL);
        c.text(&s, x, 52, INK);
        x += text_width(&s) + 3;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pomodoro::Settings;

    #[test]
    fn plant_grows_with_focus() {
        let mut p = Pomodoro::new(Settings::default());
        assert_eq!(stage(&p, false), 0);
        assert_eq!(stage(&p, true), 5);
        p.start_focus();
        assert_eq!(stage(&p, false), 1);
        p.tick(13 * 60_000);
        assert_eq!(stage(&p, false), 3);
        p.tick(12 * 60_000 - 1);
        assert_eq!(stage(&p, false), 4);
    }

    #[test]
    fn draws_without_panicking() {
        let mut c = Canvas::new(GW, GH);
        let mut p = Pomodoro::new(Settings::default());
        draw(&mut c, &p, false, 0, 0);
        p.start_focus();
        draw(&mut c, &p, true, 123, 7);
        assert!(c.px.iter().any(|&x| x != 0));
    }
}
