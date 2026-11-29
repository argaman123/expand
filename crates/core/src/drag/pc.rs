//! The PC's half of a drag, as the share session sees it: what the drop target last published,
//! turned into messages for the Mac, and the files sent after them a piece at a time.

use super::{fraction, name_of, DragMsg, Feed};
use crate::share::geometry::Area;
use std::collections::VecDeque;
use std::path::PathBuf;

/// Where a drag over the display window is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcPhase {
    Over,
    Dropped,
    /// It left the window, or was given up (Escape).
    Left,
}

/// A drag over the display window, as its drop target last saw it. `at` is on the screen, in
/// physical pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct PcDrag {
    pub id: u64,
    pub files: Vec<PathBuf>,
    pub sizes: Vec<u64>,
    pub at: (f64, f64),
    pub phase: PcPhase,
}

/// What the session does for the Mac.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Enter { id: u64, files: Vec<PathBuf>, sizes: Vec<u64>, at: (f64, f64) },
    Move { id: u64, at: (f64, f64) },
    Drop { id: u64, at: (f64, f64) },
    Cancel { id: u64 },
}

/// The steps from the drag last acted on (`sent`) to the one seen `now`. The session may see
/// only some of the drop target's changes (moves coalesce), so a drag that entered and was
/// dropped between two looks still enters and drops; one that entered and left unseen is
/// nothing to the Mac.
pub fn steps(sent: Option<&PcDrag>, now: Option<&PcDrag>) -> Vec<Step> {
    let Some(now) = now else { return Vec::new() };
    match sent {
        Some(sent) if sent.id == now.id => match (sent.phase, now.phase) {
            (PcPhase::Over, PcPhase::Over) if sent.at != now.at => vec![Step::Move { id: now.id, at: now.at }],
            (PcPhase::Over, PcPhase::Dropped) => vec![Step::Drop { id: now.id, at: now.at }],
            (PcPhase::Over, PcPhase::Left) => vec![Step::Cancel { id: now.id }],
            _ => Vec::new(),
        },
        _ => {
            let mut steps = Vec::new();
            // A drag still over the window when another begins is over.
            if let Some(sent) = sent.filter(|s| s.phase == PcPhase::Over) {
                steps.push(Step::Cancel { id: sent.id });
            }
            let enter = Step::Enter { id: now.id, files: now.files.clone(), sizes: now.sizes.clone(), at: now.at };
            match now.phase {
                PcPhase::Over => steps.push(enter),
                PcPhase::Dropped => steps.extend([enter, Step::Drop { id: now.id, at: now.at }]),
                PcPhase::Left => {}
            }
            steps
        }
    }
}

/// The messages for `steps`, with points as fractions of the `picture` (the stream inside the
/// display window; the middle when it is not known). An entering drag's files join `feeds`; a
/// cancelled one's leave them.
pub fn messages(steps: Vec<Step>, picture: Option<Area>, feeds: &mut VecDeque<Feed>) -> Vec<DragMsg> {
    let place = |at: (f64, f64)| picture.map_or((0.5, 0.5), |p| fraction(p, at));
    steps
        .into_iter()
        .map(|step| match step {
            Step::Enter { id, files, sizes, at } => {
                let (x, y) = place(at);
                let names = files.iter().map(|f| name_of(f)).collect();
                feeds.push_back(Feed::new(id, files, sizes.clone()));
                DragMsg::Enter { id, names, sizes, x, y }
            }
            Step::Move { id, at } => {
                let (x, y) = place(at);
                DragMsg::Move { id, x, y }
            }
            Step::Drop { id, at } => {
                let (x, y) = place(at);
                DragMsg::Drop { id, x, y }
            }
            Step::Cancel { id } => {
                feeds.retain(|f| f.id() != id);
                DragMsg::Cancel { id }
            }
        })
        .collect()
}

