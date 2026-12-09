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
    Wizard,
    Viking,
    Halo,
}

pub const HATS: [Hat; 10] =
    [Hat::None, Hat::Party, Hat::Flower, Hat::Beanie, Hat::Chef, Hat::TopHat, Hat::Crown, Hat::Wizard, Hat::Viking, Hat::Halo];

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
            Hat::Wizard => "Wizard hat",
            Hat::Viking => "Viking helmet",
            Hat::Halo => "Halo",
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
            Hat::Wizard => 50,
            Hat::Viking => 75,
            Hat::Halo => 100,
        }
    }
}

/// Feather colours. Golden is earned by finding every trinket, the rest by sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plumage {
    Classic = 0,
    Greylag,
    Toasted,
    Midnight,
    Golden,
}

pub const PLUMAGES: [Plumage; 5] = [Plumage::Classic, Plumage::Greylag, Plumage::Toasted, Plumage::Midnight, Plumage::Golden];

impl Plumage {
    pub fn from_u32(v: u32) -> Plumage {
        *PLUMAGES.get(v as usize).unwrap_or(&Plumage::Classic)
    }
    pub fn name(self) -> &'static str {
        match self {
            Plumage::Classic => "Classic white",
            Plumage::Greylag => "Greylag grey",
            Plumage::Toasted => "Toasted brown",
            Plumage::Midnight => "Midnight",
            Plumage::Golden => "Golden goose",
        }
    }
    /// Sessions needed, or None for the golden goose (complete the trinket collection).
    pub fn unlock_at(self) -> Option<u32> {
        match self {
            Plumage::Classic => Some(0),
            Plumage::Greylag => Some(5),
            Plumage::Toasted => Some(12),
            Plumage::Midnight => Some(30),
            Plumage::Golden => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pot {
    Terracotta = 0,
    Blue,
    Mint,
    Gold,
}

pub const POTS: [Pot; 4] = [Pot::Terracotta, Pot::Blue, Pot::Mint, Pot::Gold];

impl Pot {
    pub fn from_u32(v: u32) -> Pot {
        *POTS.get(v as usize).unwrap_or(&Pot::Terracotta)
    }
    pub fn name(self) -> &'static str {
        match self {
            Pot::Terracotta => "Terracotta pot",
            Pot::Blue => "Blue glazed pot",
            Pot::Mint => "Mint pot",
            Pot::Gold => "Golden pot",
        }
    }
    pub fn unlock_at(self) -> u32 {
        match self {
            Pot::Terracotta => 0,
            Pot::Blue => 8,
            Pot::Mint => 18,
            Pot::Gold => 35,
        }
    }
}

/// Golden tomatoes start appearing after this many sessions.
pub const GOLDEN_UNLOCK: u32 = 20;

/// Things Toast finds and brings you after focus sessions.
pub const TRINKETS: [&str; 16] = [
    "Shiny button",
    "Bread crust",
    "Lost sock",
    "Bottle cap",
    "Paperclip",
    "Pond pebble",
    "Acorn",
    "Snail shell",
    "Marble",
    "Rubber duck",
    "Guitar pick",
    "Tiny key",
    "Ticket stub",
    "Lucky coin",
    "Four-leaf clover",
    "Golden egg",
];
pub const ALL_TRINKETS: u32 = (1 << TRINKETS.len()) - 1;

/// Friendship levels: (points needed, name).
pub const BOND_LEVELS: [(u32, &str); 5] = [(0, "Stranger"), (20, "Acquaintance"), (60, "Buddy"), (150, "Best friend"), (300, "Soulmate")];
pub const BOND_BUDDY: usize = 2;
pub const BOND_BEST: usize = 3;
pub const BOND_SOULMATE: usize = 4;
/// Most bond points a day's petting can give.
pub const PETS_PER_DAY: u32 = 10;

pub fn bond_level(points: u32) -> usize {
    BOND_LEVELS.iter().rposition(|&(at, _)| points >= at).unwrap_or(0)
}

/// Every session-based unlock, sorted.
fn session_unlocks() -> Vec<(u32, &'static str)> {
    let mut items: Vec<(u32, &'static str)> = HATS[1..].iter().map(|h| (h.unlock_at(), h.name())).collect();
    items.extend(PLUMAGES[1..].iter().filter_map(|p| p.unlock_at().map(|a| (a, p.name()))));
    items.extend(POTS[1..].iter().map(|p| (p.unlock_at(), p.name())));
    items.push((GOLDEN_UNLOCK, "Golden tomatoes"));
    items.sort();
    items
}

/// (sessions needed, description) of the next thing to unlock, if any.
pub fn next_unlock(sessions: u32) -> Option<(u32, &'static str)> {
    session_unlocks().into_iter().find(|(n, _)| *n > sessions)
}

/// Unlocks that become available exactly when reaching `sessions`.
pub fn unlocked_now(sessions: u32) -> Option<&'static str> {
    session_unlocks().into_iter().find(|(n, _)| *n == sessions).map(|(_, s)| s)
}

/// Days since 1970-01-01 for a yyyymmdd date (proleptic Gregorian).
pub fn day_number(date: u32) -> i64 {
    let (y, m, d) = ((date / 10000) as i64, ((date / 100) % 100) as i64, (date % 100) as i64);
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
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
    pub plumage: Plumage,
    pub pot: Pot,
    /// stay behind other windows, peek up now and then
    pub discreet: bool,
    /// show the small always-visible timer (Windows) while discreet or hidden
    pub mini: bool,
    pub mini_x: i32,
    pub mini_y: i32, // i32::MIN = default position
    /// sessions a day that count towards the streak
    pub goal: u32,
    /// last date (yyyymmdd) the daily goal was met
    pub goal_day: u32,
    pub streak: u32,
    pub best_streak: u32,
    /// friendship points
    pub bond: u32,
    pub pets_today: u32,
    /// bitmask of found TRINKETS
    pub trinkets: u32,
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
            plumage: Plumage::Classic,
            pot: Pot::Terracotta,
            discreet: false,
            mini: true,
            mini_x: i32::MIN,
            mini_y: i32::MIN,
            goal: 4,
            goal_day: 0,
            streak: 0,
            best_streak: 0,
            bond: 0,
            pets_today: 0,
            trinkets: 0,
        }
    }
}

