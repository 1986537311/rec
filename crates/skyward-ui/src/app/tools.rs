//! The offline tools: a stopwatch and a countdown. Their time is the
//! recovery's monotonic clock, so both keep running while other pages show.

use super::*;

/// How much one step of the countdown's chosen time changes it.
pub const COUNTDOWN_STEP: u64 = 60_000;
/// The shortest and longest the countdown can be set to.
pub const COUNTDOWN_MIN: u64 = 60_000;
pub const COUNTDOWN_MAX: u64 = 24 * 60 * 60_000;
/// How long the countdown is set to when the pages first come up.
pub const COUNTDOWN_START: u64 = 5 * 60_000;

/// The stopwatch: the milliseconds it counted before it last stopped, when
/// it last started, and the second it last showed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stopwatch {
    elapsed: u64,
    started: Option<u64>,
    shown: u64,
}

impl Stopwatch {
    /// Whether it is counting.
    pub fn running(&self) -> bool {
        self.started.is_some()
    }

    /// The milliseconds it reads at `now`: those counted before it last
    /// stopped, and those since it last started.
    pub fn elapsed(&self, now: u64) -> u64 {
        self.elapsed + self.started.map_or(0, |start| now.saturating_sub(start))
    }

    /// Start it, or stop it at `now`.
    pub fn toggle(&mut self, now: u64) {
        match self.started.take() {
            Some(start) => self.elapsed = self.elapsed.saturating_add(now.saturating_sub(start)),
            None => self.started = Some(now),
        }
    }

    /// Put it back to zero, stopped.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Let time pass: whether the second it reads changed for its page.
    pub fn tick(&mut self, now: u64, shown: bool) -> bool {
        let second = self.elapsed(now) / 1000;
        let changed = second != self.shown;
        self.shown = second;
        changed && shown
    }

    /// When the second it reads next changes, while it runs.
    pub fn due(&self, now: u64) -> Option<u64> {
        self.started?;
        Some(now + 1000 - self.elapsed(now) % 1000)
    }
}

/// The countdown: the time chosen, what is left while stopped, when it
/// reaches zero while running, whether it has, and the second it last showed.
#[derive(Clone, Debug, PartialEq)]
pub struct Countdown {
    preset: u64,
    remaining: u64,
    end: Option<u64>,
    finished: bool,
    shown: u64,
}

impl Default for Countdown {
    fn default() -> Self {
        Self { preset: COUNTDOWN_START, remaining: COUNTDOWN_START, end: None, finished: false, shown: COUNTDOWN_START / 1000 }
    }
}

impl Countdown {
    /// Whether it is counting down.
    pub fn running(&self) -> bool {
        self.end.is_some()
    }

    /// Whether it has just reached zero.
    pub fn finished(&self) -> bool {
        self.finished
    }

    /// The time chosen, in milliseconds.
    pub fn preset(&self) -> u64 {
        self.preset
    }

    /// The milliseconds left at `now`.
    pub fn remaining(&self, now: u64) -> u64 {
        self.end.map_or(self.remaining, |end| end.saturating_sub(now))
    }

    /// Start it, or pause it at `now`. One that has reached zero starts
    /// again from its chosen time.
    pub fn toggle(&mut self, now: u64) {
        if let Some(end) = self.end.take() {
            self.remaining = end.saturating_sub(now);
        } else {
            if self.finished || self.remaining == 0 {
                self.remaining = self.preset;
                self.finished = false;
            }
            self.end = Some(now.saturating_add(self.remaining));
        }
    }

    /// Stop it at its chosen time.
    pub fn reset(&mut self) {
        self.remaining = self.preset;
        self.end = None;
        self.finished = false;
        self.shown = self.remaining.div_ceil(1000);
    }

    /// Choose a minute less, while it does not run.
    pub fn shorter(&mut self) {
        if !self.running() {
            self.choose(self.preset.saturating_sub(COUNTDOWN_STEP));
        }
    }

    /// Choose a minute more, while it does not run.
    pub fn longer(&mut self) {
        if !self.running() {
            self.choose(self.preset.saturating_add(COUNTDOWN_STEP));
        }
    }

    fn choose(&mut self, time: u64) {
        self.preset = time.clamp(COUNTDOWN_MIN, COUNTDOWN_MAX);
        self.remaining = self.preset;
        self.finished = false;
        self.shown = self.preset.div_ceil(1000);
    }

