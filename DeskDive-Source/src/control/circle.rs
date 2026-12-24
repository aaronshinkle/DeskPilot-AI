//! Notices two buttons that only lead back to each other. "Next" brings up a message that something
//! is still open, "Close" takes it away, and a model that does not read it presses "Next" again.
//! Each of these clicks changes the screen, so taken alone every one of them looks fine.
use std::{collections::VecDeque, sync::Mutex};

use super::settle::moved;
use crate::desktop::Observation;

/// Less than this share of the screen looks different: it is the same place again.
const SAME: f32 = 0.04;

struct Circle<T> {
    clicks: VecDeque<(String, T)>,
}

static CIRCLE: Mutex<Circle<Observation>> = Mutex::new(Circle { clicks: VecDeque::new() });

impl<T> Circle<T> {
    /// The two names when the last four clicks were A, B, A, B and led to the same two pictures.
    fn step(&mut self, name: &str, after: T, same: impl Fn(&T, &T) -> bool) -> Option<(String, String)> {
        self.clicks.push_back((name.into(), after));
        if self.clicks.len() > 4 {
            self.clicks.pop_front();
        }
        let [(a, first), (b, second), (c, third), (d, fourth)] = self.clicks.make_contiguous() else {
            return None;
        };
        (a == c && b == d && a != b && same(first, third) && same(second, fourth)).then(|| (a.clone(), b.clone()))
    }
}

/// Every click passes here with its name and the picture after it.
pub(super) fn step(name: Option<&str>, after: &Observation) -> Option<(String, String)> {
    let mut circle = CIRCLE.lock().unwrap_or_else(|p| p.into_inner());
    let Some(name) = name else {
        circle.clicks.clear();
        return None;
    };
    circle.step(name, after.clone(), |a, b| moved(a, b) < SAME)
}

/// Text was typed or a key was pressed: whatever comes now may be new.
pub(super) fn forget() {
    CIRCLE.lock().unwrap_or_else(|p| p.into_inner()).clicks.clear();
}

pub(super) fn warning((a, b): &(String, String)) -> String {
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
            clicks.iter().map(|&(name, look)| circle.step(name, look, |a, b| a == b).is_some()).collect::<Vec<_>>()
        };
        assert_eq!(run(&[("Next", 1), ("Close", 2), ("Next", 1), ("Close", 2), ("Next", 1)]), [false, false, false, true, true]);
        // Cards: turned over and on to another one.
        assert_eq!(run(&[("Flip", 1), ("Next", 2), ("Flip", 3), ("Next", 4)]), [false; 4]);
        // The same button again and again is for others to judge, and a third one breaks the circle.
        assert_eq!(run(&[("Plus", 1), ("Plus", 1), ("Plus", 1), ("Plus", 1)]), [false; 4]);
        assert_eq!(run(&[("Next", 1), ("Close", 2), ("Video", 3), ("Next", 1), ("Close", 2)]), [false; 5]);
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