impl Save {
    pub fn hat_unlocked(&self, h: Hat) -> bool {
        self.sessions_total >= h.unlock_at()
    }

    pub fn plumage_unlocked(&self, p: Plumage) -> bool {
        match p.unlock_at() {
            Some(n) => self.sessions_total >= n,
            None => self.trinkets & ALL_TRINKETS == ALL_TRINKETS,
        }
    }

    pub fn pot_unlocked(&self, p: Pot) -> bool {
        self.sessions_total >= p.unlock_at()
    }

    pub fn trinkets_found(&self) -> u32 {
        (self.trinkets & ALL_TRINKETS).count_ones()
    }

    pub fn bond_level(&self) -> usize {
        bond_level(self.bond)
    }

    pub fn add_bond(&mut self, n: u32) {
        self.bond = (self.bond + n).min(9999);
    }

    /// A friendly pat: counts towards bond a few times a day.
    pub fn pet(&mut self) {
        if self.pets_today < PETS_PER_DAY {
            self.pets_today += 1;
            self.add_bond(1);
        }
    }

    /// Called when a new day starts (date as yyyymmdd).
    pub fn roll_day(&mut self, date: u32) {
        if self.today != date {
            self.today = date;
            self.sessions_today = 0;
            self.pets_today = 0;
        }
        if self.goal_day != 0 && day_number(date) - day_number(self.goal_day) > 1 {
            self.streak = 0;
        }
    }

