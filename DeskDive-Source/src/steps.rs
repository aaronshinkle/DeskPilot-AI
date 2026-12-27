//! Tells the window about each step as soon as it is over, for its Activity list.
//!
//! Only for the person at this PC: shown in the window and kept in its debug log. Typed text
//! is never repeated, and of an address only the site.

use std::time::Duration;

use serde_json::{Value, json};
use url::Url;

use crate::{
    control::{Action, Update},
    desktop::aim,
    models::Target,
    report::Reports,
};

static STEPS: Reports = Reports::new();

pub async fn next() -> Value {
    serde_json::from_str(&STEPS.next().await).unwrap_or_default()
}

/// The next step that is already waiting.
pub fn take() -> Option<Value> {
    serde_json::from_str(&STEPS.take()?).ok()
}

/// How long the last few steps took from the picture to the action.
static LAGS: std::sync::Mutex<Vec<Duration>> = std::sync::Mutex::new(Vec::new());

/// The usual time between a picture and the step that follows it. A slow answer now and then does not count.
pub(crate) fn lag() -> Option<Duration> {
    let mut lags = LAGS.lock().unwrap_or_else(|broken| broken.into_inner()).clone();
    lags.sort();
    lags.get(lags.len() / 2).copied()
}

fn took(thinking: Duration) {
    let mut lags = LAGS.lock().unwrap_or_else(|broken| broken.into_inner());
    if lags.len() == 5 {
        lags.remove(0);
    }
    lags.push(thinking);
}

/// `thinking` is everything since the step before, `acting` the step itself.
pub fn report(
    action: &impl serde::Serialize,
    label: &str,
    clicks: u8,
    result: &impl serde::Serialize,
    thinking: Duration,
    acting: Duration,
) {
    took(thinking);
    let step = json!({
        "action": action,
        "label": label,
        "clicks": clicks,
        "result": result,
        "thinking_ms": thinking.as_millis() as u64,
        "acting_ms": acting.as_millis() as u64,
    });
    STEPS.push(step.to_string());
}

fn short(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > 60 {
        text.chars().take(59).chain(['\u{2026}']).collect()
    } else {
        text
    }
}

fn target(target: &Target) -> String {
    match target {
        Target::Query(name) => short(name),
        Target::Point(point) => aim::named(*point).map_or_else(String::new, |name| short(&name)),
    }
}

/// What the step is about, in a few words. Empty when there is nothing safe or useful to say.
pub(crate) fn label(update: &Update) -> String {
    match update {
        Update::Ready(Action::Click { target: to, count: crate::control::HOLD, .. }) => format!("hold {}", target(to)).trim().into(),
        Update::Ready(Action::Click { target: to, count: crate::control::FOLLOW, .. }) => format!("hold and follow {}", target(to)).trim().into(),
        Update::Ready(Action::Click { target: to, count: crate::control::LET_GO, .. }) => format!("let go {}", target(to)).trim().into(),
        Update::Ready(Action::Click { target: to, count, .. }) if !crate::control::along(*count).is_empty() => {
            format!("with {}: {}", crate::control::along(*count).join("+"), target(to))
        }
        Update::Ready(Action::Click { target: to, .. } | Action::Move { target: to }) => target(to),
        Update::Ready(Action::Drag { to, .. }) => target(to),
        Update::Ready(Action::Scroll { delta, .. }) => {
            if *delta > 0 { "up" } else { "down" }.into()
        }
        // A single character may be part of a password.
        Update::Ready(Action::Key { chord }) => match chord.as_slice() {
            [key, hold] if key.chars().count() == 1 && crate::control::held_for(hold).is_some() => hold.clone(),
            [key] if key.chars().count() == 1 => String::new(),
            [shift, key] if shift.eq_ignore_ascii_case("shift") && key.chars().count() == 1 => {
                String::new()
            }
            keys => short(&keys.join("+")),
        },
        Update::Ready(Action::Text(text)) => text.chars().count().to_string(),
        Update::Ready(Action::Wait(time)) => format!("{:.1}", time.as_secs_f64()),
        Update::SemanticAction { intent, target, .. } => match intent.to_ascii_lowercase().as_str()
        {
            "clipboard_paste" => String::new(),
            _ => match Url::parse(target) {
                Ok(url) if url.host_str().is_some() => url.host_str().unwrap_or_default().into(),
                _ => short(target),
            },
        },
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::{MouseButton, NormPoint};

    #[test]
    fn a_step_is_named_without_private_text() {
        let point = NormPoint { x: 0.123, y: 0.456 };
        aim::name(point, "Pop  Culture\nQuiz");
        let click = |target| {
            label(&Update::Ready(Action::Click {
                target,
                button: MouseButton::Left,
                count: 1,
            }))
        };
        assert_eq!(click(Target::Point(point)), "Pop Culture Quiz");
        assert_eq!(click(Target::Query("Next".into())), "Next");
        assert_eq!(click(Target::Query("x".repeat(90))).chars().count(), 60);
        let key = |keys: &[&str]| {
            label(&Update::Ready(Action::Key {
                chord: keys.iter().map(|key| key.to_string()).collect(),
            }))
        };
        assert_eq!(
            (key(&["Ctrl", "t"]), key(&["s"])),
            ("Ctrl+t".into(), String::new())
        );
        assert_eq!(key(&["Shift", "s"]), "");
        assert_eq!(label(&Update::Ready(Action::Text("hunter2".into()))), "7");
        let open = |target: &str| {
            label(&Update::SemanticAction {
                intent: "open_url".into(),
                target: target.into(),
                expected_effect: String::new(),
            })
        };
        assert_eq!(open("https://example.com/a?token=secret"), "example.com");
        assert_eq!(open("notepad"), "notepad");
    }
}
