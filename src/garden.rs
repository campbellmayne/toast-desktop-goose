//! The tomato pot: shows the plant growing with your focus session, the timer and your harvest.

use crate::atlas::*;
use crate::gfx::{text_width, Canvas};
use crate::pomodoro::{Phase, Pomodoro};
use crate::save::Pot;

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

/// The atlas palette with the pot recoloured.
pub fn pot_palette(pot: Pot) -> [u32; PALETTE_LEN] {
    let mut pal = PALETTE;
    // indices: 17 = terracotta, 18 = dark terracotta
    let (a, b) = match pot {
        Pot::Terracotta => return pal,
        Pot::Blue => (0xFF4678DC, 0xFF284696),
        Pot::Mint => (0xFF78CDAA, 0xFF3C9678),
        Pot::Gold => (0xFFFCD640, 0xFFCC9618),
    };
    pal[17] = a;
    pal[18] = b;
    pal
}

pub fn draw(c: &mut Canvas, p: &Pomodoro, harvested: bool, tomatoes: u32, golden: u32, pot: Pot) {
    c.clear();
    let st = stage(p, harvested);
    c.blit_pal(PLANT[st], 4, 0, false, &pot_palette(pot));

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

/// Mini timer pill size (logical pixels).
pub const MW: i32 = 45;
pub const MH: i32 = 13;
const TRACK: u32 = 0xFFD0CBC4;
const RED: u32 = 0xFFE2342C;

/// The small always-on-top timer shown in discreet mode.
pub fn draw_mini(c: &mut Canvas, p: &Pomodoro, tomatoes: u32, golden: u32) {
    c.clear();
    c.fill(1, 0, MW - 2, MH, EDGE);
    c.fill(0, 1, MW, MH - 2, EDGE);
    c.fill(1, 1, MW - 2, MH - 2, LABEL);
    let icon = if p.phase == Phase::Idle && tomatoes == 0 && golden > 0 { GOLDEN } else { TOMATO };
    c.blit(icon, 2, 1, false);
    let (tx, tw) = (14, MW - 16);
    let (text, col) = match (p.phase, p.running) {
        (Phase::Idle, _) if tomatoes + golden > 0 => (format!("x{}", (tomatoes + golden).min(99)), INK),
        (Phase::Idle, _) => (String::new(), GREY),
        (_, false) => (p.clock(), GREY),
        (Phase::Focus, true) => (p.clock(), INK),
        _ => (p.clock(), BLUE),
    };
    if text.is_empty() {
        c.fill(tx + tw / 2 - 6, 5, 5, 1, GREY);
        c.fill(tx + tw / 2 + 2, 5, 5, 1, GREY);
    } else {
        let w = text_width(&text);
        c.text(&text, tx + (tw - w) / 2, 3, col);
    }
    // progress bar
    if p.phase != Phase::Idle {
        let bw = tw - 2;
        c.fill(tx + 1, 9, bw, 2, TRACK);
        let done = (p.progress().clamp(0.0, 1.0) * bw as f32) as i32;
        let bar = if p.phase == Phase::Focus { RED } else { BLUE };
        c.fill(tx + 1, 9, done, 2, if p.running { bar } else { GREY });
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
        draw(&mut c, &p, false, 0, 0, Pot::Terracotta);
        p.start_focus();
        draw(&mut c, &p, true, 123, 7, Pot::Gold);
        assert!(c.px.iter().any(|&x| x != 0));
        let mut m = Canvas::new(MW, MH);
        draw_mini(&mut m, &p, 0, 0);
        let before = m.px.clone();
        p.tick(5 * 60_000);
        draw_mini(&mut m, &p, 0, 0);
        assert_ne!(before, m.px, "the pill shows the time and progress");
        p.stop();
        draw_mini(&mut m, &p, 3, 1);
    }
}