    /// Returns true when this session meets today's goal.
    pub fn record_session(&mut self, date: u32) -> bool {
        self.roll_day(date);
        self.sessions_total += 1;
        self.sessions_today += 1;
        self.best_day = self.best_day.max(self.sessions_today);
        if self.sessions_today < self.goal.max(1) || self.goal_day == date {
            return false;
        }
        self.streak = if self.goal_day != 0 && day_number(date) - day_number(self.goal_day) == 1 { self.streak + 1 } else { 1 };
        self.best_streak = self.best_streak.max(self.streak);
        self.goal_day = date;
        true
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
             hunger={:.1}\nannoy={:.1}\nhat={}\nsound={}\nsize={}\ngarden_x={}\ngarden_y={}\nlast_seen={}\nhidden={}\n\
             plumage={}\npot={}\ndiscreet={}\nmini={}\nmini_x={}\nmini_y={}\ngoal={}\ngoal_day={}\nstreak={}\nbest_streak={}\n\
             bond={}\npets_today={}\ntrinkets={}\n",
            s.focus_min, s.break_min, s.long_break_min, s.long_every, b(s.auto_break), b(s.auto_focus),
            self.sessions_total, self.sessions_today, self.today, self.best_day, self.tomatoes, self.golden,
            self.eaten, self.hunger, self.annoy, self.hat as u32, b(self.sound), self.size, self.garden_x,
            self.garden_y, self.last_seen, b(self.hidden), self.plumage as u32, self.pot as u32, b(self.discreet),
            b(self.mini), self.mini_x, self.mini_y, self.goal, self.goal_day, self.streak, self.best_streak,
            self.bond, self.pets_today, self.trinkets
        )
    }

    /// Parses a save. Unknown keys and bad values are ignored, so old/corrupt saves still load.
    pub fn parse(text: &str) -> Save {
        let mut d = Save::default();
        let mut has_bond = false;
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
                "plumage" => if let Some(x) = u() { d.plumage = Plumage::from_u32(x) },
                "pot" => if let Some(x) = u() { d.pot = Pot::from_u32(x) },
                "discreet" => if let Some(x) = bl() { d.discreet = x },
                "mini" => if let Some(x) = bl() { d.mini = x },
                "mini_x" => if let Some(x) = i() { d.mini_x = x },
                "mini_y" => if let Some(x) = i() { d.mini_y = x },
                "goal" => if let Some(x) = u() { d.goal = x.clamp(1, 20) },
                "goal_day" => if let Some(x) = u() { d.goal_day = x },
                "streak" => if let Some(x) = u() { d.streak = x },
                "best_streak" => if let Some(x) = u() { d.best_streak = x },
                "bond" => if let Some(x) = u() { d.bond = x.min(9999); has_bond = true },
                "pets_today" => if let Some(x) = u() { d.pets_today = x },
                "trinkets" => if let Some(x) = u() { d.trinkets = x & ALL_TRINKETS },
                _ => {}
            }
        }
        if !has_bond {
            // saves from before 1.3: Toast remembers the tomatoes and sessions you've shared
            d.bond = (d.eaten * 3 + d.sessions_total * 2).min(9999);
        }
        if !d.hat_unlocked(d.hat) {
            d.hat = Hat::None;
        }
        if !d.plumage_unlocked(d.plumage) {
            d.plumage = Plumage::Classic;
        }
        if !d.pot_unlocked(d.pot) {
            d.pot = Pot::Terracotta;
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
        s.plumage = Plumage::Toasted;
        s.pot = Pot::Blue;
        s.discreet = true;
        s.mini = false;
        s.mini_x = 77;
        s.goal = 6;
        s.goal_day = 20261208;
        s.streak = 3;
        s.best_streak = 9;
        s.bond = 123;
        s.pets_today = 4;
        s.trinkets = 0b1011;
        assert_eq!(Save::parse(&s.serialize()), s);
    }

    #[test]
    fn old_saves_get_bond_from_history() {
        let s = Save::parse("sessions_total=10\neaten=5\n");
        assert_eq!(s.bond, 35);
        assert!(!s.discreet && s.mini);
        let s = Save::parse("sessions_total=10\neaten=5\nbond=2\n");
        assert_eq!(s.bond, 2);
    }

    #[test]
    fn locked_cosmetics_are_removed_on_load() {
        let s = Save::parse("sessions_total=5\nplumage=3\npot=3\n");
        assert_eq!((s.plumage, s.pot), (Plumage::Classic, Pot::Terracotta));
        let s = Save::parse("sessions_total=35\nplumage=3\npot=3\n");
        assert_eq!((s.plumage, s.pot), (Plumage::Midnight, Pot::Gold));
        let s = Save::parse("sessions_total=999\nplumage=4\n");
        assert_eq!(s.plumage, Plumage::Classic, "golden goose needs the whole collection");
        let s = Save::parse(&format!("plumage=4\ntrinkets={}\n", ALL_TRINKETS));
        assert_eq!(s.plumage, Plumage::Golden);
    }

    #[test]
    fn daily_goal_and_streak() {
        let mut s = Save::default();
        s.goal = 2;
        assert!(!s.record_session(20261230));
        assert!(s.record_session(20261230));
        assert!(!s.record_session(20261230), "only once a day");
        assert_eq!(s.streak, 1);
        s.record_session(20261231);
        assert!(s.record_session(20261231));
        s.record_session(20270101);
        assert!(s.record_session(20270101), "streak carries over the new year");
        assert_eq!(s.streak, 3);
        s.roll_day(20270102);
        assert_eq!(s.streak, 3, "today isn't over yet");
        s.roll_day(20270103);
        assert_eq!(s.streak, 0, "missed a day");
        assert_eq!(s.best_streak, 3);
    }

    #[test]
    fn bond_levels_and_daily_pets() {
        assert_eq!(bond_level(0), 0);
        assert_eq!(bond_level(59), 1);
        assert_eq!(bond_level(60), BOND_BUDDY);
        assert_eq!(bond_level(5000), BOND_SOULMATE);
        let mut s = Save::default();
        for _ in 0..50 {
            s.pet();
        }
        assert_eq!(s.bond, PETS_PER_DAY);
        s.roll_day(20990101);
        s.pet();
        assert_eq!(s.bond, PETS_PER_DAY + 1);
    }

    #[test]
    fn day_numbers() {
        assert_eq!(day_number(19700101), 0);
        assert_eq!(day_number(20000301) - day_number(20000228), 2, "leap year");
        assert_eq!(day_number(20270101) - day_number(20261231), 1);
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
        assert_eq!(next_unlock(3), Some((5, "Greylag grey")));
        assert_eq!(next_unlock(18), Some((20, "Golden tomatoes")));
        assert_eq!(next_unlock(75), Some((100, "Halo")));
        assert_eq!(next_unlock(100), None);
        assert_eq!(unlocked_now(10), Some("Beanie"));
        assert_eq!(unlocked_now(8), Some("Blue glazed pot"));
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
