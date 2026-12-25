//! Click positions in other forms than the declared one. Some models, Qwen above all, write
//! `[0.4, 0.3]` instead of `{"x":0.4,"y":0.3}` or leave out the `target` around it, and repeat
//! that after every refusal. Only a call that was refused as it is comes here.

use std::sync::atomic::{AtomicU8, Ordering};

use serde_json::{Map, Value, json};

use crate::models::motor::quick;

const THOUSAND: u8 = 1;
const Y_FIRST: u8 = 2;
static HABITS: AtomicU8 = AtomicU8::new(0);
/// Those of the stronger model while it has taken over, otherwise NOBODY.
static HELPER: AtomicU8 = AtomicU8::new(NOBODY);
const NOBODY: u8 = u8::MAX;

/// What the model was trained to write when it points at something: thousandths of the picture, and
/// Gemini with y before x. For all others a number above 1 stays an error, as it may be pixels.
pub fn set_model(model: &str) {
    HABITS.store(habits(model), Ordering::Relaxed);
    led_by(None);
}

/// Another model has taken over, or the chosen one goes on.
pub(super) fn led_by(model: Option<&str>) {
    HELPER.store(model.map_or(NOBODY, habits), Ordering::Relaxed);
}

fn habits(model: &str) -> u8 {
    let model = model.to_lowercase();
    if model.contains("gemini") {
        THOUSAND | Y_FIRST
    } else if ["qwen", "glm"].iter().any(|name| model.contains(name)) {
        THOUSAND
    } else {
        0
    }
}

const PLACES: [&str; 8] = [
    "point",
    "coordinate",
    "coordinates",
    "position",
    "location",
    "center",
    "bbox_2d",
    "bbox",
];
const LABELS: [&str; 6] = ["name", "query", "label", "element", "text", "description"];
/// Said beside the action. It changes nothing about it.
const TALK: [&str; 5] = [
    "reason",
    "thought",
    "observation",
    "expected_effect",
    "expectation",
];

/// Field names that are safe to write to the log.
pub(super) fn known(key: &str) -> bool {
    matches!(key, "x" | "y" | "target")
        || PLACES.contains(&key)
        || LABELS.contains(&key)
        || TALK.contains(&key)
}

/// The same call in the declared form, or None when it cannot be read without guessing.
pub(super) fn tidy(tool: &str, args: &Value) -> Option<Value> {
    let habits = match HELPER.load(Ordering::Relaxed) {
        NOBODY => HABITS.load(Ordering::Relaxed),
        habits => habits,
    };
    tidy_as(tool, args, habits, quick::on())
}

fn tidy_as(tool: &str, args: &Value, habits: u8, by_name: bool) -> Option<Value> {
    let fields = args.as_object()?;
    match tool {
        "action_block" => {
            let steps = match fields.get("steps")? {
                Value::Array(steps) => steps.clone(),
                Value::String(text) => serde_json::from_str(text).ok()?,
                _ => return None,
            };
            let steps = steps
                .into_iter()
                .map(|step| {
                    let step = usual_name(step)?;
                    let (name, args) = step.as_object().filter(|s| s.len() == 1)?.iter().next()?;
                    if !matches!(name.as_str(), "click" | "move" | "scroll") || well_formed(args) {
                        return Some(step);
                    }
                    Some(json!({ name: tidy_as(name, args, habits, by_name)? }))
                })
                .collect::<Option<Vec<_>>>()?;
            let mut fields = fields.clone();
            fields.insert("steps".into(), Value::Array(steps));
            Some(Value::Object(fields))
        }
        "drag" => {
            let mut fields = fields.clone();
            for end in ["from", "to"] {
                let mut parts = Map::new();
                gather(fields.get(end)?, &mut parts)?;
                fields.insert(end.into(), target(&parts, habits, by_name)?);
            }
            Some(Value::Object(fields))
        }
        "click" | "move" | "scroll" | "inspect" => {
            let (mut kept, mut parts) = (Map::new(), Map::new());
            for (key, value) in fields {
                match key.as_str() {
                    "button" | "count" | "delta" | "finish_on_success" => {
                        kept.insert(key.clone(), value.clone());
                    }
                    "target" => {}
                    _ => {
                        parts.insert(key.clone(), value.clone());
                    }
                }
            }
            if let Some(target) = fields.get("target").filter(|target| !target.is_null()) {
                gather(target, &mut parts)?;
            }
            kept.insert("target".into(), target(&parts, habits, by_name)?);
            Some(Value::Object(kept))
        }
        _ => None,
    }
}

