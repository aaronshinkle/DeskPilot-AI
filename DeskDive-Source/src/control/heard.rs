//! Tells requests from talk in the room, for a spoken session that has nothing to do.
//!
//! The microphone hears everybody. On 2026-12-24 a family's talk about apples went to the model for
//! nine minutes, with a picture of the screen each time. So only a clear instruction begins
//! something, or an answer to a question that the model just asked.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

/// Before the words that were heard and not acted on. The window looks for this.
pub(super) const PASSED_OVER: &str = "Not acted on, as it was not a clear instruction:";

/// These begin something in whatever way they go on.
const STRONG: [&str; 51] = [
    "open", "launch", "click", "scroll", "type", "press", "paste", "copy", "select", "drag", "minimize",
    "maximize", "navigate", "visit", "search", "google", "write", "draw", "read", "switch", "save", "close",
    "delete", "download", "refresh", "reload", "zoom", "undo", "redo", "summarize", "summarise", "translate",
    "explain", "compare", "calculate", "submit", "continue", "resume", "fill",
    "browse", "x", "uncheck", "untick", "unselect", "deselect", "unmute", "expand",
    "pause", "unpause", "mute", "rewind",
];
/// Everyday words too. "Play the next video" is meant, "play nice" and "move it" may not be.
const WEAK: [&str; 30] = [
    "find", "start", "show", "play", "make", "create", "answer", "check", "print", "send", "finish",
    "complete", "add", "enter", "choose", "pick", "focus", "move", "rename", "run", "install", "remove", "log",
    "sign", "look", "clear", "hit", "put", "change", "replace",
];
/// What a sentence may begin with before it gets to the point.
const BEFORE: [&str; 27] = [
    "please", "okay", "ok", "now", "and", "then", "so", "alright", "all right", "hey", "just", "no", "yes",
    "could you", "can you", "would you", "will you", "i want you to", "i need you to", "i d like you to",
    "i would like you to", "you can", "go ahead and", "go and", "let s", "thank you", "thanks",
];
/// Whoever begins with this means the program.
const NAMES: [&str; 3] = ["deskpilot", "desk pilot", "desktop pilot"];
/// Whoever begins with these wants to look something up, whatever it is.
const LOOKS: [&str; 10] =
    ["search", "google", "find", "look", "type", "write", "translate", "compare", "summarize", "read"];
/// Things at home that people also open, close and go to.
const HOME: [&str; 32] = [
    "door", "doors", "fridge", "refrigerator", "mouth", "eyes", "bed", "sleep", "bathroom", "garage", "car",
    "oven", "present", "presents", "gift", "gifts", "outside", "upstairs", "downstairs", "kitchen",
    "table", "dishes", "room", "clothes", "diaper", "shoes", "coat", "jacket", "hat", "socks", "brother", "sister",
];
const POINTS: [&str; 12] =
    ["it", "that", "this", "me", "him", "her", "them", "up", "sure", "out", "over", "nice"];

fn words(text: &str) -> String {
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    words.join(" ").to_lowercase()
}

fn after<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let rest = text.strip_prefix(start)?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim_start())
}

/// Whether this sentence asks for something to be done on the computer.
fn instruction(text: &str) -> bool {
    let whole = words(text);
    let mut text = whole.as_str();
    loop {
        if let Some(rest) = NAMES.iter().find_map(|name| after(text, name)) {
            return !rest.is_empty();
        }
        match BEFORE.iter().find_map(|start| after(text, start)) {
            Some(rest) => text = rest,
            None => break,
        }
    }
    let all: Vec<&str> = text.split(' ').filter(|word| !word.is_empty()).collect();
    let Some((verb, rest)) = all.split_first() else {
        return false;
    };
    // "Open the car door" ends with it. "Open car insurance" is about something else.
    let end = rest.iter().rev().find(|word| !matches!(**word, "please" | "now" | "again"));
    if all.len() <= 8 && !LOOKS.contains(verb) && end.is_some_and(|word| HOME.contains(word)) {
        return false;
    }
    let starts = |phrases: &[&str]| phrases.iter().any(|phrase| after(text, phrase).is_some());
    if starts(&["look up", "find out", "tell me", "show me", "take me to", "go back", "go forward", "go to", "keep going", "carry on",
        "double click", "right click", "next tab", "previous tab", "next page", "next question"])
    {
        // "Tell me" alone, and "go to" with nothing after it when it is not the start of a pause.
        return all.len() > 2 || !matches!(all[0], "tell" | "show");
    }
    if starts(&["get rid of"]) {
        return all.len() > 3 && !POINTS.contains(&all[3]);
    }
    // "Take off Salt Lake City", "take that off the filter". "Take that off" can be about a hat.
    if *verb == "take" && all.len() > 3 && rest.iter().take(4).any(|word| matches!(*word, "off" | "out")) {
        return !rest.iter().any(|word| HOME.contains(word) || matches!(*word, "your" | "trash" | "dog"));
    }
    if *verb == "take" {
        return rest.iter().any(|word| matches!(*word, "quiz" | "test" | "exam" | "screenshot" | "notes" | "survey" | "course"));
    }
    if *verb == "turn" {
        return rest.iter().any(|word| matches!(*word, "volume" | "sound" | "brightness" | "wifi" | "bluetooth" | "computer" | "screen"));
    }
    // "Use Chrome." Not "use your head".
    if *verb == "use" {
        return (1..=3).contains(&rest.len()) && !POINTS.contains(&rest[0]) && !matches!(rest[0], "your" | "my" | "his" | "their");
    }
    STRONG.contains(verb)
        || (WEAK.contains(verb)
            && rest.first().is_some_and(|word| !POINTS.contains(word) || (*word == "me" || *word == "this") && rest.len() > 1))
}

