//! What a run did and cost, read from the engine's own logs.
use serde_json::{Map, Value};
use std::{
    collections::HashMap,
    fs,
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct RunStats {
    pub session: String,
    pub steps: usize,
    pub clicks: u32,
    pub landed: u32,
    pub keys: u32,
    pub failed: u32,
    pub named_missed: u32,
    pub spatial: u32,
    pub lines: Vec<String>,
}

type Row = Map<String, Value>;

pub(crate) fn text(d: &Row, key: &str) -> String {
    match d.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    }
}
pub(crate) fn number(d: &Row, key: &str) -> Option<f64> {
    match d.get(key)? {
        Value::String(s) => s.trim().parse().ok(),
        v => v.as_f64(),
    }
    .filter(|n| n.is_finite())
}

/// Log rows between two times, in milliseconds since 1970.
fn rows(dir: &Path, prefix: &str, from: u64, to: u64) -> Vec<Row> {
    let mut out = vec![];
    let oldest = UNIX_EPOCH + Duration::from_millis(from.saturating_sub(60_000));
    for file in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = file.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with(prefix) || !name.ends_with(".jsonl") {
            continue;
        }
        if file
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t < oldest)
        {
            continue;
        }
        let Ok(bytes) = fs::read(file.path()) else {
            continue;
        };
        for line in String::from_utf8_lossy(&bytes).lines() {
            // The engine may still be writing the last line.
            let Ok(Value::Object(row)) = serde_json::from_str(line) else {
                continue;
            };
            if number(&row, "timestamp_ms").is_some_and(|t| t >= from as f64 && t <= to as f64) {
                out.push(row);
            }
        }
    }
    out
}

fn step(s: &Row) -> String {
    let action = text(s, "action");
    let point = s
        .get("descriptor")
        .and_then(|d| d.get("point"))
        .and_then(Value::as_array)
        .and_then(|p| Some((p.first()?.as_f64()?, p.get(1)?.as_f64()?)));
    let place = match point {
        Some((x, y)) => format!(" at {:.0}%, {:.0}% of the screen", x * 100.0, y * 100.0),
        None if action == "click" || action == "focus" => " on a named element".into(),
        None => String::new(),
    };
    let how = text(s, "disposition");
    let how = match how.as_str() {
        "verified" => "done (checked)",
        "executed" => "done",
        "applied_unverified" => "done (not checked)",
        "failed" => "missed",
        other => other,
    };
    format!("{action}{place} | {how}")
}

impl RunStats {
    /// None when there is no log, or more than one session wrote to it at that time.
    pub fn read(telemetry: &Path, from: u64, to: u64) -> Option<Self> {
        let mut best: HashMap<String, Vec<Value>> = HashMap::new();
        for mut row in rows(telemetry, "history-", from, to) {
            let id = text(&row, "session_id");
            let Some(Value::Array(steps)) = row.remove("steps") else {
                continue;
            };
            if best.get(&id).is_none_or(|old| old.len() <= steps.len()) {
                best.insert(id, steps);
            }
        }
        if best.len() != 1 {
            return None;
        }
        let (session, steps) = best.into_iter().next()?;
        let all: Vec<&Row> = steps.iter().filter_map(Value::as_object).collect();
        let mut r = Self {
            session,
            steps: all.len(),
            ..Self::default()
        };
        for s in &all {
            let (action, how) = (text(s, "action"), text(s, "disposition"));
            let named = s.get("descriptor").is_some_and(Value::is_string);
            r.failed += u32::from(how == "failed");
            r.keys += u32::from(action == "key" || action == "text");
            if action != "click" {
                continue;
            }
            r.clicks += 1;
            r.landed += u32::from(how == "verified" || how == "executed");
            if !named {
                r.spatial += 1;
            } else if how == "failed" {
                r.named_missed += 1;
            }
        }
        r.lines = all.iter().take(150).map(|s| step(s)).collect();
        Some(r)
    }
}

