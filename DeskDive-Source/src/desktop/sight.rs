//! What the user agreed to. A page may move in the background while a question is open: snow,
//! a film, a button that lights up. Until 2026-12-27 the whole window had to look exactly the same,
//! and so nine of nine answers of the user were thrown away. Now Windows is asked for the things on
//! the page. The same button at the same place, and the same words, prices, ticks and fields around
//! it, are what the user said yes to. What is drawn as a picture cannot be read.
use tokio::time::Instant;

use super::{Rect, aim::Control};

/// A button lights up or grows a little under the mouse.
const GROWS: u32 = 12;
/// Rounding of a page that is zoomed.
const ROUNDING: u32 = 4;

/// Something that can be pressed, and which one it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub name: String,
    pub place: Rect,
    /// Stays the same as long as the page keeps this very control. 0 is unknown.
    pub id: u64,
    /// It buys, pays, sends or deletes.
    pub is_final: bool,
}

impl Thing {
    pub(crate) fn of(control: &Control, id: u64) -> Self {
        Self { name: control.name.clone(), place: control.bounds, id, is_final: control.is_final() }
    }

    /// The same name at the same place. Two rows of a list may both have a "Delete".
    pub(crate) fn stays(&self, now: &Self) -> bool {
        let ((x, y), (a, b)) = (super::aim::center(&self.place), super::aim::center(&now.place));
        self.name == now.name && x.abs_diff(a) <= GROWS && y.abs_diff(b) <= GROWS
    }

    /// The very same control, as far as the program tells.
    pub(crate) fn is(&self, now: &Self) -> bool {
        self.stays(now) && (self.id == 0 || now.id == 0 || self.id == now.id)
    }
}

/// One thing on the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub kind: i32,
    pub words: String,
    /// Stands for what is written or chosen in it. The text itself is not kept.
    pub value: u64,
    /// Ticked, switched on or selected.
    pub on: Option<i32>,
    /// Where a slider stands.
    pub level: Option<f64>,
    /// Its upper left corner.
    pub at: (i32, i32),
}

/// The window in front, as far as Windows can read it.
#[derive(Clone, Debug)]
pub struct Sight {
    pub window: u64,
    pub taken: Instant,
    pub parts: Vec<Part>,
    /// What is at the places that the step uses.
    pub under: Vec<Option<Thing>>,
    /// What the keys go to.
    pub keyboard: Option<Thing>,
}

/// Who is asked for the names on the screen, for messages.
pub(crate) const SYSTEM: &str = if cfg!(windows) { "Windows" } else { "the system" };

/// Why this is not what the user agreed to any more, or nothing. No words of the page are told.
pub(crate) fn differs(before: &Sight, now: &Sight, keys: bool) -> Option<String> {
    if before.window != now.window {
        return Some("another window is in front".into());
    }
    if keys {
        if !before.keyboard.as_ref().zip(now.keyboard.as_ref()).is_some_and(|(a, b)| a.is(b)) {
            return Some(format!("the keyboard is somewhere else, or {SYSTEM} does not say where"));
        }
    } else {
        if before.under.is_empty() || before.under.len() != now.under.len() {
            return Some(format!("{SYSTEM} does not say what is there"));
        }
        for pair in before.under.iter().zip(&now.under) {
            match pair {
                (Some(a), Some(b)) if a.stays(b) => {}
                (Some(_), Some(_)) => return Some("the button is another one, or it has moved".into()),
                _ => return Some(format!("{SYSTEM} does not name what is there")),
            }
        }
    }
    if !before.parts.iter().any(|part| part.words.chars().any(char::is_alphanumeric)) {
        return Some(format!("{SYSTEM} cannot read the words on this page"));
    }
    let passed = now.taken.saturating_duration_since(before.taken).as_secs_f64();
    let other = before.parts.iter().zip(&now.parts).filter(|(a, b)| !a.stays(b, passed)).count();
    let more = before.parts.len().abs_diff(now.parts.len());
    (other + more > 0).then(|| {
        format!("the words, prices, ticks or fields on the page are not the same ({} then, {} now, {other} different)", before.parts.len(), now.parts.len())
    })
}

impl Part {
    fn stays(&self, now: &Self, passed: f64) -> bool {
        let level = match (self.level, now.level) {
            // A film tells how many seconds of it have passed.
            (Some(a), Some(b)) => (a - b).abs() < 1e-6 || ((a - b).abs() - passed).abs() <= EARLIER,
            (None, None) => true,
            _ => false,
        };
        level
            && (self.kind, self.value, self.on) == (now.kind, now.value, now.on)
            && self.at.0.abs_diff(now.at.0) <= ROUNDING
            && self.at.1.abs_diff(now.at.1) <= ROUNDING
            && runs_on(&self.words, &now.words, passed)
    }
}

/// A clock may be read a little earlier or later than the page.
const EARLIER: f64 = 2.0;

/// The same words, but for clocks that went on: "0:31 / 2:00" and "0:37 / 2:00" six seconds later.
/// A price or an appointment does not change by just as much as the time that has passed.
fn runs_on(before: &str, now: &str, passed: f64) -> bool {
    if before == now {
        return true;
    }
    let (a, b): (Vec<&str>, Vec<&str>) = (before.split_whitespace().collect(), now.split_whitespace().collect());
    a.len() == b.len()
        && a.iter().zip(&b).all(|(a, b)| {
            a == b || clock(a).zip(clock(b)).is_some_and(|(a, b)| (f64::from(a.abs_diff(b)) - passed).abs() <= EARLIER)
        })
}

