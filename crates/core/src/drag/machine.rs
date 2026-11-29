//! The Mac's half of one drag, as decisions only: when to press, move and let go of the button,
//! when the helper gets the files, and when the files go to the Desktop instead.
//!
//! A real drag needs the menu-bar helper: it puts a small catch window under the point, the
//! button is pressed on it (a drag can only begin from a press in a window), it begins a drag of
//! file promises there, and the pointer follows the PC's until it is let go where the PC's was.
//! Whenever that cannot happen (no helper, no catch window in time, no drag begun after the
//! press), the drop puts the files on the Desktop, so a drop is never lost.

use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long the helper has to show its catch window...
pub const SHOW_WAIT: Duration = Duration::from_secs(2);
/// ...and to begin the drag once the button is pressed on it.
pub const START_WAIT: Duration = Duration::from_secs(2);

/// What the runner does. Points are on the Mac's screens (global, top-left origin).
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// The helper puts its catch window at `at`, ready to drag `names`.
    Show { id: u64, names: Vec<String>, at: (f64, f64) },
    /// The button goes down at `at` (on the catch window).
    Press { at: (f64, f64) },
    /// The pointer moves to `at` with the button down.
    Move { at: (f64, f64) },
    /// The pointer moves to `at` and the button comes up there.
    Release { at: (f64, f64) },
    /// The files are in: the helper keeps its promises with them.
    Hand { id: u64, paths: Vec<PathBuf> },
    /// The files go on the Desktop.
    Desktop { id: u64, paths: Vec<PathBuf> },
    /// The helper closes its catch window and fails anything it promised.
    Hide { id: u64 },
    /// Nobody wants the files: they are deleted.
    Discard { id: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    /// The catch window was asked for.
    Asked { since: Instant },
    /// The button is down on it.
    Pressed,
    /// The helper began the drag.
    Dragging,
    /// The button came up where the PC let go.
    Released,
    /// No real drag: the drop goes to the Desktop.
    Fallback,
    Done,
}

#[derive(Debug, Clone)]
pub struct MacDrop {
    id: u64,
    /// Where the drag came in, where the catch window is.
    start: (f64, f64),
    /// Where the PC's pointer is now.
    at: (f64, f64),
    stage: Stage,
    pressed_at: Option<Instant>,
    started: bool,
    dropped: bool,
    files: Option<Vec<PathBuf>>,
    handed: bool,
    /// The helper's drag ended with the files taken.
    taken: bool,
}

