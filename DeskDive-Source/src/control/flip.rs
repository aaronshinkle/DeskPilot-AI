//! Notices a click that only takes back the one before it. A star, a heart or a switch looks the
//! same in the list of controls whether it is on or off, and a model that is not sure clicks again.
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use crate::desktop::Observation;

pub(super) const FLIPPED: &str = "This click took back what your click before it on the same thing had done.";

const AS_BEFORE: &str = "It is again as it was BEFORE your first click on it, so that click no longer counts. If your first click was right, click it once more and then leave it alone.";
const AS_CLICKED: &str = "It is again as your FIRST click on it had made it. If that is what you set out to do, it is done: leave it alone and go on.";

pub(super) const SETTLED: &str = "Not clicked. You have switched this back and forth already. It is now as your first click on it had made it, so that click counts. Leave it alone and go on with the rest of the task, or finish if nothing is left.";

pub(super) const DONE: &str = "Not clicked. Your click before this one was on the same thing and it worked: what you clicked looks different now. One more click would take that back. Compare it with what is wanted. Only if it really needs one more click, send the click again.";

struct Last {
    name: String,
    at: (i32, i32),
    /// Before the first click, and after each one since.
    looks: Vec<Observation>,
    held: bool,
    /// How often in a row a click took back the one before it.
    turns: usize,
    /// When it was clicked last, and how often a click was refused since.
    clicked: Instant,
    refused: usize,
}

static LAST: Mutex<Option<Last>> = Mutex::new(None);

/// A button can grow with its text, from "Star" to "Starred", and its middle moves along. Only a
/// place from the list (`listed`) is a middle: on a slider, another place is another click.
fn same(last: &Last, name: Option<&str>, at: (i32, i32), listed: bool) -> bool {
    Some(last.name.as_str()) == name && (last.at.0 - at.0).abs() < if listed { 60 } else { 5 } && (last.at.1 - at.1).abs() < 5
}

/// What to say when it looks again as it did before the last click on it.
pub(super) fn flipped(name: Option<&str>, at: (i32, i32), listed: bool, before: &Observation, after: &Observation) -> Option<String> {
    let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
    let Some(name) = name else {
        *last = None;
        return None;
    };
    if !last.as_ref().is_some_and(|last| same(last, Some(name), at, listed)) {
        *last = Some(Last { name: name.into(), at, looks: vec![before.clone(), after.clone()], held: false, turns: 0, clicked: Instant::now(), refused: 0 });
        return None;
    }
    let last = last.as_mut()?;
    let at = last.at;
    let count = last.looks.len();
    // Next, Print or plus can flash or turn grey and look as before, while the page has moved on.
    let back = returned(&last.looks[count - 2], &last.looks[count - 1], after, at)
        && still(&last.looks[count - 2], after, at);
    last.looks.push(after.clone());
    if last.looks.len() > 3 {
        last.looks.remove(0);
    }
    (last.clicked, last.refused) = (Instant::now(), 0);
    last.turns = if back { last.turns + 1 } else { 0 };
    back.then(|| format!("{FLIPPED} {}", if last.turns % 2 == 1 { AS_BEFORE } else { AS_CLICKED }))
}

/// Whether the last click was on the same thing and changed nothing but that: a star, a heart, a
/// tick. Says so once; the model may insist, but not go round and round.
pub(super) fn done_already(name: Option<&str>, at: (i32, i32), listed: bool, now: &Observation) -> Option<&'static str> {
    /// A next round of a game or a new page has the same button again. It is clicked for something new.
    const NEW: Duration = Duration::from_secs(3);
    let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
    let last = last.as_mut().filter(|last| same(last, name, at, listed))?;
    if last.refused > 0 && last.clicked.elapsed() >= NEW && !still(&last.looks[last.looks.len() - 1], now, last.at) {
        (last.turns, last.held) = (0, true);
        return None;
    }
    last.refused += 1;
    if last.turns >= 2 && last.turns % 2 == 0 {
        return Some(SETTLED);
    }
    if last.held || last.turns % 2 == 1 {
        return None;
    }
    let count = last.looks.len();
    last.held = only_there(&last.looks[count - 2], &last.looks[count - 1], last.at);
    last.held.then_some(DONE)
}

/// Something else was done in between.
pub(super) fn forget() {
    LAST.lock().unwrap_or_else(|p| p.into_inner()).take();
}

/// Changed at the place itself and nowhere else on the screen.
fn only_there(a: &Observation, b: &Observation, at: (i32, i32)) -> bool {
    !alike(a, b, at) && still(a, b, at)
}

