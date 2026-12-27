//! Only complete function calls become control updates. No partial text or
//! provider-supplied sequence number can execute a desktop action.
use std::{sync::LazyLock, time::Duration};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{BrainEvent, Ctx, ModelError};
use crate::{
    control::{Action, ActionBlock, ActionBlockStep, ControlError, ControlValidation, Envelope, Update},
    desktop::{MouseButton, NormPoint, Rect, aim, listing},
    models::{Target, motor::quick},
    overlay::OverlayShape,
    reader,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::models) enum FinishOnSuccess {
    #[default]
    Never,
    OnExecuted,
    OnConfirmed,
}

impl FinishOnSuccess {
    fn for_tool(name: &str) -> Self {
        match name {
            "annotate" | "circle" | "box" | "arrow" | "label" | "clear" | "key" | "text"
            | "move" => Self::OnExecuted,
            "click" | "drag" | "scroll" => Self::OnConfirmed,
            _ => Self::Never,
        }
    }
}

/// A click target always has a name. The point may be left out: then the name alone is looked for.
fn by_number_too(mut target: Value) -> Value {
    target["properties"]["item"] = json!({
        "type":"integer","minimum":crate::desktop::listing::FIRST,
        "description":"The number of the control in the list below the newest picture. Whenever what you mean is listed, give this instead of a point: it always hits."
    });
    let named = target["properties"].get("name").is_some();
    target["required"] = if named { json!(["name"]) } else { json!([]) };
    target
}

/// Actions that can leave something behind that is needed later.
const NOTING: [&str; 3] = ["click", "scroll", "action_block"];

/// Lets the model keep what it sees now and needs later. The words stay in the conversation with the
/// call, long after the picture is gone.
pub(super) fn may_note(tools: &mut [Value]) {
    for tool in tools {
        if NOTING.iter().any(|name| tool["name"] == *name) {
            tool["parameters"]["properties"]["note"] = json!({
                "type":"string",
                "description":"Leave this out in most steps. Only when the newest picture shows something that a later step or the answer needs and that will be out of sight by then, such as a code, a price or a name: the exact value and what it belongs to. Older pictures are taken away from you, notes stay."
            });
        }
    }
}

/// A word for the way of a scroll instead of a sign, which weak models mix up. Without the word,
/// the sign still counts: more than zero is up.
fn directed(name: &str, mut args: Value) -> Value {
    fn turn(args: &mut Value) {
        let Some(fields) = args.as_object_mut() else {
            return;
        };
        let Some(way) = fields.remove("direction") else {
            return;
        };
        let sign = match way.as_str().map(|way| way.trim().to_lowercase()).as_deref() {
            Some("down") => -1,
            Some("up") => 1,
            _ => return,
        };
        let far = match fields.get("delta") {
            None | Some(Value::Null) => Some(8),
            // A number that makes no sense is refused later, with a reason.
            Some(delta) => delta.as_i64().or_else(|| delta.as_f64().filter(|d| d.fract() == 0.0).map(|d| d as i64)),
        };
        if let Some(far) = far {
            fields.insert("delta".into(), json!(far.saturating_abs().saturating_mul(sign)));
        }
    }
    if name == "scroll" {
        turn(&mut args);
    } else if name == "action_block"
        && let Some(steps) = args.get_mut("steps").and_then(Value::as_array_mut)
    {
        steps.iter_mut().filter_map(|step| step.get_mut("scroll")).for_each(turn);
    }
    args
}

/// Several actions in one step of a group, such as a click with the text that belongs into the field.
/// In four of twelve tasks on 2026-12-27 a whole group was refused for that. They are taken apart
/// when only one order makes sense: click, select all, type, Enter or Tab, wait.
fn apart(name: &str, mut args: Value) -> Value {
    fn parts(step: &Value) -> Option<Vec<Value>> {
        let fields = step.as_object().filter(|fields| fields.len() > 1)?;
        let mut fields = fields.clone();
        // The click may have lost its name: {"target":{..},"type_text":{..}}.
        if !fields.contains_key("click") && let Some(target) = fields.remove("target") {
            fields.insert("click".into(), json!({"target":target}));
        }
        let mut take = |name: &str| fields.remove(name).filter(|own| !own.is_null()).map(|own| json!({name:own}));
        let (click, text, key, wait) = (take("click"), take("type_text"), take("press_key"), take("wait"));
        if !fields.is_empty() {
            return None;
        }
        let chord: Vec<String> = key.as_ref().and_then(|key| key["press_key"]["chord"].as_array()).into_iter().flatten().filter_map(|key| Some(key.as_str()?.trim().to_lowercase())).collect();
        let chord: Vec<&str> = chord.iter().map(String::as_str).collect();
        let (first, last) = match chord[..] {
            [] if key.is_none() => (None, None),
            ["ctrl" | "control", "a"] if text.is_some() => (key, None),
            ["enter" | "return" | "tab"] => (None, key),
            _ if text.is_none() && click.is_some() => (None, key),
            _ => return None,
        };
        let all: Vec<Value> = [click, first, text, last, wait].into_iter().flatten().collect();
        (all.len() > 1).then_some(all)
    }
    if name == "action_block" && let Some(steps) = args.get_mut("steps").and_then(Value::as_array_mut) {
        let before = steps.len();
        *steps = std::mem::take(steps).into_iter().flat_map(|step| parts(&step).unwrap_or_else(|| vec![step])).collect();
        if steps.len() > before {
            crate::diary::note(format!("The AI put several actions into one step of a group. Taken apart: {before} steps became {}.", steps.len()));
        }
    }
    args
}

pub(in crate::models) fn noted(mut args: Value) -> Value {
    if let Some(note) = args.as_object_mut().and_then(|fields| fields.remove("note"))
        && let Some(note) = note.as_str()
    {
        crate::ledger::note(note);
    }
    args
}

/// A number of the list becomes the middle of that control, with its name. Also when it stands
/// beside the action instead of in its target. The number counts more than a point beside it.
fn numbered(name: &str, args: &Value, last: bool) -> Option<Result<Value, ModelError>> {
    fn place(value: &Value) -> Option<Result<Value, ModelError>> {
        let item = value.get("item")?;
        let number = item.as_u64().or_else(|| item.as_str()?.trim().parse().ok());
        let said = value.get("name").and_then(Value::as_str).unwrap_or_default();
        if let Some(number) = number
            && let Err(is) = listing::fits(number, said)
        {
            return Some(Err(invalid(format!(
                "Number {number} of the newest list is \"{is}\", not \"{said}\". The numbers change with every picture. Look for the number again in the newest list"
            ))));
        }
        if let Some(number) = number
            && let Some(is) = listing::unsaid(number, said)
        {
            return Some(Err(invalid(format!(
                "Not clicked: number {number} of the newest list is \"{is}\", and you did not write that you want that. If you meant something else, look for its number again or give its point. Compare with the user's request first: \"{is}\" can end all of it, and what is missing then can no longer be done. If nothing is missing and you do want \"{is}\", do it again with that name"
            ))));
        }
        Some(match number.and_then(|number| listing::meant(number, said)) {
            Some((name, at)) => Ok(json!({"name":name,"point":{"x":at.x,"y":at.y}})),
            None if value.get("point").is_some() => {
                let mut rest = value.clone();
                rest.as_object_mut()?.remove("item");
                Ok(rest)
            }
            None if number.is_some_and(|number| number < listing::FIRST) => Err(invalid(format!(
                "The numbers of the list begin at {}. If you mean an option of the page itself, give its point",
                listing::FIRST
            ))),
            None => Err(invalid("There is no control with this number in the newest list. Give a point")),
        })
    }
    if !listing::on() {
        return None;
    }
    let mut args = args.clone();
    // A model that says nothing about the count wants the icon to open. Unless more steps follow in
    // the same group: then it is selected for them, to be renamed or moved.
    let count = |args: &mut Value| {
        let read = |value: &Value| value.as_f64();
        let at = &args["target"]["point"];
        if name == "click"
            && last
            && !crate::desktop::icons::handled()
            && args.get("count").is_none_or(Value::is_null)
            && args.get("button").is_none_or(|button| button.is_null() || button == "left")
            && let (Some(x), Some(y)) = (read(&at["x"]), read(&at["y"]))
            && listing::opens(crate::desktop::NormPoint { x, y })
        {
            args["count"] = json!(2);
        }
    };
    match name {
        "click" | "move" | "scroll" | "inspect" => {
            if args.get("item").is_some() && args.get("target").is_none_or(Value::is_null) {
                let target = place(&args)?;
                let fields = args.as_object_mut()?;
                for key in ["item", "name", "point"] {
                    fields.remove(key);
                }
                return Some(target.map(|target| {
                    args["target"] = target;
                    count(&mut args);
                    args
                }));
            }
            let target = place(&args["target"])?;
            Some(target.map(|target| {
                args["target"] = target;
                count(&mut args);
                args
            }))
        }
        "action_block" => {
            let mut any = false;
            let steps = args.get_mut("steps")?.as_array_mut()?;
            let end = steps.iter().rposition(|step| step.get("wait").is_none());
            for (at, step) in steps.iter_mut().enumerate() {
                for name in ["click", "move", "scroll"] {
                    let Some(read) = step.get(name).and_then(|args| numbered(name, args, end == Some(at))) else {
                        continue;
                    };
                    match read {
                        Ok(read) => step[name] = read,
                        Err(error) => return Some(Err(error)),
                    }
                    any = true;
                }
            }
            any.then_some(Ok(args))
        }
        _ => None,
    }
}

fn by_name_too(mut target: Value) -> Value {
    target["properties"]["name"] = json!({
        "type":"string",
        "description":"The visible label of the button, link or field you mean, exactly as shown. Always give it: it finds the control when your point is a little off. Only for a control without any text, write an empty string."
    });
    target["required"] = json!(["name"]);
    let note = "Give the name and the point of the control. Leave out the point only for a control that is not in the picture yet.";
    let text = target["description"].as_str().unwrap_or_default();
    target["description"] = json!(format!("{text} {note}"));
    target
}

/// Weak models leave out whatever is optional, and without the name nothing can correct their aim.
fn with_name(mut target: Value) -> Value {
    target["properties"]["name"] = json!({
        "type":"string",
        "description":"Always give this with a point: the visible label of the control you mean, exactly as shown. Only for a control without any text, write an empty string."
    });
    if target["required"].is_array() {
        target["required"] = json!(["name", "point"]);
    }
    target
}

