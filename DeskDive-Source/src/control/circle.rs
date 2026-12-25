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

pub(super) enum Loop {
    /// Four clicks alternated between two different button names and led back to the same two pictures.
    Two(String, String),
    /// Four clicks alternated between two separate things with the same name (for example two tabs).
    SameName(String),
    /// Three clicks on the same control changed very little.
    Stuck(String),
}

struct Circle<T> {
    clicks: VecDeque<(String, (i32, i32), T)>,
}

static CIRCLE: Mutex<Circle<Observation>> = Mutex::new(Circle { clicks: VecDeque::new() });

fn near(p: &(i32, i32), q: &(i32, i32)) -> bool {
    (p.0 - q.0).abs() < NEAR && (p.1 - q.1).abs() < NEAR
}

impl<T> Circle<T> {
    /// Notices either three clicks on the same control with no meaningful progress, or four clicks
    /// A, B, A, B leading back to the same two pictures. Two things can have one name, such as tabs
    /// with the same page; their places tell them apart.
    fn step(&mut self, name: &str, at: (i32, i32), after: T, same: impl Fn(&T, &T) -> bool) -> Option<Loop> {
        self.clicks.push_back((name.into(), at, after));
        if self.clicks.len() > 4 {
            self.clicks.pop_front();
        }
        // Repeated use of a named control with no meaningful screen progress.
        // Keep deliberate double clicks and changing pages working.
        let tail = self.clicks.make_contiguous();
        if let [.., (a, at_a, x), (b, at_b, y), (c, at_c, z)] = tail
            && !a.trim().is_empty()
            && a == b
            && b == c
            && near(at_a, at_b)
            && near(at_b, at_c)
            && same(x, y)
            && same(y, z)
            && same(x, z)
        {
            return Some(Loop::Stuck(a.clone()));
        }
        let [(a, at_a, first), (b, at_b, second), (c, at_c, third), (d, at_d, fourth)] = tail else {
            return None;
        };
        let two = a != b || !near(at_a, at_b) && near(at_a, at_c) && near(at_b, at_d);
        if a == c && b == d && two && same(first, third) && same(second, fourth) {
            Some(if a == b {
                Loop::SameName(a.clone())
            } else {
                Loop::Two(a.clone(), b.clone())
            })
        } else {
            None
        }
    }
}

/// Every click passes here with its name and the picture after it.
pub(super) fn step(name: Option<&str>, at: (i32, i32), after: &Observation) -> Option<Loop> {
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

pub(super) fn warning(found: &Loop) -> String {
    match found {
        Loop::Stuck(_) => "Three clicks on the same control changed very little. If you meant to press it several times, as for a number or a counter, go on. If you are waiting for something to open, do not click it again: look for a new tab or window, wait, or take another way.".into(),
        Loop::SameName(a) => format!(
            "You went in a circle: there are two things with the name \"{a}\", and clicking them in turn only leads back to the same two pictures. One of these two is what you need. Decide which, stay there and go on with the task. If neither helps, tell the person what is missing."
        ),
        Loop::Two(a, b) => format!(
            "You went in a circle: \"{a}\" and \"{b}\" in turn only lead back to the same two pictures, and one more round changes nothing. Read what the screen says is missing or still open, find that on the page, also above and below, and do it first."
        ),
    }
}

/// For the next visit to this website.
pub(super) fn lesson((a, b): (&str, &str)) -> String {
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
        assert_eq!(run(&[("Article", 1), ("Article", 1), ("Article", 1)]), [false, false, true]);
        // It may be meant: 111 on a calculator changes just as little.
        assert!(warning(&Loop::Stuck("1".into())).contains("If you meant to press it several times"));
        assert_eq!(run(&[("Plus", 1), ("Plus", 2), ("Plus", 3), ("Plus", 4)]), [false; 4]);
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
        assert!(warning(&Loop::SameName("Shop".into())).contains("two things with the name"));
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
