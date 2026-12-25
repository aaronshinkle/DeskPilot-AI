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

/// Said with every request, typed or spoken: a website in one step instead of three, and no
/// switch that is already right gets flipped to the wrong side.
const HINTS: &str = "To go to a website, use open_url with its full https address instead of typing it. Before using a switch or tick box, look whether it is already as wanted; if so, leave it. Before reporting success, check in the newest picture that the result is really there. When the user wants to know something, give the answer itself, not only that you searched for it. Before you copy or report something that is cut off with dots, open it or point at it to get all of it. When it depends on a whole list, table or page, scroll to the end before you answer. In a quiz or form, begin at the first question and see after scrolling that no number was passed over. Enter a number, a sum or a word in one go with text, also in a calculator, and not with one key or button for each character. Clear a calculator with Escape. Do only what the newest request says and stop there: \"close the pop-up\" means the one that is in the way, not every ad on the page, and nothing is scrolled or opened besides. A player that shows a pause sign or a moving time is playing already: leave it alone. A text field needs one click at most, then type.";
/// Only the Windows screen capture covers them.
const COVERED: &str = " A plain grey area hides a password manager: ask the user to act there.";
const STEPS: &str = "When you already know the next steps, send up to three together with action_block, for example click a field, type the text and press Enter. Do not include a click on something that only appears after an earlier step. Only the picture after the last step reaches you, so a click that opens something you must read is the last of its group.";
/// While clicks can be found by name. Must not contradict the description of action_block.
const LONG_STEPS: &str = "Every answer of yours takes the user about two seconds, so put steps that belong together into one action_block: filling in several fields or choices you can see, going on with Next, closing one thing and opening the next. The screen is given time to settle after every step by itself, so do not send a wait after a click unless something plays or loads for longer, and then put that wait into the same group as the click. Only the picture after the last step of a group reaches you. So a click that opens something you must read, such as a room, a message or a tab, is always the last of its group. Send a single step only when you must see its result before you can decide the next one, and when a step sends a message, pays, orders or deletes: look at the result of the earlier steps first, then do it alone. Submit may end the group that filled in its form or answer.";

fn grouping(step_groups: bool, by_name: bool) -> &'static str {
    match (step_groups, by_name) {
        (false, _) => "",
        (true, false) => STEPS,
        (true, true) => LONG_STEPS,
    }
}

/// The notes for a run: the person's own rules and skills first, then ours.
pub fn notes(own: &str, step_groups: bool) -> String {
    let covered = if cfg!(windows) { COVERED } else { "" };
    let steps = grouping(step_groups, crate::models::motor::quick::on());
    format!("{own}\n{HINTS}{covered} {steps}").trim().into()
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
        "{text}\nFor this task keep using tools until done. The task ends where the user's request ends: do not begin a next page, section or chapter that it does not cover. If something was only asked, answer as soon as the screen shows it, without looking for a second source. End a finished answer with TASK_COMPLETE. If blocked or you need the user, say NEEDS_INPUT and explain why. Only for an unfinished progress update needing another turn, end with a separate line CONTINUE_TASK."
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
        let long = grouping(true, true);
        assert!(long.contains("action_block") && long.contains("sends a message, pays, orders or deletes"));
        assert!(!long.contains("only appears after an earlier step") && !long.contains("up to three"));
        assert!(grouping(true, false).contains("only appears after an earlier step"));
        assert_eq!(grouping(false, true), "");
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