pub(in crate::models) fn declarations(motor: super::MotorMode) -> Vec<Value> {
    let coordinate = json!({"type":"number", "minimum":0, "maximum":1});
    let point = json!({
        "type":"object",
        "description":"Fraction of the screen from top left (0,0) to bottom right (1,1). Use [0,1] on each axis, never pixels or [0,1000].",
        "properties":{"x":coordinate,"y":coordinate},"required":["x","y"]
    });
    let string = json!({"type":"string"});
    let guidance = match motor {
        super::MotorMode::Grounded => {
            r#"Provide an object with a short query naming only the visible control label (2-4 words, e.g. Issues tab, without surrounding landmarks). A grounding model locates the target. Use query only, never coordinates."#
        }
        super::MotorMode::Direct => {
            r#"Use {"point":{"x":0.75,"y":0.2}} with normalized screen coordinates for a clearly visible target. Text grounding is unavailable."#
        }
        super::MotorMode::Unspecified => {
            r#"Choose exactly one. Prefer {"point":{"x":0.75,"y":0.2}} for visible controls. Use {"query":"button label"} only with a grounding model."#
        }
    };
    let target = if motor == super::MotorMode::Direct {
        json!({
            "type":"object",
            "description":format!("{guidance} If the requested control is absent, obscured or ambiguous, explain that without acting. Never guess its position."),
            "properties":{"point":point},
            "required":["point"]
        })
    } else if motor == super::MotorMode::Grounded {
        json!({
            "type":"object",
            "description":format!("{guidance} If the requested control is absent, obscured or ambiguous, explain that without acting. Never guess its position."),
            "properties":{"query":string}, "required":["query"], "additionalProperties":false
        })
    } else {
        json!({
            "type":"object",
            "description":format!("{guidance} If the requested control is absent, obscured or ambiguous, explain that without acting. Never guess its position."),
            "properties":{"query":string,"point":point}
        })
    };
    // Only for clicks at a point, and only while the click check wants it.
    let clicked = if motor != super::MotorMode::Grounded && aim::mode() != aim::Mode::Off {
        with_name(target.clone())
    } else {
        target.clone()
    };
    // Quick clicks: a control that is not in the picture yet can only be named.
    let quick = motor != super::MotorMode::Grounded && quick::on();
    let clicked = if quick { by_name_too(clicked) } else { clicked };
    let clicked = if motor != super::MotorMode::Grounded && listing::on() {
        by_number_too(clicked)
    } else {
        clicked
    };
    let block_click = clicked.clone();
    let hold = json!({"type":"string","enum":["press","follow","release"],"description":"Only for something that must be held. press keeps the button down after this step: go on with move, as often as needed, then click with release where it should be let go. follow is press on something that moves by itself: the mouse then stays on it without you, also between your answers and while keys are held. What has to be done to it while it moves, such as holding one key and then pressing another, goes into then. Use move only when it is on the wrong thing. Leave it out for a normal click."});
    let in_zoom = json!({"type":"boolean","description":"Only right after a zoom. true: the point is a place in the enlarged second picture, not in the full one. This is the exact way to hit something tiny."});
    let keys = json!({"type":"array","items":{"type":"string","enum":["Ctrl","Shift"]},"maxItems":2,"description":"Keys that are down during this click. To select several files, rows or messages: click the first normally, then each other one with [\"Ctrl\"], or only the last of a row of them with [\"Shift\"]."});
    let then = json!({"type":"array","maxItems":THEN,"items":{"type":"object","properties":{"chord":{"type":"array","items":{"type":"string"}},"seconds":{"type":"number","minimum":0,"maximum":5}},"required":["chord"]},"description":"Only with hold: follow. Keys that are pressed right away, one after the other, while the mouse stays on the moving thing. This is the way to do something to a thing that moves: one key per step comes too late, as it has moved on by your next answer. Example, to lower something onto it, take it and lift it: [{\"chord\":[\"s\"],\"seconds\":1.5},{\"chord\":[\"space\"]},{\"chord\":[\"w\"],\"seconds\":1}]"});
    let seconds = json!({"type":"number","minimum":0,"maximum":5,"description":"Only to hold the key down for this long, as games want it. Leave it out for a normal key press."});
    let stay = json!({"type":"number","minimum":0,"maximum":5,"description":"How long to stay at the end with the button still down before letting go. For what follows the mouse only slowly, such as a robot arm in a game. Leave it out for a normal drag."});
    let block_note = if quick {
        format!(
            "Do 1 to {} steps in a row without waiting for you. This is the normal way to act whenever you know more than the next step. Use exactly one action per item. Example: make three choices in a form you can see, then press Next. A Submit button may be the last step of such a group. Never put a step that sends a message, pays, orders or deletes into a group. Plan ahead whenever you already know the next clicks: for a control that only appears after an earlier step, give only its visible label, {{\"name\":\"Next\"}}, without a point. Stop the group before anything you must read or decide first: only the picture after its last step reaches you, so what an earlier step opened is never seen. Do not guess a choice you cannot see yet. If a label is not found clearly, the group ends there and you get a new picture.",
            ActionBlock::most()
        )
    } else {
        format!(
            "When blocks are enabled, propose 1 to {} sequential steps. Use exactly one action per item. A review stops the sequence. To fill in a form you can see, put up to {} steps into one group: click a field, type_text, click the next field, type_text, and at the end the button. For a drop-down list: click it, type_text the wanted entry, press_key Enter. Every step is checked, and the group stops when something unexpected happens.{}",
            ActionBlock::most(),
            ActionBlock::MANY,
            if crate::desktop::listing::on() { " To read several messages, clients or orders of a list, click them all in one group: the words that each brought up are given to you." } else { "" }
        )
    };
    let ring = if crate::desktop::mark::on() {
        " The screenshot after a click has a thin magenta ring where it landed. The ring is only in your picture, not on the screen, so never click it or mention it. If it is not on what you meant and nothing changed, click again at a corrected position."
    } else {
        ""
    };
    let signed = json!({"type":"integer","minimum":i32::MIN,"maximum":i32::MAX});
    let size = json!({"type":"integer","minimum":1,"maximum":u32::MAX});
    let rect = json!({
        "type":"object",
        "properties":{
            "x":signed, "y":signed, "width":size, "height":size
        },
        "required":["x","y","width","height"]
    });
    let function = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({"name":name,"description":description,"parameters":{
            "type":"object","properties":properties,"required":required
        }})
    };
    let drawing = |description: &str| {
        format!(
            "{description} Use at most one drawing tool call per turn. Use annotate for up to 16 shapes in one update."
        )
    };
    vec![
        json!({"name":"save_screenshot","description":"Save one local screenshot on the operator's request.",
            "parameters":{"type":"object","properties":{},"required":[],"additionalProperties":false}}),
        function(
            "move",
            "Hover the pointer without clicking. Do not call move before click, drag, or scroll.",
            json!({"target":target}),
            &["target"],
        ),
        function(
            "click",
            &format!("Move the pointer to a target and click it (defaults to one left click; no separate move call needed). Icons on the desktop and files or folders in File Explorer open with a double click: give count 2. One click only selects them. In the list they are marked (double-click to open); there, leaving out count double-clicks, unless the task is to move or change files, and count 1 only selects. To rename, move, copy or delete one, only select it: count 1. To rename it, press F2, then Ctrl+A, then type the whole new name with its ending: F2 alone leaves the old ending in place. Everything else takes one click: links, buttons, menus, the taskbar and the Start menu. After clicking, inspect the updated screenshot: if the requested change is now visible (even if verification reports uncertain), finish by replying briefly with no tool calls instead of clicking again.{ring}"),
            json!({"target":clicked,
            "button":{"type":"string","enum":["left","middle","right"]},"count":{"type":"integer","minimum":1,"maximum":u8::MAX},"keys":keys,"in_zoom":in_zoom,"hold":hold,"then":then}),
            &["target"],
        ),
        function(
            "drag",
            "Drag from one target to another. After acting, inspect the updated screenshot before repeating.",
            json!({"from":target,"to":target,"seconds":stay}),
            &["from", "to"],
        ),
        function(
            "scroll",
            "Scroll in whole mouse-wheel ticks. direction \"down\" shows what is further down the page, \"up\" goes back toward its top. delta is how far: 3 ticks for a small scroll or 8 for approximately one page, 1 to 20. Never use pixel distances. Inspect the updated screenshot before repeating.",
            json!({"target":target,"direction":{"type":"string","enum":["down","up"]},"delta":{"type":"integer","minimum":1,"maximum":20}}),
            &["target", "direction", "delta"],
        ),
        function(
            "key",
            r#"Press a key chord. Supply separate key names, e.g. ["Ctrl","L"]."#,
            json!({"chord":{"type":"array","items":string},"seconds":seconds}),
            &["chord"],
        ),
        function("text", "Type text", json!({"text":string}), &["text"]),
        function(
            "inspect",
            "Look at the screen again. With a target, a second picture shows the area around it enlarged, for text or icons too small to read. The pointer does not move. Coordinates always refer to the first, full picture.",
            json!({"target":target}),
            &[],
        ),
        function(
            "wait",
            if quick {
                "Wait for a whole number of milliseconds. Every step already waits until the screen has settled. If a click needs longer, put the wait into one action_block with that click and what follows."
            } else {
                "Wait for a whole number of milliseconds"
            },
            json!({"ms":{"type":"integer","minimum":0}}),
            &["ms"],
        ),
        function(
            "stop",
            "Shut down and exit the DeskPilot AI assistant session immediately. Never call stop to complete a normal user request; finish by responding to the user with no tool calls instead.",
            json!({}),
            &[],
        ),
        function(
            "circle",
            &drawing("Draw a circle at a point in [0,1] with radius_px > 0."),
            json!({"center":point,"radius_px":{"type":"number","description":"Radius in pixels, greater than zero."}}),
            &["center", "radius_px"],
        ),
        function(
            "box",
            &drawing("Outline a rectangle in desktop pixels."),
            json!({"bounds":rect}),
            &["bounds"],
        ),
        function(
            "arrow",
            &drawing("Draw an arrow between points in [0,1]."),
            json!({"from":point,"to":point}),
            &["from", "to"],
        ),
        function(
            "label",
            &drawing("Place a text label at a point in [0,1]."),
            json!({"at":point,"text":string}),
            &["at", "text"],
        ),
        function(
            "annotate",
            "Draw up to 16 shapes in one update. Use at most one drawing tool call per turn. Points use [0,1], boxes use desktop pixels, and radius_px > 0.",
            json!({"shapes":{
                "type":"array",
                "description":"1 to 16 overlay shapes; each item supplies one of circle, box, arrow, or label.",
                "items":{"type":"object","properties":{
                    "circle":{"type":"object","properties":{
                        "center":point,"radius_px":{"type":"number"}
                    },"required":["center","radius_px"]},
                    "box":{"type":"object","properties":{"bounds":rect},"required":["bounds"]},
                    "arrow":{"type":"object","properties":{"from":point,"to":point},"required":["from","to"]},
                    "label":{"type":"object","properties":{"at":point,"text":string},"required":["at","text"]}
                }}
            }}),
            &["shapes"],
        ),
        function(
            "action_block",
            &block_note,
            json!({"steps":{"type":"array","minItems":1,"maxItems":ActionBlock::MANY,
                "items":{"type":"object","additionalProperties":false,"properties":{
                    "move":{"type":"object","properties":{"target":target},"required":["target"]},
                    "click":{"type":"object","properties":{"target":block_click,
                        "button":{"type":"string","enum":["left","middle","right"]},
                        "count":{"type":"integer","minimum":1,"maximum":255},"keys":keys,"in_zoom":in_zoom,"hold":hold},
                        "required":["target"]},
                    "type_text":{"type":"object","properties":{"text":string},"required":["text"]},
                    "press_key":{"type":"object","properties":{"chord":{"type":"array","items":string,"minItems":1},"seconds":seconds},"required":["chord"]},
                    "scroll":{"type":"object","properties":{"target":target,"direction":{"type":"string","enum":["down","up"]},"delta":{"type":"integer","minimum":1,"maximum":20}},"required":["target","direction","delta"]},
                    "wait":{"type":"object","properties":{"ms":{"type":"integer","minimum":0}},"required":["ms"]}
                }}
            }}),
            &["steps"],
        ),
        function("clear", &drawing("Clear the annotations."), json!({}), &[]),
        function(
            "semantic_action",
            "Request a native action such as focus_window, launch_app, open_url or clipboard_paste. Use click or key to minimize or close a window.",
            json!({
                "intent":string,
                "target":{"type":"string","description":"Plain text such as a window title, application name, URL or paste content."},
                "expected_effect":{"type":"string","description":"Describe the expected change for verification."}
            }),
            &["intent", "target", "expected_effect"],
        ),
    ]
}

