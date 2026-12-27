//! How long the model may think before each step.
//! The engine asks compatible services for no thinking at all, but the large ones ignore that
//! request and use the model's own default, which for some is the slowest level there is.
use crate::config::{AppConfig, RoleRoute};
use std::sync::Mutex;

/// Thinking level and route, in this order.
static CHOSEN: Mutex<Option<(String, String)>> = Mutex::new(None);

/// What a window in this process chose for the run it is about to start: the thinking level and
/// "latency" or "throughput" for the quickest server and the fast lane. Either may be empty.
/// A program in another language sets DESKPILOT_EFFORT and DESKPILOT_ROUTE instead. Rust must not:
/// on Linux, changing the environment while other threads run can crash the program.
pub fn choose(effort: &str, route: &str) {
    let mut chosen = CHOSEN.lock().unwrap_or_else(|e| e.into_inner());
    *chosen = Some((effort.into(), route.into()));
}

fn chosen() -> Option<(String, String)> {
    CHOSEN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn effort() -> Option<String> {
    chosen().map(|c| c.0).or_else(|| std::env::var("DESKPILOT_EFFORT").ok())
}

pub(crate) fn route() -> Option<String> {
    chosen().map(|c| c.1).or_else(|| std::env::var("DESKPILOT_ROUTE").ok())
}

static STRONGER: Mutex<Option<String>> = Mutex::new(None);

/// The model of the same service that takes over while the chosen one gets nowhere. Empty: none.
/// From another language: DESKPILOT_STRONGER.
pub fn stronger(model: &str) {
    *STRONGER.lock().unwrap_or_else(|e| e.into_inner()) = Some(model.into());
}

pub(crate) fn stronger_model() -> Option<String> {
    let chosen = STRONGER.lock().unwrap_or_else(|e| e.into_inner()).clone();
    chosen
        .or_else(|| std::env::var("DESKPILOT_STRONGER").ok())
        .map(|model| model.trim().to_owned())
        .filter(|model| !model.is_empty())
}

static BACKUP: Mutex<Option<String>> = Mutex::new(None);

/// The model of the same service that takes over for the rest of a task when the chosen one keeps
/// failing. Empty: none. From another language: DESKPILOT_BACKUP.
pub fn backup(model: &str) {
    *BACKUP.lock().unwrap_or_else(|e| e.into_inner()) = Some(model.into());
}

pub(crate) fn backup_model() -> Option<String> {
    let chosen = BACKUP.lock().unwrap_or_else(|e| e.into_inner()).clone();
    chosen
        .or_else(|| std::env::var("DESKPILOT_BACKUP").ok())
        .map(|model| model.trim().to_owned())
        .filter(|model| !model.is_empty())
}

/// Said with every request, typed or spoken: a website in one step instead of three, and no
/// switch that is already right gets flipped to the wrong side.
const HINTS: &str = "To go to a website, use open_url with its full https address instead of typing it. After you press play, look once whether it plays and report; do not wait for the video unless the task needs it watched. To go through the pictures of a page, use the arrow on the large picture or the Right key, one at a time, about two seconds each so the user can see them; small preview pictures often react only to the pointer resting on them. Never choose \"Continue as\", \"Sign in with\" or a similar account button to get rid of a pop-up: close it with its X. Before using a switch or tick box, look whether it is already as wanted; if so, leave it. Before reporting success, check in the newest picture that the result is really there. When the user wants to know something, give the answer itself, not only that you searched for it. Before you copy or report something that is cut off with dots, open it or point at it to get all of it. When it depends on a whole list, table or page, scroll to the end before you answer. In a quiz or form, begin at the first question and see after scrolling that no number was passed over. Enter a number, a sum or a word in one go with text, also in a calculator, and not with one key or button for each character. Clear a calculator with Escape. To fill several cells of a spreadsheet, click the first cell once and send the whole table as one text, a tab between columns and a line break between rows, never cell by cell; then compare the filled cells with what you meant. Do only what the newest request says and stop there: \"close the pop-up\" means the one that is in the way, not every ad on the page, and nothing is scrolled or opened besides. A player that shows a pause sign or a moving time is playing already: leave it alone. A text field needs one click at most, then type. Before a step write one short sentence at most, or nothing: every word costs the user time.";
/// Only the Windows screen capture covers them.
const COVERED: &str = " A plain grey area hides a password manager: ask the user to act there.";
const STEPS: &str = "When you already know the next steps, send up to three together with action_block, for example click a field, type the text and press Enter. Do not include a click on something that only appears after an earlier step. Only the picture after the last step reaches you, so a click that opens something you must read is the last of its group.";
/// While clicks can be found by name. Must not contradict the description of action_block.
const LONG_STEPS: &str = "Every answer of yours takes the user about two seconds, so put steps that belong together into one action_block: filling in several fields or choices you can see, going on with Next, closing one thing and opening the next. The screen is given time to settle after every step by itself, so do not send a wait after a click unless something plays or loads for longer, and then put that wait into the same group as the click. Only the picture after the last step of a group reaches you. So a click that opens something you must read, such as a room, a message or a tab, is always the last of its group. Send a single step only when you must see its result before you can decide the next one, and when a step sends a message, pays, orders or deletes: look at the result of the earlier steps first, then do it alone. Submit may end the group that filled in its form or answer.";

/// Where the words of a page can be read, what every step of a group brought up is told as well.
const READS: &str = " To read several entries of a list that stays on the screen, such as messages, clients or orders, never open one per answer: click them one after the other in one action_block. What each of them brought up is then given to you in writing, all at once.";

fn grouping(step_groups: bool, by_name: bool, reads: bool) -> String {
    let text = match (step_groups, by_name) {
        (false, _) => return String::new(),
        (true, false) => STEPS,
        (true, true) => LONG_STEPS,
    };
    if !reads {
        return text.into();
    }
    // Must not contradict what follows.
    let most = format!("send up to {} together", crate::control::ActionBlock::most());
    let text = text
        .replace("send up to three together", &most)
        .replace("a click that opens something you must read is the last of its group", LOOKS)
        .replace("a click that opens something you must read, such as a room, a message or a tab, is always the last of its group", LOOKS);
    text + READS
}

const LOOKS: &str = "a click that opens something you must look at, such as a room or a drawing, is the last of its group";

static GROUPS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ALONE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The AI clicked something by itself that it could have sent together with the step before. Now and
/// then it is reminded of that.
pub fn alone() -> Option<&'static str> {
    use std::sync::atomic::Ordering::Relaxed;
    const REMINDER: &str = "Several times now you sent a click alone although what it was on already stood in the list before. When you know the next steps already, send them together as one action_block.";
    let times = GROUPS.load(Relaxed).then(|| ALONE.fetch_add(1, Relaxed) + 1)?;
    due(times).then_some(REMINDER)
}

