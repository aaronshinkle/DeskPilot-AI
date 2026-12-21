//! Read only bounded usage telemetry. Never enumerate a profile or emit raw records.
use crate::{run_cost, Charge, Usage};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::Path,
};

fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn count(v: &Value) -> Option<u64> {
    if v.is_null() {
        Some(0)
    } else {
        number(v)
    }
}
fn plain(p: &Path) -> bool {
    let Ok(m) = fs::symlink_metadata(p) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !m.file_type().is_symlink()
}
fn permitted(p: &Path, prefix: &str) -> bool {
    let Some(dir) = p.parent() else { return false };
    let Some(app) = dir.parent() else {
        return false;
    };
    let Some(config) = app.parent() else {
        return false;
    };
    let Some(n) = p.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    p.is_absolute()
        && n.starts_with(prefix)
        && n.ends_with(".jsonl")
        && !n.contains(':')
        && dir.ends_with("telemetry")
        && (app.ends_with("deskpilot") || app.ends_with("deskdive"))
        && config.ends_with(".config")
        && [p, dir, app, config].iter().all(|x| plain(x))
        && p.is_file()
}
fn read_rows(
    q: &Value,
    prefix: &str,
    mut accept: impl FnMut(Value) -> Option<()>,
) -> Option<String> {
    let start = q["start"].as_i64()?;
    let end = q["end"].as_i64()?;
    if start > end {
        return None;
    }
    let mut source = None;
    let mut session = None;
    let mut remaining = 64 * 1024 * 1024u64;
    let files = q["files"].as_array()?;
    if files.len() > 256 {
        return None;
    }
    let mut visited = std::collections::HashSet::new();
    for path in files {
        let p = Path::new(path.as_str()?);
        if !permitted(p, prefix) || !visited.insert(p) {
            return None;
        }
        let file = File::open(p).ok()?;
        let size = file.metadata().ok()?.len();
        remaining = remaining.checked_sub(size)?;
        let mut reader = BufReader::new(file.take(size));
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let n = reader
                .by_ref()
                .take(1_048_577)
                .read_until(b'\n', &mut buf)
                .ok()?;
            if n == 0 {
                break;
            }
            if n > 1_048_576 {
                return None;
            }
            let bytes = buf.strip_prefix(&[239, 187, 191]).unwrap_or(&buf);
            if bytes.iter().all(|b| b.is_ascii_whitespace()) {
                continue;
            }
            let row: Value = serde_json::from_slice(bytes).ok()?;
            let t = i64::try_from(number(&row["timestamp_ms"])?).ok()?;
            if !(start..=end).contains(&t) {
                continue;
            }
            let id = match &row["session_id"] {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => return None,
            };
            if let Some(known) = q["session"].as_str() {
                if !known.is_empty() && !id.is_empty() && id != known {
                    continue;
                }
            }
            if source.is_some_and(|s| Some(s) != p.parent())
                || session.as_ref().is_some_and(|s| s != &id)
            {
                return None;
            }
            source = p.parent();
            session = Some(id);
            accept(row)?;
        }
    }
    session
}

pub fn history(input: &str) -> Option<String> {
    let q: Value = serde_json::from_str(input).ok()?;
    let mut best = Vec::new();
    let session = read_rows(&q, "history-", |mut row| {
        let steps = row["steps"].as_array_mut()?;
        if steps.len() >= best.len() {
            best = std::mem::take(steps)
        }
        Some(())
    })?;
    if best.is_empty() {
        return None;
    }
    let (mut clicks, mut keys, mut failed, mut named_misses, mut spatial, mut landed) =
        (0, 0, 0, 0, 0, 0);
    let mut lines = Vec::new();
    for step in &best {
        let action = step["action"].as_str().unwrap_or("step");
        let disposition = step["disposition"].as_str().unwrap_or("unknown");
        let named = step["descriptor"].is_string();
        if action == "click" {
            clicks += 1;
            if !named {
                spatial += 1
            }
            if named && disposition == "failed" {
                named_misses += 1
            }
            if matches!(disposition, "executed" | "verified") {
                landed += 1
            }
        }
        if matches!(action, "key" | "text") {
            keys += 1
        }
        if disposition == "failed" {
            failed += 1
        }
        if lines.len() >= 150 {
            continue;
        }
        // Keep only categories and screen coordinates. Drop all payload text.
        let label = match action {
            "click" | "focus" | "key" | "text" | "move" | "drag" | "scroll" | "wait"
            | "screenshot" | "shell" | "open" | "type" | "press" | "hotkey" => action,
            _ => "step",
        };
        let mut location = String::new();
        let point = &step["descriptor"]["point"];
        if let (Some(x), Some(y)) = (point[0].as_f64(), point[1].as_f64()) {
            if (0.0..=1.).contains(&x) && (0.0..=1.).contains(&y) {
                location = format!(" at {:.0}%, {:.0}% of the screen", 100. * x, 100. * y)
            }
        } else if named && matches!(action, "click" | "focus") {
            location = " on a named element".to_owned()
        }
        let result = match disposition {
            "verified" => "done (checked)",
            "executed" => "done",
            "applied_unverified" => "done (not checked)",
            "failed" => "missed",
            _ => "unknown",
        };
        lines.push(format!("{label}{location} | {result}"));
    }
    if session.len() > 256 {
        return None;
    }
    Some(serde_json::json!({"session":session,"steps":best.len(),"clicks":clicks,"keys":keys,"failed":failed,"namedMisses":named_misses,"spatial":spatial,"landed":landed,"lines":lines}).to_string())
}

