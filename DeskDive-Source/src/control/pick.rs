//! An entry that was typed into an open drop-down list only counts after Enter. A model often
//! leaves that out, or its group of steps ends right there. The next click then closes the list
//! without choosing anything and is lost as well. So Enter is pressed here, and one that the
//! model sends afterwards is not pressed again: on a closed list it could submit the form.
use std::sync::Mutex;

#[derive(Clone, Debug, Default, PartialEq)]
enum List {
    #[default]
    None,
    /// Clicked once, so it is open.
    Open((i32, i32)),
    /// The entry was typed and chosen.
    Chosen,
}

static LIST: Mutex<List> = Mutex::new(List::None);

fn list() -> std::sync::MutexGuard<'static, List> {
    LIST.lock().unwrap_or_else(|p| p.into_inner())
}

impl List {
    fn clicked(&mut self, at: (i32, i32), list: bool) {
        *self = match self {
            // The second click closes it again.
            Self::Open(before) if *before == at => Self::None,
            _ if list => Self::Open(at),
            _ => Self::None,
        };
    }

    /// Whether Enter has to follow this text. It only counts as chosen when that was pressed.
    fn typed(&mut self, text: &str, may: bool) -> bool {
        let open = may && matches!(self, Self::Open(_)) && !text.trim().is_empty() && !text.contains(['\n', '\r', '\t']);
        *self = Self::None;
        open
    }

    /// Whether this key was pressed already.
    fn pressed(&mut self, chord: &[String]) -> bool {
        let done = *self == Self::Chosen && matches!(chord, [key] if key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return"));
        *self = Self::None;
        done
    }
}

/// `list`: one click, on a drop-down list.
pub(super) fn clicked(at: (i32, i32), list: bool) {
    self::list().clicked(at, list);
}

/// `may`: whether Enter needs no question here.
pub(super) fn typed(text: &str, may: bool) -> bool {
    list().typed(text, may)
}

/// Enter was pressed into the open list.
pub(super) fn chosen() {
    *list() = List::Chosen;
}

pub(super) fn pressed(chord: &[String]) -> bool {
    list().pressed(chord)
}

pub(super) fn forget() {
    *list() = List::None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_follows_an_entry_and_is_pressed_once() {
        let (enter, tab) = (vec!["Enter".to_owned()], vec!["Tab".to_owned()]);
        let mut list = List::None;
        // Text elsewhere, and Enter after it, stay as they are.
        list.clicked((90, 40), false);
        assert!(!list.typed("Call", true) && !list.pressed(&enter));
        list.clicked((90, 80), true);
        assert!(list.typed("30 minutes", true));
        list = List::Chosen;
        assert!(list.pressed(&enter) && !list.pressed(&enter));
        // The list had closed by itself, so nothing was pressed. The Enter of the model counts.
        list.clicked((90, 80), true);
        assert!(list.typed("30 minutes", true) && !list.pressed(&enter));
        // Where Enter is asked for, it is left to the model and the question.
        list.clicked((90, 80), true);
        assert!(!list.typed("30 minutes", false) && !list.pressed(&enter));
        // Something else came in between.
        list.clicked((90, 80), true);
        assert!(list.typed("30 minutes", true));
        list = List::Chosen;
        list.clicked((90, 40), false);
        assert!(!list.typed("Room 4", true) && !list.pressed(&enter));
        // Closed by a second click, or left with a key.
        list.clicked((90, 80), true);
        list.clicked((90, 80), true);
        assert!(!list.typed("Wed", true));
        list.clicked((90, 80), true);
        assert!(!list.pressed(&tab) && !list.typed("Wed", true));
        // The text brings its own Enter.
        list.clicked((90, 80), true);
        assert!(!list.typed("Wed\n", true) && !list.pressed(&enter));
    }
}