/// Nothing changed away from that place.
fn still(a: &Observation, b: &Observation, at: (i32, i32)) -> bool {
    /// Every third pixel is enough, and a clock may move on.
    const STEP: usize = 3;
    const STRAY: usize = 60;
    if a.bounds != b.bounds || a.frame.dimensions() != b.frame.dimensions() || a.bounds.width == 0 {
        return false;
    }
    let scale = a.frame.width() as f32 / a.bounds.width as f32;
    let middle = (((at.0 - a.bounds.x) as f32 * scale) as i32, ((at.1 - a.bounds.y) as f32 * scale) as i32);
    let mut elsewhere = 0;
    for y in (0..a.frame.height()).step_by(STEP) {
        for x in (0..a.frame.width()).step_by(STEP) {
            if (x as i32 - middle.0).abs() <= 130 && (y as i32 - middle.1).abs() <= 45 {
                continue;
            }
            let (one, two) = (a.frame.get_pixel(x, y), b.frame.get_pixel(x, y));
            elsewhere += usize::from((0..3).any(|i| one[i].abs_diff(two[i]) > 24));
        }
    }
    elsewhere <= STRAY
}

/// Rounded edges can be painted a little differently.
const STRAY: usize = 10;

/// Whether it looks as it did two pictures ago and not as in the last one. Before the first click the
/// mouse was not on it yet, and many buttons get another edge under the mouse. That is little beside
/// what the click itself changes.
fn returned(first: &Observation, last: &Observation, now: &Observation, at: (i32, i32)) -> bool {
    let (Some(back), Some(step)) = (different(first, now, at), different(last, now, at)) else {
        return false;
    };
    step > STRAY && (back <= STRAY || back * 6 <= step)
}

fn alike(a: &Observation, b: &Observation, at: (i32, i32)) -> bool {
    different(a, b, at).is_some_and(|count| count <= STRAY)
}

