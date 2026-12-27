//! What the person reads: the rows of the Activity tab, the card at the pill and the spoken reply.
//! The Windows window has the same texts in Card.cs and Voice.cs.
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Warn,
    Bad,
    Accent,
    Quiet,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub time: String,
    pub tone: Tone,
    pub text: String,
    /// How it went, and how long it took.
    pub word: String,
    pub took: String,
    pub tip: String,
    /// A new task.
    pub strong: bool,
}

pub const MOST_ROWS: usize = 400;
/// Words the AI ends an answer with. They are for the program, not for the person.
const SIGNALS: [&str; 4] = ["TASK_COMPLETE", "CONTINUE_TASK", "NEEDS_INPUT", "NOTHING_LEFT"];

pub fn without_signals(text: &str) -> String {
    let mut text = text.to_owned();
    for word in SIGNALS {
        while let Some(at) = text.find(word) {
            let mut end = at + word.len();
            end += usize::from(text[end..].starts_with([':', '.', '!']));
            // Some models put them in bold.
            let stars = |part: &str| part.chars().take(2).take_while(|c| *c == '*').count();
            let before = text[..at].chars().rev().take(2).take_while(|c| *c == '*').count();
            let after = if before > 0 { stars(&text[end..]) } else { 0 };
            text.replace_range(at - before..end + after, "");
        }
    }
    text.trim().to_owned()
}

fn number(step: &Value, key: &str) -> f64 {
    step.get(key).and_then(Value::as_f64).unwrap_or_default()
}

pub fn seconds(ms: f64) -> String {
    if ms < 9950.0 {
        format!("{:.1} s", ms / 1000.0)
    } else {
        format!("{:.0} s", ms / 1000.0)
    }
}

/// One action of the AI, for the log and for the Activity tab.
pub fn step(step: &Value) -> (String, Row) {
    let text = |key: &str| match step.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    let (mut action, label, result) = (text("action"), text("label"), text("result"));
    // How often it was clicked decides whether an icon on the desktop opens.
    if action == "click" && number(step, "clicks") > 1.0 {
        action = "double click".into();
    }
    let (thinking, acting) = (number(step, "thinking_ms"), number(step, "acting_ms"));
    let shown = match &*action {
        _ if label.is_empty() => String::new(),
        "text" => format!(" ({label} characters)"),
        _ => format!(" \"{label}\""),
    };
    let line = format!(
        "{action}{shown} -> {result}, waited for the AI {thinking:.0} ms, action {acting:.0} ms"
    );
    let (word, tone) = match &*result {
        "verified" => ("checked", Tone::Ok),
        "executed" => ("done", Tone::Quiet),
        "applied_unverified" => ("not sure", Tone::Quiet),
        "failed" | "blocked" => (&*result, Tone::Bad),
        other => (other, Tone::Quiet),
    };
    let row = Row {
        time: String::new(),
        tone,
        text: step_text(&action, &label),
        word: word.into(),
        took: seconds(thinking + acting),
        tip: format!(
            "Waiting for the AI: {}\nThe action itself: {}",
            seconds(thinking),
            seconds(acting)
        ),
        strong: false,
    };
    (line, row)
}

fn step_text(action: &str, label: &str) -> String {
    let or = |other: &str| if label.is_empty() { other.to_owned() } else { label.to_owned() };
    let named = if label.is_empty() { String::new() } else { format!(" \u{201C}{label}\u{201D}") };
    let to = if label.is_empty() { String::new() } else { format!(" to{named}") };
    match action {
        "click" => format!("Clicked{named}"),
        "double click" => format!("Double-clicked{named}"),
        "move" => format!("Moved the mouse{to}"),
        "drag" => format!("Dragged{to}"),
        "scroll" => format!("Scrolled {label}"),
        "key" => format!("Pressed {}", or("a key")),
        "text" if label.is_empty() => "Pasted text".into(),
        "text" => format!("Typed {label} character{}", if label == "1" { "" } else { "s" }),
        "wait" => format!("Waited {label} s"),
        "inspect" if label.is_empty() => "Looked closer".into(),
        "inspect" => format!("Read {label}"),
        "launch" => format!("Opened {}", or("a program")),
        "focus" => format!("Switched to {}", or("another window")),
        other => format!("{other}{named}"),
    }
}

