//! What was asked before in this session. Every request that follows a finished or interrupted one
//! starts a new conversation with the model, so without this "go on" or "it is the yellow one"
//! refers to nothing.
use crate::pace::carries_on;
use std::{collections::VecDeque, fmt::Write};

const MAX: usize = 8;
/// The end of an answer is kept: that is where a question to the user stands.
const ANSWER: usize = 600;

struct Asked {
    text: String,
    answer: String,
    open: bool,
    /// The user opened it for editing: the next request takes its place.
    editing: bool,
    /// It does not add to or correct one that was still going on.
    alone: bool,
}

#[derive(Default)]
pub(super) struct Earlier {
    asked: VecDeque<Asked>,
    /// The last turn came to its end, so the model still has all of it. An interrupted one is
    /// taken out of the conversation, with everything that was said along with it.
    ended: bool,
    told: bool,
}

impl Earlier {
    /// Returns whether this is something new, not the same task going on.
    pub fn ask(&mut self, text: &str) -> bool {
        let text = text.trim();
        self.told = std::mem::take(&mut self.ended) && carries_on(text);
        let last = self.asked.back_mut();
        if carries_on(text) {
            if let Some(last) = last {
                last.open = true;
                last.editing = false;
            }
            return false;
        }
        // Edited, or the rest of a sentence that was cut at a pause.
        if last.is_some_and(|last| last.open && (last.editing || text.starts_with(&last.text))) {
            self.asked.pop_back();
        }
        let alone = self.asked.iter().all(|asked| !asked.open);
        if self.asked.len() == MAX {
            // An unfinished first request is the task that the later ones are about.
            let at = self.asked.iter().position(|asked| !asked.open).unwrap_or(1);
            self.asked.remove(at);
        }
        self.asked.push_back(Asked {
            text: text.into(),
            answer: String::new(),
            open: true,
            editing: false,
            alone,
        });
        true
    }

    pub fn answered(&mut self, more: &str) {
        let Some(last) = self.asked.back_mut() else {
            return;
        };
        last.answer.push_str(more);
        if last.answer.len() > 8 * ANSWER {
            last.answer = tail(&last.answer).into();
        }
    }

    /// The task that is going on, when its words say all of it.
    pub fn task(&self) -> Option<&str> {
        let last = self.asked.back().filter(|last| last.alone)?;
        Some(&last.text)
    }

    /// The model said that it is waiting for the user or has more to do.
    pub fn waiting(&self) -> bool {
        let answer = self.asked.back().map_or("", |last| &last.answer);
        answer.contains("NEEDS_INPUT") || answer.contains("CONTINUE_TASK")
    }

    pub fn edit(&mut self) {
        if let Some(last) = self.asked.back_mut() {
            last.editing = true;
        }
    }

    /// The request goes on with a turn that the model still knows word for word.
    pub fn told(&self) -> bool {
        self.told
    }