fn due(times: u32) -> bool {
    times % 4 == 2
}

/// The notes for a run: the person's own rules and skills first, then ours.
const WATCHES: &str = " To see how something moves, use a wait of up to 2 seconds: it ends once something has moved. To press and hold, use click with hold: press, then move, then click with hold: release; for something that moves by itself, hold: follow keeps the mouse on it until you release. To take, hit or change something that moves, do not nudge towards it key by key, as it has moved on by your next answer: click it with hold: follow and give the keys in then, all in one step. Follow lets go when you release or click something else. A key is held with seconds. Small pictures of the movement come with your next picture after a wait. While things move or speak, small copies of your last pictures stay in the conversation, each with its second: look at them to see what was there before, but take every position from the newest full picture. Then also begin each answer with one short line, State: and what you must not lose, such as where the thing is now, what was said and what was on the screen at that moment.";
const HEARS: &str = " You can hear what the PC plays: spoken words reach you in writing with your next picture, about a second after they were said. When the task depends on them, use wait to listen. It ends as soon as something was said.";

/// The first thing that fits half of the words is often the wrong one.
const ALIKE: &str = " When the user names something by what it is or what it says, make sure that it is exactly that before you act on it. The same person, company or title often stands there several times: look at all that could be meant, open them where the title does not tell, and take the one that fits every word of the request. If what you opened calls itself something else than the user did, it is not the one: go on looking. \"The cheapest\", \"the newest\" and the like mean one single thing, also with a word that is always plural, such as headphones or trousers: \"3 of them\" is then that same one three times, not three different ones. A group, such as \"the four newsletters\" or \"all unpaid bills\", needs the same care: a sender or a title is only a guess. Before you move, delete, mark or send any of them, open each one that could belong to it, note for each one what in it shows that it does or that it does not, so that none is opened twice, and go through the whole list down to its end. That the right number of likely ones stands at the top proves nothing. When you copy figures or names from one place into another that has a different order, first write down each pair, such as Oslo 412, then type them in the order of the target. Before you finish, look at the source once more and compare it line by line with what stands there now, not with what you remember. When you look something up, read each fact on the screen. If a question leads through a person, place or thing, open its page first and follow what it says; never assume the link between them. When a fact cannot be reached any more, as in a quiz whose pages are closed, do not go looking for it again and again: choose the answer that fits best by what you remember and know, go on, and say at the end which one was not certain.";

