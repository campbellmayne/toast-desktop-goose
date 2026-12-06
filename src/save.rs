//! Save data, unlocks and the plain-text save format (key=value lines).

use crate::pomodoro::Settings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hat {
    None = 0,
    Party,
    Flower,
    Beanie,
    Chef,
    TopHat,
    Crown,
}

pub const HATS: [Hat; 7] = [Hat::None, Hat::Party, Hat::Flower, Hat::Beanie, Hat::Chef, Hat::TopHat, Hat::Crown];

impl Hat {
    pub fn from_u32(v: u32) -> Hat {
        *HATS.get(v as usize).unwrap_or(&Hat::None)
    }
    pub fn name(self) -> &'static str {
        match self {
            Hat::None => "No hat",
            Hat::Party => "Party hat",
            Hat::Flower => "Flower",
            Hat::Beanie => "Beanie",
            Hat::Chef => "Chef's hat",
            Hat::TopHat => "Top hat",
            Hat::Crown => "Crown",
        }
    }
    /// Completed focus sessions needed to unlock.
    pub fn unlock_at(self) -> u32 {
        match self {
            Hat::None => 0,
            Hat::Party => 3,
            Hat::Flower => 6,
            Hat::Beanie => 10,
            Hat::Chef => 15,
            Hat::TopHat => 25,
            Hat::Crown => 40,
        }
    }
}

/// Golden tomatoes start appearing after this many sessions.
pub const GOLDEN_UNLOCK: u32 = 20;

