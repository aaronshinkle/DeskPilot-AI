//! The Speed setting: how long the model may think before each step. Ported from Settings.cs and History.cs.
use crate::catalog;
use serde_json::{Value, json};
use std::collections::HashMap;

pub struct Speed {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}
/// The first one is the default.
pub const SPEEDS: [Speed; 4] = [
    Speed {
        id: "fastest",
        label: "Fastest (least thinking)",
        hint: "Uses the lowest thinking level the chosen model accepts.",
    },
    Speed {
        id: "turbo",
        label: "Fastest + fast lane (can cost double)",
        hint: "Also asks for the quickest server and, where the service sells one, its paid fast lane. GPT-6.1 Terra then costs about $2/$10 instead of $1/$5.",
    },
    Speed {
        id: "balanced",
        label: "Balanced (a little)",
        hint: "Slower. Try this if a model makes careless mistakes.",
    },
    Speed {
        id: "careful",
        label: "Careful (model decides)",
        hint: "Slowest. Some models then use their highest level.",
    },
];

/// An unknown name gives the default.
pub fn speed(id: &str) -> &'static Speed {
    SPEEDS.iter().find(|s| s.id == id).unwrap_or(&SPEEDS[0])
}

fn quickest(speed: &str) -> bool {
    matches!(speed, "fastest" | "turbo")
}

/// Whether the model may send up to three steps at once.
pub fn step_groups(speed: &str) -> bool {
    quickest(speed)
}

/// Which server to prefer, in OpenRouter's words. Empty leaves it to the service.
pub fn route(speed: &str) -> &'static str {
    if speed == "turbo" { "throughput" } else { "" }
}

const THINKING: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

/// Thinking levels a model accepts, quickest first. Empty when it offers no choice.
pub fn levels(model: &Value) -> String {
    let Some(reasoning) = model["reasoning"].as_object() else {
        return String::new();
    };
    let must = reasoning.get("mandatory").and_then(Value::as_bool) == Some(true);
    let listed = reasoning.get("supported_efforts");
    let accepts = |level: &str| match listed {
        None => level == "none",
        Some(Value::Array(some)) => some.iter().any(|v| v == level),
        Some(_) => true,
    };
    let fits = |level: &&str| accepts(level) && !(must && *level == "none");
    THINKING.into_iter().filter(fits).collect::<Vec<_>>().join(",")
}

/// The level to ask for. Empty leaves the model's own. `None` means the levels are not known,
/// because the list has not arrived yet or the model is brand new.
pub fn effort(speed: &str, levels: Option<&str>, service: &str) -> String {
    // These take only an on/off switch.
    if matches!(service, "deepseek" | "ollama") {
        return if quickest(speed) { "none" } else { "" }.into();
    }
    if speed == "careful" || !matches!(service, "openrouter" | "openai" | "gemini" | "xai") {
        return String::new();
    }
    let Some(levels) = levels else {
        return if service == "openrouter" { "low" } else { "" }.into();
    };
    // Direct services do not document the two lowest levels for every model.
    let little = speed == "balanced" || service != "openrouter";
    let level = levels
        .split(',')
        .find(|l| !little || !matches!(*l, "none" | "minimal"));
    level.unwrap_or_default().into()
}

/// The name of a model in OpenRouter's list, also when it is used directly at its maker.
pub fn list_name(service: &str, model: &str) -> String {
    let Some(vendor) = catalog::service(service).and_then(|s| s.vendor) else {
        return if service == "openrouter" { model } else { "" }.into();
    };
    let model = model.strip_prefix(&format!("{vendor}/")).unwrap_or(model);
    let lower = model.to_ascii_lowercase();
    if service == "deepseek"
        && matches!(
            &*lower,
            "deepseek-flash" | "deepseek-v4-flash" | "deepseek-v4-flash-vision-exp"
        )
    {
        return "deepseek/deepseek-v4.1-flash-1214".into();
    }
    // Anthropic itself writes claude-opus-5-5, OpenRouter claude-opus-5.5.
    let digit = |s: &str| s.len() == 1 && s.as_bytes()[0].is_ascii_digit();
    if service == "anthropic"
        && let Some((start, last)) = model.rsplit_once('-')
        && digit(last)
        && start.rsplit_once('-').is_some_and(|(_, n)| digit(n))
    {
        return format!("{vendor}/{start}.{last}");
    }
    format!("{vendor}/{model}")
}