/// How many points around the place look different. None: the pictures cannot be compared.
fn different(a: &Observation, b: &Observation, at: (i32, i32)) -> Option<usize> {
    /// Half the size of what is compared: a button and its text.
    const AROUND: (i32, i32) = (70, 24);
    if a.bounds != b.bounds || a.frame.dimensions() != b.frame.dimensions() || a.bounds.width == 0 {
        return None;
    }
    let scale = a.frame.width() as f32 / a.bounds.width as f32;
    let middle = (((at.0 - a.bounds.x) as f32 * scale) as i32, ((at.1 - a.bounds.y) as f32 * scale) as i32);
    let mut different = 0;
    for y in middle.1 - AROUND.1..=middle.1 + AROUND.1 {
        for x in middle.0 - AROUND.0..=middle.0 + AROUND.0 {
            if x < 0 || y < 0 || x >= a.frame.width() as i32 || y >= a.frame.height() as i32 {
                continue;
            }
            let (one, two) = (a.frame.get_pixel(x as u32, y as u32), b.frame.get_pixel(x as u32, y as u32));
            different += usize::from((0..3).any(|i| one[i].abs_diff(two[i]) > 24));
        }
    }
    Some(different)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Rect;
    use image::{Rgba, RgbaImage};

    #[test]
    fn a_star_that_goes_on_and_off_is_noticed() {
        let look = |lit: bool, count: u32| {
            let mut frame = RgbaImage::from_pixel(400, 300, Rgba([250, 250, 250, 255]));
            for (x, y) in (190..206).flat_map(|x| (140..156).map(move |y| (x, y))).filter(|_| lit) {
                frame.put_pixel(x, y, Rgba([240, 180, 20, 255]));
            }
            // A number that counts up in the same button, or not.
            for x in 0..count * 12 {
                frame.put_pixel(150 + x % 80, 150 + x / 80, Rgba([0, 0, 0, 255]));
            }
            Observation {
                observation_id: 1,
                captured_at: tokio::time::Instant::now(),
                bounds: Rect { x: 0, y: 0, width: 400, height: 300 },
                frame: std::sync::Arc::new(frame),
                monitors: vec![],
                active_window: None,
                pointer: None,
            }
        };
        let at = (200, 150);
        forget();
        assert!(flipped(Some("Star"), at, true, &look(false, 0), &look(true, 0)).is_none());
        assert!(flipped(Some("Star"), at, true, &look(true, 0), &look(false, 0)).unwrap().ends_with(AS_BEFORE));
        assert!(done_already(Some("Star"), at, true, &look(true, 0)).is_none(), "the first click may be done again");
        assert!(flipped(Some("Star"), at, true, &look(false, 0), &look(true, 0)).unwrap().ends_with(AS_CLICKED));
        // Round once is enough: from here on it stays as the first click made it.
        assert_eq!(done_already(Some("Star"), at, true, &look(true, 0)), Some(SETTLED));
        assert_eq!(done_already(Some("Star"), at, true, &look(true, 0)), Some(SETTLED));
        // A new round looks different elsewhere. Then the same button is there for something new.
        let mut round = look(true, 0);
        for (x, y) in (0..100).flat_map(|x| (0..60).map(move |y| (x, y))) {
            std::sync::Arc::make_mut(&mut round.frame).put_pixel(x, y, Rgba([0, 0, 0, 255]));
        }
        assert_eq!(done_already(Some("Star"), at, true, &round), Some(SETTLED), "too soon");
        LAST.lock().unwrap().as_mut().unwrap().clicked -= Duration::from_secs(4);
        assert_eq!(done_already(Some("Star"), at, true, &look(true, 0)), Some(SETTLED), "nothing is new");
        assert!(done_already(Some("Star"), at, true, &round).is_none());
        assert!(done_already(Some("Star"), at, true, &round).is_none());
        // Held back once, then the model is taken at its word.
        forget();
        assert!(done_already(Some("Star"), at, true, &look(true, 0)).is_none());
        flipped(Some("Star"), at, true, &look(false, 0), &look(true, 0));
        assert!(done_already(Some("Heart"), at, true, &look(true, 0)).is_none() && done_already(Some("Star"), (300, 200), true, &look(true, 0)).is_none());
        assert!(done_already(Some("Star"), (217, 151), false, &look(true, 0)).is_none(), "another place on a slider");
        assert!(done_already(Some("Star"), (217, 151), true, &look(true, 0)).is_some(), "it grew a little");
        assert!(done_already(Some("Star"), at, true, &look(true, 0)).is_none());
        // The page changed elsewhere too, as with Next or a plus button.
        forget();
        let mut turned = look(true, 0);
        for (x, y) in (0..100).flat_map(|x| (0..60).map(move |y| (x, y))) {
            std::sync::Arc::make_mut(&mut turned.frame).put_pixel(x, y, Rgba([0, 0, 0, 255]));
        }
        flipped(Some("Next"), at, true, &look(false, 0), &turned);
        assert!(done_already(Some("Next"), at, true, &look(true, 0)).is_none());
        forget();
        // The button looks as before, but the page went on.
        flipped(Some("Next"), at, true, &look(false, 0), &look(true, 0));
        let mut on = look(false, 0);
        for (x, y) in (0..100).flat_map(|x| (0..60).map(move |y| (x, y))) {
            std::sync::Arc::make_mut(&mut on.frame).put_pixel(x, y, Rgba([0, 0, 0, 255]));
        }
        assert!(flipped(Some("Next"), at, true, &look(true, 0), &on).is_none());
        forget();
        // Another control starts anew, and a counter is no switch.
        assert!(flipped(Some("+"), at, true, &look(false, 0), &look(false, 1)).is_none());
        assert!(flipped(Some("+"), at, true, &look(false, 1), &look(false, 2)).is_none());
        assert!(flipped(Some("+"), at, true, &look(false, 2), &look(false, 3)).is_none());
        forget();
        assert!(flipped(Some("+"), at, true, &look(false, 3), &look(false, 2)).is_none());
        assert!(flipped(None, at, true, &look(true, 0), &look(false, 0)).is_none());
        // A whole button that changes its colour, with an edge that appears with the mouse.
        forget();
        let button = |lit: bool, edge: bool| {
            let mut seen = look(false, 0);
            let frame = std::sync::Arc::make_mut(&mut seen.frame);
            for (x, y) in (140..260).flat_map(|x| (120..180).map(move |y| (x, y))) {
                let line = edge && (x < 142 || x > 257);
                frame.put_pixel(x, y, if line { Rgba([0, 0, 0, 255]) } else if lit { Rgba([255, 204, 51, 255]) } else { Rgba([221, 221, 221, 255]) });
            }
            seen
        };
        assert!(flipped(Some("Lamp"), at, true, &button(false, false), &button(true, true)).is_none());
        assert!(flipped(Some("Lamp"), at, true, &button(true, true), &button(false, true)).unwrap().ends_with(AS_BEFORE));
        assert!(flipped(Some("Lamp"), at, true, &button(false, true), &button(true, true)).unwrap().ends_with(AS_CLICKED));
        assert_eq!(done_already(Some("Lamp"), at, true, &button(true, true)), Some(SETTLED));
        forget();
    }
}