/// Inside a group, keys and text have other names than the single tools, and models mix them up.
fn usual_name(step: Value) -> Option<Value> {
    let (name, args) = step.as_object().filter(|s| s.len() == 1)?.iter().next()?;
    Some(match (name.as_str(), args) {
        ("key" | "press_key", Value::Array(_)) => json!({"press_key":{"chord":args}}),
        ("key" | "press_key", Value::String(keys)) => {
            let keys: Vec<_> = keys.split('+').map(str::trim).collect();
            if keys.contains(&"") {
                return None;
            }
            json!({"press_key":{"chord":keys}})
        }
        ("key", args) => json!({"press_key":args}),
        ("text" | "type_text", Value::String(text)) => json!({"type_text":{"text":text}}),
        ("text", args) => json!({"type_text":args}),
        _ => step,
    })
}

/// A step that needs no help must come out as it went in.
fn well_formed(args: &Value) -> bool {
    let Some(args) = args.as_object() else {
        return false;
    };
    let number = |value: &Value, key: &str| value[key].is_number();
    let Some(target) = args.get("target") else {
        return false;
    };
    let place = target.get("point").unwrap_or(target);
    !args.keys().any(|key| known(key) && key != "target")
        && (target["query"].is_string() || (number(place, "x") && number(place, "y")))
}