/// When a model came out, in seconds since 1970, if it can do the work: see pictures and use tools.
/// Otherwise 0. Variants such as ":batch" answer too late or are the same model again, and "~" names
/// only point to another one.
fn fresh(m: &Value) -> i64 {
    let id = m["id"].as_str().unwrap_or_default();
    let has = |list: &Value, word: &str| list.as_array().is_some_and(|l| l.iter().any(|x| x == word));
    let fits = !id.contains(':')
        && !id.starts_with('~')
        && crate::text::slug(id)
        && has(&m["architecture"]["input_modalities"], "image")
        && has(&m["supported_parameters"], "tools");
    if fits { m["created"].as_f64().unwrap_or(0.0) as i64 } else { 0 }
}

/// Name and note of the newest models that the built-in list does not have yet, newest first.
/// `now` in seconds since 1970.
pub fn new_models(bytes: &[u8], now: i64) -> Vec<(String, String)> {
    const DAYS: i64 = 60;
    const MOST: usize = 12;
    let list = serde_json::from_slice::<Value>(bytes).unwrap_or_default();
    let known = |id: &str| catalog::MODELS.iter().any(|m| m.slug == id);
    let mut new: Vec<_> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| Some((m["n"].as_i64()?, m["id"].as_str()?, m)))
        .filter(|(at, id, _)| *at > now - DAYS * 86_400 && !known(id))
        .collect();
    new.sort_by_key(|(at, _, _)| std::cmp::Reverse(*at));
    let price = |v: &Value| format!("${:.2}", v.as_f64().unwrap_or(0.0) * 1e6);
    let note = |at: i64, m: &Value| {
        let days = (now - at).max(0) / 86_400;
        let age = match days {
            0 => "New today".to_owned(),
            1 => "New since yesterday".to_owned(),
            n => format!("New, {n} days old"),
        };
        format!("{age}, not tried yet ({}/{})", price(&m["p"]), price(&m["c"]))
    };
    new.into_iter().take(MOST).map(|(at, id, m)| (id.to_owned(), note(at, m))).collect()
}

/// What is kept of OpenRouter's public model list. The same file as on Windows.
#[derive(Default)]
pub struct ModelList(HashMap<String, String>);

impl ModelList {
    /// The small file made from the full list. `None` if the answer is not such a list.
    pub fn shrink(answer: &Value) -> Option<Vec<u8>> {
        let number = |v: &Value| {
            let text = v.as_str().and_then(|s| s.parse::<f64>().ok());
            text.or_else(|| v.as_f64()).filter(|n| n.is_finite())
        };
        let list = answer["data"].as_array()?;
        let slim: Vec<_> = list
            .iter()
            .filter(|m| m["id"].is_string() && m["pricing"].is_object())
            .map(|m| {
                let price = &m["pricing"];
                let paid = |key: &str| number(&price[key]);
                let reused = paid("input_cache_read").or_else(|| paid("prompt"));
                json!({"id":m["id"],"p":paid("prompt"),"c":paid("completion"),"r":reused,"e":levels(m),"n":fresh(m)})
            })
            .collect();
        (!slim.is_empty()).then(|| Value::from(slim).to_string().into_bytes())
    }