/// "1:02:05" in seconds.
fn clock(word: &str) -> Option<u32> {
    let word = word.trim_matches(|c: char| !c.is_ascii_digit());
    let mut parts = word.split(':');
    let mut all = parts.next().filter(|first| (1..=2).contains(&first.len()))?.parse::<u32>().ok()?;
    let mut more = 0;
    for part in parts {
        all = all * 60 + part.parse::<u32>().ok().filter(|n| part.len() == 2 && *n < 60)?;
        more += 1;
    }
    (1..=2).contains(&more).then_some(all)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn thing(name: &str, x: i32, y: i32, id: u64) -> Thing {
        Thing { name: name.into(), place: Rect { x, y, width: 200, height: 40 }, id, is_final: true }
    }

    fn part(words: &str, y: i32) -> Part {
        Part { words: words.into(), at: (100, y), ..Part::default() }
    }

    fn page(words: &[&str], under: Thing) -> Sight {
        Sight {
            window: 7,
            taken: Instant::now(),
            parts: words.iter().enumerate().map(|(i, words)| part(words, 100 + 40 * i as i32)).collect(),
            under: vec![Some(under)],
            keyboard: Some(thing("Message", 100, 600, 9)),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_same_button_among_the_same_words_is_what_was_agreed_to() {
        let words = ["Basket", "Snow globe", "Total $20.00"];
        let before = page(&words, thing("Buy now", 300, 400, 3));
        tokio::time::advance(Duration::from_secs(6)).await;
        assert_eq!(differs(&before, &page(&words, thing("Buy now", 303, 398, 3)), false), None);
        // The page may build its list anew. The last look before the press sees which one it is.
        assert_eq!(differs(&before, &page(&words, thing("Buy now", 300, 400, 4)), false), None);
        for now in [
            page(&["Basket", "Snow globe", "Total $200.00"], thing("Buy now", 300, 400, 3)),
            page(&["Basket", "Snow globe", "Total $20.00", "Shipping $9.00"], thing("Buy now", 300, 400, 3)),
            page(&["Basket", "Total $20.00"], thing("Buy now", 300, 400, 3)),
            // Two rows have changed places.
            page(&["Basket", "Total $20.00", "Snow globe"], thing("Buy now", 300, 400, 3)),
            page(&words, thing("Buy 3", 300, 400, 3)),
            page(&words, thing("Buy now", 300, 440, 3)),
            Sight { window: 8, ..page(&words, thing("Buy now", 300, 400, 3)) },
            Sight { under: vec![None], ..page(&words, thing("Buy now", 300, 400, 3)) },
            Sight { under: vec![], ..page(&words, thing("Buy now", 300, 400, 3)) },
        ] {
            assert!(differs(&before, &now, false).is_some(), "{now:?}");
        }
        // What is written in a field, ticked or chosen counts as well.
        for change in [
            |part: &mut Part| part.value = 5,
            |part: &mut Part| part.on = Some(1),
            |part: &mut Part| part.level = Some(3.0),
            |part: &mut Part| part.kind = 5,
            |part: &mut Part| part.at.1 += 20,
        ] {
            let mut now = page(&words, thing("Buy now", 300, 400, 3));
            change(&mut now.parts[1]);
            assert!(differs(&before, &now, false).is_some());
        }
        // Nothing can be read: that is no proof.
        let nothing = page(&["", "\u{2022}"], thing("Buy now", 300, 400, 3));
        assert!(differs(&nothing, &nothing, false).is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn keys_need_the_keyboard_at_the_same_place() {
        let before = page(&["Dear Mira"], thing("Send", 300, 400, 3));
        let mut now = before.clone();
        now.under = vec![];
        assert_eq!(differs(&before, &now, true), None);
        now.keyboard = Some(thing("Message", 100, 600, 10));
        assert!(differs(&before, &now, true).is_some());
        now.keyboard = None;
        assert!(differs(&now, &now, true).is_some());
    }

    #[test]
    fn a_clock_goes_on_and_a_price_does_not() {
        for (before, now, passed) in [
            ("0:31 / 2:00", "0:37 / 2:00", 6.0),
            ("Your place is kept for 09:41", "Your place is kept for 09:33", 7.2),
            ("1:59:58", "2:00:04", 5.0),
            ("Total $20.00", "Total $20.00", 60.0),
        ] {
            assert!(runs_on(before, now, passed), "{before} {now}");
        }
        for (before, now, passed) in [
            ("Total $20.00", "Total $26.00", 6.0),
            ("Room for 10:30", "Room for 11:30", 6.0),
            ("Room for 10:30", "Room for 10:45", 6.0),
            ("Room for 10:30", "Flat for 10:36", 6.0),
            ("6 left", "12 left", 6.0),
            ("2:1 odds", "2:7 odds", 6.0),
            ("0:31", "0:37 now", 6.0),
        ] {
            assert!(!runs_on(before, now, passed), "{before} {now}");
        }
    }
}