/// The engine's messages are for the log. This is what a person can do about it.
pub fn friendly(error: &str) -> String {
    let has = |words: &[&str]| words.iter().any(|w| error.contains(w));
    if has(&["HTTP request failed", "HTTP stream interrupted", "Cannot reach", "DNS lookup"]) {
        return "The connection to the AI failed for 5 minutes. Check the internet connection, then press Resume or run the task again.".into();
    }
    // What Codex says about the plan is clear already.
    let plan = ["The Codex limit of your ChatGPT plan", "Codex is not signed in to ChatGPT", "Your ChatGPT plan does not offer"];
    if let Some(at) = plan.iter().find_map(|text| error.find(text)) {
        return error[at..].into();
    }
    if has(&["HTTP 401", "HTTP 403"]) {
        return "The AI service did not accept the API key. Check it with the API Keys button.".into();
    }
    if has(&["HTTP 402"]) {
        return "The AI service says your account does not have enough credit for this model. Add credit there, or choose a cheaper model.".into();
    }
    if has(&["HTTP 429"]) {
        return "The AI service kept saying \"too many requests\". It is busy, or your limit is reached. Wait a few minutes, then press Resume.".into();
    }
    if has(&["HTTP 50", "HTTP 52"]) {
        return "The AI service has a problem right now. Try again in a minute, or choose another model.".into();
    }
    error.into()
}

/// An answer without the marks that only make sense on a web page.
pub fn plain(answer: &str) -> String {
    let mut parts = String::new();
    for line in without_signals(answer).lines() {
        let line = line.trim();
        if line.starts_with("```") || line.chars().all(|c| "-=_*|: \t".contains(c)) {
            continue;
        }
        let line = line.trim_start_matches(['#', '>']).trim_start();
        let line = ["- ", "* ", "+ "].iter().find_map(|m| line.strip_prefix(m)).unwrap_or(line);
        let line = links(line).replace("**", "").replace("__", "").replace('`', "");
        let cells = line.split('|').map(str::trim).filter(|c| !c.is_empty());
        let line = cells.collect::<Vec<_>>().join(", ");
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            continue;
        }
        if !parts.is_empty() {
            parts.push_str(if parts.ends_with(['.', '!', '?', ':', ';', ',']) { " " } else { ". " });
        }
        parts.push_str(&line);
    }
    let ends = parts.is_empty() || parts.ends_with(['.', '!', '?', ':', ';', ',']);
    if parts.contains(". ") && !ends {
        parts.push('.');
    }
    parts
}

/// `[words](address)` becomes the words, and a bare address becomes "link".
fn links(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find('[') {
        let named = rest[at..].find("](").and_then(|middle| {
            let after = at + middle + 2;
            let end = after + rest[after..].find(')')?;
            Some((&rest[at + 1..at + middle], end + 1))
        });
        let Some((words, end)) = named else { break };
        out.push_str(&rest[..at]);
        out.push_str(words);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out.split(' ')
        .map(|w| if w.starts_with("https://") || w.starts_with("http://") { "link" } else { w })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Text that fits on the card.
pub fn short(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}\u{2026}", text[..end].trim_end()),
        None => text.into(),
    }
}

/// What is read aloud. About half a minute at most. Empty: nothing.
pub fn spoken(answer: &str, result: &str, voice: bool) -> String {
    let text = plain(answer);
    let text = match result {
        "ended" => return String::new(),
        "stopped" => return if voice { "Stopped.".into() } else { String::new() },
        "completed" if text.is_empty() => return "Done.".into(),
        "completed" | "needs_input" => text,
        _ => format!("The task did not finish. {text}").trim().to_owned(),
    };
    let Some((most, _)) = text.char_indices().nth(400) else {
        return text;
    };
    // Longer answers stop at the end of a sentence.
    let start = &text[..most];
    let cut = start.rfind(". ").filter(|at| *at >= 120).map(|at| at + 1);
    let cut = cut.or_else(|| start.rfind(' ')).unwrap_or(most);
    format!("{} The rest is in the window.", text[..cut].trim_end())
}