pub fn scan(input: &str) -> Option<f64> {
    let q: Value = serde_json::from_str(input).ok()?;
    let start = q["start"].as_i64()?;
    let mut micros = 0u64;
    let mut ins = 0u64;
    let mut outs = 0u64;
    let mut billed = false;
    let session = read_rows(&q, "usage-", |row| {
        let amount = &row["micro_usd"];
        if !amount.is_null() && amount.as_str() != Some("") {
            micros = micros.checked_add(number(amount)?)?;
            billed = true;
        } else {
            let i = count(&row["input_tokens"])?;
            let o = count(&row["output_tokens"])?;
            if i == 0 && o == 0 {
                return None;
            }
            ins = ins.checked_add(i)?;
            outs = outs.checked_add(o)?;
        }
        Some(())
    })?;
    let entry = |charge| Usage {
        timestamp_ms: start,
        session: Some(&session),
        source: "single",
        charge,
    };
    let mut rows = Vec::new();
    if billed {
        rows.push(entry(Charge::MicroUsd(micros)))
    }
    if ins != 0 || outs != 0 {
        rows.push(entry(Charge::Tokens {
            input: ins,
            output: outs,
        }))
    }
    let prices = q["prompt"].as_f64().zip(q["completion"].as_f64());
    if prices.is_none() && (ins != 0 || outs != 0) {
        return Some(-2.);
    }
    run_cost(&rows, start, q["end"].as_i64()?, None, prices).map(|c| c.usd)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn file_boundaries() {
        let root = std::env::temp_dir().join(format!(
            "deskpilot-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = root.join(".config/deskpilot/telemetry");
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("usage-test.jsonl");
        let mut q = json!({"start":10,"end":20,"files":[p]});
        let a = json!({"timestamp_ms":10,"session_id":"a","micro_usd":20000});
        let b = json!({"timestamp_ms":20,"session_id":"a","input_tokens":100});
        fs::write(&p, format!("{a}\n{b}\n")).unwrap();
        assert_eq!(scan(&q.to_string()), Some(-2.));
        q["prompt"] = json!(0.0001);
        q["completion"] = json!(0.0002);
        assert_eq!(scan(&q.to_string()), Some(0.03));
        let c = json!({"timestamp_ms":19,"session_id":"b","micro_usd":2000});
        fs::write(&p, format!("{a}\n{c}")).unwrap();
        assert_eq!(scan(&q.to_string()), None);
        q["session"] = json!("a");
        assert_eq!(scan(&q.to_string()), Some(0.02));
        fs::write(&p, format!("{a}\n{{")).unwrap();
        assert_eq!(scan(&q.to_string()), None);
        assert!(!permitted(&dir.join("history-test.jsonl"), "usage-"));
        let h = dir.join("history-test.jsonl");
        let q = json!({"start":10,"end":20,"files":[h]});
        let short = json!({"timestamp_ms":11,"session_id":"a","steps":[]});
        let step =
            json!({"action":"click","descriptor":{"point":[0.3,0.5]},"disposition":"verified"});
        let row = json!({"timestamp_ms":12,"session_id":"a","steps":[step,{"action":"text","descriptor":"private fixture","disposition":"executed"},{"action":"click","descriptor":"private fixture","disposition":"failed"}]});
        fs::write(&h, format!("{short}\n{row}\n{short}")).unwrap();
        let result = history(&q.to_string()).unwrap();
        assert!(!result.contains("private fixture"));
        let obj: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(obj["steps"], 3);
        assert_eq!(obj["clicks"], 2);
        assert_eq!(obj["landed"], 1);
        assert_eq!(obj["keys"], 1);
        assert_eq!(obj["namedMisses"], 1);
        assert!(result.contains("30%, 50%"));
        fs::write(&h, format!("{row}\n{c}")).unwrap();
        assert_eq!(history(&q.to_string()), None);
        fs::remove_file(h).unwrap();
        fs::remove_file(p).unwrap();
        for path in dir.ancestors().take(4) {
            fs::remove_dir(path).unwrap()
        }
    }
}
