//! What one click only selects: icons on the desktop and files in File Explorer. Everything else
//! on a screen opens with one click, so models forget the second one.
use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use super::aim::{self, Control};

pub(crate) const SELECTED: &str = "One click only selects this icon or file, it does not open it. To open it, click it with count 2.";
pub(crate) const OPENED: &str = "It was double-clicked. A program or folder can take a few seconds to appear, so wait and look again before you open it once more.";

/// Two single clicks on the same icon within this time mean that it should open.
const SOON: Duration = Duration::from_secs(60);

static LAST: Mutex<Option<(Control, Instant)>> = Mutex::new(None);
static DOUBLED: AtomicBool = AtomicBool::new(false);
static HANDLED: AtomicBool = AtomicBool::new(false);

/// The request of a new task. In one that moves or renames files, a click without a count selects.
pub(crate) fn task(text: &str) {
    HANDLED.store(handles(text), Ordering::Relaxed);
}

pub(crate) fn handled() -> bool {
    HANDLED.load(Ordering::Relaxed)
}

fn handles(text: &str) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| ["rename", "move", "copy", "delete", "select", "drag", "cut"].contains(&word))
}

#[cfg(test)]
#[test]
fn a_task_about_files_is_told_from_one_that_opens_them() {
    assert!(handles("Rename draft.txt, then MOVE old.txt into it"));
    for text in ["Open the Movies folder", "open the Recycle Bin", "Play the selected song"] {
        assert!(!handles(text), "{text}");
    }
}

/// The icon or file at this place. Its name may be a control of its own inside it.
pub(crate) fn under(at: (i32, i32), controls: &[Control]) -> Option<&Control> {
    controls.iter().find(|control| control.opens && aim::contains(&control.bounds, at))
}

/// Remembers a single click. True when the click before it was on the same icon and did not open it.
pub(crate) fn again(icon: &Control) -> bool {
    let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
    let again = last.take().is_some_and(|(other, at)| other == *icon && at.elapsed() < SOON);
    if again {
        DOUBLED.store(true, Ordering::Relaxed);
    } else {
        *last = Some((icon.clone(), Instant::now()));
    }
    again
}

/// Something else was done in between.
pub(crate) fn done() {
    LAST.lock().unwrap_or_else(|p| p.into_inner()).take();
}

/// A new task begins.
pub fn forget() {
    done();
    DOUBLED.store(false, Ordering::Relaxed);
}

/// Whether the last single click was made a double click. For the report of the step.
pub(crate) fn doubled() -> bool {
    DOUBLED.swap(false, Ordering::Relaxed)
}