/// Offered only when it is switched on.
pub(in crate::models) fn read_page() -> Value {
    json!({
        "name":"read_page",
        "description":"Read a public web page as plain text in about a second, without opening it. Use it to look something up when you know the address. It is not signed in and does not see the user's open tabs, so use the browser for pages with a sign-in, for forms and buttons, and whenever the user wants to see the page.",
        "parameters":{
            "type":"object",
            "properties":{"url":{"type":"string","description":"The full address, starting with https://"}},
            "required":["url"]
        }
    })
}

/// A close look at an exact area, for the model clients that can add a second picture.
pub(in crate::models) fn zoom() -> Value {
    let part = json!({"type":"number","minimum":0,"maximum":1});
    json!({
        "name":"zoom",
        "description":"Look closely at one area of the screen: a second picture shows it sharp and enlarged. Use it before you click a tiny icon or tick box, or to read small text, not for what you can see well already. x and y are the top left corner, w and h the size, all as fractions of the screen from 0 to 1. The smaller the area, the larger you see it. Nothing is clicked. Afterwards you can click a place in it, with in_zoom.",
        "parameters":{
            "type":"object",
            "properties":{"x":part,"y":part,"w":part,"h":part},
            "required":["x","y","w","h"]
        }
    })
}

/// The area of a call to zoom, kept inside the screen: left, top, width, height.
pub(in crate::models) fn area(args: &Value) -> Result<(f64, f64, f64, f64), ModelError> {
    let read = |key: &str| {
        args[key]
            .as_f64()
            .filter(|n| (0.0..=1.0).contains(n))
            .ok_or_else(|| invalid(format!("{key} must be a number in [0,1]")))
    };
    let (x, y, w, h) = (read("x")?, read("y")?, read("w")?, read("h")?);
    let (w, h) = (w.min(1.0 - x), h.min(1.0 - y));
    if w <= 0.0 || h <= 0.0 {
        return Err(invalid("The area to zoom into is empty. w and h must be more than 0"));
    }
    Ok((x, y, w, h))
}

/// What the enlarged second picture of the newest screen shows, if there is one.
static ENLARGED: std::sync::Mutex<Option<(f64, f64, f64, f64)>> = std::sync::Mutex::new(None);

/// With every new screen. The text tells the model what the second picture shows.
pub(in crate::models) fn enlarged(area: Option<(f64, f64, f64, f64)>) -> Option<String> {
    *ENLARGED.lock().unwrap_or_else(|broken| broken.into_inner()) = area;
    let (x, y, w, h) = area?;
    Some(format!(
        "The enlarged second picture shows this part of the screen: x from {x:.3} to {:.3}, y from {y:.3} to {:.3}. To click something small in it exactly, give its place in the second picture, from 0 to 1, together with in_zoom: true.",
        x + w,
        y + h
    ))
}

/// A click at a place of the enlarged picture becomes one on the screen.
pub(in crate::models) fn from_zoom(name: &str, args: &Value) -> Result<Option<Value>, ModelError> {
    if name == "action_block" {
        let Some(steps) = args["steps"].as_array() else { return Ok(None) };
        let mut read = args.clone();
        let mut any = false;
        for (at, step) in steps.iter().enumerate() {
            if let Some(click) = step.get("click").map(|click| from_zoom("click", click)).transpose()?.flatten() {
                read["steps"][at]["click"] = click;
                any = true;
            }
        }
        return Ok(any.then_some(read));
    }
    if name != "click" || args.get("in_zoom").is_none() {
        return Ok(None);
    }
    let mut args = args.clone();
    let wanted = args.as_object_mut().and_then(|args| args.remove("in_zoom")).is_some_and(|value| value == true);
    let place = args["target"]["point"].clone();
    if wanted && let (Some(u), Some(v)) = (place["x"].as_f64(), place["y"].as_f64()) {
        let area = *ENLARGED.lock().unwrap_or_else(|broken| broken.into_inner());
        let Some((x, y, w, h)) = area else {
            return Err(invalid("in_zoom only goes right after a zoom, and there is no enlarged picture now. Give the point in the full picture, or zoom first"));
        };
        args["target"]["point"] = json!({"x": x + w * u.clamp(0.0, 1.0), "y": y + h * v.clamp(0.0, 1.0)});
    }
    Ok(Some(args))
}

/// The name of the action inside the engine.
pub(crate) const WINDOWS: &str = "list_windows";

/// Windows and programs without a picture of the taskbar.
pub(in crate::models) fn windows() -> [Value; 3] {
    let one = |name: &str, description: &str, field: &str, about: &str| {
        json!({"name":name,"description":description,"parameters":{
            "type":"object","properties":{field:{"type":"string","description":about}},"required":[field]
        }})
    };
    [
        json!({
            "name":WINDOWS,
            "description":"List the open windows with their titles, programs and ids, minimized ones too. Quicker and surer than looking for them on the taskbar.",
            "parameters":{"type":"object","properties":{},"required":[]}
        }),
        one("bring_to_front", "Bring an open window to the front, also a minimized one. Use this instead of the taskbar or Alt+Tab.",
            "window", "Its title, its program, or its id from list_windows."),
        one("launch_app", "Start an installed program by its name. Use this instead of the Start menu.",
            "app", "The name of the program, such as Notepad or Excel."),
    ]
}

pub(in crate::models) fn allow_finish_on_success(tools: &mut [Value]) {
    for tool in tools {
        if FinishOnSuccess::for_tool(tool["name"].as_str().unwrap_or_default())
            != FinishOnSuccess::Never
        {
            tool["parameters"]["properties"]["finish_on_success"] = json!({
                "type":"boolean",
                "description":"Set true when this single action completes the user's request and no further step or written answer is needed."
            });
        }
    }
}

// Gemini's Schema protobuf rejects additionalProperties.
pub(in crate::models) fn strip_additional_properties(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("additionalProperties");
            for child in map.values_mut() {
                strip_additional_properties(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                strip_additional_properties(item);
            }
        }
        _ => {}
    }
}

const TARGET_ERROR: &str = r#"TARGET_MODE_MISMATCH: Use query only, e.g. {"query":"Save"}, for each target or drag endpoint. Omit coordinates."#;

const TARGET_MODE_MISMATCH: &str = "TARGET_MODE_MISMATCH";

pub(in crate::models) struct ToolError {
    pub error: ModelError,
    code: &'static str,
}

impl ToolError {
    pub(in crate::models) fn is_target_mismatch(&self) -> bool {
        self.code == TARGET_MODE_MISMATCH
    }
}

impl From<ModelError> for ToolError {
    fn from(error: ModelError) -> Self {
        Self {
            error,
            code: "INVALID_TOOL_ARGUMENTS",
        }
    }
}

pub(in crate::models) fn feedback<T>(result: &Result<T, ToolError>) -> Value {
    match result {
        Err(failure) => {
            json!({"status":"failed","code":failure.code,"error":failure.error.to_string()})
        }
        Ok(_) => {
            json!({"status":"skipped","error":"Skipped due to another invalid call. Retry the corrected batch."})
        }
    }
}

pub(in crate::models) struct RejectedBatch {
    pub error: ModelError,
    pub responses: Vec<Value>,
}

/// Stage all calls in provider order. Even skipped siblings need a tool result.
pub(in crate::models) fn batch<'a>(
    motor: super::MotorMode,
    calls: impl Iterator<Item = &'a super::chat::Call>,
    chat: bool,
) -> Result<(Vec<Update>, FinishOnSuccess), RejectedBatch> {
    let results: Vec<_> = calls
        .map(|call| {
            let args = call.args()?;
            super::trace::tool(call, &args, chat);
            let args = noted(args);
            checked(motor, &call.name, args, chat)
        })
        .collect();
    let mut finish = FinishOnSuccess::Never;
    let mut updates = Vec::with_capacity(results.len());
    if let Some(index) = results.iter().position(Result::is_err) {
        let responses = results.iter().map(feedback).collect();
        let mut results = results;
        let failure = results.swap_remove(index).unwrap_err();
        return Err(RejectedBatch {
            error: failure.error,
            responses,
        });
    }
    if let [Ok((_, rule))] = results.as_slice() {
        finish = *rule;
    }
    updates.extend(results.into_iter().flatten().map(|(update, _)| update));
    Ok((updates, finish))
}

fn serialized_coordinates(text: &str) -> bool {
    serde_json::from_str::<Value>(text.trim()).is_ok_and(|v| {
        v.as_object().is_some_and(|o| {
            o.contains_key("bounds")
                || o.contains_key("point")
                || o.contains_key("x")
                || o.contains_key("y")
        })
    })
}

fn valid_query_str(text: &str) -> bool {
    let trimmed = text.trim();
    let query = trimmed
        .get(..6)
        .filter(|prefix| prefix.eq_ignore_ascii_case("query:"))
        .map_or(trimmed, |prefix| {
            let _ = prefix;
            trimmed[6..].trim()
        });
    !query.is_empty() && !serialized_coordinates(query) && !coordinate_pair(query)
}

fn query_only(value: &Value) -> bool {
    value.as_str().is_some_and(valid_query_str)
        || (value.as_object().is_some_and(|o| o.len() == 1)
            && value["query"].as_str().is_some_and(valid_query_str))
}

fn check_block_mode(motor: super::MotorMode, steps: &Value) -> Result<(), ToolError> {
    let Some(steps) = steps.as_array() else {
        return Ok(());
    };
    for step in steps {
        for name in ["move", "click", "scroll"] {
            if let Some(args) = step.get(name) {
                check_mode(motor, name, args)?;
            }
        }
    }
    Ok(())
}

impl ActionBlock {
    /// Experimental opt-in decoder. Never run this on streamed text fragments.
    /// Each argument is a JSON string. Separate complete steps with semicolons.
    pub fn parse_terse(line: &str, motor: super::MotorMode) -> Result<Self, ModelError> {
        let syntax = || invalid("Expected a complete click, type or key proposal");
        if line.contains(['\r', '\n']) {
            return Err(syntax());
        }
        let mut rest = line.trim();
        let mut steps = Vec::new();
        loop {
            if steps.len() == Self::MANY {
                return Err(invalid("Expected fewer steps"));
            }
            let (verb, arg) = rest.split_once(' ').ok_or_else(syntax)?;
            let (field, raw) = arg.trim_start().split_once('=').ok_or_else(syntax)?;
            let grounded = verb == "click" && motor == super::MotorMode::Grounded;
            if grounded
                && (matches!(field, "x" | "y" | "point" | "bounds")
                    || raw.starts_with(['{', '['])
                    || coordinate_pair(raw))
            {
                return Err(invalid(TARGET_ERROR));
            }
            let mut values = serde_json::Deserializer::from_str(raw).into_iter::<String>();
            let value = values.next().and_then(Result::ok).ok_or_else(syntax)?;
            let step = match (verb, field) {
                ("click", "target") => {
                    json!({"click":{"target":{"query":value},"button":"left","count":1}})
                }
                ("type", "text") => json!({"type_text":{"text":value}}),
                ("key", "name") => {
                    json!({"press_key":{"chord":value.split('+').map(str::trim).collect::<Vec<_>>()}})
                }
                _ => return Err(syntax()),
            };
            steps.push(step);
            rest = raw[values.byte_offset()..].trim_start();
            if rest.is_empty() {
                break;
            }
            rest = rest.strip_prefix(';').ok_or_else(syntax)?.trim_start();
        }
        let (Update::Block(block), _) =
            checked(motor, "action_block", json!({"steps":steps}), false)
                .map_err(|failure| failure.error)?
        else {
            unreachable!()
        };
        Ok(block)
    }
}

fn coordinate_pair(query: &str) -> bool {
    let mut parts = query
        .trim_matches([' ', '(', ')', '[', ']'])
        .split([',', ' '])
        .filter(|v| !v.is_empty());
    (0..2).all(|_| parts.next().is_some_and(|v| v.parse::<f64>().is_ok())) && parts.next().is_none()
}