    /// Let time pass: whether the second it reads changed for its page,
    /// and whether it has just reached zero.
    pub fn tick(&mut self, now: u64, shown: bool) -> (bool, bool) {
        let mut reached = false;
        if let Some(end) = self.end
            && now >= end
        {
            self.end = None;
            self.remaining = 0;
            self.finished = true;
            reached = true;
        }
        let second = self.remaining(now).div_ceil(1000);
        let changed = second != self.shown;
        self.shown = second;
        ((changed || reached) && shown, reached)
    }

    /// When the second it reads next changes, while it runs.
    pub fn due(&self, now: u64) -> Option<u64> {
        let end = self.end?;
        let left = end.saturating_sub(now);
        if left == 0 {
            return Some(now);
        }
        Some(now + if left % 1000 == 0 { 1000 } else { left % 1000 })
    }
}

/// A time in milliseconds as hours, minutes and seconds, each two digits.
pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// What a control of the offline tools page does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    StopwatchToggle,
    StopwatchReset,
    CountdownToggle,
    CountdownReset,
    CountdownShorter,
    CountdownLonger,
}

impl State {
    /// Carry out a control of the offline tools page.
    pub fn act_tool(&mut self, tool: Tool, now: u64) {
        match tool {
            Tool::StopwatchToggle => self.stopwatch.toggle(now),
            Tool::StopwatchReset => self.stopwatch.reset(),
            Tool::CountdownToggle => self.countdown.toggle(now),
            Tool::CountdownReset => self.countdown.reset(),
            Tool::CountdownShorter => self.countdown.shorter(),
            Tool::CountdownLonger => self.countdown.longer(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stopwatch_counts_up_pauses_and_clears() {
        let mut watch = Stopwatch::default();
        assert_eq!(watch.elapsed(500), 0, "it reads nothing before it starts");
        watch.toggle(1_000);
        assert!(watch.running());
        assert_eq!(watch.elapsed(3_250), 2_250);
        assert_eq!(watch.due(3_250), Some(4_000), "the next second turns");
        watch.toggle(3_250);
        assert!(!watch.running());
        assert_eq!(watch.elapsed(9_000), 2_250, "it holds what it counted");
        watch.toggle(10_000);
        assert_eq!(watch.elapsed(11_500), 3_750);
        watch.reset();
        assert!(!watch.running());
        assert_eq!(watch.elapsed(50_000), 0);
        assert_eq!(watch.due(50_000), None, "nothing to redraw stopped");
    }

    #[test]
    fn the_countdown_counts_down_and_reaches_zero_once() {
        let mut count = Countdown::default();
        assert_eq!(count.preset(), COUNTDOWN_START);
        assert_eq!(count.remaining(0), COUNTDOWN_START);
        count.toggle(1_000);
        assert!(count.running());
        assert_eq!(count.remaining(2_000), COUNTDOWN_START - 1_000);
        assert_eq!(count.due(1_000), Some(2_000));
        assert_eq!(count.tick(2_000, true), (true, false));
        assert_eq!(count.tick(2_500, true), (false, false), "the second shown stays until it turns");
        let end = 1_000 + COUNTDOWN_START;
        assert_eq!(count.tick(end + 5_000, true), (true, true));
        assert!(!count.running());
        assert!(count.finished());
        assert_eq!(count.remaining(end + 5_000), 0);
        assert_eq!(count.due(end + 5_000), None, "nothing more to wait for");
        assert_eq!(count.tick(end + 6_000, true), (false, false), "it reaches zero once");
        count.toggle(10_000);
        assert!(count.running(), "started again from its chosen time");
        assert!(!count.finished());
        assert_eq!(count.remaining(10_000), COUNTDOWN_START);
    }

    #[test]
    fn the_countdown_is_chosen_in_minutes_and_stays_while_it_runs() {
        let mut count = Countdown::default();
        count.longer();
        assert_eq!(count.preset(), COUNTDOWN_START + COUNTDOWN_STEP);
        assert_eq!(count.remaining(0), COUNTDOWN_START + COUNTDOWN_STEP, "the time left follows the choice");
        for _ in 0..1_000 {
            count.shorter();
        }
        assert_eq!(count.preset(), COUNTDOWN_MIN);
        for _ in 0..2_000 {
            count.longer();
        }
        assert_eq!(count.preset(), COUNTDOWN_MAX);
        count.shorter();
        let chosen = count.preset();
        count.toggle(0);
        count.longer();
        count.shorter();
        assert_eq!(count.preset(), chosen, "the chosen time stays while it runs");
        count.toggle(1_000);
        count.shorter();
        assert_eq!(count.preset(), chosen - COUNTDOWN_STEP, "and changes once paused");
        assert_eq!(count.remaining(1_000), chosen - COUNTDOWN_STEP);
        count.reset();
        assert_eq!(count.remaining(1_000), chosen - COUNTDOWN_STEP);
        assert!(!count.running());
        assert!(!count.finished());
    }

    #[test]
    fn a_time_is_written_in_hours_minutes_and_seconds() {
        assert_eq!(clock(0), "00:00:00");
        assert_eq!(clock(59_999), "00:00:59");
        assert_eq!(clock(60_000), "00:01:00");
        assert_eq!(clock(3_600_000 + 2 * 60_000 + 3_000), "01:02:03");
        assert_eq!(clock(100 * 3_600_000), "100:00:00");
    }

    #[test]
    fn the_tools_page_starts_the_stopwatch_and_stops_it_with_a_tap() {
        use crate::app::testing::*;

        let (f, i) = (fonts(), info());
        let mut app = opened(Screen::Tools, &f, &i);
        assert_eq!(app.screen(), Screen::Tools);
        assert_eq!(app.state.stopwatch.elapsed(0), 0);

        tap_at(&mut app, &f, &i, Action::Tool(Tool::StopwatchToggle), 1_000);
        assert!(app.state.stopwatch.running());
        assert_eq!(app.deadline(1_000), Some(2_000), "a frame is asked for as the second turns");
        app.tick(2_000);
        assert_eq!(app.state.stopwatch.elapsed(5_500), 4_500);

        tap_at(&mut app, &f, &i, Action::Tool(Tool::StopwatchToggle), 5_500);
        assert!(!app.state.stopwatch.running());
        app.tick(9_000);
        assert_eq!(app.state.stopwatch.elapsed(9_000), 4_500, "it holds its time while stopped");
        let rows = app.frame(&f, &i).hits.iter().filter(|h| matches!(h.action, Action::Tool(Tool::StopwatchReset))).count();
        assert_eq!(rows, 1, "the page offers a reset");

        tap_at(&mut app, &f, &i, Action::Tool(Tool::StopwatchReset), 9_000);
        assert_eq!(app.state.stopwatch.elapsed(9_000), 0);
        assert!(!app.state.stopwatch.running());
    }

    #[test]
    fn the_tools_page_times_the_countdown_out_and_rings_once() {
        use crate::app::testing::*;

        let (f, i) = (fonts(), info());
        let mut app = opened(Screen::Tools, &f, &i);
        // The countdown outlasts the default screen timeout; keep the panel
        // lit so the reset after it can be tapped.
        app.state.screen_off = SCREEN_OFF.len() - 1;
        tap_at(&mut app, &f, &i, Action::Tool(Tool::CountdownShorter), 0);
        assert_eq!(app.state.countdown.preset(), COUNTDOWN_START - COUNTDOWN_STEP);
        tap_at(&mut app, &f, &i, Action::Tool(Tool::CountdownLonger), 0);
        assert_eq!(app.state.countdown.preset(), COUNTDOWN_START);

        let start = 1_000;
        tap_at(&mut app, &f, &i, Action::Tool(Tool::CountdownToggle), start);
        assert!(app.state.countdown.running());
        assert_eq!(app.deadline(start), Some(start + 1_000), "a frame is asked for every second");
        assert_eq!(app.state.countdown.remaining(start + 1_000), COUNTDOWN_START - 1_000);

        let end = start + COUNTDOWN_START;
        app.tick(end - 1_000);
        assert!(app.state.countdown.running());
        let fx = app.tick(end);
        assert!(app.state.countdown.finished());
        assert!(!app.state.countdown.running());
        assert!(fx.contains(&Effect::Haptic), "the motor taps when the time is up");

        let choices = app.frame(&f, &i).hits.iter().filter(|h| matches!(h.action, Action::Tool(Tool::CountdownShorter | Tool::CountdownLonger))).count();
        assert_eq!(choices, 2, "the time can be chosen again once it stopped");
        tap_at(&mut app, &f, &i, Action::Tool(Tool::CountdownReset), end + 1_000);
        assert!(!app.state.countdown.finished());
        assert_eq!(app.state.countdown.remaining(end + 1_000), COUNTDOWN_START);
    }
}
