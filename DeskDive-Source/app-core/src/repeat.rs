//! Repeat mode planning, prompt wrapping, stop rules, and 10-round history cap.
//! Ported from DeskPilotAI-App/Repeat.cs.
use crate::state::RunEntry;

pub const NOTHING_LEFT: &str = "NOTHING_LEFT";
pub const ENDLESS: i32 = -1;
pub const MAX_ROUNDS: i32 = 1000;
pub const FAIL_LIMIT: u32 = 3;
pub const KEEP_ROUNDS: usize = 10;

pub const REPEAT_CHOICES: &[&str] = &[
    "Once",
    "5 times",
    "10 times",
    "25 times",
    "50 times",
    "100 times",
    "Until I stop it",
];

pub const WAIT_CHOICES: &[(&str, u32)] = &[
    ("No wait", 1),
    ("Wait 10 seconds", 10),
    ("Wait 30 seconds", 30),
    ("Wait 1 minute", 60),
    ("Wait 5 minutes", 300),
    ("Wait 15 minutes", 900),
    ("Wait 1 hour", 3600),
];

/// Parses the Repeat selector value:
/// - `1` = run once
/// - `ENDLESS` (`-1`) = repeat until stopped
/// - `2..=MAX_ROUNDS` = repeat N times
/// - `0` = not understood / out of range
pub fn parse_times(s: &str) -> i32 {
    let lower = s.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.starts_with("once") {
        return 1;
    }
    if lower.starts_with("until") {
        return ENDLESS;
    }
    let digits_end = lower
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if digits_end == 0 || digits_end > 4 {
        return 0;
    }
    let suffix = lower[digits_end..].trim();
    if !(suffix.is_empty() || suffix == "time" || suffix == "times" || suffix == "x") {
        return 0;
    }
    match lower[..digits_end].parse::<i32>() {
        Ok(n) if (1..=MAX_ROUNDS).contains(&n) => n,
        _ => 0,
    }
}

pub fn round_name(round: i32, rounds: i32) -> String {
    if rounds > 0 {
        format!("Round {round} of {rounds}")
    } else {
        format!("Round {round}")
    }
}

/// Wraps a repeated task prompt with the round number and previous-round summary warning.
pub fn round_prompt(base_prompt: &str, round: i32, rounds: i32, last_round: &str) -> String {
    if rounds == 0 {
        return base_prompt.to_owned();
    }
    let rn = round_name(round, rounds).to_ascii_lowercase();
    let mut s = format!(
        "{base_prompt}\n(This is {rn} of a repeated task. Do the task once, starting from what is on the screen now, then finish; the next round starts by itself. If everything is already done and nothing is left to repeat, write {NOTHING_LEFT} in the final answer."
    );
    let trimmed = last_round.trim();
    if !trimmed.is_empty() {
        s.push_str(&format!(
            " The previous round ended with this report, which may be wrong, so trust the screen: \"{trimmed}\""
        ));
    }
    s.push(')');
    s
}

/// Collapses whitespace and caps the previous-round summary at 300 characters.
pub fn format_last_round(text: &str) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(300).collect()
}

/// Returns the human-readable reason the repeat series should end, or `None` to continue.
pub fn repeat_end(
    final_state: &str,
    stopped: bool,
    armed: bool,
    answer: &str,
    failures: u32,
    round: i32,
    rounds: i32,
) -> Option<String> {
    if stopped || final_state == "stopped" {
        return Some("you stopped it".into());
    }
    if final_state == "needs_input" {
        return Some("the AI needs you".into());
    }
    if final_state == "completed" && answer.contains(NOTHING_LEFT) {
        return Some("the AI says nothing is left to do".into());
    }
    if rounds > 0 && round >= rounds {
        return Some("that was the last round".into());
    }
    if failures >= FAIL_LIMIT {
        return Some(format!("{FAIL_LIMIT} rounds in a row failed"));
    }
    if !armed {
        return Some("the stop keys could not be prepared for the next round".into());
    }
    None
}

/// Keeps at most `keep` (typically 10) newest rounds belonging to `series` in `runs`,
/// leaving runs from other series or non-repeated tasks untouched.
pub fn trim_series_history(runs: &mut Vec<RunEntry>, series: &str, keep: usize) {
    if series.is_empty() {
        return;
    }
    let mut seen = 0usize;
    runs.retain(|r| {
        if r.series == series {
            seen += 1;
            seen <= keep
        } else {
            true
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_times_accepts_presets_numbers_and_rejects_bad_input() {
        assert_eq!(parse_times(""), 1);
        assert_eq!(parse_times("Once"), 1);
        assert_eq!(parse_times("Until I stop it"), ENDLESS);
        assert_eq!(parse_times("10 times"), 10);
        assert_eq!(parse_times("25x"), 25);
        assert_eq!(parse_times("1000"), 1000);
        assert_eq!(parse_times("0"), 0);
        assert_eq!(parse_times("1001"), 0);
        assert_eq!(parse_times("banana"), 0);
    }

    #[test]
    fn repeat_end_enforces_all_stop_rules() {
        assert_eq!(
            repeat_end("completed", true, true, "ok", 0, 1, 5).as_deref(),
            Some("you stopped it")
        );
        assert_eq!(
            repeat_end("stopped", false, true, "ok", 0, 1, 5).as_deref(),
            Some("you stopped it")
        );
        assert_eq!(
            repeat_end("needs_input", false, true, "help", 0, 1, 5).as_deref(),
            Some("the AI needs you")
        );
        assert_eq!(
            repeat_end("completed", false, true, "All done. NOTHING_LEFT", 0, 1, ENDLESS).as_deref(),
            Some("the AI says nothing is left to do")
        );
        assert_eq!(
            repeat_end("completed", false, true, "ok", 0, 5, 5).as_deref(),
            Some("that was the last round")
        );
        assert_eq!(
            repeat_end("failed", false, true, "err", 3, 3, ENDLESS).as_deref(),
            Some("3 rounds in a row failed")
        );
        assert_eq!(
            repeat_end("completed", false, false, "ok", 0, 1, ENDLESS).as_deref(),
            Some("the stop keys could not be prepared for the next round")
        );
        assert_eq!(
            repeat_end("completed", false, true, "ok", 0, 1, 5),
            None
        );
    }

    #[test]
    fn round_prompt_includes_round_number_and_previous_summary_warning() {
        let p = round_prompt("Check inbox", 2, 10, "Archived 3 messages");
        assert!(p.contains("round 2 of 10"));
        assert!(p.contains(NOTHING_LEFT));
        assert!(p.contains("may be wrong, so trust the screen"));
        assert!(p.contains("Archived 3 messages"));
    }

    #[test]
    fn trim_series_history_caps_only_matching_series_at_keep() {
        let mut runs = Vec::new();
        for i in 0..14 {
            runs.push(RunEntry {
                prompt: format!("round-{i}"),
                series: "s1".into(),
                ..Default::default()
            });
        }
        runs.push(RunEntry {
            prompt: "other-task".into(),
            series: "s2".into(),
            ..Default::default()
        });
        trim_series_history(&mut runs, "s1", KEEP_ROUNDS);
        let s1_count = runs.iter().filter(|r| r.series == "s1").count();
        assert_eq!(s1_count, 10);
        assert_eq!(runs.len(), 11);
        assert_eq!(runs[0].prompt, "round-0");
        assert_eq!(runs[9].prompt, "round-9");
        assert_eq!(runs[10].prompt, "other-task");
    }
}