fn check_mode(motor: super::MotorMode, name: &str, args: &Value) -> Result<(), ToolError> {
    if motor == super::MotorMode::Grounded {
        let valid = match name {
            "action_block" => {
                check_block_mode(motor, &args["steps"])?;
                true
            }
            "semantic_action" => !args["target"].as_str().is_some_and(serialized_coordinates),
            "drag" => {
                query_only(&args["from"])
                    && query_only(&args["to"])
                    && ["point", "bounds", "target", "x", "y"]
                        .iter()
                        .all(|key| args.get(key).is_none())
            }
            "click" | "move" | "scroll" | "inspect" => {
                (name == "inspect" && args.is_object() && args["target"].is_null()
                    || query_only(&args["target"]))
                    && ["point", "bounds", "from", "to", "x", "y"]
                        .iter()
                        .all(|key| args.get(key).is_none())
            }
            _ => true,
        };
        if !valid {
            return Err(ToolError {
                error: invalid(TARGET_ERROR),
                code: TARGET_MODE_MISMATCH,
            });
        }
    }
    Ok(())
}

pub(super) fn schema(name: &str) -> Option<&'static Value> {
    // Top-level keys do not vary with motor mode.
    static SCHEMAS: LazyLock<Vec<Value>> =
        LazyLock::new(|| {
            let mut all = declarations(super::MotorMode::Unspecified);
            // Offered only at times, but known at all times.
            all.extend([read_page(), zoom()]);
            all.extend(windows());
            all
        });
    SCHEMAS.iter().find(|tool| tool["name"] == name)
}

fn check_fields(name: &str, args: &Value, chat: bool) -> Result<(), ModelError> {
    let schema = schema(name).ok_or_else(|| invalid("Unknown desktop tool"))?;
    if args.as_object().is_some_and(|args| {
        args.keys().any(|key| {
            !(chat && key == "finish_on_success")
                && schema["parameters"]["properties"].get(key).is_none()
        })
    }) {
        return Err(invalid(
            "Unexpected tool argument. Use only declared fields.",
        ));
    }
    Ok(())
}

/// A typed gateway action is externally tagged. Check the original fields
/// before serde can discard an extra coordinate next to a valid target.
pub(in crate::models) fn gateway_update(
    motor: super::MotorMode,
    mut value: Value,
) -> Result<Update, ToolError> {
    if let Some(steps) = value.get_mut("block") {
        check_block_mode(motor, steps)?;
        normalize_block_targets(steps, false)?;
    }
    if let Some(args) = value.get("semantic_action") {
        check_mode(motor, "semantic_action", args)?;
    }
    if let Some(action) = value.get_mut("ready").and_then(Value::as_object_mut) {
        for (name, args) in action {
            check_mode(motor, name, args)?;
            // Typed text and wait carry a string and a Duration, respectively.
            if !matches!(name.as_str(), "text" | "wait") {
                check_fields(name, args, false)?;
            }
            normalize_action_targets(name, args, false)?;
        }
    }
    validated(serde_json::from_value(value).map_err(|_| super::transport::invalid_response())?)
        .map_err(Into::into)
}

/// Check the raw object before the permissive legacy target parser can discard fields.
pub(in crate::models) fn checked(
    motor: super::MotorMode,
    name: &str,
    args: Value,
    chat: bool,
) -> Result<(Update, FinishOnSuccess), ToolError> {
    let (name, args) = native(name, args);
    let args = apart(name, directed(name, args));
    let validate = |args: &Value| -> Result<_, ToolError> {
        if name == "save_screenshot" {
            if !args.as_object().is_some_and(|obj| obj.is_empty()) {
                return Err(invalid("save_screenshot requires an empty object").into());
            }
            return Ok((Update::StillExport, FinishOnSuccess::Never));
        }
        check_mode(motor, name, args)?;
        let finish = match args.get("finish_on_success") {
            None | Some(Value::Null | Value::Bool(false)) => FinishOnSuccess::Never,
            Some(Value::Bool(true)) => FinishOnSuccess::for_tool(name),
            Some(_) => return Err(invalid("finish_on_success must be a boolean").into()),
        };
        let update = match with_keys(name, args)? {
            Some(group) => parse("action_block", &held("action_block", &group)?).and_then(validated)?,
            None => parse(name, &held(name, args)?).and_then(validated)?,
        };
        check_fields(name, args, chat)?;
        Ok((update, finish))
    };
    let args = match numbered(name, &args, true).filter(|_| motor != super::MotorMode::Grounded) {
        Some(read) => read.inspect_err(|error| warn_rejected(name, &args, error))?,
        None => args,
    };
    let args = match from_zoom(name, &args).inspect_err(|error| warn_rejected(name, &args, error))? {
        Some(read) => read,
        None => args,
    };
    let mut result = validate(&args);
    // A position as text would pass for the name of a control.
    let text = args["target"].as_str();
    let odd = text.is_some_and(|text| serialized_coordinates(text) || coordinate_pair(text));
    if motor != super::MotorMode::Grounded
        && (result.is_err() || odd)
        && let Some(tidy) = super::loose::tidy(name, &args)
        && let Ok(read) = validate(&tidy)
    {
        crate::diary::note(match tidy["steps"].as_array() {
            Some(steps) => format!("The AI wrote a group of {} steps in another form. It could be read.", steps.len()),
            None => format!(
                "The AI wrote the place of a {name} in another form. Read it as {}.",
                sanitized(&tidy["target"], &json!({"properties":{"point":{"properties":{"x":{"type":"number"},"y":{"type":"number"}}}}}))
            ),
        });
        result = Ok(read);
    }
    result.inspect_err(|failure| warn_rejected(name, &args, &failure.error))
}

// Only declared field names and numbers in numeric fields are safe to show.
// The schema also bounds recursion and output size regardless of the payload.
fn sanitized(args: &Value, schema: &Value) -> Value {
    match args {
        Value::Object(fields) => {
            let mut summary = serde_json::Map::new();
            if let Some(properties) = schema["properties"].as_object() {
                for (key, property) in properties {
                    if let Some(value) = fields.get(key) {
                        summary.insert(key.clone(), sanitized(value, property));
                    }
                }
            }
            if fields.len() > summary.len() {
                let extra = fields.len() - summary.len();
                let mut known: Vec<_> = fields
                    .keys()
                    .filter(|key| super::loose::known(key) && !summary.contains_key(*key))
                    .cloned()
                    .collect();
                known.sort();
                summary.insert("extra_fields".into(), json!(extra));
                if !known.is_empty() {
                    summary.insert("among_them".into(), json!(known));
                }
            }
            Value::Object(summary)
        }
        Value::Number(_) if matches!(schema["type"].as_str(), Some("number" | "integer")) => {
            args.clone()
        }
        Value::Number(_) => json!("<number>"),
        Value::String(_) => json!("<string>"),
        // A place as a list. Without the numbers nobody can tell what the model meant by it.
        Value::Array(items) if items.len() <= 4 && items.iter().all(Value::is_number) => args.clone(),
        Value::Array(items) => json!({"items":items.len()}),
        Value::Bool(_) | Value::Null => args.clone(),
    }
}

/// Our own hints speak of open_url, so some models call a tool of that name. It is an intent of
/// semantic_action, and there is only one way to read the call.
const NATIVE: [&str; 5] = ["open_url", "launch_app", "focus_window", "bring_to_front", "clipboard_paste"];

fn native(name: &str, args: Value) -> (&str, Value) {
    if !NATIVE.contains(&name) {
        return (name, args);
    }
    let target = ["target", "url", "app", "name", "title", "window", "text"].iter().find_map(|key| args[*key].as_str());
    let Some(target) = target else {
        return (name, args);
    };
    let effect = args["expected_effect"].as_str().unwrap_or("It is open");
    let intent = if name == "bring_to_front" { "focus_window" } else { name };
    let mut read = json!({"intent":intent,"target":target,"expected_effect":effect});
    if let Some(finish) = args.get("finish_on_success") {
        read["finish_on_success"] = finish.clone();
    }
    if schema(name).is_none() {
        crate::diary::note(format!("The AI called {name} as a tool of its own. Read it as semantic_action."));
    }
    ("semantic_action", read)
}

/// The tools of an answer for the log. A name that is not ours could be anything.
pub(in crate::models) fn declared(calls: &[super::chat::Call]) -> String {
    let name = |call: &super::chat::Call| if schema(&call.name).is_some() || NATIVE.contains(&call.name.as_str()) { call.name.clone() } else { "unknown tool".into() };
    calls.iter().map(name).collect::<Vec<_>>().join(", ")
}

pub(in crate::models) fn warn_rejected(name: &str, args: &Value, error: &ModelError) {
    let tool = schema(name).unwrap_or(&Value::Null);
    tracing::warn!(
        tool = tool["name"].as_str().unwrap_or("<unknown>"),
        reason = %error,
        args = %sanitized(args, &tool["parameters"]),
        "Rejected desktop tool call"
    );
}

pub(in crate::models) fn update(name: &str, args: Value) -> Result<Update, ModelError> {
    checked(super::MotorMode::Unspecified, name, args, false)
        .map(|(update, _)| update)
        .map_err(|failure| failure.error)
}

/// How many keys a click can bring along.
const THEN: usize = 6;

/// A click on something that moves, with the keys that belong to it: one group, as nothing may
/// wait for an answer in between.
fn with_keys(name: &str, args: &Value) -> Result<Option<Value>, ModelError> {
    let Some(keys) = args.get("then").filter(|then| name == "click" && !then.is_null()) else {
        return Ok(None);
    };
    let keys = keys.as_array().filter(|keys| keys.len() <= THEN).ok_or_else(|| invalid("then must be a list of up to 6 keys"))?;
    if keys.is_empty() {
        return Ok(None);
    }
    if args["hold"] != "follow" {
        return Err(invalid("then only goes with hold: follow. For other keys, use the key tool"));
    }
    let mut click = args.clone();
    if let Some(fields) = click.as_object_mut() {
        fields.retain(|name, _| matches!(name.as_str(), "target" | "button" | "hold"));
    }
    let mut steps = vec![json!({"click":click})];
    steps.extend(keys.iter().map(|key| json!({"press_key":key})));
    Ok(Some(json!({"steps":steps})))
}

