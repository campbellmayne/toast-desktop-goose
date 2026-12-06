//! Pomodoro timer state machine (pure logic, driven by elapsed milliseconds).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Focus,
    Break,
    LongBreak,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub focus_min: u32,
    pub break_min: u32,
    /// 0 = long breaks off
    pub long_break_min: u32,
    pub long_every: u32,
    pub auto_break: bool,
    pub auto_focus: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { focus_min: 25, break_min: 5, long_break_min: 15, long_every: 4, auto_break: true, auto_focus: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    FocusDone,
    BreakDone,
}

#[derive(Clone, Debug)]
pub struct Pomodoro {
    pub settings: Settings,
    pub phase: Phase,
    pub running: bool,
    pub remaining_ms: u64,
    pub total_ms: u64,
    /// focus sessions finished in the current long-break cycle
    pub cycle: u32,
}

impl Pomodoro {
    pub fn new(settings: Settings) -> Self {
        Pomodoro { settings, phase: Phase::Idle, running: false, remaining_ms: 0, total_ms: 0, cycle: 0 }
    }

    fn enter(&mut self, phase: Phase, running: bool) {
        let mins = match phase {
            Phase::Idle => 0,
            Phase::Focus => self.settings.focus_min,
            Phase::Break => self.settings.break_min,
            Phase::LongBreak => self.settings.long_break_min,
        };
        self.phase = phase;
        self.total_ms = mins as u64 * 60_000;
        self.remaining_ms = self.total_ms;
        self.running = running && phase != Phase::Idle;
    }

    pub fn start_focus(&mut self) {
        self.enter(Phase::Focus, true);
    }

    pub fn pause(&mut self) {
        self.running = false;
    }

    pub fn resume(&mut self) {
        if self.phase != Phase::Idle {
            self.running = true;
        }
    }

    pub fn stop(&mut self) {
        self.enter(Phase::Idle, false);
    }

    /// Ends the current phase now. Skipping focus does NOT count as a completed session.
    pub fn skip(&mut self) {
        match self.phase {
            Phase::Focus => self.after_focus(false),
            Phase::Break | Phase::LongBreak => self.after_break(),
            Phase::Idle => {}
        }
    }

    fn after_focus(&mut self, completed: bool) {
        if completed {
            self.cycle += 1;
        }
        let long = self.settings.long_break_min > 0 && self.settings.long_every > 0 && self.cycle >= self.settings.long_every;
        if long {
            self.cycle = 0;
        }
        let phase = if long { Phase::LongBreak } else { Phase::Break };
        self.enter(phase, self.settings.auto_break);
    }

    fn after_break(&mut self) {
        if self.settings.auto_focus {
            self.enter(Phase::Focus, true);
        } else {
            self.enter(Phase::Idle, false);
        }
    }

    /// Advance by `dt_ms`. Returns the event of a phase that just finished.
    pub fn tick(&mut self, dt_ms: u64) -> Option<Event> {
        if !self.running {
            return None;
        }
        if dt_ms < self.remaining_ms {
            self.remaining_ms -= dt_ms;
            return None;
        }
        // phase complete (any leftover time is dropped: we never complete two phases at once)
        match self.phase {
            Phase::Focus => {
                self.after_focus(true);
                Some(Event::FocusDone)
            }
            Phase::Break | Phase::LongBreak => {
                self.after_break();
                Some(Event::BreakDone)
            }
            Phase::Idle => None,
        }
    }

    /// 0.0 .. 1.0 progress through the current phase.
    pub fn progress(&self) -> f32 {
        if self.total_ms == 0 {
            0.0
        } else {
            1.0 - self.remaining_ms as f32 / self.total_ms as f32
        }
    }

    /// "MM:SS" remaining (rounded up so it never shows 00:00 while running).
    pub fn clock(&self) -> String {
        let secs = (self.remaining_ms + 999) / 1000;
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }

    pub fn is_focus(&self) -> bool {
        self.phase == Phase::Focus && self.running
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 60_000;

    #[test]
    fn focus_completes_into_break() {
        let mut p = Pomodoro::new(Settings::default());
        p.start_focus();
        assert_eq!(p.phase, Phase::Focus);
        assert_eq!(p.tick(24 * MIN), None);
        assert_eq!(p.clock(), "01:00");
        assert_eq!(p.tick(MIN), Some(Event::FocusDone));
        assert_eq!(p.phase, Phase::Break);
        assert!(p.running);
        assert_eq!(p.remaining_ms, 5 * MIN);
        assert_eq!(p.tick(5 * MIN), Some(Event::BreakDone));
        assert_eq!(p.phase, Phase::Idle);
        assert!(!p.running);
    }

    #[test]
    fn long_break_every_n() {
        let mut p = Pomodoro::new(Settings { auto_focus: true, ..Settings::default() });
        p.start_focus();
        for i in 1..=4 {
            assert_eq!(p.tick(25 * MIN), Some(Event::FocusDone));
            if i < 4 {
                assert_eq!(p.phase, Phase::Break);
                assert_eq!(p.tick(5 * MIN), Some(Event::BreakDone));
                assert_eq!(p.phase, Phase::Focus);
            }
        }
        assert_eq!(p.phase, Phase::LongBreak);
        assert_eq!(p.remaining_ms, 15 * MIN);
    }

    #[test]
    fn long_breaks_can_be_disabled() {
        let mut p = Pomodoro::new(Settings { long_break_min: 0, auto_focus: true, ..Settings::default() });
        p.start_focus();
        for _ in 0..8 {
            p.tick(25 * MIN);
            assert_eq!(p.phase, Phase::Break);
            p.tick(5 * MIN);
        }
    }

    #[test]
    fn pause_freezes_time() {
        let mut p = Pomodoro::new(Settings::default());
        p.start_focus();
        p.tick(MIN);
        p.pause();
        assert_eq!(p.tick(100 * MIN), None);
        assert_eq!(p.remaining_ms, 24 * MIN);
        p.resume();
        p.tick(MIN);
        assert_eq!(p.remaining_ms, 23 * MIN);
    }

    #[test]
    fn skip_focus_does_not_count() {
        let mut p = Pomodoro::new(Settings { long_every: 1, ..Settings::default() });
        p.start_focus();
        p.skip();
        assert_eq!(p.phase, Phase::Break); // not a long break: skipped focus didn't count
        assert_eq!(p.cycle, 0);
    }

    #[test]
    fn manual_break_start_waits() {
        let mut p = Pomodoro::new(Settings { auto_break: false, ..Settings::default() });
        p.start_focus();
        p.tick(25 * MIN);
        assert_eq!(p.phase, Phase::Break);
        assert!(!p.running);
        assert_eq!(p.tick(MIN), None);
        p.resume();
        p.tick(MIN);
        assert_eq!(p.remaining_ms, 4 * MIN);
    }

    #[test]
    fn progress_and_clock() {
        let mut p = Pomodoro::new(Settings { focus_min: 10, ..Settings::default() });
        assert_eq!(p.progress(), 0.0);
        p.start_focus();
        p.tick(5 * MIN);
        assert!((p.progress() - 0.5).abs() < 1e-6);
        p.tick(1);
        assert_eq!(p.clock(), "05:00");
        p.stop();
        assert_eq!(p.phase, Phase::Idle);
        assert!(!p.is_focus());
    }
}
