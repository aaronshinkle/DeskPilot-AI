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

/// Something else came in between. A longer round goes on through that.
pub(super) fn other() {
    CIRCLE.lock().unwrap_or_else(|p| p.into_inner()).clicks.clear();
}

/// Text was typed or a key was pressed: whatever comes now may be new.
pub(super) fn forget() {
    CIRCLE.lock().unwrap_or_else(|p| p.into_inner()).clicks.clear();
    ROUND.lock().unwrap_or_else(|p| p.into_inner()).clear();
    *KNOWN.lock().unwrap_or_else(|p| p.into_inner()) = Known::new();
}

/// A longer round: the same things opened one after the other a second time, each with the same
/// picture as before. A model that only writes down what it found opens the rest again and again.
type Looks = VecDeque<(String, Vec<u8>)>;
static ROUND: Mutex<Looks> = Mutex::new(VecDeque::new());
const LONGEST: usize = 8;
const GRID: (u32, u32) = (96, 54);

/// The picture as a coarse grid of brightness. The newest sixteen pictures themselves would be too much to keep.
fn coarse(seen: &Observation) -> Vec<u8> {
    let (width, height) = seen.frame.dimensions();
    let (wide, high) = ((width / GRID.0).max(1), (height / GRID.1).max(1));
    let mut cells = Vec::with_capacity((GRID.0 * GRID.1) as usize);
    for row in 0..GRID.1.min(height) {
        for column in 0..GRID.0.min(width) {
            let (mut sum, mut count) = (0u32, 0u32);
            for y in (row * high..(row + 1) * high).step_by(2) {
                for x in (column * wide..(column + 1) * wide).step_by(2) {
                    let [r, g, b, _] = seen.frame.get_pixel(x, y).0;
                    sum += (u32::from(r) + 2 * u32::from(g) + u32::from(b)) / 4;
                    count += 1;
                }
            }
            cells.push((sum / count.max(1)) as u8);
        }
    }
    cells
}

/// One line of a list gone or changed is already more than this. A clock is not.
fn alike(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 8).count() <= 6
}

fn rounds(done: &mut Looks, name: &str, look: Vec<u8>) -> Option<Vec<String>> {
    done.push_back((name.into(), look));
    while done.len() > 2 * LONGEST {
        done.pop_front();
    }
    let all = done.make_contiguous();
    let round = (3..=LONGEST).find(|&round| {
        all.len() >= 2 * round && {
            let (before, now) = all[all.len() - 2 * round..].split_at(round);
            let mut names: Vec<_> = now.iter().map(|(name, _)| name).collect();
            names.sort();
            names.dedup();
            names.len() >= 3 && before.iter().zip(now).all(|(a, b)| a.0 == b.0 && !a.0.trim().is_empty() && alike(&a.1, &b.1))
        }
    })?;
    let names = all[all.len() - round..].iter().map(|(name, _)| name.clone()).collect();
    done.clear();
    Some(names)
}

/// A round of any length and in any order. On 2026-12-27 ten messages were opened eight times over,
/// until the time was up: one more than `LONGEST` can see, and not always in the same order.
struct Known {
    seen: Looks,
    /// The clicks since something new was seen, and their different names.
    clicks: usize,
    names: Vec<String>,
}

static KNOWN: Mutex<Known> = Mutex::new(Known::new());

impl Known {
    const fn new() -> Self {
        Self { seen: VecDeque::new(), clicks: 0, names: Vec::new() }
    }

    /// The names when the last clicks all showed what they had shown before.
    fn step(&mut self, name: &str, look: &[u8]) -> Option<Vec<String>> {
        const CLICKS: usize = 7;
        const NAMES: usize = 5;
        const KEPT: usize = 60;
        if name.trim().is_empty() {
            (self.clicks, self.names) = (0, Vec::new());
            return None;
        }
        if !self.seen.iter().any(|(before, seen)| before == name && alike(seen, look)) {
            (self.clicks, self.names) = (0, Vec::new());
            self.seen.push_back((name.into(), look.into()));
            if self.seen.len() > KEPT {
                self.seen.pop_front();
            }
            return None;
        }
        self.clicks += 1;
        if !self.names.iter().any(|one| one == name) {
            self.names.push(name.into());
        }
        (self.clicks >= CLICKS && self.names.len() >= NAMES).then(|| {
            self.clicks = 0;
            std::mem::take(&mut self.names)
        })
    }
}

/// The names of the round when the last clicks were the same as the ones before and showed the same.
pub(super) fn round(name: Option<&str>, after: &Observation) -> Option<Vec<String>> {
    let mut done = ROUND.lock().unwrap_or_else(|p| p.into_inner());
    let Some(name) = name else {
        done.clear();
        return None;
    };
    let look = coarse(after);
    let mut known = KNOWN.lock().unwrap_or_else(|p| p.into_inner());
    let long = known.step(name, &look);
    let short = rounds(&mut done, name, look);
    if short.is_some() {
        (known.clicks, known.names) = (0, Vec::new());
    }
    short.or(long)
}