    pub fn finished(&mut self) {
        self.ended = true;
        for asked in &mut self.asked {
            asked.open = false;
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// What a new conversation has to know before it handles `now`, which was asked last.
    pub fn note(&self, now: &str) -> String {
        let on = carries_on(now);
        let count = self.asked.len().saturating_sub(usize::from(!on));
        if count == 0 {
            return String::new();
        }
        let mut note = String::from("(Earlier in this session the user asked, oldest first:");
        let mut open = false;
        for (i, asked) in self.asked.iter().take(count).enumerate() {
            let _ = write!(note, "\n{}. {}", i + 1, asked.text);
            let answer = tail(asked.answer.trim());
            if !answer.is_empty() {
                let _ = write!(note, "\n   You said: \"{answer}\"");
            }
            if asked.open {
                open = true;
                note.push_str("\n   This is not finished.");
            }
        }
        note.push_str(if on {
            "\nGo on with what is not finished, from what is on the screen now. Parts of it may be done already. It is finished only when everything that was asked for is done.)"
        } else if open {
            "\nIf the new request corrects, answers or adds to what is not finished, go on with that task from what is on the screen now until everything that was asked for is done. If it asks for something else, do only that.)"
        } else {
            "\nUse this only to understand what the new request refers to. Do not do it again.)"
        });
        note
    }
}

fn tail(text: &str) -> &str {
    let from = text.len().saturating_sub(ANSWER);
    let from = (from..=text.len())
        .find(|&at| text.is_char_boundary(at))
        .unwrap_or(0);
    &text[from..]
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESUME: &str =
        "Continue the same task from where you paused. Stop if complete or blocked.";

    #[test]
    fn a_first_request_needs_no_note() {
        let mut earlier = Earlier::default();
        assert_eq!(earlier.note("continue"), "");
        earlier.ask("continue");
        earlier.answered("Nothing to continue.");
        assert_eq!(earlier.note("continue"), "");
        earlier.ask("take the quiz");
        assert_eq!(earlier.note("take the quiz"), "");
    }

    #[test]
    fn going_on_names_the_task() {
        for go_on in [RESUME, "Keep going."] {
            let mut earlier = Earlier::default();
            earlier.ask("take the quiz");
            earlier.answered("Question 1 answered.");
            earlier.ask(go_on);
            let note = earlier.note(go_on);
            assert!(note.contains("1. take the quiz\n"), "{note}");
            assert!(note.contains("not finished") && note.contains("everything that was asked"));
            assert!(!note.contains(go_on));
        }
        // It stopped too early and called itself done.
        let mut earlier = Earlier::default();
        earlier.ask("take the quiz");
        earlier.finished();
        earlier.ask("continue");
        assert!(earlier.note("continue").contains("This is not finished."));
        assert!(earlier.told());
        // Interrupted now: the model has lost that turn, so it has to hear everything again.
        earlier.ask("continue");
        assert!(!earlier.told());
        earlier.finished();
        earlier.ask("something else");
        assert!(!earlier.told());
    }

    #[test]
    fn words_during_a_task_keep_the_task() {
        let mut earlier = Earlier::default();
        earlier.ask("take the quiz");
        earlier.ask("Tweety is yellow");
        let note = earlier.note("Tweety is yellow");
        assert!(note.contains("1. take the quiz\n   This is not finished."));
        assert!(note.contains("adds to what is not finished"));
        assert!(!note.contains("yellow"));
        // Both are over once that turn ends well.
        earlier.finished();
        earlier.ask("open notepad");
        let note = earlier.note("open notepad");
        assert!(note.contains("2. Tweety is yellow") && note.contains("Do not do it again."));
        assert!(!note.contains("not finished"));
    }

    #[test]
    fn a_question_from_the_model_is_remembered() {
        let mut earlier = Earlier::default();
        earlier.ask("send the mail");
        earlier.answered(&"\u{e9}".repeat(4000));
        earlier.answered(" Which of the two addresses?");
        earlier.finished();
        earlier.ask("the first one");
        let note = earlier.note("the first one");
        assert!(note.contains("Which of the two addresses?\""));
        assert!(note.len() < 1200, "{}", note.len());
    }

    #[test]
    fn an_edited_or_completed_sentence_replaces_the_old_one() {
        let mut earlier = Earlier::default();
        earlier.ask("open the");
        earlier.ask("open the calculator");
        assert_eq!(earlier.note("open the calculator"), "");
        earlier.edit();
        earlier.ask("open notepad");
        assert_eq!(earlier.note("open notepad"), "");
        // Editing was cancelled and the task resumed.
        earlier.edit();
        earlier.ask(RESUME);
        assert!(earlier.note(RESUME).contains("1. open notepad"));
        earlier.ask("write hello");
        assert!(earlier.note("write hello").contains("1. open notepad"));
    }

    #[test]
    fn the_first_unfinished_request_stays() {
        let mut earlier = Earlier::default();
        earlier.ask("take the quiz");
        for i in 0..20 {
            earlier.ask(&format!("hint {i}"));
        }
        let note = earlier.note("hint 19");
        assert!(note.contains("1. take the quiz") && note.contains("7. hint 18"));
        assert!(!note.contains("hint 5\n"));
        earlier.clear();
        assert_eq!(earlier.note("continue"), "");
    }
}