    /// Damaged contents give an empty list.
    pub fn read(bytes: &[u8]) -> Self {
        let list = serde_json::from_slice::<Value>(bytes).unwrap_or_default();
        let entry = |m: &Value| Some((m["id"].as_str()?.to_owned(), m["e"].as_str()?.to_owned()));
        Self(list.as_array().into_iter().flatten().filter_map(entry).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `name` as from [`list_name`]. "model:free" counts as "model" unless it is listed itself.
    pub fn levels(&self, name: &str) -> Option<&str> {
        let short = name.split(':').next().unwrap_or_default();
        self.0.get(name).or_else(|| self.0.get(short)).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_are_quickest_first_and_never_off_when_thinking_is_mandatory() {
        for (reasoning, want) in [
            (json!({"mandatory":false,"supported_efforts":["max","high","low","none"]}), "none,low,high,max"),
            (json!({"mandatory":true,"supported_efforts":["high","none","medium"]}), "medium,high"),
            (json!({"mandatory":true,"supported_efforts":null}), "minimal,low,medium,high,xhigh,max"),
            (json!({"mandatory":false}), "none"),
            (json!({"mandatory":true}), ""),
            (json!(null), ""),
        ] {
            assert_eq!(levels(&json!({"id":"x","reasoning":reasoning})), want);
        }
        assert_eq!(levels(&json!({"id":"x"})), "");
    }

    #[test]
    fn each_speed_asks_for_the_right_level() {
        for case in [
            "fastest|none,low,high|openrouter|none",
            "turbo|none,low|openrouter|none",
            "balanced|none,low,high|openrouter|low",
            "balanced|none|openrouter|",
            "careful|none,low|openrouter|",
            "fastest|medium,high|openrouter|medium",
            "fastest||openrouter|",
            "fastest|?|openrouter|low",
            "fastest|none,low|openai|low",
            "fastest|?|openai|",
            "fastest|?|deepseek|none",
            "balanced|?|deepseek|",
            "turbo|?|ollama|none",
            "fastest|low|anthropic|",
            "fastest|low|mistral|",
        ] {
            let p: Vec<_> = case.split('|').collect();
            let known = (p[1] != "?").then_some(p[1]);
            assert_eq!(effort(p[0], known, p[2]), p[3], "{case}");
        }
        assert_eq!(speed("nonsense").id, "fastest");
        assert_eq!((route("turbo"), route("fastest")), ("throughput", ""));
        assert!(step_groups("fastest") && step_groups("turbo"));
        assert!(!step_groups("balanced") && !step_groups("careful"));
    }

    #[test]
    fn models_used_directly_are_found_in_the_list() {
        for (service, model, name) in [
            ("openrouter", "google/gemini-3.8-flash", "google/gemini-3.8-flash"),
            ("openai", "gpt-6.2-sol", "openai/gpt-6.2-sol"),
            ("openai", "openai/gpt-6.1-terra", "openai/gpt-6.1-terra"),
            ("anthropic", "claude-opus-5-5", "anthropic/claude-opus-5.5"),
            ("anthropic", "claude-opus-5-20261001", "anthropic/claude-opus-5-20261001"),
            ("anthropic", "claude-opus-5", "anthropic/claude-opus-5"),
            ("deepseek", "deepseek-flash", "deepseek/deepseek-v4.1-flash-1214"),
            ("deepseek", "deepseek-v4-pro", "deepseek/deepseek-v4-pro"),
            ("nobody", "x", ""),
        ] {
            assert_eq!(list_name(service, model), name);
        }
    }

    #[test]
    fn the_list_survives_being_stored_and_damaged() {
        let answer = json!({"data":[
            {"id":"a/b","pricing":{"prompt":"0.000001","completion":"0.000005"},"reasoning":{"mandatory":true,"supported_efforts":["low","high"]}},
            {"id":"a/no-price"},
            {"id":"a/plain","pricing":{"prompt":"0","completion":"0"}},
        ]});
        let bytes = ModelList::shrink(&answer).unwrap();
        let first = &serde_json::from_slice::<Value>(&bytes).unwrap()[0];
        assert_eq!(*first, json!({"id":"a/b","p":1e-6,"c":5e-6,"r":1e-6,"e":"low,high","n":0}));
        let list = ModelList::read(&bytes);
        assert_eq!(list.levels("a/b"), Some("low,high"));
        assert_eq!(list.levels("a/b:free"), Some("low,high"));
        assert_eq!((list.levels("a/plain"), list.levels("a/no-price")), (Some(""), None));

        for bad in [&b""[..], b"{", b"{}", b"[1,{\"id\":2}]"] {
            assert!(ModelList::read(bad).is_empty());
        }
        for bad in [json!({}), json!({"error":"x"}), json!({"data":[]})] {
            assert!(ModelList::shrink(&bad).is_none());
        }
    }

    #[test]
    fn new_models_are_offered_when_they_can_do_the_work() {
        const DAY: i64 = 86_400;
        let now = 1_800_000_000;
        let model = |id: &str, age: i64, sees: &str, takes: &str| {
            json!({"id":id,"created":now - age * DAY,"pricing":{"prompt":"0.0000003","completion":"0.0000012","input_cache_read":"0.0000001"},
                "architecture":{"input_modalities":["text", sees]},"supported_parameters":["temperature", takes]})
        };
        let answer = json!({"data":[
            model("a/older", 20, "image", "tools"),
            model("a/newest", 0, "image", "tools"),
            model("a/newest:batch", 0, "image", "tools"),
            model("~a/latest", 0, "image", "tools"),
            model("a/blind", 1, "audio", "tools"),
            model("a/no-hands", 1, "image", "logprobs"),
            model("a/old", 61, "image", "tools"),
            model(catalog::MODELS[0].slug, 1, "image", "tools"),
        ]});
        let bytes = ModelList::shrink(&answer).unwrap();
        let new = new_models(&bytes, now);
        assert_eq!(new.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["a/newest", "a/older"]);
        assert_eq!(new[0].1, "New today, not tried yet ($0.30/$1.20)");
        assert_eq!(new[1].1, "New, 20 days old, not tried yet ($0.30/$1.20)");
        assert!(new_models(b"{broken", now).is_empty());
        // The list of an older version has no dates.
        assert!(new_models(br#"[{"id":"a/b","p":1,"c":1,"e":""}]"#, now).is_empty());
    }
}