/// Whether this changes what is being done, said while a task runs. Then the user watches the
/// screen and talks to it, often with the reason first: "You've got Salt Lake City already in
/// there, so X that out and just search for poodles."
pub(super) fn steers(text: &str) -> bool {
    let clear = |part: &str| {
        let words = words(part);
        let first = words.split(' ').next().unwrap_or("");
        // An everyday word further on in a sentence says too little.
        instruction(part) && !WEAK.contains(&first)
    };
    if instruction(text) || super::instant::known(text) || not(text) {
        return true;
    }
    let text = text.replace(" and ", ". ").replace(" so ", ". ").replace(" but ", ". ").replace(" then ", ". ");
    text.split(['.', ',', ';', '!', '?']).any(|part| clear(part) || not(part))
}

/// "Don't sign in", "actually, don't hit Continue". The word after it says what is meant.
fn not(part: &str) -> bool {
    /// "You don't have to close every pop-up."
    const NOT: [&str; 8] = [
        "you don t have to", "you don t need to", "you do not have to", "you do not need to", "don t", "do not",
        "you didn t need to", "quit",
    ];
    /// Of the everyday words those that belong to a screen.
    const ALSO: [&str; 14] = [
        "hit", "sign", "log", "send", "play", "enter", "install", "remove", "choose", "pick", "answer", "add", "start", "use",
    ];
    let whole = words(part);
    let mut words = whole.as_str();
    while let Some(rest) = ["actually", "no", "wait", "okay", "ok", "please", "just"].iter().find_map(|start| after(words, start)) {
        words = rest;
    }
    NOT.iter().find_map(|start| after(words, start)).is_some_and(|rest| {
        let mut all = rest.split(' ');
        let verb = all.next().unwrap_or("").trim_end_matches("ing");
        let next = all.next().unwrap_or("");
        let end = rest.rsplit(' ').next().unwrap_or("");
        !next.is_empty()
            && !HOME.contains(&end)
            && (STRONG.contains(&verb) || ALSO.contains(&verb) && !matches!(next, "him" | "her" | "them" | "me" | "your" | "his" | "with"))
    })
}

/// What was said last and acted on.
static TAKEN: Mutex<String> = Mutex::new(String::new());
static TAKEN_AT: Mutex<Option<Instant>> = Mutex::new(None);

pub(super) fn taken(text: &str) {
    text.clone_into(&mut TAKEN.lock().unwrap_or_else(|broken| broken.into_inner()));
    *TAKEN_AT.lock().unwrap_or_else(|broken| broken.into_inner()) = Some(Instant::now());
}

/// Just after something was done, "Don't sign in" is about that.
fn just_done() -> bool {
    const LATELY: Duration = Duration::from_secs(45);
    TAKEN_AT.lock().unwrap_or_else(|broken| broken.into_inner()).is_some_and(|at| at.elapsed() <= LATELY)
}

/// Whether someone is just taking something back. The rest of the sentence is still to come, and
/// a click made now could be the very one that is not wanted.
pub(super) fn objects(text: &str) -> bool {
    const TAKES_BACK: [&str; 11] = [
        "don t", "do not", "wait", "hold on", "hang on", "actually", "never mind", "no no", "no don t", "no wait", "not that",
    ];
    text.split(['.', ',', ';', '!', '?']).any(|part| {
        let part = words(part);
        TAKES_BACK.iter().any(|start| after(&part, start).is_some())
    })
}

/// No click and no key before this moment.
static HELD: Mutex<Option<Instant>> = Mutex::new(None);
/// Long enough for the rest of a sentence and for judging it.
const HOLD: Duration = Duration::from_millis(2500);

