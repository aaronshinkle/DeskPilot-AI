//! Notices two buttons that only lead back to each other. "Next" brings up a message that something
//! is still open, "Close" takes it away, and a model that does not read it presses "Next" again.
//! Each of these clicks changes the screen, so taken alone every one of them looks fine.
use std::{collections::VecDeque, sync::Mutex};

use super::settle::moved;
use crate::desktop::Observation;

/// Less than this share of the screen looks different: it is the same place again.
const SAME: f32 = 0.04;

/// Desktop pixels between two clicks on the same thing.
const NEAR: i32 = 30;

struct Circle<T> {
    clicks: VecDeque<(String, (i32, i32), T)>,
}

static CIRCLE: Mutex<Circle<Observation>> = Mutex::new(Circle { clicks: VecDeque::new() });

impl<T> Circle<T> {
    /// The two names when the last four clicks were A, B, A, B and led to the same two pictures. Two
    /// things can have one name, such as tabs with the same page. Then their places tell them apart.
    fn step(&mut self, name: &str, at: (i32, i32), after: T, same: impl Fn(&T, &T) -> bool) -> Option<(String, String)> {
        self.clicks.push_back((name.into(), at, after));
        if self.clicks.len() > 4 {
            self.clicks.pop_front();
        }
        let [(a, at_a, first), (b, at_b, second), (c, at_c, third), (d, at_d, fourth)] = self.clicks.make_contiguous() else {
            return None;
        };
        let near = |p: &(i32, i32), q: &(i32, i32)| (p.0 - q.0).abs() < NEAR && (p.1 - q.1).abs() < NEAR;
        let two = a != b || !near(at_a, at_b) && near(at_a, at_c) && near(at_b, at_d);
        (a == c && b == d && two && same(first, third) && same(second, fourth)).then(|| (a.clone(), b.clone()))
    }
}

/// Every click passes here with its name and the picture after it.
pub(super) fn step(name: Option<&str>, at: (i32, i32), after: &Observation) -> Option<(String, String)> {
    let mut circle = CIRCLE.lock().unwrap_or_else(|p| p.into_inner());
    let Some(name) = name else {
        circle.clicks.clear();
        return None;
    };
    circle.step(name, at, after.clone(), |a, b| moved(a, b) < SAME)
}

/// Text was typed or a key was pressed: whatever comes now may be new.
pub(super) fn forget() {
    CIRCLE.lock().unwrap_or_else(|p| p.into_inner()).clicks.clear();
}

pub(super) fn warning((a, b): &(String, String)) -> String {
    if a == b {
        return format!(
            "You went in a circle: there are two things with the name \"{a}\", and clicking them in turn only leads back to the same two pictures. One of these two is what you need. Decide which, stay there and go on with the task. If neither helps, tell the person what is missing."
        );
    }
    format!(
        "You went in a circle: \"{a}\" and \"{b}\" in turn only lead back to the same two pictures, and one more round changes nothing. Read what the screen says is missing or still open, find that on the page, also above and below, and do it first."
    )
}

/// For the next visit to this website.
pub(super) fn lesson((a, b): &(String, String)) -> String {
    let short = |name: &str| name.chars().take(40).collect::<String>();
    format!(
        "\"{}\" and \"{}\" in turn only led in a circle here. First do what the page lists as open or incomplete.",
        short(a),
        short(b)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_buttons_that_lead_back_to_each_other_are_noticed() {
        let run = |clicks: &[(&str, i32)]| {
            let mut circle = Circle { clicks: VecDeque::new() };
            clicks.iter().map(|&(name, look)| circle.step(name, (0, 0), look, |a, b| a == b).is_some()).collect::<Vec<_>>()
        };
        assert_eq!(run(&[("Next", 1), ("Close", 2), ("Next", 1), ("Close", 2), ("Next", 1)]), [false, false, false, true, true]);
        // Cards: turned over and on to another one.
        assert_eq!(run(&[("Flip", 1), ("Next", 2), ("Flip", 3), ("Next", 4)]), [false; 4]);
        // The same button again and again is for others to judge, and a third one breaks the circle.
        assert_eq!(run(&[("Plus", 1), ("Plus", 1), ("Plus", 1), ("Plus", 1)]), [false; 4]);
        assert_eq!(run(&[("Next", 1), ("Close", 2), ("Video", 3), ("Next", 1), ("Close", 2)]), [false; 5]);
    }

    #[test]
    fn two_tabs_with_one_name_are_told_apart_by_their_places() {
        let run = |clicks: [(i32, i32); 4]| {
            let mut circle = Circle { clicks: VecDeque::new() };
            clicks.map(|(x, look)| circle.step("Shop", (x, 60), look, |a, b| a == b).is_some())
        };
        assert_eq!(run([(80, 1), (400, 2), (82, 1), (398, 2)]), [false, false, false, true]);
        // One thing clicked four times, and four things in a row.
        assert_eq!(run([(80, 1), (80, 2), (80, 1), (80, 2)]), [false; 4]);
        assert_eq!(run([(80, 1), (400, 2), (700, 1), (900, 2)]), [false; 4]);
        assert!(warning(&("Shop".into(), "Shop".into())).contains("two things with the name"));
    }

    /// `DESKPILOT_TRY_CIRCLE="a.jpg|b.jpg;..."`: how different two saved pictures are.
    #[test]
    #[ignore = "needs pictures from a run"]
    fn compares_real_pictures() {
        for pair in std::env::var("DESKPILOT_TRY_CIRCLE").unwrap().split(';') {
            let (a, b) = pair.split_once('|').unwrap();
            let open = |path: &str| {
                let frame = image::open(path).unwrap().to_rgba8();
                Observation {
                    observation_id: 1,
                    captured_at: tokio::time::Instant::now(),
                    bounds: crate::desktop::Rect { x: 0, y: 0, width: frame.width(), height: frame.height() },
                    frame: std::sync::Arc::new(frame),
                    monitors: vec![],
                    active_window: None,
                    pointer: None,
                }
            };
            eprintln!("{pair}: {:.3}", moved(&open(a), &open(b)));
        }
    }
}