pub fn notes(own: &str, step_groups: bool) -> String {
    let covered = if cfg!(windows) { COVERED } else { "" };
    let steps = grouping(step_groups, crate::models::motor::quick::on(), crate::desktop::listing::on());
    GROUPS.store(step_groups, std::sync::atomic::Ordering::Relaxed);
    ALONE.store(0, std::sync::atomic::Ordering::Relaxed);
    let hears = if crate::audio::played::on() { HEARS } else { "" };
    format!("{own}\n{HINTS}{covered} {steps}{ALIKE}{WATCHES}{hears}").trim().into()
}

/// "Continue", said by the user or sent by a window after a pause: the request before it goes on.
pub fn carries_on(text: &str) -> bool {
    let text = text.trim().trim_end_matches(['.', '!', ',']).to_lowercase();
    let bare = text
        .strip_prefix("please ")
        .or_else(|| text.strip_suffix(" please"))
        .unwrap_or(&text);
    text.starts_with("continue the same ")
        || matches!(
            bare.trim_end_matches(','),
            "continue" | "go on" | "keep going" | "carry on" | "resume"
        )
}

/// A typed task as it is sent. A short command such as "next tab" must arrive in its exact words.
pub fn task(text: &str, continuous: bool) -> String {
    if !continuous || carries_on(text) || crate::control::instant_command(text) {
        return text.into();
    }
    format!(
        "{text}\nFor this task keep using tools until done. The task ends where the user's request ends: do not begin a next page, section or chapter that it does not cover. If something was only asked, answer as soon as the screen shows it, without looking for a second source. End a finished answer with TASK_COMPLETE. If blocked or you need the user, say NEEDS_INPUT and explain why; a sign-in, a code or a captcha is theirs to do, so tell them in one sentence what to do, and you go on afterwards. Only for an unfinished progress update needing another turn, end with a separate line CONTINUE_TASK."
    )
}

const LEVELS: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];
/// Services that take `reasoning_effort` in this form.
const HOSTS: [&str; 4] = [
    "openrouter.ai",
    "api.openai.com",
    "generativelanguage.googleapis.com",
    "api.x.ai",
];

