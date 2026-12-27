//! A click that changed nothing, and the model's next click on the same control. Some buttons do
//! not react to a mouse that is moved by a program. The second time Windows presses them itself.
//! It is never done unasked: the first click may have worked without showing it.
use std::{sync::Mutex, time::Duration};

use tokio::time::Instant;

const REMEMBERED: Duration = Duration::from_secs(30);
/// The model points at the same control a little differently each time.
const NEAR: i32 = 40;

static LAST: Mutex<Option<(String, (i32, i32), Instant)>> = Mutex::new(None);

fn last() -> std::sync::MutexGuard<'static, Option<(String, (i32, i32), Instant)>> {
    LAST.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// After every step: the name of what was clicked, if nothing at all changed.
pub(super) fn clicked(name: Option<&str>, at: Option<(i32, i32)>) {
    *last() = name.filter(|name| !name.trim().is_empty()).zip(at).map(|(name, at)| (name.into(), at, Instant::now()));
}

/// The place of the last click, if it changed something and nothing else was done since.
static WORKED: Mutex<Option<(i32, i32)>> = Mutex::new(None);

pub(super) const DONE: &str = "Nothing changed this time. The same place was clicked right before, and that click did change something here. So it is probably selected or done already, even if only a light background shows it. Do not click it again. Look closely, with a zoom if needed, and go on with the next step";

/// A control of the list was clicked and looks the same as before.
pub(super) const HIT: &str = "The click did go to what you chose, so it may be selected or active already. Then do not click it again, go on with the next step. ";

/// Whether this click only repeated one that had worked. After every step.
pub(super) fn repeated(at: Option<(i32, i32)>, still: bool) -> bool {
    const SAME: i32 = 12;
    let mut worked = WORKED.lock().unwrap_or_else(|broken| broken.into_inner());
    let again = still && at.zip(*worked).is_some_and(|(p, q)| (p.0 - q.0).abs() <= SAME && (p.1 - q.1).abs() <= SAME);
    if !again {
        *worked = at.filter(|_| !still);
    }
    again
}

/// Places without a control that were clicked in vain, and how often, since the screen last changed.
static DEAD: Mutex<Vec<((i32, i32), u32)>> = Mutex::new(Vec::new());

/// After every step: a click on something that no list names, and whether the screen stayed as it
/// was. On 2026-12-27 a model wanted to look something up and clicked a line of text beside a page
/// sixty times. "No effect" was said each time, and named what it could click instead.
pub(super) fn nothing_there(at: Option<(i32, i32)>, still: bool) -> Option<String> {
    const TOLD: u32 = 3;
    let mut dead = DEAD.lock().unwrap_or_else(|broken| broken.into_inner());
    if !still {
        dead.clear();
        return None;
    }
    let at = at?;
    let near = |place: &(i32, i32)| (place.0 - at.0).abs() <= NEAR && (place.1 - at.1).abs() <= NEAR;
    let place = dead.iter().position(|(place, _)| near(place)).unwrap_or_else(|| {
        dead.push((at, 0));
        dead.len() - 1
    });
    dead[place].1 += 1;
    let times = dead[place].1;
    (times >= TOLD).then(|| {
        crate::diary::note(format!("{times} clicks at the same place, which is no control, changed nothing. Told the AI to go another way."));
        format!("This place was clicked {times} times and nothing on the screen changed. It is only text or a picture here, or it is locked, and one more click will not change that. Do not click there again, also not a little beside it. If you wanted to look something up there, it cannot be reached this way: use a control of the list, such as Back or a tab, or go on with what is on the screen and what you know already.")
    })
}

/// The last key and how often in a row it changed nothing at all.
static IDLE: Mutex<Option<(String, u32)>> = Mutex::new(None);

/// These do something that nobody sees.
const UNSEEN: &[&str] = &["volume", "mute", "media", "play", "brightness"];