fn held() -> std::sync::MutexGuard<'static, Option<Instant>> {
    HELD.lock().unwrap_or_else(|broken| broken.into_inner())
}

pub fn hold() {
    let mut held = held();
    if held.is_none_or(|until| until <= Instant::now()) {
        crate::diary::note("Holding the next step until you have finished your sentence.");
    }
    *held = Some(Instant::now() + HOLD);
}

/// Somebody goes on talking.
pub(super) fn hold_on() {
    let mut held = held();
    if held.is_some_and(|until| until > Instant::now()) {
        *held = Some(Instant::now() + HOLD);
    }
}

pub(super) fn release() {
    *held() = None;
}

/// Before every click, key and text of a spoken session. New instructions end the step while it waits.
pub(super) async fn until_released() {
    loop {
        match *held() {
            Some(until) if until > Instant::now() => {}
            _ => return,
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

/// Whether that was one small thing, such as "Close the pop-up." It is over when the model says so.
/// Asked whether everything is done, a model looks for more to do.
pub fn small() -> bool {
    one_thing(&TAKEN.lock().unwrap_or_else(|broken| broken.into_inner()))
}

fn one_thing(text: &str) -> bool {
    const DOES: [&str; 15] = [
        "click", "close", "scroll", "press", "hit", "x", "clear", "take", "go back", "minimize", "maximize", "zoom",
        "refresh", "uncheck", "open",
    ];
    const MORE: [&str; 16] = [
        "and", "then", "all", "every", "each", "until", "quiz", "test", "exam", "course", "module", "lesson", "form",
        "survey", "both", "after",
    ];
    let whole = words(text);
    let mut text = whole.as_str();
    while let Some(rest) = BEFORE.iter().find_map(|start| after(text, start)) {
        text = rest;
    }
    let all: Vec<&str> = text.split(' ').filter(|word| !word.is_empty()).collect();
    (1..=12).contains(&all.len())
        && DOES.iter().any(|start| after(text, start).is_some())
        && !all.iter().any(|word| MORE.contains(word))
}

/// A question of the model, and how many answers it may still get.
struct Asked {
    at: Instant,
    left: u8,
}

static ASKED: Mutex<Option<Asked>> = Mutex::new(None);
/// So long after a question the next words may be its answer. It may have been read out first.
const ANSWER: Duration = Duration::from_secs(30);

fn asked() -> std::sync::MutexGuard<'static, Option<Asked>> {
    ASKED.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// The model has finished with these words. A question can be answered with any words, but not
/// without end: it also asks what the talk in the room was about.
pub fn answered(text: &str) {
    let text = text.replace("TASK_COMPLETE", "");
    let question = text.contains("NEEDS_INPUT") || text.trim_end().ends_with('?');
    let mut asked = asked();
    match asked.as_mut() {
        Some(asked) if question => asked.at = Instant::now(),
        _ => *asked = question.then(|| Asked { at: Instant::now(), left: 2 }),
    }
}

/// Nothing was asked yet: for a new session.
pub fn forget() {
    *asked() = None;
}

/// Whether to act on this while there is nothing to do.
pub(super) fn begins(text: &str) -> bool {
    let mut asked = asked();
    if instruction(text) || super::instant::known(text) || not(text) && just_done() {
        *asked = None;
        return true;
    }
    match asked.as_mut() {
        Some(asked) if asked.left > 0 && asked.at.elapsed() <= ANSWER && !words(text).is_empty() => {
            asked.left -= 1;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All of it was really said in the owner's sessions.
    #[test]
    fn requests_begin_something_and_talk_in_the_room_does_not() {
        for text in [
            "Go to Chrome.", "Go to the article Vance's AI Vision is Less Radical Than It Sounds.",
            "Click on the massive or Christmas chaos", "Open up Chrome Browser.", "Open up paint and",
            "Open up Chrome browser and go to Wikipedia and look up Brigham Young.", "search for PyCrode weather.",
            "Search for an online math quiz and take it.", "Write six paragraphs about gun control.",
            "Navigate to realclearpolitics.com", "Can you read this article out loud to me?", "Okay, now close the window.",
            "Please find a quiz about history", "Take the quiz", "Tell me what the weather is in Miami",
            "I want you to fill out the form", "Turn down the volume", "Keep going", "Look up the score",
            "DeskPilot, what is on my screen?", "Hey Desk Pilot, how much is that?", "Show me the news",
            "Find a used car", "Open car insurance", "Look up kitchen remodel", "Find a birthday gift",
        ] {
            assert!(instruction(text), "{text}");
        }
        for text in [
            "Be sure.", "How many how many years, Ready?", "How much?", "I play one.", "In the ring.", "Mm.", "",
            "I'm gonna get pissed a minute and beat your shit out of you.", "I'm not gonna go to the authentic.",
            "Mm. Why is this road in Sam is giving us so much money?", "No, me turn it up.", "Oh.", "Okay, and mine.",
            "No, no, I like to do mine.", "No, not on my two. That's your worst.", "No, you didn't. We'll beat your apple.",
            "Not flapping birds.", "See what we attend.", "Speaking of", "That one looks peaceful. I know more.",
            "That sounds good.", "What's that?", "Yes.", "You want another apple or not?", "two.",
            "You want to bring me the Apple now so I can cut it up?", "Yours doesn't have peanut butter on it.",
            "This thing is insane how this stuff is adapting. Did you just hear this thing? It was just saying, open up Chrome.",
            "Close the door!", "Open your mouth", "Go to bed.", "Move it", "Make sure you eat that", "Take it", "Tell me",
            "DeskPilot", "Stop it!", "Turn that off", "Open the presents", "Go to the garage", "Close the car door please",
        ] {
            assert!(!instruction(text), "{text}");
        }
    }

    /// Said on 2026-12-25 while it worked on something else, and all of it was passed over.
    #[test]
    fn what_is_said_during_a_task_changes_it() {
        for text in [
            "Browse to KSL Classifieds in Salt Lake City.", "X off the Salt Lake City from Clearall.", "X out the Pets Salt Lake City",
            "You've got Salt Lake City already in there, so X that out and just search for poodles.",
            "It will already search for Salt Lake City. So just take that off the filter on the clear all, take off Salt Lake City, and just type in poodle.",
            "You don't have to close every pop-up.", "You don't have to close every pop-up. Just scroll down.", "Don't click on that ad",
            "Take off Salt Lake City", "Clear the search box", "Get rid of the filter", "Go back",
            "Actually, don't hit continuous, Robin. Just", "Actually don't hit continuous Robin. Just close out the pop-up.",
            "Don't sign in.", "Pause this.", "Use Chrome.", "No, don't send it", "Mute the video",
        ] {
            assert!(steers(text), "{text}");
        }
        for text in [
            "Yes, both.", "So my presentation I never", "You've got", "It will already search for Salt Lake City.", "I think so.",
            "Did you see that?", "We went home and I read a book.", "Don't open the door", "Take off your shoes", "He was tired so he slept.",
            "Clear the table", "Take that off", "", "Don't hit your brother", "Don't start with me", "Use your head", "Use it",
            "Don't do that", "I don't know",
        ] {
            assert!(!steers(text), "{text}");
        }
        for text in ["X out the Pets Salt Lake City", "Browse to KSL Classifieds.", "Take off Salt Lake City", "Clear the filter"] {
            assert!(instruction(text), "{text}");
        }
        for text in ["Did you understand that?", "What are you doing there?", "Take that off", "Take the dog out now", "Clear the table"] {
            assert!(!instruction(text), "{text}");
        }
    }

    #[test]
    fn whoever_takes_something_back_is_heard_at_once() {
        for text in ["Actually, don't hit", "Don't", "Wait", "No, wait a second", "Close the pop-up. Actually", "Hold on.", "Never mind"] {
            assert!(objects(text), "{text}");
        }
        for text in ["Scroll down", "Click on the waiting list", "I was actually there", "Notepad", "No", ""] {
            assert!(!objects(text), "{text}");
        }
    }

    #[test]
    fn one_small_thing_needs_no_second_look() {
        for text in ["Close the pop-up.", "Scroll down.", "Okay, click on the link A Carol for the Working Class", "X out the pets"] {
            assert!(one_thing(text), "{text}");
        }
        for text in [
            "Take the quiz", "Click every answer", "Close the pop-up and scroll down", "Search for poodles", "Finish the course", "",
        ] {
            assert!(!one_thing(text), "{text}");
        }
    }

    #[test]
    fn an_answer_counts_after_a_question_but_not_for_ever() {
        forget();
        assert!(!begins("the second one"));
        answered("Which quiz do you mean, the first or the second?");
        assert!(begins("the second one"));
        answered("Is it the one about history?");
        assert!(begins("yes"));
        // It goes on asking, and it was only talk. A clear request starts all of it anew.
        answered("What do you mean?");
        assert!(!begins("you want another apple"));
        assert!(begins("open the first quiz"));
        answered("Shall I begin?");
        assert!(begins("yeah"));
        answered("Done. TASK_COMPLETE");
        assert!(!begins("yeah"));
        forget();
    }
}