/// `level` is the window's choice for the current model. Levels in the settings file always win.
pub fn apply(app: &mut AppConfig, level: &str) {
    let (RoleRoute::Named(name) | RoleRoute::WithModel { provider: name, .. }) = &app.routing.brain;
    let Some(service) = app.providers.get_mut(name) else {
        return;
    };
    // Without this, Claude reads the whole conversation anew at every step.
    if service.kind == "anthropic" {
        let cache = service.cache.get_or_insert_default();
        cache.anthropic_breakpoint.get_or_insert(true);
    }
    if service.thinking == Some(true) || service.reasoning_effort.is_some() {
        return;
    }
    let address = service.endpoint.as_deref();
    let host = address.and_then(|e| url::Url::parse(e).ok());
    let host = host.as_ref().and_then(|u| u.host_str());
    if host == Some("api.deepseek.com") || service.kind == "ollama" {
        // These know only on and off.
        if level == "none" {
            service.thinking = Some(false);
        }
    } else if LEVELS.contains(&level) && host.is_some_and(|h| HOSTS.contains(&h)) {
        service.reasoning_effort = Some(level.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_long_requests_get_the_instructions_for_the_model() {
        for text in ["next tab", "scroll down 5", "Press Ctrl+T."] {
            assert_eq!(task(text, true), text);
        }
        for text in ["Keep going.", "please continue", "Go on, please", "Continue the same task from where you paused. Stop if complete or blocked."] {
            assert!(carries_on(text), "{text}");
            assert_eq!(task(text, true), text);
        }
        for text in ["continue to the next page", "resume the video", "go on holiday", ""] {
            assert!(!carries_on(text), "{text}");
        }
        let long = task("book a table", true);
        assert!(long.starts_with("book a table\n") && long.contains("TASK_COMPLETE"));
        assert_eq!(task("book a table", false), "book a table");
    }

    #[test]
    fn notes_mention_step_groups_only_when_they_are_on() {
        let with = notes("My rule", true);
        assert!(with.starts_with("My rule\nTo go to a website"));
        assert!(with.contains("action_block") && !notes("", false).contains("action_block"));
        assert!(notes("", false).starts_with("To go to a website"));
        // Nothing is covered on Linux, so a grey area must not be explained away there.
        assert_eq!(with.contains("password manager"), cfg!(windows));
    }

    /// Two instructions that contradict each other made the model group its steps only now and then.
    #[test]
    fn grouping_is_described_in_one_way_only() {
        let long = grouping(true, true, false);
        assert!(long.contains("action_block") && long.contains("sends a message, pays, orders or deletes"));
        assert!(!long.contains("only appears after an earlier step") && !long.contains("up to three"));
        assert!(grouping(true, false, false).contains("only appears after an earlier step"));
        assert_eq!(grouping(false, true, true), "");
        for by_name in [false, true] {
            let text = grouping(true, by_name, true);
            assert!(text.contains(LOOKS) && text.ends_with(READS) && !text.contains("you must read"), "{text}");
        }
    }

    #[test]
    fn clicks_that_could_have_come_together_are_mentioned_now_and_then() {
        let told: Vec<u32> = (1..12).filter(|times| super::due(*times)).collect();
        assert_eq!(told, [2, 6, 10]);
    }

    #[test]
    fn services_with_a_switch_are_only_switched_off() {
        for (kind, endpoint, level, thinking) in [
            ("openai-compat", "https://api.deepseek.com/v1", "none", Some(false)),
            ("openai-compat", "https://api.deepseek.com/v1", "low", None),
            ("openai-compat", "https://api.example.com/v1", "none", None),
            ("ollama", "http://localhost:11434", "none", Some(false)),
            ("ollama", "http://localhost:11434", "", None),
        ] {
            let mut app = AppConfig::from_toml_str(&format!(
                "[providers.one]\nkind=\"{kind}\"\nendpoint=\"{endpoint}\"\nmodel=\"m\"\n[routing]\nspeech=\"disabled\"\nbrain=\"one\"\n"
            ))
            .unwrap();
            apply(&mut app, level);
            assert_eq!(app.providers["one"].thinking, thinking, "{kind} {endpoint} {level}");
            assert_eq!(app.providers["one"].reasoning_effort, None);
        }
    }

    #[test]
    fn known_services_get_the_level_and_the_settings_file_wins() {
        let router = "https://openrouter.ai/api/v1";
        for (level, extra, endpoint, effort) in [
            ("none", "", router, Some("none")),
            ("low", "", router, Some("low")),
            ("low", "thinking=false", router, Some("low")),
            ("low", "", "https://api.x.ai/v1", Some("low")),
            ("", "", router, None),
            ("fastest", "", router, None),
            ("none", "reasoning_effort=\"high\"", router, Some("high")),
            ("none", "thinking=true", router, None),
            ("none", "", "https://api.example.com/v1", None),
            ("none", "", "https://openrouter.ai.example.com/v1", None),
        ] {
            for brain in ["\"one\"", "{provider=\"one\",model=\"c/d\"}"] {
                let mut app = AppConfig::from_toml_str(&format!(
                    "[providers.one]\nkind=\"openai-compat\"\nendpoint=\"{endpoint}\"\nmodel=\"a/b\"\n{extra}\n[routing]\nspeech=\"disabled\"\nbrain={brain}\n"
                ))
                .unwrap();
                apply(&mut app, level);
                let got = app.providers["one"].reasoning_effort.as_deref();
                assert_eq!(got, effort, "{level} {extra} {endpoint} {brain}");
            }
        }
    }
}