pub(super) fn again(names: &[String]) -> String {
    let names: Vec<_> = names.iter().map(|name| format!("\"{}\"", name.chars().take(50).collect::<String>())).collect();
    format!(
        "{WENT} you clicked {} one after the other once more, and each showed exactly the same as before. They are checked now. Write down for each what it is, also that it is not what you look for, and do not open any of them again. What is still missing is somewhere else: further down the list (scroll it), on the next page, in another place, or by a search.",
        names.join(", ")
    )
}

/// The model gets a second look at what it did: the next answer is thought through.
pub(crate) const WENT: &str = "You went in a circle:";

/// The same for clicks that did not even change what they were on.
pub(super) fn useless(found: &Loop) -> String {
    let what = match found {
        Loop::Stuck(a) => format!("Three clicks on \"{a}\""),
        Loop::SameName(a) => format!("Clicking the two things called \"{a}\" in turn"),
        Loop::Two(a, b) => format!("Clicking \"{a}\" and \"{b}\" in turn"),
    };
    format!("{what} did not do what you want, and one more will not either. It may be half hidden under a bar: scroll a little until it is well in sight and choose from the new list. A box in front of a line only marks the line. To open it, click its words.")
}

pub(super) fn warning(found: &Loop) -> String {
    match found {
        Loop::Stuck(_) => "Three clicks on the same control changed very little. If you meant to press it several times, as for a number or a counter, go on. If you are waiting for something to open, do not click it again: look for a new tab or window, wait, or take another way.".into(),
        Loop::SameName(a) => format!(
            "{WENT} there are two things with the name \"{a}\", and clicking them in turn only leads back to the same two pictures. One of these two is what you need. Decide which, stay there and go on with the task. If neither helps, tell the person what is missing."
        ),
        Loop::Two(a, b) => format!(
            "{WENT} \"{a}\" and \"{b}\" in turn only lead back to the same two pictures, and one more round changes nothing. Before the next step look back at your last steps: what did you want, what did the screen show instead, and why? Then do something else than these two. Read what the screen says is missing or still open, find that on the page, also above and below, and do it first."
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

    #[test]
    fn opening_the_same_things_a_second_time_is_noticed_and_progress_is_not() {
        let run = |clicks: &[(&str, u8)]| {
            let mut done = Looks::new();
            clicks.iter().map(|&(name, look)| rounds(&mut done, name, vec![look; 100]).map(|names| names.len())).collect::<Vec<_>>()
        };
        let list = [("Shop", 10), ("Museum", 40), ("Library", 70), ("Station", 100), ("Office", 130)];
        let twice = [list, list].concat();
        assert_eq!(run(&twice).last().unwrap(), &Some(5));
        assert!(run(&twice[..9]).iter().all(Option::is_none));
        // Files moved one by one: the same clicks, but the list gets shorter.
        let moved = [("Row", 10), ("Cut", 40), ("Folder", 70), ("Paste", 100), ("Row", 25), ("Cut", 55), ("Folder", 85), ("Paste", 115)];
        assert!(run(&moved).iter().all(Option::is_none));
        // Cells that differ a little, and one line that is gone.
        let (mut clock, mut line) = (vec![200u8; 100], vec![200u8; 100]);
        clock[3] = 100;
        line[10..20].fill(255);
        assert!(alike(&clock, &[200; 100]) && !alike(&line, &[200; 100]));
        assert!(again(&["Shop".into(), "Museum".into()]).starts_with(WENT));
    }

    #[test]
    fn a_long_round_in_any_order_is_noticed_and_something_new_is_not() {
        let mut known = Known::new();
        let mut run = |clicks: &[(usize, u8)]| {
            clicks.iter().map(|&(name, look)| known.step(&format!("Message {name}"), &[look; 100]).map(|names| names.len())).collect::<Vec<_>>()
        };
        let list: Vec<_> = (0..12).map(|n| (n, 10 + 20 * n as u8)).collect();
        assert!(run(&list).iter().all(Option::is_none));
        // Some a second time, then one that is new: still looking for something.
        assert!(run(&[list[3], list[5], list[4], list[8], list[2], (20, 5)]).iter().all(Option::is_none));
        let mixed = [7, 2, 9, 2, 11, 0, 4].map(|n| list[n]);
        assert_eq!(run(&mixed), [None, None, None, None, None, None, Some(6)]);
        // It is not said again with every click.
        assert_eq!(run(&mixed).iter().flatten().count(), 1);
        // The same rows of a list that gets shorter, and plus and minus, are progress.
        let shorter: Vec<_> = (0..12).map(|n| (n, 20 + 20 * n as u8)).collect();
        assert!(run(&shorter[..7]).iter().all(Option::is_none));
        assert!(run(&[list[0], list[1]].repeat(6)).iter().all(Option::is_none));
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