/// "hold" of a click and "seconds" of a key, in the form the rest of the program knows.
fn held(name: &str, args: &Value) -> Result<Value, ModelError> {
    use crate::control::{FOLLOW, HOLD, LET_GO, WITH_BOTH, hold_for};
    let mut args = args.clone();
    match name {
        "click" => {
            let way = args.as_object_mut().and_then(|args| args.remove("hold")).unwrap_or(Value::Null);
            let keys = args.as_object_mut().and_then(|args| args.remove("keys")).unwrap_or(Value::Null);
            let along = along(&keys)?;
            if way.is_null() && let Some(count) = along {
                args["count"] = json!(count);
                return Ok(args);
            }
            match way.as_str() {
                Some("press") => args["count"] = json!(HOLD),
                Some("follow") => args["count"] = json!(FOLLOW),
                Some("release") => args["count"] = json!(LET_GO),
                None if way.is_null() => {
                    if args["count"].as_u64().is_some_and(|count| (u64::from(WITH_BOTH)..=u64::from(HOLD)).contains(&count)) {
                        return Err(invalid("count is too large. To hold the button down, give hold: press"));
                    }
                }
                _ => return Err(invalid("hold must be press, follow or release")),
            }
        }
        "key" | "press_key" => {
            let time = args.as_object_mut().and_then(|args| args.remove("seconds")).unwrap_or(Value::Null);
            if let Some(chord) = args.get_mut("chord").and_then(Value::as_array_mut) {
                if chord.iter().any(|key| key.as_str().is_some_and(|key| crate::control::held_for(key).is_some())) {
                    return Err(invalid("chord must contain key names only"));
                }
                if let [key] = &chord[..]
                    && key.as_str().is_some_and(modifies)
                    && time.as_f64().is_none_or(|time| time < 0.3)
                {
                    return Err(invalid("Ctrl or Shift alone does nothing, and it is up again before the next step. For a click with that key down, give the click itself keys, such as [\"Ctrl\"]. For a shortcut, put all its keys into one chord. To hold the key alone, give seconds from 0.3 on"));
                }
                if !time.is_null() {
                    let seconds = time.as_f64().filter(|s| (0.0..=5.0).contains(s)).ok_or_else(|| invalid("seconds must be a number from 0 to 5"))?;
                    if seconds > 0.0 && !chord.is_empty() {
                        chord.push(json!(hold_for((seconds * 1000.0) as u64)));
                    }
                }
            }
        }
        "action_block" => {
            for step in args.get_mut("steps").and_then(Value::as_array_mut).into_iter().flatten() {
                for name in ["click", "press_key"] {
                    if let Some(own) = step.get(name) {
                        step[name] = held(name, own)?;
                    }
                }
            }
        }
        _ => {}
    }
    Ok(args)
}

fn modifies(key: &str) -> bool {
    ["ctrl", "control", "shift"].iter().any(|one| key.trim().eq_ignore_ascii_case(one))
}

/// The count that stands for a click with these keys down.
fn along(keys: &Value) -> Result<Option<u8>, ModelError> {
    use crate::control::{WITH_BOTH, WITH_CTRL, WITH_SHIFT};
    let named: Vec<&str> = match keys {
        Value::Null => return Ok(None),
        Value::String(key) => vec![key],
        Value::Array(keys) => keys.iter().map(|key| key.as_str().unwrap_or("")).collect(),
        _ => vec![""],
    };
    if !named.iter().all(|key| modifies(key)) {
        return Err(invalid("keys of a click must be \"Ctrl\" or \"Shift\""));
    }
    let shift = named.iter().any(|key| key.trim().eq_ignore_ascii_case("shift"));
    let ctrl = named.iter().any(|key| !key.trim().eq_ignore_ascii_case("shift"));
    Ok(match (ctrl, shift) {
        (true, true) => Some(WITH_BOTH),
        (true, false) => Some(WITH_CTRL),
        (false, true) => Some(WITH_SHIFT),
        _ => None,
    })
}

fn invalid(message: impl Into<String>) -> ModelError {
    ModelError::Protocol(message.into())
}

// Live can encode an integer as 1.0. Never round fractional values or
// saturate a conversion. Keep native JSON integers at their full precision.
fn integer<T: TryFrom<i128>>(value: &Value, expected: &str) -> Result<T, ModelError> {
    value
        .as_number()
        .and_then(|n| {
            n.as_i128().or_else(|| {
                let f = n.as_f64()?;
                (f.fract() == 0.0 && f.abs() < (1u64 << 53) as f64).then_some(f as i128)
            })
        })
        .and_then(|n| T::try_from(n).ok())
        .ok_or_else(|| invalid(expected))
}

fn point(value: &Value, field: &str) -> Result<NormPoint, ModelError> {
    let axis = |key: &str| {
        value[key]
            .as_f64()
            .ok_or_else(|| invalid(format!("{field}.{key} must be a number in [0,1]")))
    };
    Ok(NormPoint {
        x: axis("x")?,
        y: axis("y")?,
    })
}

fn rect(value: &Value, field: &str) -> Result<Rect, ModelError> {
    Ok(Rect {
        x: integer(
            &value["x"],
            &format!("{field}.x must be a signed 32-bit pixel coordinate"),
        )?,
        y: integer(
            &value["y"],
            &format!("{field}.y must be a signed 32-bit pixel coordinate"),
        )?,
        width: integer(
            &value["width"],
            &format!("{field}.width must be a positive 32-bit integer in pixels"),
        )?,
        height: integer(
            &value["height"],
            &format!("{field}.height must be a positive 32-bit integer in pixels"),
        )?,
    })
}

fn overlay_shape(value: &Value, index: usize) -> Result<OverlayShape, ModelError> {
    let prefix = format!("shapes[{index}]");
    let Some(entries) = value.as_object().filter(|entries| entries.len() == 1) else {
        return Err(invalid(format!(
            "{prefix} must be an object specifying exactly one of circle, box, arrow or label"
        )));
    };
    let (kind, body) = entries.iter().next().expect("checked len == 1");
    let kind = match kind.as_str() {
        "circle" | "box" | "arrow" | "label" => kind.as_str(),
        _ => {
            return Err(invalid(format!(
                "{prefix} must specify one of circle, box, arrow or label"
            )));
        }
    };
    if !body.is_object() {
        return Err(invalid(format!("{prefix}.{kind} must be a JSON object")));
    }
    match kind {
        "circle" => Ok(OverlayShape::Circle {
            center: point(&body["center"], &format!("{prefix}.circle.center"))?,
            radius_px: body["radius_px"].as_f64().ok_or_else(|| {
                invalid(format!(
                    "{prefix}.circle.radius_px must be a positive number in pixels"
                ))
            })?,
        }),
        "box" => Ok(OverlayShape::Box {
            bounds: rect(&body["bounds"], &format!("{prefix}.box.bounds"))?,
        }),
        "arrow" => Ok(OverlayShape::Arrow {
            from: point(&body["from"], &format!("{prefix}.arrow.from"))?,
            to: point(&body["to"], &format!("{prefix}.arrow.to"))?,
        }),
        "label" => Ok(OverlayShape::Label {
            at: point(&body["at"], &format!("{prefix}.label.at"))?,
            text: body["text"]
                .as_str()
                .map(String::from)
                .ok_or_else(|| invalid(format!("{prefix}.label.text must be a string")))?,
        }),
        _ => Err(invalid(format!(
            "{prefix} must specify one of circle, box, arrow or label"
        ))),
    }
}

fn is_flat_point(value: &Value) -> bool {
    value.as_object().is_some_and(|fields| {
        fields.len() == 2 && fields.contains_key("x") && fields.contains_key("y")
    })
}

/// A point without a name. One from an earlier click at the very same point must not stay.
fn unnamed(point: NormPoint) -> Result<Target, ModelError> {
    aim::name(point, "");
    Ok(Target::Point(point))
}

/// With Quick clicks the name alone is enough. Models also still say `query`, or give all of them.
fn by_name(value: &Value, field: &str) -> Option<Result<Target, ModelError>> {
    let fields = value.as_object()?;
    if fields.keys().any(|key| !["name", "point", "query"].contains(&key.as_str())) {
        return None;
    }
    let label = ["query", "name"]
        .iter()
        .find_map(|key| fields.get(*key)?.as_str().filter(|text| !text.trim().is_empty()))?;
    Some(match fields.get("point") {
        Some(p) => point(p, &format!("{field}.point")).map(|p| quick::named_point(p, label)),
        None => Ok(Target::Query(label.into())),
    })
}

fn target(value: &Value, field: &str) -> Result<Target, ModelError> {
    if let Some(query) = value.as_str() {
        let trimmed = query.trim();
        let stripped = trimmed
            .get(..6)
            .filter(|prefix| prefix.eq_ignore_ascii_case("query:"))
            .map(|_| trimmed[6..].trim())
            .filter(|rest| !rest.is_empty());
        return Ok(Target::Query(stripped.unwrap_or(query).into()));
    }
    if quick::on()
        && let Some(target) = by_name(value, field)
    {
        return target;
    }
    // The name only serves the click check. Without it, or with a strange one, the point counts.
    if let Some(p) = value.get("point")
        && let Some(name) = value.get("name")
        && value.as_object().is_some_and(|fields| fields.len() == 2)
    {
        let point = point(p, &format!("{field}.point"))?;
        aim::name(point, name.as_str().unwrap_or_default());
        return Ok(Target::Point(point));
    }
    if let Some(fields) = value.as_object().filter(|fields| fields.len() == 1) {
        if let Some(query) = fields.get("query").and_then(Value::as_str) {
            return Ok(Target::Query(query.into()));
        }
        if let Some(p) = fields.get("point") {
            return unnamed(point(p, &format!("{field}.point"))?);
        }
    }
    if is_flat_point(value) {
        return unnamed(point(value, field)?);
    }
    Err(invalid(format!(
        r#"{field} must contain exactly one of {{"query":"label"}}, {{"point":{{"x":0.5,"y":0.5}}}} or {{"x":0.5,"y":0.5}} with coordinates in [0,1]"#
    )))
}

// Serde expects tagged targets. Only tool calls also accept bare query strings.
fn normalize_action_targets(
    name: &str,
    args: &mut Value,
    allow_strings: bool,
) -> Result<(), ModelError> {
    let fields: &[&str] = match name {
        "move" | "click" | "scroll" | "inspect" => &["target"],
        "drag" => &["from", "to"],
        _ => return Ok(()),
    };
    for &field in fields {
        if let Some(raw) = args.get_mut(field)
            && (is_flat_point(raw) || raw.get("name").is_some() || (allow_strings && raw.is_string()))
        {
            *raw = json!(target(raw, field)?);
        } else if let Some(p) = args.get(field).and_then(|raw| raw.get("point"))
            && let Ok(p) = point(p, field)
        {
            aim::name(p, "");
        }
    }
    Ok(())
}

fn normalize_block_targets(steps: &mut Value, allow_strings: bool) -> Result<(), ModelError> {
    let Some(steps) = steps.as_array_mut() else {
        return Ok(());
    };
    for step in steps {
        for name in ["move", "click", "scroll"] {
            if let Some(args) = step.get_mut(name) {
                normalize_action_targets(name, args, allow_strings)?;
            }
        }
    }
    Ok(())
}

/// The steps of a group that is only too long. Its beginning is done, and the AI goes on from the
/// next picture. Refusing it all brought the same answer again, until the task stood still.
fn beginning(steps: &Value) -> Option<ActionBlock> {
    let all = steps.as_array().filter(|all| all.len() > 1)?;
    if all.iter().any(|step| serde_json::from_value::<ActionBlock>(json!([step])).is_err()) {
        return None;
    }
    let (done, block) = (1..all.len().min(ActionBlock::MANY + 1))
        .rev()
        .find_map(|n| Some((n, serde_json::from_value::<ActionBlock>(json!(all[..n])).ok()?)))?;
    crate::diary::note(format!("The AI gave {} steps at once. The first {done} are done.", all.len()));
    crate::control::tell(format!(
        "Your last group had {} steps. Only the first {done} were done. Look at the picture and go on from there.",
        all.len()
    ));
    Some(block)
}

/// Only the names of the fields, never what is in them.
fn form_of(step: &Value) -> String {
    let short = |name: &String| name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(20).collect::<String>();
    match step {
        Value::Object(fields) => fields
            .iter()
            .take(6)
            .map(|(name, value)| match value {
                Value::Object(inner) => format!("{} {{{}}}", short(name), inner.keys().take(6).map(short).collect::<Vec<_>>().join(", ")),
                Value::String(kind) if ["click", "move", "scroll", "type_text", "press_key", "wait"].contains(&kind.as_str()) => format!("{} = {kind}", short(name)),
                _ => short(name),
            })
            .collect::<Vec<_>>()
            .join(", "),
        Value::Array(list) => format!("a list of {}", list.len()),
        Value::String(_) => "text".into(),
        _ => "something else".into(),
    }
}