/// (sessions needed, description) of the next thing to unlock, if any.
pub fn next_unlock(sessions: u32) -> Option<(u32, &'static str)> {
    let mut items: Vec<(u32, &'static str)> = HATS[1..].iter().map(|h| (h.unlock_at(), h.name())).collect();
    items.push((GOLDEN_UNLOCK, "Golden tomatoes"));
    items.sort();
    items.into_iter().find(|(n, _)| *n > sessions)
}

/// Unlocks that become available exactly when reaching `sessions`.
pub fn unlocked_now(sessions: u32) -> Option<&'static str> {
    if sessions == GOLDEN_UNLOCK {
        return Some("Golden tomatoes");
    }
    HATS[1..].iter().find(|h| h.unlock_at() == sessions).map(|h| h.name())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Save {
    pub settings: Settings,
    pub sessions_total: u32,
    pub sessions_today: u32,
    pub today: u32, // yyyymmdd
    pub best_day: u32,
    pub tomatoes: u32,
    pub golden: u32,
    pub eaten: u32,
    pub hunger: f32,
    pub annoy: f32,
    pub hat: Hat,
    pub sound: bool,
    pub size: u32, // 2..=5 pixel scale
    pub garden_x: i32,
    pub garden_y: i32, // i32::MIN = default position
    pub last_seen: u64, // unix seconds
    pub hidden: bool,
}

impl Default for Save {
    fn default() -> Self {
        Save {
            settings: Settings::default(),
            sessions_total: 0,
            sessions_today: 0,
            today: 0,
            best_day: 0,
            tomatoes: 1, // a welcome tomato
            golden: 0,
            eaten: 0,
            hunger: 30.0,
            annoy: 0.0,
            hat: Hat::None,
            sound: true,
            size: 3,
            garden_x: i32::MIN,
            garden_y: i32::MIN,
            last_seen: 0,
            hidden: false,
        }
    }
}

impl Save {
    pub fn hat_unlocked(&self, h: Hat) -> bool {
        self.sessions_total >= h.unlock_at()
    }

    /// Called when a new day starts (date as yyyymmdd).
    pub fn roll_day(&mut self, date: u32) {
        if self.today != date {
            self.today = date;
            self.sessions_today = 0;
        }
    }

    pub fn record_session(&mut self, date: u32) {
        self.roll_day(date);
        self.sessions_total += 1;
        self.sessions_today += 1;
        self.best_day = self.best_day.max(self.sessions_today);
    }

    /// Apply time spent with the app closed: Toast gets hungrier but is forgiving.
    pub fn apply_absence(&mut self, now: u64) {
        if self.last_seen == 0 || now <= self.last_seen {
            return;
        }
        let hours = (now - self.last_seen) as f32 / 3600.0;
        self.hunger = (self.hunger + (hours * 8.0).min(40.0)).min(90.0);
        self.annoy = (self.annoy - hours * 30.0).max(0.0);
    }

    pub fn serialize(&self) -> String {
        let s = &self.settings;
        let b = |v: bool| if v { 1 } else { 0 };
        format!(
            "version=1\nfocus_min={}\nbreak_min={}\nlong_break_min={}\nlong_every={}\nauto_break={}\nauto_focus={}\n\
             sessions_total={}\nsessions_today={}\ntoday={}\nbest_day={}\ntomatoes={}\ngolden={}\neaten={}\n\
             hunger={:.1}\nannoy={:.1}\nhat={}\nsound={}\nsize={}\ngarden_x={}\ngarden_y={}\nlast_seen={}\nhidden={}\n",
            s.focus_min, s.break_min, s.long_break_min, s.long_every, b(s.auto_break), b(s.auto_focus),
            self.sessions_total, self.sessions_today, self.today, self.best_day, self.tomatoes, self.golden,
            self.eaten, self.hunger, self.annoy, self.hat as u32, b(self.sound), self.size, self.garden_x,
            self.garden_y, self.last_seen, b(self.hidden)
        )
    }

    /// Parses a save. Unknown keys and bad values are ignored, so old/corrupt saves still load.
    pub fn parse(text: &str) -> Save {
        let mut d = Save::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            let u = || v.parse::<u32>().ok();
            let i = || v.parse::<i32>().ok();
            let f = || v.parse::<f32>().ok().filter(|x| x.is_finite());
            let bl = || v.parse::<u32>().ok().map(|x| x != 0);
            match k.trim() {
                "focus_min" => if let Some(x) = u() { d.settings.focus_min = x.clamp(1, 180) },
                "break_min" => if let Some(x) = u() { d.settings.break_min = x.clamp(1, 60) },
                "long_break_min" => if let Some(x) = u() { d.settings.long_break_min = x.min(90) },
                "long_every" => if let Some(x) = u() { d.settings.long_every = x.clamp(1, 12) },
                "auto_break" => if let Some(x) = bl() { d.settings.auto_break = x },
                "auto_focus" => if let Some(x) = bl() { d.settings.auto_focus = x },
                "sessions_total" => if let Some(x) = u() { d.sessions_total = x },
                "sessions_today" => if let Some(x) = u() { d.sessions_today = x },
                "today" => if let Some(x) = u() { d.today = x },
                "best_day" => if let Some(x) = u() { d.best_day = x },
                "tomatoes" => if let Some(x) = u() { d.tomatoes = x.min(999) },
                "golden" => if let Some(x) = u() { d.golden = x.min(999) },
                "eaten" => if let Some(x) = u() { d.eaten = x },
                "hunger" => if let Some(x) = f() { d.hunger = x.clamp(0.0, 100.0) },
                "annoy" => if let Some(x) = f() { d.annoy = x.clamp(0.0, 100.0) },
                "hat" => if let Some(x) = u() { d.hat = Hat::from_u32(x) },
                "sound" => if let Some(x) = bl() { d.sound = x },
                "size" => if let Some(x) = u() { d.size = x.clamp(2, 5) },
                "garden_x" => if let Some(x) = i() { d.garden_x = x },
                "garden_y" => if let Some(x) = i() { d.garden_y = x },
                "last_seen" => if let Some(x) = v.parse::<u64>().ok() { d.last_seen = x },
                "hidden" => if let Some(x) = bl() { d.hidden = x },
                _ => {}
            }
        }
        if !d.hat_unlocked(d.hat) {
            d.hat = Hat::None;
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut s = Save::default();
        s.sessions_total = 17;
        s.hat = Hat::Chef;
        s.hunger = 42.5;
        s.settings.focus_min = 50;
        s.settings.auto_focus = true;
        s.garden_x = -300;
        s.last_seen = 1_800_000_000;
        assert_eq!(Save::parse(&s.serialize()), s);
    }

    #[test]
    fn garbage_is_ignored() {
        let s = Save::parse("hello\nfocus_min=abc\nhunger=NaN\nsize=99\nhat=55\n=\n");
        assert_eq!(s.settings.focus_min, 25);
        assert_eq!(s.hunger, 30.0);
        assert_eq!(s.size, 5);
        assert_eq!(s.hat, Hat::None);
    }

    #[test]
    fn locked_hat_is_removed_on_load() {
        let s = Save::parse("sessions_total=2\nhat=6\n");
        assert_eq!(s.hat, Hat::None);
        let s = Save::parse("sessions_total=40\nhat=6\n");
        assert_eq!(s.hat, Hat::Crown);
    }

    #[test]
    fn unlock_schedule() {
        assert_eq!(next_unlock(0), Some((3, "Party hat")));
        assert_eq!(next_unlock(15), Some((20, "Golden tomatoes")));
        assert_eq!(next_unlock(40), None);
        assert_eq!(unlocked_now(10), Some("Beanie"));
        assert_eq!(unlocked_now(20), Some("Golden tomatoes"));
        assert_eq!(unlocked_now(11), None);
    }

    #[test]
    fn sessions_and_days() {
        let mut s = Save::default();
        s.record_session(20261206);
        s.record_session(20261206);
        s.record_session(20261207);
        assert_eq!(s.sessions_total, 3);
        assert_eq!(s.sessions_today, 1);
        assert_eq!(s.best_day, 2);
    }

    #[test]
    fn absence_is_forgiving() {
        let mut s = Save::default();
        s.hunger = 50.0;
        s.annoy = 60.0;
        s.last_seen = 1000;
        s.apply_absence(1000 + 7 * 24 * 3600);
        assert!(s.hunger <= 90.0);
        assert_eq!(s.annoy, 0.0);
    }
}
