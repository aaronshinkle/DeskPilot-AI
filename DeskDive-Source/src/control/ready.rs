//! Notices a second click where the first one was enough. A text field that has the cursor looks the
//! same after another click, so a model that expects to see something clicks again and again. And
//! a play button pressed twice is a pause button.
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use super::settle::moved;
use crate::desktop::Observation;

pub(super) const FIELD: &str = "Not clicked again. Your last click was on this text field, so it has the cursor. A field that is ready looks the same after another click. Type now with text. To replace what is in it, press Ctrl+A first, then type.";
pub(super) const PLAYING: &str = "Not clicked. You pressed play a moment ago, and pressing it again pauses. A pause sign, a moving bar or a running time means that it plays: then this part is done. Only if the newest picture shows that nothing plays, send the click again.";
pub(super) const SLIDE_NOW: &str = "The click was on the handle of a slider. It has the focus now, even if it looks as before. Now send type_text with the wanted value, such as 65: it is set exactly. Do not click it again.";
pub(super) const SLIDE: &str = "You clicked this slider twice, and it was ready after the first click. Clicking does not set it. Send only type_text now, with the wanted value, such as 65: it is set exactly.";
pub(super) const LOCKED: &str = "Nothing happened: this control is switched off by the page (disabled). Clicking it again, exactly in its middle or with the keyboard will not help. Do first what the page waits for: scroll the box with the rules or terms above it to its very end, fill what is empty, tick what is required, or wait.";
pub(super) const TYPE_NOW: &str = "The click was on a text field. It has the cursor now, even if it looks as before: type next, do not click it again.";

/// More than this share of the screen looks different: it may be another page by now.
const SAME: f32 = 0.04;
/// So long after a click on play, the next one is most likely meant to make sure.
const PLAYS: Duration = Duration::from_secs(25);

struct Field<T> {
    at: (i32, i32),
    after: T,
}

struct Ready<T> {
    field: Option<Field<T>>,
    played: Option<Instant>,
}

static READY: Mutex<Ready<Observation>> = Mutex::new(Ready { field: None, played: None });

fn plays(name: Option<&str>) -> bool {
    name.is_some_and(|name| {
        let name = name.to_lowercase();
        let mut words = name.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
        words.clone().count() <= 6 && words.any(|word| word == "play") && !name.contains("play store")
    })
}

impl<T> Ready<T> {
    fn again(&mut self, name: Option<&str>, at: (i32, i32), now: Instant, same: impl Fn(&T) -> bool) -> Option<&'static str> {
        if let Some(field) = &self.field
            && (field.at.0 - at.0).abs() < 60
            && (field.at.1 - at.1).abs() < 5
            && same(&field.after)
        {
            return Some(FIELD);
        }
        // Said once: the model may insist.
        if plays(name) && self.played.take().is_some_and(|then| now.duration_since(then) < PLAYS) {
            return Some(PLAYING);
        }
        None
    }

    fn clicked(&mut self, name: Option<&str>, at: (i32, i32), field: bool, after: T, now: Instant) {
        self.field = field.then_some(Field { at, after });
        if plays(name) {
            self.played = Some(now);
        }
    }
}

fn state() -> std::sync::MutexGuard<'static, Ready<Observation>> {
    READY.lock().unwrap_or_else(|p| p.into_inner())
}

/// Before a single click: why it is not needed.
pub(super) fn again(name: Option<&str>, at: (i32, i32), before: &Observation) -> Option<&'static str> {
    state().again(name, at, Instant::now(), |after| moved(after, before) < SAME)
}

/// After a single click.
pub(super) fn clicked(name: Option<&str>, at: (i32, i32), field: bool, after: &Observation) {
    state().clicked(name, at, field, after.clone(), Instant::now());
}

/// Something was typed or pressed. The cursor may be anywhere now.
pub(super) fn typed() {
    state().field = None;
}

pub(super) fn forget() {
    let mut state = state();
    state.field = None;
    state.played = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_that_has_the_cursor_is_not_clicked_again() {
        let now = Instant::now();
        let mut ready = Ready { field: None, played: None };
        let same = |page: &u8| *page == 1;
        assert_eq!(ready.again(Some("Search"), (500, 300), now, same), None);
        ready.clicked(Some("Search"), (500, 300), true, 1, now);
        for _ in 0..12 {
            assert_eq!(ready.again(Some("Search"), (510, 301), now, same), Some(FIELD));
        }
        // Another field, or another page in the same place.
        assert_eq!(ready.again(Some("Zip"), (500, 340), now, same), None);
        assert_eq!(ready.again(Some("Search"), (500, 300), now, |page| *page == 2), None);
        // A click on something else takes the cursor away.
        ready.clicked(Some("Close"), (900, 100), false, 1, now);
        assert_eq!(ready.again(Some("Search"), (500, 300), now, same), None);
    }

    #[test]
    fn play_is_not_pressed_again_right_away() {
        let now = Instant::now();
        let mut ready = Ready::<u8> { field: None, played: None };
        ready.clicked(Some("audio play button"), (500, 300), false, 1, now);
        // It scrolled in between, and the button has another name in the list.
        assert_eq!(ready.again(Some("Play/Pause"), (500, 700), now, |_| true), Some(PLAYING));
        assert_eq!(ready.again(Some("Play/Pause"), (500, 700), now, |_| true), None);
        ready.clicked(Some("Play"), (500, 300), false, 1, now);
        assert_eq!(ready.again(Some("Pause"), (500, 300), now, |_| true), None);
        assert_eq!(ready.again(Some("Play"), (500, 300), now + PLAYS, |_| true), None);
        assert!(!plays(Some("Display settings")) && !plays(Some("Google Play Store")) && !plays(None));
    }
}
