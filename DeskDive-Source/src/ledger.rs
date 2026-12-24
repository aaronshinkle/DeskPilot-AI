//! What a task has done and found out so far, in short lines. Only the newest picture stays with
//! the model, and after a pause it starts anew: without this it guesses what it saw or repeats what
//! it did. The idea of a short record in place of the whole history is from NVIDIA's NOCA.
use std::{collections::VecDeque, sync::Mutex};

/// The last steps are the ones a task can be picked up from.
const STEPS: usize = 40;
const NOTES: usize = 40;
const NOTE: usize = 300;

#[derive(Default)]
struct Ledger {
    steps: VecDeque<String>,
    dropped: usize,
    notes: VecDeque<String>,
}

static LEDGER: Mutex<Option<Ledger>> = Mutex::new(None);

fn with<T>(change: impl FnOnce(&mut Ledger) -> T) -> T {
    let mut ledger = LEDGER.lock().unwrap_or_else(|p| p.into_inner());
    change(ledger.get_or_insert_default())
}

/// A new task begins. "Continue" is not one.
pub fn start() {
    with(|ledger| *ledger = Ledger::default());
    crate::desktop::seen::start();
}

/// What the model wants to keep. Not written to the log: it may be a code or a name.
pub(crate) fn note(text: &str) {
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(NOTE).collect();
    if text.is_empty() {
        return;
    }
    let fresh = with(|ledger| {
        if ledger.notes.contains(&text) {
            return false;
        }
        if ledger.notes.len() == NOTES {
            ledger.notes.pop_front();
        }
        ledger.notes.push_back(text);
        true
    });
    if fresh {
        crate::diary::note("The AI wrote down something it needs later.");
    }
}

/// `label` never holds typed text, only its length.
pub(crate) fn step(action: &str, label: &str, clicks: u8, worked: bool) {
    let action = match action {
        "click" if clicks > 1 => "double click",
        "wait" => return,
        action => action,
    };
    let result = if worked { "" } else { ": no effect seen" };
    let line = format!("{action} {label}").trim().to_owned() + result;
    with(|ledger| {
        if ledger.steps.len() == STEPS {
            ledger.steps.pop_front();
            ledger.dropped += 1;
        }
        ledger.steps.push_back(line);
    });
}

/// For a model that goes on with the task but no longer has the conversation about it.
pub(crate) fn text() -> String {
    with(|ledger| {
        let mut text = String::new();
        if !ledger.steps.is_empty() {
            let before = match ledger.dropped {
                0 => String::new(),
                count => format!(" ({count} earlier ones are left out)"),
            };
            text = format!("\n(Steps of this task before the break, oldest first{before}: ");
            text += &ledger.steps.iter().cloned().collect::<Vec<_>>().join("; ");
            text += ". They are history, not what the screen shows now. Do not repeat one just because it is listed.)";
        }
        if !ledger.notes.is_empty() {
            text += "\n(What you wrote down on the way: ";
            text += &ledger.notes.iter().cloned().collect::<Vec<_>>().join("; ");
            text += ")";
        }
        text
    })
}

/// Tests that look at the whole text would otherwise see each other's steps.
#[cfg(test)]
pub(crate) static ALONE: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_can_be_picked_up_from_its_steps_and_notes() {
        let _alone = ALONE.lock().unwrap_or_else(|p| p.into_inner());
        start();
        assert_eq!(text(), "");
        step("click", "Kitchen", 1, true);
        step("click", "Trip", 2, true);
        step("wait", "1.0", 1, true);
        step("scroll", "up", 1, false);
        note(" Kitchen:\n 7291 ");
        note("Kitchen: 7291");
        let all = text();
        assert!(all.contains("click Kitchen; double click Trip; scroll up: no effect seen."), "{all}");
        assert!(all.contains("on the way: Kitchen: 7291)"), "{all}");
        (0..50).for_each(|i| step("click", &format!("button {i}."), 1, true));
        let all = text();
        assert!(all.contains("(14 earlier ones are left out)") || all.contains("(13 earlier ones are left out)"), "{all}");
        assert!(!all.contains("button 9.") && all.contains("button 10.") && all.contains("button 49."), "{all}");
        start();
        assert_eq!(text(), "");
    }
}