/// Dollars. The engine's own cost when it knows the price, otherwise tokens times `price` (in, out; per token).
pub fn cost(
    telemetry: &Path,
    from: u64,
    to: u64,
    price: Option<(f64, f64)>,
    only: Option<&str>,
) -> Option<f64> {
    let (mut total, mut input, mut output, mut found) = (0.0, 0.0, 0.0, false);
    let mut session: Option<String> = None;
    for u in rows(telemetry, "usage-", from, to) {
        let id = text(&u, "session_id");
        if only.is_some_and(|o| o != id) {
            continue;
        }
        if session.as_ref().is_some_and(|s| *s != id) {
            return None;
        }
        session = Some(id);
        if let Some(n) = number(&u, "micro_usd") {
            total += n / 1e6;
            found = true;
        } else {
            input += number(&u, "input_tokens").unwrap_or(0.0);
            output += number(&u, "output_tokens").unwrap_or(0.0);
        }
    }
    if input + output > 0.0 {
        let (i, o) = price?;
        total += input * i + output * o;
        found = true;
    }
    found.then(|| (total * 1e5).round() / 1e5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;
    fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
    }
    fn log(name: &str, lines: &[String]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join(name), lines.join("\n")).unwrap();
        d
    }
    #[test]
    fn counts_the_longest_record_of_one_session() {
        let t = now();
        let steps = r#"[{"action":"click","descriptor":"Save","disposition":"failed"},{"action":"click","descriptor":{"point":[0.5,0.25]},"disposition":"verified"},{"action":"text","disposition":"executed"}]"#;
        let d = log(
            "history-x.jsonl",
            &[
                format!(r#"{{"timestamp_ms":{t},"session_id":"a","steps":{steps}}}"#),
                format!(r#"{{"timestamp_ms":{t},"session_id":"a","steps":[]}}"#),
                format!(
                    r#"{{"timestamp_ms":{},"session_id":"old","steps":{steps}}}"#,
                    t - 99_000
                ),
                r#"{"timestamp_ms":"#.into(),
            ],
        );
        let r = RunStats::read(d.path(), t - 1000, t + 1000).unwrap();
        assert_eq!(
            (
                r.steps,
                r.clicks,
                r.landed,
                r.keys,
                r.failed,
                r.named_missed,
                r.spatial
            ),
            (3, 2, 1, 1, 1, 1, 1)
        );
        assert_eq!(
            r.lines,
            [
                "click on a named element | missed",
                "click at 50%, 25% of the screen | done (checked)",
                "text | done"
            ]
        );
    }
    #[test]
    fn two_sessions_are_not_guessed_at() {
        let t = now();
        let row =
            |id| format!(r#"{{"timestamp_ms":{t},"session_id":"{id}","steps":[],"micro_usd":5}}"#);
        let d = log("history-x.jsonl", &[row("a"), row("b")]);
        fs::copy(
            d.path().join("history-x.jsonl"),
            d.path().join("usage-x.jsonl"),
        )
        .unwrap();
        assert_eq!(RunStats::read(d.path(), t - 1, t + 1), None);
        assert_eq!(cost(d.path(), t - 1, t + 1, None, None), None);
        assert_eq!(cost(d.path(), t - 1, t + 1, None, Some("a")), Some(0.00001));
        assert_eq!(RunStats::read(&d.path().join("missing"), 0, t), None);
    }
    #[test]
    fn cost_uses_the_price_only_when_needed() {
        let t = now();
        let tokens = format!(
            r#"{{"timestamp_ms":{t},"session_id":"a","input_tokens":1000,"output_tokens":100}}"#
        );
        let known = format!(r#"{{"timestamp_ms":{t},"session_id":"a","micro_usd":2500}}"#);
        let d = log("usage-x.jsonl", &[tokens, known]);
        assert_eq!(cost(d.path(), t, t, Some((1e-6, 5e-6)), None), Some(0.004));
        assert_eq!(cost(d.path(), t, t, None, None), None);
    }
}