/// What is wrong with a group, so that the next try is better. Never repeats what the model wrote.
fn wrong_step(steps: &Value) -> String {
    const NAMES: [&str; 6] = ["click", "move", "scroll", "type_text", "press_key", "wait"];
    let most = ActionBlock::most();
    let Some(steps) = steps.as_array().filter(|steps| (1..=ActionBlock::MANY).contains(&steps.len())) else {
        return format!("Expected a few complete action steps, from 1 to {most}, or up to {} to fill in a form", ActionBlock::MANY);
    };
    for (at, step) in steps.iter().enumerate() {
        let name = step.as_object().filter(|step| step.len() == 1).and_then(|step| step.keys().next());
        let Some(name) = NAMES.iter().find(|known| Some(**known) == name.map(String::as_str)) else {
            crate::diary::note(format!("Step {} of the group had this form: {}", at + 1, form_of(step)));
            return format!(
                "Expected a few complete action steps. Step {} is none: each one is an object with exactly one of {}. Everything else is a tool of its own and goes outside the group",
                at + 1,
                NAMES.join(", ")
            );
        };
        if serde_json::from_value::<ActionBlockStep>(step.clone()).is_err() {
            return format!("Expected a few complete action steps. Step {}, {name}, lacks something or has a field too many", at + 1);
        }
    }
    "Expected a few complete action steps".into()
}