/// "again" and the like: the last task once more.
pub fn same_again(text: &str) -> bool {
    let text = text.trim().trim_end_matches(['.', '!']).trim_end().to_lowercase();
    matches!(
        &*text,
        "again" | "repeat" | "repeat it" | "repeat that" | "do it again" | "do that again" | "do this again"
    )
}

/// The big window keeps the last task in its box. Unless that window is in front, the person does
/// not see it, so a key never starts it.
pub fn to_start(on_pill: &str, in_window: &str, window_in_front: bool) -> String {
    let (on_pill, in_window) = (on_pill.trim(), in_window.trim());
    match (on_pill.is_empty(), window_in_front) {
        (false, _) => on_pill.into(),
        (true, true) => in_window.into(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn steps_read_like_sentences_and_typed_text_is_only_counted() {
        let (line, row) = step(&json!({"action":"click","label":"Trash","result":"verified","clicks":2,"thinking_ms":900,"acting_ms":310}));
        assert_eq!(line, "double click \"Trash\" -> verified, waited for the AI 900 ms, action 310 ms");
        assert_eq!((&*row.text, &*row.word, &*row.took), ("Double-clicked \u{201C}Trash\u{201D}", "checked", "1.2 s"));
        let (line, row) = step(&json!({"action":"text","label":"12","result":"applied_unverified","thinking_ms":1,"acting_ms":1}));
        assert!(line.starts_with("text (12 characters) -> applied_unverified"));
        assert_eq!((&*row.text, &*row.word), ("Typed 12 characters", "not sure"));
        assert_eq!(step(&json!({"action":"move","label":null,"result":"failed"})).1.text, "Moved the mouse");
        assert_eq!(seconds(12_345.0), "12 s");
    }

    #[test]
    fn answers_are_plain_words() {
        let answer = "## Result\n- **Two** windows\n```\n| a | b |\nSee [the site](https://x.y/z) or https://q.r\nTASK_COMPLETE";
        assert_eq!(plain(answer), "Result. Two windows. a, b. See the site or link.");
        assert_eq!(plain("[a] is not a link"), "[a] is not a link");
        assert_eq!(without_signals("Which one?\nNEEDS_INPUT."), "Which one?");
    }

    #[test]
    fn replies_are_spoken_briefly() {
        assert_eq!(spoken("TASK_COMPLETE", "completed", false), "Done.");
        assert_eq!(without_signals("All **four** are done.\n**TASK_COMPLETE**"), "All **four** are done.");
        assert_eq!(spoken("", "failed", true), "The task did not finish.");
        assert_eq!(spoken("Which file? NEEDS_INPUT", "needs_input", true), "Which file?");
        assert_eq!(spoken("x", "stopped", true), "Stopped.");
        assert_eq!(spoken("x", "stopped", false) + &spoken("x", "ended", true), "");
        let long = format!("{}. {}", "x".repeat(150), "\u{1F600}".repeat(300));
        let said = spoken(&long, "completed", false);
        assert_eq!(said, format!("{}. The rest is in the window.", "x".repeat(150)));
        assert!(spoken(&"\u{e9}".repeat(500), "completed", false).starts_with("\u{e9}"));
    }

    #[test]
    fn again_means_the_last_task_and_a_hidden_task_never_starts() {
        for text in ["again", "Do that again.", " repeat it", "Repeat!"] {
            assert!(same_again(text), "{text}");
        }
        for text in ["repeat after me", "again and again", "try again"] {
            assert!(!same_again(text), "{text}");
        }
        assert_eq!(to_start(" a ", "b", false), "a");
        assert_eq!(to_start("", "b", true), "b");
        assert_eq!(to_start("", "b", false), "");
    }

    #[test]
    fn known_problems_say_what_to_do() {
        assert!(friendly("Model returned HTTP 401 Unauthorized").contains("API key"));
        assert!(friendly("HTTP 503 Service Unavailable").contains("another model"));
        assert_eq!(friendly("Something else"), "Something else");
        assert_eq!(friendly("Model returned HTTP 401: Codex is not signed in to ChatGPT. Open it."), "Codex is not signed in to ChatGPT. Open it.");
        assert_eq!(short("abcdef", 3), "abc\u{2026}");
        assert_eq!(short("abc", 3), "abc");
    }
}