impl MacDrop {
    /// A drag came in at `at`. `helper`: the helper was asked for its catch window.
    pub fn new(id: u64, names: Vec<String>, at: (f64, f64), helper: bool, now: Instant) -> (MacDrop, Vec<Act>) {
        let stage = if helper { Stage::Asked { since: now } } else { Stage::Fallback };
        let drop = MacDrop {
            id,
            start: at,
            at,
            stage,
            pressed_at: None,
            started: false,
            dropped: false,
            files: None,
            handed: false,
            taken: false,
        };
        let acts = if helper { vec![Act::Show { id, names, at }] } else { Vec::new() };
        (drop, acts)
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// Nothing more will happen to it.
    pub fn finished(&self) -> bool {
        self.stage == Stage::Done
    }

    /// The button is down for it (a newer drag cancels it first).
    pub fn holds_the_button(&self) -> bool {
        matches!(self.stage, Stage::Pressed | Stage::Dragging)
    }

    /// The catch window is up: the button goes down on it, and follows the PC's pointer from
    /// there (straight to where it was let go, if it already was).
    pub fn shown(&mut self, now: Instant) -> Vec<Act> {
        if !matches!(self.stage, Stage::Asked { .. }) {
            return Vec::new();
        }
        self.pressed_at = Some(now);
        let mut acts = vec![Act::Press { at: self.start }];
        if self.dropped {
            self.stage = Stage::Released;
            acts.push(Act::Release { at: self.at });
        } else {
            self.stage = Stage::Pressed;
            if self.at != self.start {
                acts.push(Act::Move { at: self.at });
            }
        }
        acts
    }

    /// The helper began the drag.
    pub fn started(&mut self) -> Vec<Act> {
        self.started = true;
        if self.stage == Stage::Pressed {
            self.stage = Stage::Dragging;
        }
        Vec::new()
    }

    pub fn moved(&mut self, at: (f64, f64)) -> Vec<Act> {
        self.at = at;
        if self.holds_the_button() {
            vec![Act::Move { at }]
        } else {
            Vec::new()
        }
    }

    /// The PC let go at `at`.
    pub fn dropped(&mut self, at: (f64, f64)) -> Vec<Act> {
        self.at = at;
        self.dropped = true;
        match self.stage {
            Stage::Pressed | Stage::Dragging => {
                self.stage = Stage::Released;
                vec![Act::Release { at }]
            }
            Stage::Fallback => self.to_desktop(),
            _ => Vec::new(),
        }
    }

    /// The PC gave the drag up: nothing is dropped. With the button down, it comes up over the
    /// catch window, which takes nothing (the helper closes it as its drag ends).
    pub fn cancelled(&mut self) -> Vec<Act> {
        let acts = match self.stage {
            Stage::Done => return Vec::new(),
            Stage::Pressed | Stage::Dragging => vec![Act::Release { at: self.start }, Act::Discard { id: self.id }],
            Stage::Asked { .. } | Stage::Released => vec![Act::Hide { id: self.id }, Act::Discard { id: self.id }],
            Stage::Fallback => vec![Act::Discard { id: self.id }],
        };
        self.stage = Stage::Done;
        acts
    }

    /// All the files are in.
    pub fn files_ready(&mut self, paths: Vec<PathBuf>) -> Vec<Act> {
        self.files = Some(paths.clone());
        match self.stage {
            Stage::Fallback => self.to_desktop(),
            Stage::Done => Vec::new(),
            _ => {
                self.handed = true;
                if self.taken {
                    self.stage = Stage::Done;
                }
                vec![Act::Hand { id: self.id, paths }]
            }
        }
    }

    /// The helper's drag ended; `taken`: something accepted the files.
    pub fn ended(&mut self, taken: bool) -> Vec<Act> {
        if self.stage == Stage::Done {
            return Vec::new();
        }
        if !self.started {
            // It never began: the files go to the Desktop when dropped.
            self.stage = Stage::Fallback;
            return self.to_desktop();
        }
        if !taken {
            // Let go where nothing takes files, as with any drag on the Mac.
            self.stage = Stage::Done;
            return vec![Act::Discard { id: self.id }];
        }
        self.taken = true;
        if self.handed {
            self.stage = Stage::Done;
        }
        Vec::new()
    }

    /// Gives up on the helper when it is late: no catch window, or no drag after the press.
    pub fn tick(&mut self, now: Instant) -> Vec<Act> {
        let late_press = self.pressed_at.is_some_and(|at| now.duration_since(at) >= START_WAIT);
        let mut acts = match self.stage {
            Stage::Asked { since } if now.duration_since(since) >= SHOW_WAIT => vec![Act::Hide { id: self.id }],
            Stage::Pressed if !self.started && late_press => {
                vec![Act::Release { at: self.start }, Act::Hide { id: self.id }]
            }
            Stage::Released if !self.started && late_press => vec![Act::Hide { id: self.id }],
            _ => return Vec::new(),
        };
        self.stage = Stage::Fallback;
        acts.extend(self.to_desktop());
        acts
    }

    /// In the fallback, once dropped and the files are in: the Desktop.
    fn to_desktop(&mut self) -> Vec<Act> {
        match (&self.files, self.dropped) {
            (Some(paths), true) => {
                self.stage = Stage::Done;
                vec![Act::Desktop { id: self.id, paths: paths.clone() }]
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: (f64, f64) = (100.0, 200.0);

    fn names() -> Vec<String> {
        vec!["a.txt".into()]
    }

    fn paths() -> Vec<PathBuf> {
        vec![PathBuf::from("/tmp/drag/1/a.txt")]
    }

    fn with_helper(now: Instant) -> MacDrop {
        let (drop, acts) = MacDrop::new(1, names(), START, true, now);
        assert_eq!(acts, vec![Act::Show { id: 1, names: names(), at: START }]);
        drop
    }

    #[test]
    fn the_happy_path_presses_follows_lets_go_and_hands_the_files_over() {
        let t = Instant::now();
        let mut d = with_helper(t);
        assert_eq!(d.moved((110.0, 200.0)), vec![], "nothing moves before the catch window is up");
        assert_eq!(d.shown(t), vec![Act::Press { at: START }, Act::Move { at: (110.0, 200.0) }]);
        assert_eq!(d.started(), vec![]);
        assert_eq!(d.moved((300.0, 400.0)), vec![Act::Move { at: (300.0, 400.0) }]);
        assert_eq!(d.dropped((310.0, 410.0)), vec![Act::Release { at: (310.0, 410.0) }]);
        assert_eq!(d.ended(true), vec![]);
        assert!(!d.finished(), "still waiting for the files");
        assert_eq!(d.files_ready(paths()), vec![Act::Hand { id: 1, paths: paths() }]);
        assert!(d.finished());
        assert_eq!(d.tick(t + Duration::from_secs(10)), vec![], "nothing times out after the end");
    }

    #[test]
    fn files_in_before_the_drop_are_handed_over_at_once() {
        let t = Instant::now();
        let mut d = with_helper(t);
        d.shown(t);
        d.started();
        assert_eq!(d.files_ready(paths()), vec![Act::Hand { id: 1, paths: paths() }]);
        d.dropped(START);
        assert!(!d.finished());
        assert_eq!(d.ended(true), vec![]);
        assert!(d.finished());
    }

    #[test]
    fn a_drop_before_the_catch_window_shows_presses_and_lets_go_at_once() {
        let t = Instant::now();
        let mut d = with_helper(t);
        assert_eq!(d.dropped((50.0, 60.0)), vec![]);
        assert_eq!(d.shown(t), vec![Act::Press { at: START }, Act::Release { at: (50.0, 60.0) }]);
        d.started();
        assert_eq!(d.tick(t + START_WAIT * 2), vec![], "a drag that began is never given up");
    }

    #[test]
    fn with_no_helper_the_drop_goes_to_the_desktop_once_the_files_are_in() {
        let (mut d, acts) = MacDrop::new(1, names(), START, false, Instant::now());
        assert_eq!(acts, vec![]);
        assert_eq!(d.moved((1.0, 1.0)), vec![], "the pointer is left alone");
        assert_eq!(d.dropped((1.0, 1.0)), vec![]);
        assert_eq!(d.files_ready(paths()), vec![Act::Desktop { id: 1, paths: paths() }]);
        assert!(d.finished());
    }

    #[test]
    fn with_no_helper_files_in_before_the_drop_wait_for_it() {
        let (mut d, _) = MacDrop::new(1, names(), START, false, Instant::now());
        assert_eq!(d.files_ready(paths()), vec![]);
        assert_eq!(d.dropped((1.0, 1.0)), vec![Act::Desktop { id: 1, paths: paths() }]);
    }

    #[test]
    fn no_catch_window_in_time_falls_back_to_the_desktop() {
        let t = Instant::now();
        let mut d = with_helper(t);
        assert_eq!(d.tick(t + SHOW_WAIT / 2), vec![]);
        d.dropped((5.0, 5.0));
        assert_eq!(d.tick(t + SHOW_WAIT), vec![Act::Hide { id: 1 }]);
        assert_eq!(d.shown(t + SHOW_WAIT), vec![], "too late: the button is never pressed");
        assert_eq!(d.files_ready(paths()), vec![Act::Desktop { id: 1, paths: paths() }]);
    }

    #[test]
    fn no_drag_begun_after_the_press_lets_go_over_the_catch_window_and_falls_back() {
        let t = Instant::now();
        let mut d = with_helper(t);
        d.shown(t);
        d.moved((300.0, 300.0));
        assert_eq!(d.tick(t + START_WAIT), vec![Act::Release { at: START }, Act::Hide { id: 1 }]);
        assert_eq!(d.moved((310.0, 300.0)), vec![], "the button is up: nothing follows");
        assert_eq!(d.files_ready(paths()), vec![]);
        assert_eq!(d.dropped((320.0, 300.0)), vec![Act::Desktop { id: 1, paths: paths() }]);
    }

    #[test]
    fn a_drop_with_no_drag_begun_falls_back_too() {
        let t = Instant::now();
        let mut d = with_helper(t);
        d.shown(t);
        d.files_ready(paths());
        assert_eq!(d.dropped((9.0, 9.0)), vec![Act::Release { at: (9.0, 9.0) }]);
        assert_eq!(d.tick(t + START_WAIT), vec![Act::Hide { id: 1 }, Act::Desktop { id: 1, paths: paths() }]);
    }

    #[test]
    fn a_drag_the_helper_could_not_begin_falls_back() {
        let t = Instant::now();
        let mut d = with_helper(t);
        d.shown(t);
        assert_eq!(d.ended(false), vec![]);
        assert_eq!(d.moved((2.0, 2.0)), vec![]);
        d.dropped((2.0, 2.0));
        assert_eq!(d.files_ready(paths()), vec![Act::Desktop { id: 1, paths: paths() }]);
    }

    #[test]
    fn a_cancel_while_dragging_lets_go_over_the_catch_window_and_discards() {
        let t = Instant::now();
        let mut d = with_helper(t);
        d.shown(t);
        d.started();
        d.moved((500.0, 500.0));
        assert_eq!(d.cancelled(), vec![Act::Release { at: START }, Act::Discard { id: 1 }]);
        assert!(d.finished());
        assert_eq!(d.files_ready(paths()), vec![]);
        assert_eq!(d.ended(false), vec![]);
    }

    #[test]
    fn a_cancel_before_the_press_or_after_the_drop_closes_the_catch_window() {
        let t = Instant::now();
        let mut d = with_helper(t);
        assert_eq!(d.cancelled(), vec![Act::Hide { id: 1 }, Act::Discard { id: 1 }]);
        let mut d = with_helper(t);
        d.shown(t);
        d.started();
        d.dropped(START);
        // The PC could not read a file after the drop: what was promised fails.
        assert_eq!(d.cancelled(), vec![Act::Hide { id: 1 }, Act::Discard { id: 1 }]);
        let (mut d, _) = MacDrop::new(1, names(), START, false, t);
        assert_eq!(d.cancelled(), vec![Act::Discard { id: 1 }]);
    }

    #[test]
    fn a_drag_let_go_where_nothing_takes_files_discards_them() {
        let t = Instant::now();
        let mut d = with_helper(t);
        d.shown(t);
        d.started();
        d.dropped(START);
        assert_eq!(d.ended(false), vec![Act::Discard { id: 1 }]);
        assert!(d.finished());
    }

    #[test]
    fn only_a_drag_with_the_button_down_holds_it() {
        let t = Instant::now();
        let mut d = with_helper(t);
        assert!(!d.holds_the_button());
        d.shown(t);
        assert!(d.holds_the_button());
        d.started();
        assert!(d.holds_the_button());
        d.dropped(START);
        assert!(!d.holds_the_button());
    }
}