fn parse(name: &str, args: &Value) -> Result<Update, ModelError> {
    if !args.is_object() {
        return Err(invalid("Tool arguments must be a JSON object"));
    }
    let string = |key: &str| {
        args[key]
            .as_str()
            .map(String::from)
            .ok_or_else(|| invalid(format!("{key} must be a string")))
    };
    let action = match name {
        "action_block" => {
            let mut steps = args["steps"].clone();
            normalize_block_targets(&mut steps, true)?;
            return match serde_json::from_value(steps.clone()) {
                Ok(block) => Ok(Update::Block(block)),
                Err(_) => beginning(&steps).map(Update::Block).ok_or_else(|| invalid(wrong_step(&steps))),
            };
        }
        "annotate" => {
            let shapes = match args.get("shapes") {
                Some(Value::Array(shapes)) if !shapes.is_empty() && shapes.len() <= 16 => shapes,
                _ => {
                    return Err(invalid(
                        "shapes must contain a non-empty array of 1 to 16 overlay shapes",
                    ));
                }
            };
            let changes = shapes
                .iter()
                .enumerate()
                .map(|(i, shape)| overlay_shape(shape, i))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(Update::SceneDelta {
                base_revision: 0,
                changes,
            });
        }
        "semantic_action" => {
            return Ok(Update::SemanticAction {
                intent: string("intent")?,
                target: string("target")?,
                expected_effect: string("expected_effect")?,
            });
        }
        "read_page" => {
            return Ok(Update::SemanticAction {
                intent: reader::INTENT.into(),
                target: string("url")?,
                expected_effect: "The text of the page.".into(),
            });
        }
        WINDOWS => {
            return Ok(Update::SemanticAction {
                intent: WINDOWS.into(),
                target: "the list of open windows".into(),
                expected_effect: "The open windows.".into(),
            });
        }
        // The model client cuts the area out of the picture that comes next.
        "zoom" => {
            let (x, y, w, h) = area(args)?;
            Action::Inspect {
                target: Some(Target::Point(NormPoint { x: x + w / 2.0, y: y + h / 2.0 })),
            }
        }
        "text" => Action::Text(string("text")?),
        "wait" => Action::Wait(Duration::from_millis(integer(
            &args["ms"],
            "ms must be a nonnegative integer in milliseconds",
        )?)),
        "stop" => Action::Stop,
        "clear" => Action::Clear,
        "move" => Action::Move {
            target: target(&args["target"], "target")?,
        },
        "click" => Action::Click {
            target: target(&args["target"], "target")?,
            button: match args.get("button") {
                None | Some(Value::Null) => MouseButton::Left,
                Some(value) => match value.as_str() {
                    Some("left") => MouseButton::Left,
                    Some("middle") => MouseButton::Middle,
                    Some("right") => MouseButton::Right,
                    _ => return Err(invalid("button must be left, middle or right")),
                },
            },
            count: match args.get("count") {
                None | Some(Value::Null) => 1,
                Some(n) => integer(n, "count must be an integer in [1,255]")?,
            },
        },
        "drag" => {
            let (from, to) = (target(&args["from"], "from")?, target(&args["to"], "to")?);
            let stay = match args.get("seconds") {
                None | Some(Value::Null) => None,
                Some(time) => Some(
                    time.as_f64()
                        .filter(|time| (0.0..=5.0).contains(time))
                        .ok_or_else(|| invalid("seconds must be a number from 0 to 5"))?,
                ),
            };
            if let Target::Point(point) = to {
                crate::control::rest_at(point, stay.map(std::time::Duration::from_secs_f64));
            }
            Action::Drag { from, to }
        }
        "scroll" => Action::Scroll {
            target: target(&args["target"], "target")?,
            delta: integer(&args["delta"], "delta must be a signed 32-bit integer")?,
        },
        "key" => Action::Key {
            chord: Vec::<String>::deserialize(&args["chord"]).map_err(|_| {
                invalid(r#"chord must be an array of key names, e.g. ["Ctrl","L"]"#)
            })?,
        },
        "inspect" => Action::Inspect {
            target: args
                .get("target")
                .filter(|v| !v.is_null())
                .map(|v| target(v, "target"))
                .transpose()?,
        },
        "circle" => Action::Circle {
            center: point(&args["center"], "center")?,
            radius_px: args["radius_px"]
                .as_f64()
                .ok_or_else(|| invalid("radius_px must be a positive number in pixels"))?,
        },
        "box" => Action::Box {
            bounds: rect(&args["bounds"], "bounds")?,
        },
        "arrow" => Action::Arrow {
            from: point(&args["from"], "from")?,
            to: point(&args["to"], "to")?,
        },
        "label" => Action::Label {
            at: point(&args["at"], "at")?,
            text: string("text")?,
        },
        _ => {
            return Err(invalid(
                "Unknown desktop tool. Use a declared function name.",
            ));
        }
    };
    Ok(Update::Ready(action))
}

pub fn valid_point(p: NormPoint) -> bool {
    (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y)
}

fn validated(update: Update) -> Result<Update, ModelError> {
    ControlValidation::update(&update).map_err(|error| match error {
        ControlError::InvalidRequest(reason) => invalid(reason),
        other => invalid(other.to_string()),
    })?;
    Ok(update)
}

#[derive(Default, Clone, Copy)]
pub(in crate::models) struct Scene {
    pub observation_id: Option<u64>,
    pub revision: u64,
}

impl Scene {
    pub fn event(
        self,
        ctx: &Ctx,
        seq: &mut u64,
        command_id: String,
        mut update: Update,
    ) -> BrainEvent {
        *seq += 1;
        if let Update::SceneDelta { base_revision, .. } = &mut update {
            *base_revision = self.revision;
        }
        BrainEvent::Update {
            envelope: Envelope {
                session_id: ctx.session_id.clone(),
                generation_id: ctx.generation_id,
                seq: *seq,
                command_id,
                observation_id: self.observation_id,
                scene_revision: self.revision,
            },
            update,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_that_follows_brings_its_keys_along() {
        use crate::control::{ActionBlockStep, FOLLOW, held_for};
        let target = json!({"point":{"x":0.4,"y":0.5}});
        let read = |args: Value| checked(super::super::MotorMode::Unspecified, "click", args, false).map(|(update, _)| update);
        let then = json!([{"chord":["s"],"seconds":1.5},{"chord":["space"]}]);
        let Ok(Update::Block(block)) = read(json!({"target":target,"hold":"follow","then":then})) else { panic!() };
        let steps = block.steps();
        assert_eq!(steps.len(), 3);
        assert!(matches!(&steps[0], ActionBlockStep::Click { count: FOLLOW, .. }));
        assert!(matches!(&steps[1], ActionBlockStep::PressKey { chord } if chord[0] == "s" && held_for(&chord[1]).is_some()));
        assert!(matches!(&steps[2], ActionBlockStep::PressKey { chord } if chord.len() == 1));
        // Without keys it stays one click, and other clicks have none.
        for args in [json!({"target":target,"hold":"follow","then":[]}), json!({"target":target,"then":null})] {
            assert!(matches!(read(args), Ok(Update::Ready(Action::Click { .. }))));
        }
        assert!(read(json!({"target":target,"then":then})).is_err());
        assert!(read(json!({"target":target,"hold":"follow","then":[{"chord":["s"],"seconds":9}]})).is_err());
    }

    #[test]
    fn a_native_action_called_by_its_own_name_is_understood() {
        let read = |name: &str, args: Value| update(name, args);
        for args in [json!({"url":"https://example.org"}), json!({"target":"https://example.org","expected_effect":"The page"})] {
            assert!(matches!(read("open_url", args), Ok(Update::SemanticAction { intent, target, .. }) if intent == "open_url" && target == "https://example.org"));
        }
        assert!(read("open_url", json!({})).is_err() && read("format_disk", json!({"target":"c"})).is_err());
    }

    /// One test, because the switch is global.
    #[tokio::test]
    async fn a_number_of_the_list_hits_the_middle_of_its_control() {
        use crate::desktop::aim::Control;
        let screen = Rect { x: 0, y: 0, width: 1000, height: 1000 };
        let control = |name: &str, x: i32| Control {
            name: name.into(),
            bounds: Rect { x, y: 190, width: 40, height: 20 },
            text: false,
            opens: false,
            tick: false,
        };
        let click = |args: Value| {
            checked(super::super::MotorMode::Unspecified, "click", args, false).map(|(update, _)| update)
        };
        let at = |update: Update| match update {
            Update::Ready(Action::Click { target: Target::Point(p), .. }) => (p.x, p.y, aim::named(p)),
            other => panic!("{other:?}"),
        };
        assert!(click(json!({"target":{"item":102}})).is_err(), "no list, no numbers");
        listing::set_on(true);
        listing::asked();
        listing::read(&[control("EXPAND", 80), control("EXPAND", 580)], &[7, 9]);
        let text = listing::text(screen).await.unwrap();
        assert!(text.contains("2 EXPAND (0.60,0.20)"), "{text}");
        let second = (0.6, 0.2, Some("EXPAND".to_owned()));
        for args in [
            json!({"target":{"item":102}}),
            json!({"target":{"item":"102","name":"EXPAND"}}),
            json!({"item":102}),
            json!({"target":{"item":102,"point":{"x":0.1,"y":0.9},"name":"EXPAND"}}),
        ] {
            let (x, y, name) = at(click(args.clone()).ok().unwrap());
            assert!((x - second.0).abs() < 0.002 && (y - second.1).abs() < 0.002, "{args} {x} {y}");
            assert_eq!(name, second.2);
        }
        let steps = json!({"steps":[{"click":{"target":{"item":101}}},{"click":{"target":{"item":102}}}]});
        let block = checked(super::super::MotorMode::Unspecified, "action_block", steps, false);
        assert!(matches!(block.ok().unwrap().0, Update::Block(_)));
        let failure = click(json!({"target":{"item":109}})).err().unwrap();
        assert!(failure.error.to_string().contains("no control with this number"));
        assert!(click(json!({"target":{"item":109,"point":{"x":0.1,"y":0.9}}})).is_ok());
        let declared = declarations(super::super::MotorMode::Unspecified);
        assert!(declared[2]["parameters"]["properties"]["target"]["properties"]["item"].is_object());
        // Numbers from an older picture show by the name beside them.
        listing::asked();
        listing::read(&[control("Star News", 80), control("Archive News", 280), control("Star Key", 480), control("Save", 680)], &[1, 2, 3, 4]);
        listing::text(screen).await.unwrap();
        for (number, name, wanted) in [
            (101, "Archive News", Some("Archive News")),
            (104, "star key", Some("Star Key")),
            (102, "archive", Some("Archive News")),
            (104, "The disk symbol", Some("Save")),
            (104, "", Some("Save")),
            (104, "Star", None),
        ] {
            let read = click(json!({"target":{"item":number,"name":name}}));
            assert_eq!(read.ok().and_then(|update| at(update).2).as_deref(), wanted, "{number} {name}");
        }
        // An icon on the desktop opens with two clicks. A model that says how many gets what it says.
        let icon = Control {
            name: "Google Chrome".into(),
            bounds: Rect { x: 10, y: 10, width: 80, height: 90 },
            text: false,
            opens: true,
            tick: false,
        };
        listing::asked();
        listing::read(&[icon], &[3]);
        let list = listing::text(screen).await.unwrap();
        assert!(list.contains("101 Google Chrome (double-click to open) ("), "{list}");
        for (extra, wanted) in [(json!({}), 2), (json!({"count":null}), 2), (json!({"count":1}), 1), (json!({"count":2}), 2), (json!({"button":"right"}), 1)] {
            for mut args in [json!({"target":{"item":101}}), json!({"item":101})] {
                args.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
                let read = checked(super::super::MotorMode::Unspecified, "click", args.clone(), false).unwrap_or_else(|_| panic!("{args}"));
                assert!(format!("{read:?}").contains(&format!("count: {wanted}")), "{args} -> {read:?}");
            }
        }
        // In a group it is selected for the steps that follow.
        for (steps, wanted) in [
            (json!([{"click":{"target":{"item":101}}},{"press_key":{"chord":["F2"]}}]), 1),
            (json!([{"press_key":{"chord":["Escape"]}},{"click":{"target":{"item":101}}},{"wait":{"ms":500}}]), 2),
        ] {
            let args = json!({"steps":steps});
            let read = checked(super::super::MotorMode::Unspecified, "action_block", args.clone(), false).unwrap_or_else(|_| panic!("{args}"));
            assert!(format!("{read:?}").contains(&format!("count: {wanted}")), "{args} -> {read:?}");
        }
        listing::set_on(false);
    }

    #[test]
    fn a_place_in_the_enlarged_picture_is_found_on_the_screen() {
        let _alone = crate::ledger::ALONE.lock().unwrap_or_else(|p| p.into_inner());
        let ask = |name: &str, args: Value| checked(super::super::MotorMode::Unspecified, name, args, false).map(|(update, _)| update);
        let click = json!({"target":{"point":{"x":0.5,"y":0.25}},"in_zoom":true});
        assert!(enlarged(None).is_none() && ask("click", click.clone()).is_err());
        assert!(enlarged(Some((0.2, 0.4, 0.1, 0.2))).unwrap().contains("x from 0.200 to 0.300, y from 0.400 to 0.600"));
        let near = |target: &Target| matches!(target, Target::Point(p) if (p.x - 0.25).abs() < 1e-9 && (p.y - 0.45).abs() < 1e-9);
        assert!(matches!(ask("click", click.clone()), Ok(Update::Ready(Action::Click { target, .. })) if near(&target)));
        let Ok(Update::Block(block)) = ask("action_block", json!({"steps":[{"click":click},{"wait":{"ms":5}}]})) else { panic!() };
        assert!(matches!(&block.steps()[0], crate::control::ActionBlockStep::Click { target, .. } if near(target)));
        let plain = json!({"target":{"point":{"x":0.25,"y":0.45}},"in_zoom":false});
        assert!(matches!(ask("click", plain), Ok(Update::Ready(Action::Click { target, .. })) if near(&target)));
        enlarged(None);
    }

    #[test]
    fn a_click_can_have_ctrl_or_shift_down() {
        use crate::control::{WITH_BOTH, WITH_CTRL, WITH_SHIFT};
        let ask = |name: &str, args: Value| checked(super::super::MotorMode::Unspecified, name, args, false).map(|(update, _)| update);
        let at = json!({"point":{"x":0.5,"y":0.5}});
        for (keys, wanted) in [(json!(["Ctrl"]), WITH_CTRL), (json!(["shift"]), WITH_SHIFT), (json!(["Ctrl","Shift"]), WITH_BOTH), (json!([]), 1), (json!("Ctrl"), WITH_CTRL)] {
            let Ok(Update::Ready(Action::Click { count, .. })) = ask("click", json!({"target":at,"keys":keys})) else { panic!("{keys}") };
            assert_eq!(count, wanted);
            let Ok(Update::Block(block)) = ask("action_block", json!({"steps":[{"click":{"target":at,"keys":keys}},{"wait":{"ms":5}}]})) else { panic!("{keys}") };
            assert!(matches!(&block.steps()[0], crate::control::ActionBlockStep::Click { count, .. } if *count == wanted));
        }
        assert!(ask("click", json!({"target":at,"keys":["Alt"]})).is_err());
        assert!(ask("click", json!({"target":at,"count":252})).is_err());
        // The key alone would be up again before the click.
        assert!(ask("key", json!({"chord":["Ctrl"]})).is_err_and(|failure| failure.error.to_string().contains("keys")));
        assert!(ask("key", json!({"chord":["Shift"],"seconds":2})).is_ok());
        assert!(ask("key", json!({"chord":["Ctrl","C"]})).is_ok());
    }

    #[test]
    fn a_scroll_goes_the_way_the_word_says() {
        let way = |name: &str, args: Value| match checked(super::super::MotorMode::Unspecified, name, args, false) {
            Ok((update, _)) => format!("{update:?}"),
            Err(_) => panic!("refused"),
        };
        let at = json!({"point":{"x":0.5,"y":0.5}});
        for (extra, wanted) in [
            (json!({"direction":"down","delta":8}), -8),
            (json!({"direction":"down","delta":-8}), -8),
            (json!({"direction":"up","delta":3}), 3),
            (json!({"direction":"Down"}), -8),
            (json!({"delta":-5}), -5),
            (json!({"delta":5}), 5),
        ] {
            let mut args = json!({"target":at});
            args.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            assert!(way("scroll", args.clone()).contains(&format!("delta: {wanted} ")), "{args}");
            let group = json!({"steps":[{"scroll":args},{"wait":{"ms":10}}]});
            assert!(way("action_block", group).contains(&format!("delta: {wanted} ")), "{args}");
        }
        let sideways = json!({"target":at,"direction":"left"});
        assert!(checked(super::super::MotorMode::Unspecified, "scroll", sideways, false).is_err());
    }

    #[test]
    fn a_note_is_kept_and_does_not_disturb_the_action() {
        let _alone = crate::ledger::ALONE.lock().unwrap_or_else(|p| p.into_inner());
        let mut declared = declarations(super::super::MotorMode::Unspecified);
        may_note(&mut declared);
        let with: Vec<_> = declared.iter().filter(|tool| tool["parameters"]["properties"]["note"].is_object()).map(|tool| tool["name"].as_str().unwrap()).collect();
        assert_eq!(with, ["click", "scroll", "action_block"]);
        crate::ledger::start();
        let args = noted(json!({"target":{"point":{"x":0.5,"y":0.5}},"note":"Kitchen: 7291"}));
        assert!(args.get("note").is_none() && parse("click", &args).is_ok());
        assert!(crate::ledger::text().contains("Kitchen: 7291"));
        crate::ledger::start();
    }

    #[test]
    fn a_click_may_name_what_it_means() {
        let point = NormPoint { x: 0.3125, y: 0.71875 };
        let target = json!({"point":{"x":point.x,"y":point.y},"name":"Next"});
        let click = Action::Click { target: Target::Point(point), button: MouseButton::Left, count: 1 };
        assert_eq!(parse("click", &json!({"target":target})).unwrap(), Update::Ready(click));
        assert_eq!(aim::named(point).as_deref(), Some("Next"));
        aim::name(point, "");
        // Also inside a group of steps, and an odd name is no reason to refuse the click.
        let steps = json!({"steps":[{"click":{"target":target}}]});
        assert!(matches!(parse("action_block", &steps).unwrap(), Update::Block(_)));
        assert_eq!(aim::named(point).as_deref(), Some("Next"));
        // The same point again without a name, in each way a model may write it: the old name is gone.
        let p = json!({"x":point.x,"y":point.y});
        for bare in [p.clone(), json!({ "point": p })] {
            aim::name(point, "Next");
            assert!(parse("click", &json!({ "target": bare })).is_ok());
            assert_eq!(aim::named(point), None, "{bare}");
        }
        assert!(parse("click", &json!({"target":{"point":{"x":0.5,"y":0.5},"name":7}})).is_ok());
        assert!(parse("click", &json!({"target":{"point":{"x":"5","y":0.5},"name":"Next"}})).is_err());
        let either = by_name_too(json!({"required":["point"],"properties":{"point":{}}}));
        assert_eq!(either["required"], json!(["name"]));
        assert!(either["properties"]["point"].is_object());
        assert_eq!(either["properties"]["name"]["type"], "string");
        assert_eq!(with_name(json!({}))["properties"]["name"]["type"], "string");
        assert_eq!(with_name(json!({"required":["point"]}))["required"], json!(["name", "point"]));
    }

    #[test]
    fn a_place_in_another_form_is_clicked_all_the_same() {
        let p = NormPoint { x: 0.15625, y: 0.40625 };
        let click = Update::Ready(Action::Click { target: Target::Point(p), button: MouseButton::Left, count: 1 });
        for args in [
            json!({"point":[p.x,p.y],"name":"Stock"}),
            json!({"target":{"point":[p.x,p.y]},"name":"Stock"}),
            json!({"target":{"point":p.x,"y":p.y,"name":"Stock"}}),
        ] {
            aim::name(p, "");
            let (update, _) = checked(super::super::MotorMode::Unspecified, "click", args.clone(), true)
                .unwrap_or_else(|e| panic!("{args}: {}", e.error));
            assert_eq!(update, click, "{args}");
            assert_eq!(aim::named(p).as_deref(), Some("Stock"));
        }
        let text = json!({"target":format!("[{}, {}]", p.x, p.y)});
        assert_eq!(update("click", text).unwrap(), click);
        let steps = json!({"steps":[{"click":{"target":[p.x,p.y]}},{"type_text":{"text":"a"}}]});
        assert!(matches!(update("action_block", steps).unwrap(), Update::Block(_)));
        // A model that has to name things is still told so.
        let grounded = checked(super::super::MotorMode::Grounded, "click", json!({"target":[p.x,p.y]}), true);
        assert!(grounded.is_err());
        // What cannot be read is refused, and the log shows why.
        let bad = json!({"target":{"point":[1200,300]},"name":"PRIVATE"});
        assert!(update("click", bad.clone()).is_err());
        let log = sanitized(&bad, &schema("click").unwrap()["parameters"]).to_string();
        assert!(log.contains("[1200,300]") && log.contains("name") && !log.contains("PRIVATE"), "{log}");
    }

    #[test]
    fn a_name_alone_or_with_a_point_is_a_target() {
        let target = |value: Value| by_name(&value, "target").map(Result::ok);
        let p = NormPoint { x: 0.4375, y: 0.28125 };
        let at = json!({"x":p.x,"y":p.y});
        for alone in [json!({"name":"Next"}), json!({"query":"Next"}), json!({"query":"Next","name":""})] {
            assert_eq!(target(alone), Some(Some(Target::Query("Next".into()))));
        }
        for both in [json!({"name":"Next","point":at}), json!({"query":"Next","point":at})] {
            aim::name(p, "");
            assert_eq!(target(both), Some(Some(Target::Point(p))));
            assert_eq!(aim::named(p).as_deref(), Some("Next"));
        }
        // Everything else is read as it always was.
        for other in [json!({"name":"","point":at}), json!({"point":at}), at.clone(), json!("Next"), json!({"name":"Next","x":1})] {
            assert_eq!(target(other), None);
        }
        assert_eq!(target(json!({"name":"Next","point":{"x":"5","y":0.5}})), Some(None));
        aim::name(p, "");
    }

    /// Through the same door as a call of the model, which refuses what it does not know.
    #[test]
    fn tools_that_are_offered_at_times_are_understood() {
        let read = |name: &str, args: Value| checked(super::super::MotorMode::Direct, name, args, true).map(|(update, _)| update).map_err(|e| e.error.to_string());
        let intent = |name: &str, args: Value| match read(name, args) {
            Ok(Update::SemanticAction { intent, target, .. }) => (intent, target),
            other => panic!("{name}: {other:?}"),
        };
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(intent("read_page", json!({"url":"https://x.example/"})), pair("read_page", "https://x.example/"));
        assert_eq!(intent("bring_to_front", json!({"window":"0x1a2b"})), pair("focus_window", "0x1a2b"));
        assert_eq!(intent("launch_app", json!({"app":"Notepad"})), pair("launch_app", "Notepad"));
        assert_eq!(intent("list_windows", json!({})).0, WINDOWS);
        let Ok(Update::Ready(Action::Inspect { target: Some(Target::Point(p)) })) = read("zoom", json!({"x":0.5,"y":0.25,"w":0.1,"h":0.5})) else {
            panic!()
        };
        assert!((p.x - 0.55).abs() < 1e-9 && (p.y - 0.5).abs() < 1e-9);
        for bad in [json!({"x":0.5,"y":0.5,"w":0,"h":0.1}), json!({"x":1,"y":0.5,"w":0.1,"h":0.1}), json!({"x":50,"y":0.5,"w":10,"h":10}), json!({"x":0.5})] {
            assert!(read("zoom", bad.clone()).is_err(), "{bad}");
        }
        assert_eq!(area(&json!({"x":0.9,"y":0,"w":0.5,"h":1})).unwrap().0, 0.9);
    }

    #[test]
    fn a_page_to_read_needs_an_address() {
        let args = json!({"url":"https://x.example/"});
        assert_eq!(read_page()["parameters"]["required"][0], "url");
        let Update::SemanticAction { intent, target, .. } = parse("read_page", &args).unwrap() else {
            panic!()
        };
        assert_eq!((intent.as_str(), target.as_str()), (reader::INTENT, "https://x.example/"));
        assert!(parse("read_page", &json!({})).is_err());
    }

    #[test]
    fn gateway_flat_targets_follow_the_motor_mode() {
        use super::super::MotorMode;

        let point = json!({"x":0.0,"y":1.0});
        for raw in [
            json!({"ready":{"move":{"target":point}}}),
            json!({"ready":{"drag":{"from":point,"to":{"x":1.0,"y":0.0}}}}),
            json!({"block":[{"wait":{"ms":1}},{"scroll":{"target":point,"delta":1}}]}),
        ] {
            assert!(
                gateway_update(MotorMode::Grounded, raw.clone())
                    .unwrap_err()
                    .is_target_mismatch()
            );
            assert!(gateway_update(MotorMode::Direct, raw).is_ok());
        }
    }

    #[test]
    fn block_schema_and_gateway_enforce_the_same_grounded_targets() {
        let mode = super::super::MotorMode::Grounded;
        let steps = json!([{"wait":{"ms":1}},{"move":{"target":{"point":{"x":0.2,"y":0.4}}}}]);
        let args = json!({"steps":steps});
        assert!(
            checked(mode, "action_block", args.clone(), false)
                .unwrap_err()
                .is_target_mismatch()
        );
        assert!(
            gateway_update(mode, json!({"block":steps}))
                .unwrap_err()
                .is_target_mismatch()
        );
        assert!(matches!(update("action_block", args), Ok(Update::Block(_))));
        // The answer says which step is wrong, and repeats nothing of what stands in it.
        let wait = json!({"wait":{"ms":1}});
        for (steps, wanted) in [
            (json!([]), "from 1 to "),
            (json!(vec![wait.clone(); 30]), "from 1 to "),
            (json!([wait, {"open_url":{"url":"secret"}}]), "Step 2 is none"),
            (json!([wait, {"click":{"target":{"point":{"x":0.5,"y":0.5}},"secret":1}}]), "Step 2, click, lacks"),
            (json!([{"wait":{}}]), "Step 1, wait, lacks"),
        ] {
            let said = wrong_step(&steps);
            assert!(said.contains(wanted) && !said.contains("secret") && !said.contains("open_url"), "{said}");
        }
        // Several actions in one step: taken apart when only one order makes sense.
        let at = json!({"target":{"point":{"x":0.5,"y":0.5}}});
        let text = json!({"text":"Mira"});
        let names = |step: Value| match update("action_block", json!({"steps":[step]})) {
            Ok(Update::Block(block)) => block.steps().iter().map(|step| match step {
                ActionBlockStep::Click { .. } => "click",
                ActionBlockStep::TypeText { .. } => "text",
                ActionBlockStep::PressKey { .. } => "key",
                _ => "other",
            }).collect::<Vec<_>>().join(" "),
            _ => "refused".into(),
        };
        let key = |chord: &[&str]| json!({"chord":chord});
        assert_eq!(names(json!({"click":at,"type_text":text})), "click text");
        assert_eq!(names(json!({"target":at["target"],"type_text":text})), "click text");
        assert_eq!(names(json!({"type_text":text,"press_key":key(&["Tab"]),"click":at})), "click text key");
        assert_eq!(names(json!({"type_text":text,"press_key":key(&["Ctrl","a"]),"click":at})), "click key text");
        assert_eq!(names(json!({"press_key":key(&["F2"]),"click":at})), "click key");
        // Before or after the text? And what else stands in it is not known.
        assert_eq!(names(json!({"type_text":text,"press_key":key(&["Delete"]),"click":at})), "refused");
        assert_eq!(names(json!({"type_text":text,"click":at,"open_url":{"url":"x"}})), "refused");
        // Eight right clicks into a form are only too many: the beginning is done.
        let clicks: Vec<Value> = (1..9).map(|n| json!({"click":{"target":{"point":{"x":0.1 * f64::from(n),"y":0.5}}}})).collect();
        let Ok(Update::Block(block)) = update("action_block", json!({"steps":clicks})) else { panic!() };
        assert_eq!(block.steps().len(), ActionBlock::most().min(8));
        assert!(update("action_block", json!({"steps":[wait, wait, wait, wait, {"open_url":{"url":"x"}}]})).is_err());
        assert!(update("action_block", json!({"steps":steps,"extra":1})).is_err());
        assert!(
            update(
                "action_block",
                json!({"steps":[{"wait":{"ms":1,"extra":1}}]})
            )
            .is_err()
        );
    }

    #[test]
    fn annotate_requires_one_to_sixteen_shapes() {
        let shape = json!({"circle":{"center":{"x":0.5,"y":0.5},"radius_px":0.5}});
        for count in [0, 16, 17] {
            let args = json!({"shapes":vec![shape.clone(); count]});
            assert_eq!(update("annotate", args).is_ok(), count == 16, "{count}");
        }
        assert!(update("annotate", json!({})).is_err());
        assert!(update("annotate", json!({"shapes":shape})).is_err());
    }

    #[test]
    fn annotate_reuses_strict_field_parsers_and_reports_indexed_paths() {
        assert_eq!(
            update(
                "annotate",
                json!({"shapes":[
                    {"box":{"bounds":{"x":-5.0,"y":0,"width":8.0,"height":1}}}
                ]})
            )
            .unwrap(),
            Update::SceneDelta {
                base_revision: 0,
                changes: vec![OverlayShape::Box {
                    bounds: Rect {
                        x: -5,
                        y: 0,
                        width: 8,
                        height: 1,
                    },
                }],
            }
        );

        let err = update(
            "annotate",
            json!({"shapes":[{"circle":{"center":[0.5, 0.5],"radius_px":12}}]}),
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("shapes[0].circle.center.x"),
            "{err}"
        );

        let err = update(
            "annotate",
            json!({"shapes":[
                {"label":{"at":{"x":0.1,"y":0.2},"text":"ok"}},
                {"circle":{"center":{"x":0.5,"y":0.5},"radius_px":null}}
            ]}),
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("shapes[1].circle.radius_px"),
            "{err}"
        );

        let err = update(
            "annotate",
            json!({"shapes":[
                {"circle":{"center":{"x":0.5,"y":0.5},"radius_px":4},"clear":{}}
            ]}),
        )
        .unwrap_err();
        assert!(err.to_string().contains("shapes[0]"), "{err}");

        let err = update("annotate", json!({"shapes":["bad"]})).unwrap_err();
        assert!(err.to_string().contains("shapes[0]"), "{err}");

        let err = update("annotate", json!({"shapes":[{"PRIVATE":null}]})).unwrap_err();
        assert!(
            err.to_string().contains("shapes[0]") && !err.to_string().contains("PRIVATE"),
            "{err}"
        );
    }

    #[test]
    fn grounded_mode_accepts_plain_string_labels_and_defaulted_action_block_clicks() {
        for (name, args) in [
            ("click", json!({"target":"COUNT"})),
            ("move", json!({"target":"query: NEXT"})),
            ("scroll", json!({"target":"List","delta":-3})),
            ("drag", json!({"from":"File","to":"Bin"})),
            (
                "action_block",
                json!({"steps":[
                    {"click":{"target":"COUNT"}},
                    {"click":{"target":{"query":"NEXT"}}},
                    {"type_text":{"text":"ok"}}
                ]}),
            ),
        ] {
            let parsed = checked(super::super::MotorMode::Grounded, name, args, true)
                .unwrap_or_else(|e| panic!("{name} failed: {}", e.error));
            if name == "action_block"
                && let (Update::Block(block), _) = parsed
            {
                assert_eq!(block.steps().len(), 3);
                assert!(matches!(
                    &block.steps()[0],
                    crate::control::ActionBlockStep::Click {
                        target: Target::Query(q),
                        button: MouseButton::Left,
                        count: 1,
                    } if q == "COUNT"
                ));
            }
        }

        for bad in [
            json!({"target":""}),
            json!({"target":"0.3,0.4"}),
            json!({"target":"query: 0.3,0.4"}),
            json!({"target":"{\"point\":{\"x\":0,\"y\":1}}"}),
            json!({"target":{"query":"Save","point":{"x":0,"y":1}}}),
        ] {
            let err = checked(super::super::MotorMode::Grounded, "click", bad, true)
                .expect_err("coordinates must fail TARGET_MODE_MISMATCH");
            assert!(err.is_target_mismatch(), "{}", err.error);
        }

        assert!(
            checked(
                super::super::MotorMode::Grounded,
                "action_block",
                json!({"steps":[{"click":{"target":"0.2,0.5"}}]}),
                true,
            )
            .is_err()
        );
        // Too many steps: the first ones are done. Another test may switch the list on meanwhile.
        assert!(matches!(
            checked(
                super::super::MotorMode::Grounded,
                "action_block",
                json!({"steps":[
                    {"type_text":{"text":"1"}},
                    {"type_text":{"text":"2"}},
                    {"type_text":{"text":"3"}},
                    {"type_text":{"text":"4"}},
                    {"type_text":{"text":"5"}},
                    {"type_text":{"text":"6"}},
                    {"type_text":{"text":"7"}}
                ]}),
                true,
            ),
            Ok((Update::Block(block), _)) if [3, 6].contains(&block.steps().len())
        ));
    }
}
