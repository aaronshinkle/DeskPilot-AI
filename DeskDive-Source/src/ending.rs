//! Decides whether a task is really over when the model stops, or has to go on.
//!
//! Models stop too early in three ways: they mark an ordinary click as the last one, they write
//! a progress note without doing anything, or they claim to be done after passing things over.

use std::sync::atomic::{AtomicBool, Ordering};

static WHOLE_TASKS: AtomicBool = AtomicBool::new(false);

/// With `on`, a single action can no longer end a task. Only an answer can.
pub fn whole_tasks(on: bool) {
    WHOLE_TASKS.store(on, Ordering::Relaxed);
}

pub(crate) fn one_action_may_end_it() -> bool {
    !WHOLE_TASKS.load(Ordering::Relaxed)
}

static HALTED: AtomicBool = AtomicBool::new(false);

/// The user said to stop what is being done, but not to stop listening.
pub(crate) fn halt() {
    HALTED.store(true, Ordering::Release);
}

/// Whether that is why the model stopped. Asked once for each time.
pub fn halted() -> bool {
    HALTED.swap(false, Ordering::AcqRel)
}

const GO_ON: &str =
    "Continue the same unfinished task from the current screen. Stop if complete or blocked.";
// Both begin with words that `pace::carries_on` knows, so neither counts as a new request.
const CHECK: &str = "Continue the same task: check it before it ends. This is only a question, not a new round: what you did counts as done, even where the screen no longer shows it, so never repeat it. Go through the user's request part by part, in its own words, from the first item to the last, with what was to be left as it is. Write one short line for each part: what shows that it is done, either the result of a step you took or something in the newest picture. Having meant to do it shows nothing. A download or an installation that has only started is not finished, and text that came out differently than asked is not done. If a part is open or was passed over, such as a question without an answer, do only that. If you are not sure, look by scrolling, not by clicking again. Do not begin anything new: a next page, section or chapter counts only if the request covers it. An answer you already gave counts: do not look for more sources, a second opinion or details nobody asked for. If all of it is done, do nothing more and write TASK_COMPLETE below the lines. If you stopped on purpose or need the user, say NEEDS_INPUT and why.";

/// Our own words to a model that stopped. They are about what it just did, so it has to keep all of
/// that: with a summary in its place it does the task again.
pub(crate) fn goes_on(text: &str) -> bool {
    text.starts_with(GO_ON) || text.starts_with(CHECK)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum More {
    GoOn,
    Check,
}

impl More {
    pub fn text(self) -> &'static str {
        match self {
            Self::GoOn => GO_ON,
            Self::Check => CHECK,
        }
    }
}

/// Whether the request only wants to know something, so that a written answer is all of it. Anything
/// with work in it, or with several parts that could be passed over, does not count.
fn only_asks(task: &str) -> bool {
    const ASKS: [&str; 17] = [
        "what", "what's", "whats", "when", "who", "who's", "where", "why", "which", "how", "weather",
        "price", "score", "find out", "look up", "tell me", "check if",
    ];
    const WORK: [&str; 45] = [
        "all", "every", "each", "answer", "answers", "question", "questions", "quiz", "test", "module",
        "course", "lesson", "exam", "fill", "form", "write", "type", "send", "email", "reply", "post",
        "save", "copy", "paste", "download", "upload", "install", "buy", "order", "book", "play", "click",
        "delete", "move", "rename", "create", "make", "change", "set", "turn", "list", "compare", "finish",
        "complete", "then",
    ];
    let words: Vec<String> = task
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    let text = format!(" {} ", words.join(" "));
    let has = |word: &&str| text.contains(&format!(" {word} "));
    ASKS.iter().any(|word| has(word)) && !WORK.iter().any(|word| has(word))
}

/// More than "Done.": something the user can read. A score or a date is short.
fn says_something(answer: &str) -> bool {
    const EMPTY: [&str; 34] = [
        "done", "ok", "okay", "yes", "no", "i", "i've", "i'm", "have", "has", "it", "it's", "is", "are", "the", "a",
        "all", "task", "now", "complete", "completed", "finished", "everything", "answer", "found", "checked",
        "looked", "up", "your", "this", "that", "here", "successfully", "question",
    ];
    let answer = answer.replace("TASK_COMPLETE", "").to_lowercase();
    let words = || answer.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty());
    answer.trim().chars().count() >= 40
        || words().any(|word| word.starts_with(|c: char| c.is_ascii_digit()))
        || words().filter(|word| !EMPTY.contains(word)).count() >= 2
}

