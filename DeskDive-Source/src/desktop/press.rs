//! Presses a control without the mouse, through the accessibility service, when a click on it did not show.
//!
//! The mouse stays first: many menus on web pages only answer to a real one, and some programs say
//! yes to such a press and do nothing. Only when a click brought no change where it was and the model
//! chooses the same control again is it pressed this way. The press happens in the place of the mouse
//! button, so everything that guards a click guards this too.

use std::{
    collections::HashSet,
    sync::{Mutex, MutexGuard},
};

#[derive(Default)]
struct State {
    /// Controls that can be pressed this way, by the newest reading.
    able: HashSet<u64>,
    /// The control whose click did nothing.
    missed: Option<u64>,
    /// The control that the next press of the mouse button is for.
    armed: Option<u64>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(change: impl FnOnce(&mut State) -> T) -> T {
    let mut state: MutexGuard<'_, Option<State>> = STATE.lock().unwrap_or_else(|p| p.into_inner());
    change(state.get_or_insert_default())
}

/// The names of actions that mean the same as a click.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn is_press(action: &str) -> bool {
    ["click", "press", "jump", "activate", "check", "uncheck", "toggle", "select"]
        .contains(&action.trim().to_lowercase().as_str())
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn read(able: HashSet<u64>) {
    with(|state| state.able = able);
}

/// Before a left click on this control. True: it will be pressed directly.
pub(crate) fn arm(id: Option<u64>) -> bool {
    with(|state| {
        state.armed = id.filter(|id| state.missed == Some(*id) && state.able.contains(id));
        // Once only. After that the mouse has its turn again.
        state.missed = None;
        state.armed.is_some()
    })
}

/// The click is over, however it went.
pub(crate) fn disarm() {
    with(|state| state.armed = None);
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn take() -> Option<u64> {
    with(|state| state.armed.take())
}

/// A click with the mouse changed nothing that belongs to it. True: choosing this control again presses it directly.
pub(crate) fn missed(id: Option<u64>) -> bool {
    with(|state| {
        state.missed = id.filter(|id| state.able.contains(id));
        state.missed.is_some()
    })
}

#[test]
fn only_a_second_try_on_the_same_control_is_pressed_directly_and_only_once() {
    read([7, 9].into());
    assert!(!arm(Some(7)), "the mouse is first");
    assert!(!missed(Some(5)), "cannot be pressed");
    assert!(missed(Some(7)));
    assert!(!arm(Some(9)), "another control");
    assert!(!arm(Some(7)), "something else was clicked in between");
    assert!(missed(Some(7)) && arm(Some(7)));
    assert_eq!((take(), take()), (Some(7), None));
    assert!(!arm(Some(7)), "then the mouse again");
    assert!(missed(Some(7)) && arm(Some(7)));
    disarm();
    assert_eq!(take(), None);
    assert!(!missed(None) && !arm(None));
    assert!(is_press("Press") && is_press("jump") && !is_press("showContextMenu") && !is_press("doDefault") && !is_press(""));
}