/// Everything that is said about the target, from wherever it stands.
fn gather(target: &Value, parts: &mut Map<String, Value>) -> Option<()> {
    match target {
        Value::Object(fields) => {
            parts.extend(
                fields
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
        }
        Value::Array(_) => {
            parts.insert("point".into(), target.clone());
        }
        Value::String(text) => match serde_json::from_str::<Value>(text.trim()) {
            Ok(inner @ (Value::Object(_) | Value::Array(_))) => gather(&inner, parts)?,
            _ => {
                let key = if pair(target, 0).is_some() {
                    "point"
                } else {
                    "name"
                };
                parts.insert(key.into(), target.clone());
            }
        },
        _ => return None,
    }
    Some(())
}

fn target(parts: &Map<String, Value>, habits: u8, by_name: bool) -> Option<Value> {
    // Something unknown may change what the action means.
    if parts.keys().any(|key| !known(key) || key == "target") {
        return None;
    }
    let label = LABELS
        .iter()
        .filter_map(|key| parts.get(*key)?.as_str())
        .map(str::trim)
        .find(|text| !text.is_empty());
    let mut places = PLACES
        .iter()
        .filter_map(|key| parts.get(*key).map(|value| (*key, value)));
    let place = match (places.next(), parts.get("x"), parts.get("y")) {
        (Some(("point", x)), None, Some(y)) | (None, Some(x), Some(y)) => {
            Some((number(x)?, number(y)?))
        }
        (Some((_, place)), None, None) => Some(pair(place, habits)?),
        (None, Some(place), None) => Some(pair(place, habits)?),
        (None, None, None) => None,
        _ => return None,
    };
    if places.next().is_some() {
        return None;
    }
    let Some((x, y)) = place else {
        return label
            .filter(|_| by_name)
            .map(|label| json!({ "query": label }));
    };
    // A query is another way to choose the target, so together they are two answers. With Quick
    // clicks it is only the name.
    if !by_name && parts.contains_key("query") {
        return None;
    }
    let (x, y) = if x <= 1. && y <= 1. {
        (x, y)
    } else if habits & THOUSAND != 0 && x <= 1000. && y <= 1000. {
        (x / 1000., y / 1000.)
    } else {
        return None;
    };
    if x < 0. || y < 0. {
        return None;
    }
    let mut target = json!({"point":{"x":x,"y":y}});
    if let Some(label) = label {
        target["name"] = json!(label);
    }
    Some(target)
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().filter(|number| number.is_finite())
}

/// Two numbers are a point, four are the corners of a box around it.
fn pair(place: &Value, habits: u8) -> Option<(f64, f64)> {
    match place {
        Value::Object(fields) => {
            if fields.len() != 2 {
                return None;
            }
            Some((number(fields.get("x")?)?, number(fields.get("y")?)?))
        }
        Value::Array(items) => {
            if let [inner @ Value::Array(_)] = items.as_slice() {
                return pair(inner, habits);
            }
            let numbers = items.iter().map(number).collect::<Option<Vec<_>>>()?;
            let (first, second) = match numbers[..] {
                [a, b] => (a, b),
                [a, b, c, d] if a <= c && b <= d => ((a + c) / 2., (b + d) / 2.),
                _ => return None,
            };
            // Its habit goes with thousandths. A pair in our scale follows our order: x, then y.
            let ours = numbers.len() == 2 && first <= 1. && second <= 1.;
            Some(if habits & Y_FIRST != 0 && !ours {
                (second, first)
            } else {
                (first, second)
            })
        }
        Value::String(text) => {
            let text = text.trim().trim_matches(['(', ')', '[', ']']);
            let items: Vec<Value> = match serde_json::from_str(text) {
                Ok(inner @ Value::Object(_)) => return pair(&inner, habits),
                _ => text
                    .split(',')
                    .map(|part| part.trim().parse::<f64>().ok().map(|number| json!(number)))
                    .collect::<Option<_>>()?,
            };
            pair(&Value::Array(items), habits)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(args: Value) -> Option<Value> {
        tidy_as("click", &args, THOUSAND, true).map(|args| args["target"].clone())
    }

    #[test]
    fn gemini_puts_y_first_only_in_its_own_scale() {
        let read = |place: Value| tidy_as("click", &json!({"target":{"point":place}}), THOUSAND | Y_FIRST, true);
        let point = |x: f64, y: f64| Some(json!({"target":{"point":{"x":x,"y":y}}}));
        assert_eq!(read(json!([800, 200])), point(0.2, 0.8));
        assert_eq!(read(json!([0.2, 0.8])), point(0.2, 0.8));
        assert_eq!(read(json!([0, 500])), point(0.5, 0.));
        assert_eq!(read(json!("[0.2, 0.8]")), point(0.2, 0.8));
    }

    #[test]
    fn keys_and_text_in_a_group_may_have_the_names_of_the_single_tools() {
        let read = |steps: Value| tidy_as("action_block", &json!({"steps":steps}), 0, false).map(|args| args["steps"].clone());
        let (keys, text) = (json!({"press_key":{"chord":["ctrl","a"]}}), json!({"type_text":{"text":"a+b"}}));
        for steps in [
            json!([{"key":{"chord":["ctrl","a"]}}, {"text":{"text":"a+b"}}]),
            json!([{"key":["ctrl","a"]}, {"text":"a+b"}]),
            json!([{"press_key":"ctrl + a"}, {"type_text":"a+b"}]),
            json!([keys, text]),
        ] {
            assert_eq!(read(steps.clone()), Some(json!([keys, text])), "{steps}");
        }
        assert_eq!(read(json!([{"key":"ctrl++"}])), None);
        assert_eq!(read(json!([{"key":"Enter","text":"x"}])), None);
    }

    #[test]
    fn the_habits_are_those_of_the_model_that_is_writing() {
        assert_eq!(habits("google/gemini-3.8-flash"), THOUSAND | Y_FIRST);
        assert!([THOUSAND, Y_FIRST, THOUSAND | Y_FIRST, 0].iter().all(|habits| *habits != NOBODY));
    }

    #[test]
    fn the_forms_from_a_real_run_with_qwen_are_read() {
        let named = json!({"point":{"x":0.25,"y":0.5},"name":"Stock"});
        let bare = json!({"point":{"x":0.25,"y":0.5}});
        for (args, wanted) in [
            (json!({"point":[0.25,0.5],"name":"Stock"}), &named),
            (json!({"point":{"x":0.25,"y":0.5},"name":"Stock"}), &named),
            (json!({"x":0.25,"y":0.5}), &bare),
            (
                json!({"target":{"point":[0.25,0.5]},"name":"Stock"}),
                &named,
            ),
            (json!({"target":{"point":[0.25,0.5]}}), &bare),
            (json!({"target":{"point":0.25,"y":0.5}}), &bare),
            (json!({"target":[250,500]}), &bare),
            (
                json!({"target":{"bbox_2d":[200,400,300,600],"label":"Stock"}}),
                &named,
            ),
            (json!({"target":"{\"point\":[0.25,0.5]}"}), &bare),
            (json!({"target":"0.25, 0.5"}), &bare),
            (json!({"target":"Stock"}), &json!({"query":"Stock"})),
            (
                json!({"target":{"point":"(0.25, 0.5)"},"reason":"to see it"}),
                &bare,
            ),
            (json!({"name":"Stock"}), &json!({"query":"Stock"})),
        ] {
            assert_eq!(click(args.clone()).as_ref(), Some(wanted), "{args}");
        }
        let scroll = json!({"target":{"point":[0.25,0.5]},"delta":3});
        assert_eq!(
            tidy_as("scroll", &scroll, 0, false),
            Some(json!({"target":bare,"delta":3}))
        );
        let drag = json!({"from":[0.25,0.5],"to":{"point":[0.25,0.5]}});
        assert_eq!(
            tidy_as("drag", &drag, 0, false),
            Some(json!({"from":bare,"to":bare}))
        );
    }

    #[test]
    fn nothing_is_guessed() {
        for args in [
            json!({"target":{"point":[0.2]}}),
            json!({"target":{"point":[0.2,0.3,0.1,0.4]}}),
            json!({"target":{"point":[-0.2,0.3]}}),
            json!({"target":{"point":[1200,300]}}),
            json!({"target":{"point":[0.2,0.3],"x":0.4,"y":0.5}}),
            json!({"target":{"point":[0.2,0.3],"bbox":[0,0,1,1]}}),
            json!({"target":{"point":[0.2,0.3],"submit":true}}),
            json!({"target":{"point":["a","b"]}}),
            json!({"target":7}),
            json!({"target":{"x":"0.5","y":0.5}}),
            json!({"target":{"x":0.2,"y":0.3,"target":"Save"}}),
            json!({}),
        ] {
            assert_eq!(click(args.clone()), None, "{args}");
        }
        // Pixels or thousandths: only some models are known for the latter.
        let large = json!({"target":{"point":[250,500]}});
        assert_eq!(
            tidy_as("click", &large, habits("openai/gpt-6.1-terra"), true),
            None
        );
        let gemini = tidy_as("click", &large, habits("google/gemini-3.8-flash"), true).unwrap();
        assert_eq!(gemini["target"]["point"], json!({"x":0.5,"y":0.25}));
        assert!(tidy_as("click", &large, habits("qwen/qwen4-35b-a3b"), true).is_some());
        let both = json!({"target":{"query":"Send","point":[0.2,0.3]}});
        assert_eq!(tidy_as("click", &both, THOUSAND, false), None);
        assert!(click(both).is_some());
        // A name alone needs somebody who looks for it.
        assert_eq!(tidy_as("click", &json!({"name":"Stock"}), 0, false), None);
        assert_eq!(tidy_as("key", &json!({"chord":"Enter"}), 0, true), None);
    }

    #[test]
    fn only_the_odd_step_of_a_group_is_changed() {
        let good = json!({"click":{"target":{"point":{"x":0.1,"y":0.2},"name":"A"}}});
        let args =
            json!({"steps":[good, {"type_text":{"text":"hi"}}, {"click":{"point":[0.25,0.5]}}]});
        let tidy = tidy_as("action_block", &args, 0, true).unwrap();
        assert_eq!(tidy["steps"][0], good);
        assert_eq!(tidy["steps"][1], args["steps"][1]);
        assert_eq!(
            tidy["steps"][2],
            json!({"click":{"target":{"point":{"x":0.25,"y":0.5}}}})
        );
    }
}