/// The next piece of the oldest drag still sending. A file that cannot be read gives up its
/// drag (a `Cancel`, so the Mac lets go rather than wait); a drag whose files all went leaves.
pub fn next_piece(feeds: &mut VecDeque<Feed>) -> Option<DragMsg> {
    loop {
        let feed = feeds.front_mut()?;
        match feed.next_piece() {
            Some(Ok(piece)) => return Some(piece),
            Some(Err(_)) => {
                let id = feed.id();
                feeds.pop_front();
                return Some(DragMsg::Cancel { id });
            }
            None => {
                feeds.pop_front();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drag(id: u64, at: (f64, f64), phase: PcPhase) -> PcDrag {
        PcDrag { id, files: vec![PathBuf::from("C:/a.txt")], sizes: vec![3], at, phase }
    }

    fn enter(id: u64, at: (f64, f64)) -> Step {
        Step::Enter { id, files: vec![PathBuf::from("C:/a.txt")], sizes: vec![3], at }
    }

    #[test]
    fn a_new_drag_over_the_window_enters() {
        assert_eq!(steps(None, Some(&drag(1, (5.0, 6.0), PcPhase::Over))), vec![enter(1, (5.0, 6.0))]);
    }

    #[test]
    fn nothing_seen_is_nothing_to_do() {
        assert_eq!(steps(None, None), vec![]);
        assert_eq!(steps(Some(&drag(1, (5.0, 6.0), PcPhase::Over)), None), vec![]);
    }

    #[test]
    fn a_move_moves_and_the_same_point_again_is_nothing() {
        let was = drag(1, (5.0, 6.0), PcPhase::Over);
        assert_eq!(steps(Some(&was), Some(&drag(1, (7.0, 6.0), PcPhase::Over))), vec![Step::Move { id: 1, at: (7.0, 6.0) }]);
        assert_eq!(steps(Some(&was), Some(&was)), vec![]);
    }

    #[test]
    fn a_drop_drops_where_it_was_let_go_and_a_leave_cancels() {
        let was = drag(1, (5.0, 6.0), PcPhase::Over);
        assert_eq!(steps(Some(&was), Some(&drag(1, (8.0, 9.0), PcPhase::Dropped))), vec![Step::Drop { id: 1, at: (8.0, 9.0) }]);
        assert_eq!(steps(Some(&was), Some(&drag(1, (8.0, 9.0), PcPhase::Left))), vec![Step::Cancel { id: 1 }]);
    }

    #[test]
    fn a_drag_that_entered_and_dropped_between_two_looks_still_does_both() {
        assert_eq!(
            steps(None, Some(&drag(2, (1.0, 2.0), PcPhase::Dropped))),
            vec![enter(2, (1.0, 2.0)), Step::Drop { id: 2, at: (1.0, 2.0) }]
        );
    }

    #[test]
    fn a_drag_that_entered_and_left_unseen_is_nothing_to_the_mac() {
        assert_eq!(steps(None, Some(&drag(2, (1.0, 2.0), PcPhase::Left))), vec![]);
    }

    #[test]
    fn a_finished_drag_says_nothing_more() {
        let dropped = drag(1, (5.0, 6.0), PcPhase::Dropped);
        assert_eq!(steps(Some(&dropped), Some(&drag(1, (9.0, 9.0), PcPhase::Left))), vec![]);
        let left = drag(1, (5.0, 6.0), PcPhase::Left);
        assert_eq!(steps(Some(&left), Some(&drag(1, (9.0, 9.0), PcPhase::Dropped))), vec![]);
    }

    #[test]
    fn a_new_drag_while_one_is_over_the_window_cancels_the_old_first() {
        let was = drag(1, (5.0, 6.0), PcPhase::Over);
        assert_eq!(steps(Some(&was), Some(&drag(2, (1.0, 1.0), PcPhase::Over))), vec![Step::Cancel { id: 1 }, enter(2, (1.0, 1.0))]);
        // One already dropped keeps its files coming.
        let dropped = drag(1, (5.0, 6.0), PcPhase::Dropped);
        assert_eq!(steps(Some(&dropped), Some(&drag(2, (1.0, 1.0), PcPhase::Over))), vec![enter(2, (1.0, 1.0))]);
    }

    const PICTURE: Area = Area { left: 0.0, top: 40.0, right: 200.0, bottom: 140.0 };

    #[test]
    fn entering_starts_the_files_and_points_go_as_fractions_of_the_picture() {
        let mut feeds = VecDeque::new();
        let sent = messages(vec![enter(4, (50.0, 90.0)), Step::Move { id: 4, at: (200.0, 140.0) }], Some(PICTURE), &mut feeds);
        assert_eq!(
            sent,
            vec![
                DragMsg::Enter { id: 4, names: vec!["a.txt".into()], sizes: vec![3], x: 0.25, y: 0.5 },
                DragMsg::Move { id: 4, x: 1.0, y: 1.0 },
            ]
        );
        assert_eq!(feeds.iter().map(|f| f.id()).collect::<Vec<_>>(), vec![4]);
    }

    #[test]
    fn with_no_picture_known_the_point_is_the_middle() {
        let mut feeds = VecDeque::new();
        assert_eq!(messages(vec![Step::Drop { id: 4, at: (9.0, 9.0) }], None, &mut feeds), vec![DragMsg::Drop { id: 4, x: 0.5, y: 0.5 }]);
    }

    #[test]
    fn a_cancel_stops_that_drags_files_only() {
        let mut feeds = VecDeque::from([Feed::new(1, vec![], vec![]), Feed::new(2, vec![], vec![])]);
        assert_eq!(messages(vec![Step::Cancel { id: 1 }], None, &mut feeds), vec![DragMsg::Cancel { id: 1 }]);
        assert_eq!(feeds.iter().map(|f| f.id()).collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn pieces_go_drag_by_drag_and_an_unreadable_file_gives_its_drag_up() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), "ab").unwrap();
        let mut feeds = VecDeque::from([
            Feed::new(1, vec![dir.path().join("gone")], vec![4]),
            Feed::new(2, vec![dir.path().join("a")], vec![2]),
        ]);
        assert_eq!(next_piece(&mut feeds), Some(DragMsg::Cancel { id: 1 }));
        assert_eq!(next_piece(&mut feeds), Some(DragMsg::Piece { id: 2, file: 0, data: crate::clipboard::b64(b"ab") }));
        assert_eq!(next_piece(&mut feeds), None);
        assert!(feeds.is_empty());
    }
}