/// After every step: the key that was pressed, if it was one, and whether the screen stayed as it
/// was. A click without effect is reported, but a key seemed to work: on 2026-12-27 a model went
/// back with Alt+Left 27 times on a page that had nothing to go back to.
pub(super) fn pressed(chord: Option<&[String]>, still: bool) -> Option<String> {
    const TOLD: u32 = 3;
    let mut idle = IDLE.lock().unwrap_or_else(|broken| broken.into_inner());
    let key = chord.map(|chord| chord.join("+")).filter(|key| still && !UNSEEN.iter().any(|word| key.to_ascii_lowercase().contains(word)));
    let Some(key) = key else {
        *idle = None;
        return None;
    };
    let times = idle.as_ref().filter(|(before, _)| before.eq_ignore_ascii_case(&key)).map_or(1, |(_, times)| times + 1);
    *idle = Some((key.clone(), times));
    (times >= TOLD).then(|| {
        crate::diary::note(format!("The same key changed nothing {times} times in a row. Told the AI to go another way."));
        format!("{key} was pressed {times} times in a row and changed nothing on the screen. It has no effect here, so do not press it again. Take another way. If something you wanted cannot be reached, go on with the rest of the task and say at the end what was not possible.")
    })
}

/// Another turn begins: a click at the same place is a new one.
pub(super) fn begins() {
    DEAD.lock().unwrap_or_else(|broken| broken.into_inner()).clear();
    *IDLE.lock().unwrap_or_else(|broken| broken.into_inner()) = None;
    *WORKED.lock().unwrap_or_else(|broken| broken.into_inner()) = None;
}

pub(super) fn forget() {
    *last() = None;
    begins();
}

pub(super) fn wanted(name: Option<&str>, at: Option<(i32, i32)>) -> bool {
    let last = last();
    let (Some((before, was, when)), Some(name), Some(at)) = (last.as_ref(), name, at) else { return false };
    same((before, *was), (name, at)) && when.elapsed() < REMEMBERED
}

fn same((a, p): (&str, (i32, i32)), (b, q): (&str, (i32, i32))) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim()) && (p.0 - q.0).abs() <= NEAR && (p.1 - q.1).abs() <= NEAR
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_that_changes_nothing_is_reported_the_third_time() {
        let key = |text: &str| text.split('+').map(str::to_owned).collect::<Vec<_>>();
        let (back, down) = (key("Alt+Left"), key("PageDown"));
        assert!(pressed(Some(&back), true).is_none() && pressed(Some(&back), true).is_none());
        let text = pressed(Some(&back), true).unwrap();
        assert!(text.starts_with("Alt+Left was pressed 3 times"), "{text}");
        assert!(pressed(Some(&back), true).unwrap().contains("4 times"));
        // Something moved, another key, or a step that is no key.
        assert!(pressed(Some(&back), false).is_none() && pressed(Some(&back), true).is_none());
        assert!(pressed(Some(&down), true).is_none() && pressed(Some(&back), true).is_none());
        assert!(pressed(None, true).is_none() && pressed(Some(&back), true).is_none() && pressed(Some(&back), true).is_none());
        // Nobody sees that it gets louder.
        assert!((0..5).all(|_| pressed(Some(&key("VolumeUp")), true).is_none()));
    }

    #[test]
    fn a_place_where_nothing_can_be_clicked_is_named_the_third_time() {
        let click = |x, y| nothing_there(Some((x, y)), true);
        assert!(nothing_there(None, false).is_none());
        assert!(click(200, 300).is_none() && click(210, 295).is_none());
        // A key in between that changed nothing, and another place, do not start it again.
        assert!(nothing_there(None, true).is_none() && click(200, 500).is_none());
        assert!(click(195, 310).unwrap().starts_with("This place was clicked 3 times"));
        assert!(click(200, 300).unwrap().contains("4 times"));
        // Something changed: it may work now.
        assert!(nothing_there(None, false).is_none() && click(200, 300).is_none());
        begins();
    }

    #[test]
    fn a_click_that_only_repeats_one_that_worked_is_known() {
        assert!(!repeated(Some((100, 100)), false));
        assert!(repeated(Some((104, 98)), true));
        assert!(repeated(Some((100, 100)), true), "and once more");
        assert!(!repeated(Some((100, 160)), true), "another row that does nothing");
        assert!(!repeated(Some((100, 160)), true));
        assert!(!repeated(Some((100, 100)), false));
        assert!(!repeated(None, false), "a key in between");
        assert!(!repeated(Some((100, 100)), true));
    }

    #[test]
    fn only_the_same_control_counts() {
        assert!(same(("Next", (100, 100)), ("next ", (110, 95))));
        assert!(!same(("Next", (100, 100)), ("Close", (100, 100))));
        assert!(!same(("Next", (100, 100)), ("Next", (100, 300))));
    }
}