/// One request of the user, from its start to its real end.
#[derive(Default)]
pub struct Ending {
    steps: u32,
    total: u32,
    idle: u32,
    checks: u32,
    /// The claim to be done was checked. A note before it does not count as that.
    settled: bool,
    question: bool,
}

impl Ending {
    pub fn of(task: &str) -> Self {
        Self {
            question: only_asks(task),
            ..Self::default()
        }
    }

    pub fn step(&mut self) {
        self.steps += 1;
        self.total += 1;
    }

    /// Whether anything was done since the model last stopped.
    pub fn acted(&self) -> bool {
        self.steps > 0
    }

    /// The model stopped with this answer. None: the task is over.
    pub fn next(&mut self, answer: &str, spoken: bool) -> Option<More> {
        let steps = std::mem::take(&mut self.steps);
        // It asks for the user, or it declined. Both are for the user to settle.
        if answer.contains("NEEDS_INPUT") {
            return None;
        }
        let done = answer.contains("TASK_COMPLETE");
        if !done && answer.trim_end().lines().last() == Some("CONTINUE_TASK") {
            // As often as it likes while it gets something done in between.
            self.idle = if steps == 0 { self.idle + 1 } else { 0 };
            return (self.idle < 3).then_some(More::GoOn);
        }
        if done && self.question && says_something(answer) {
            return None;
        }
        // Asked whether everything is done, it says yes in its own words and leaves out the closing
        // one. When it found something to do instead, there were steps, or it asked to go on.
        if !done && self.settled && steps == 0 && self.idle == 0 {
            return None;
        }
        let check = if done {
            // "Done" as the plain reply to a check is the answer to it.
            let first = !std::mem::replace(&mut self.settled, true);
            first && self.total >= 5 && (self.checks == 0 || steps > 0)
        } else if spoken {
            // Nobody asked for the closing words here, so their absence means nothing.
            self.checks == 0 && self.total >= 2 && !answer.trim_end().ends_with('?')
        } else {
            // Work between two notes is progress. A look around is not.
            if steps >= 3 {
                self.checks = 0;
            }
            self.checks < 2
        };
        if !check {
            return None;
        }
        self.checks += 1;
        Some(More::Check)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each round: the steps, and the answer the model then stops with.
    fn rounds(spoken: bool, rounds: &[(u32, &str)]) -> Vec<Option<More>> {
        let mut ending = Ending::default();
        rounds
            .iter()
            .map(|(steps, answer)| {
                (0..*steps).for_each(|_| ending.step());
                assert_eq!(ending.acted(), *steps > 0);
                ending.next(answer, spoken)
            })
            .collect()
    }

    const CHECKED: Option<More> = Some(More::Check);
    const ON: Option<More> = Some(More::GoOn);

    #[test]
    fn a_short_task_that_says_it_is_done_ends_at_once() {
        assert_eq!(rounds(false, &[(0, "4. TASK_COMPLETE")]), [None]);
        assert_eq!(rounds(false, &[(4, "Opened.\nTASK_COMPLETE")]), [None]);
    }

    #[test]
    fn a_longer_task_is_checked_once() {
        let done = "All answered.\nTASK_COMPLETE";
        assert_eq!(
            rounds(false, &[(19, done), (0, "TASK_COMPLETE")]),
            [CHECKED, None]
        );
        assert_eq!(rounds(false, &[(19, done), (7, done)]), [CHECKED, None]);
    }

    #[test]
    fn an_answered_question_is_not_checked() {
        for task in [
            "Open Chrome and see what the weather will be like in Miami next week.",
            "open chrome and find out the weather in miami next week.",
            "Who won the game last night?",
        ] {
            assert!(only_asks(task), "{task}");
        }
        for task in [
            "take the pop culture quiz",
            "answer the questions on this page and tell me what the score is",
            "find out the weather and then write it into notepad",
            "tell me the price of each item",
            "open notepad",
        ] {
            assert!(!only_asks(task), "{task}");
        }
        for short in ["The score was 24-17.\nTASK_COMPLETE", "The Dallas Cowboys won. TASK_COMPLETE", "$41.20"] {
            assert!(says_something(short), "{short}");
        }
        for nothing in ["Done. TASK_COMPLETE", "OK", "I have completed the task.", "I've found it.", "TASK_COMPLETE"] {
            assert!(!says_something(nothing), "{nothing}");
        }
        let full = "Monday 74/63, Tuesday 73/66, Wednesday light rain.\nTASK_COMPLETE";
        let end = |task: &str, answer: &str| {
            let mut ending = Ending::of(task);
            (0..11).for_each(|_| ending.step());
            ending.next(answer, false)
        };
        assert_eq!(end("What is the weather in Miami?", full), None);
        assert_eq!(end("What is the weather in Miami?", "Done.\nTASK_COMPLETE"), CHECKED);
        assert_eq!(end("Take the quiz", full), CHECKED);
    }

    #[test]
    fn a_plain_yes_to_the_check_ends_the_task() {
        let done = "All answered.\nTASK_COMPLETE";
        assert_eq!(
            rounds(false, &[(6, done), (0, "Yes, everything is done.")]),
            [CHECKED, None]
        );
        // More work and then a note: that is not over yet.
        let note = "Question 7 was missing. Now question 8.";
        assert_eq!(
            rounds(false, &[(6, done), (4, note), (0, "Yes, all of it.")]),
            [CHECKED, CHECKED, None]
        );
        assert_eq!(
            rounds(false, &[(6, done), (0, "One is missing.\nCONTINUE_TASK"), (0, note)]),
            [CHECKED, ON, CHECKED]
        );
    }

    #[test]
    fn a_progress_note_does_not_end_a_task() {
        assert_eq!(
            rounds(
                false,
                &[
                    (1, "The popup is closed. Now let me go on."),
                    (30, "TASK_COMPLETE")
                ]
            ),
            [CHECKED, CHECKED]
        );
        let note = "Now the next one.";
        let done = "TASK_COMPLETE";
        assert_eq!(
            rounds(false, &[(1, note), (4, done), (1, done)]),
            [CHECKED, CHECKED, None]
        );
        assert_eq!(rounds(false, &[(9, note), (0, done)]), [CHECKED, None]);
        assert_eq!(
            rounds(false, &[(5, note), (5, note), (5, note), (5, note)]),
            [CHECKED; 4]
        );
        // Without any progress it must not go round and round.
        assert_eq!(
            rounds(false, &[(0, ""), (0, note), (0, note)]),
            [CHECKED, CHECKED, None]
        );
        assert_eq!(
            rounds(false, &[(9, note), (1, note), (1, note)]),
            [CHECKED, CHECKED, None]
        );
    }

    #[test]
    fn asking_to_go_on_is_limited_only_without_progress() {
        let on = "Half way.\nCONTINUE_TASK\n";
        assert_eq!(rounds(false, &[(4, on); 9]), [ON; 9]);
        assert_eq!(
            rounds(false, &[(4, on), (0, on), (0, on), (0, on)]),
            [ON, ON, ON, None]
        );
    }

    #[test]
    fn a_question_or_a_refusal_goes_to_the_user() {
        for spoken in [false, true] {
            assert_eq!(
                rounds(spoken, &[(9, "NEEDS_INPUT: please sign this yourself.")]),
                [None]
            );
        }
        assert_eq!(rounds(true, &[(3, "Which of the two?")]), [None]);
    }

    #[test]
    fn a_spoken_task_is_checked_once_when_it_took_steps() {
        assert_eq!(rounds(true, &[(0, "Hello!")]), [None]);
        assert_eq!(rounds(true, &[(1, "Chrome is open.")]), [None]);
        assert_eq!(
            rounds(true, &[(2, "I have searched."), (3, "It is 60 degrees.")]),
            [CHECKED, None]
        );
    }

    #[test]
    fn neither_text_counts_as_a_new_request() {
        for more in [More::GoOn, More::Check] {
            assert!(crate::pace::carries_on(more.text()));
        }
    }
}
