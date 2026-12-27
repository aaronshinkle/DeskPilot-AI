//! Notices scrolling that only goes back and forth. A model that does not find something scrolls
//! down, up and down again, and each time the page really moves, so every step looks fine.
use std::sync::Mutex;

#[derive(Default)]
struct Swing {
    down: Option<bool>,
    turns: usize,
    /// Steps in the same direction.
    run: usize,
}

static SWING: Mutex<Swing> = Mutex::new(Swing { down: None, turns: 0, run: 0 });

/// Down, up, down, up: everything in between was seen twice.
const ENOUGH: usize = 3;
/// So many steps in one direction are a long page that is read.
const READS: usize = 4;

impl Swing {
    fn step(&mut self, down: Option<bool>) -> Option<String> {
        self.turns = match (self.down, down) {
            (Some(before), Some(now)) if before != now => self.turns + 1,
            // Twice down and twice up again is the same.
            (Some(_), Some(_)) if self.run + 1 < READS => self.turns,
            _ => 0,
        };
        self.run = if self.down == down && down.is_some() { self.run + 1 } else { 1 };
        // It was told so and goes on: a careful look comes before its next step.
        if self.down != down && self.turns > ENOUGH && self.turns % 2 == 0 {
            super::stray();
        }
        self.down = down;
        (self.turns >= ENOUGH).then(|| {
            format!(
                "You turned around {} times and saw everything between these two places. Scrolling will not show anything new here, and what you did out of sight is still done. Do something else: go on with the next part of the task, use what is visible, click on the page once so that it is active, or open another page.",
                self.turns
            )
        })
    }
}

/// Every step passes here: the way of a scroll, or None for anything else.
pub(super) fn step(down: Option<bool>) -> Option<String> {
    SWING.lock().unwrap_or_else(|p| p.into_inner()).step(down)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_and_forth_is_noticed_and_reading_a_page_is_not() {
        let mut swing = Swing::default();
        let mut said = |ways: &[Option<bool>]| ways.iter().map(|&way| swing.step(way).is_some()).collect::<Vec<_>>();
        let (down, up) = (Some(true), Some(false));
        assert_eq!(said(&[down, up, down, up, down]), [false, false, false, true, true]);
        // Anything else in between starts over.
        assert_eq!(said(&[None, down, up, None, down, up]), [false; 6]);
        // Two steps each way.
        assert_eq!(said(&[None, down, down, up, up, down, down, up, up]), [false, false, false, false, false, false, false, true, true]);
        // To the end of a page and back to its start.
        assert_eq!(said(&[None, down, down, down, up, up, up, down]), [false; 8]);
    }
}
