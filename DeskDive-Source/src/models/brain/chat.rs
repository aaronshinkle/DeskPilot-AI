//! Message, tool and image formats for Chat, Messages and Ollama.
use super::{
    ModelError, ProfileConfig, anthropic, deepseek,
    history::HttpEpoch,
    loose, media, ollama, openai_compat, trace,
    transport::{AttemptError, Transport, disable_thinking, invalid_response},
};
use crate::{
    control::{Evidence, ResultMsg},
    models::{
        Verdict,
        exchange::bounded::{Assistant, Client, Codec, Settings},
    },
};
use crate::desktop::listing;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
};

pub(in crate::models) type Chat = Client<Protocol>;

#[derive(Clone)]
pub(in crate::models) enum Protocol {
    DeepSeek(deepseek::Mode),
    OpenAI {
        effort: Effort,
        disable_thinking: bool,
        extras: Extras,
        stronger: Stronger,
        backup: Backup,
    },
    Anthropic {
        thinking_budget: Option<u32>,
    },
    Ollama {
        think: Option<Value>,
    },
}

/// The thinking level to ask for. Not every model accepts every level.
#[derive(Clone, Default)]
pub(in crate::models) struct Effort {
    asked: Option<String>,
    /// How often this model refused a level. Shared by all requests of a session.
    refused: Arc<AtomicU8>,
    /// Present when the level may rise for a step that follows several fruitless ones.
    harder: Option<Arc<Harder>>,
}

#[derive(Default)]
struct Harder {
    /// Actions in a row after which the screen did not change as expected.
    fruitless: AtomicU8,
    refused: AtomicBool,
}

/// Another model of the same service that takes over while the chosen one gets nowhere.
#[derive(Clone, Default)]
pub(in crate::models) struct Stronger(Option<Arc<Helper>>);

#[derive(Default)]
struct Helper {
    model: String,
    /// Steps in a row without any effect, and then with one.
    fruitless: AtomicU8,
    fruitful: AtomicU8,
    /// How often it took over. The second time it stays.
    turns: AtomicU8,
    on: AtomicBool,
    refused: AtomicBool,
    /// How often its service was overloaded.
    busy: AtomicU8,
}

/// Another model of the same service that takes over while the chosen one does not answer.
#[derive(Clone, Default)]
pub(in crate::models) struct Backup(Option<Arc<Spare>>);

#[derive(Default)]
struct Spare {
    model: String,
    /// Failed requests in a row.
    failed: AtomicU8,
    on: AtomicBool,
    /// It failed as well. The chosen model goes on.
    spent: AtomicBool,
}

impl Backup {
    const AFTER: u8 = 3;

    pub fn new(profile: &ProfileConfig) -> Self {
        Self::with(crate::pace::backup_model(), profile.model.as_deref())
    }

    fn with(model: Option<String>, chosen: Option<&str>) -> Self {
        let other = model.filter(|model| Some(model.as_str()) != chosen);
        Self(other.map(|model| Arc::new(Spare { model, ..Spare::default() })))
    }

    fn now(&self) -> Option<&str> {
        let spare = self.0.as_ref()?;
        spare.on.load(Ordering::Relaxed).then_some(&spare.model)
    }

    fn worked(&self) {
        if let Some(spare) = &self.0 {
            spare.failed.store(0, Ordering::Relaxed);
        }
    }

    /// `passing`: trouble that may be over in a moment, so it takes several in a row.
    fn failed(&self, reason: &str, passing: bool) -> bool {
        let Some(spare) = self.0.as_ref().filter(|s| !s.spent.load(Ordering::Relaxed)) else {
            return false;
        };
        // The key or the account is the same for both, so another model would not help.
        let gone = ["HTTP 404", "HTTP 5"].iter().any(|code| reason.starts_with(code));
        if !passing && !gone {
            return false;
        }
        let count = spare.failed.load(Ordering::Relaxed).saturating_add(1);
        spare.failed.store(count, Ordering::Relaxed);
        if passing && count < Self::AFTER {
            return false;
        }
        spare.failed.store(0, Ordering::Relaxed);
        if spare.on.swap(true, Ordering::Relaxed) {
            spare.on.store(false, Ordering::Relaxed);
            spare.spent.store(true, Ordering::Relaxed);
            loose::led_by(None);
            crate::diary::network(format!("The backup model {} does not answer either. Back to the chosen model.", spare.model));
        } else {
            loose::led_by(Some(&spare.model));
            crate::diary::network(format!("The chosen model does not answer. The backup model {} goes on with this task.", spare.model));
        }
        true
    }
}

/// Whether a step or a group of steps had an effect. None: that says nothing, or only a part did.
fn went_round(reason: &str) -> bool {
    reason.contains(crate::control::circle::WENT)
}

fn worked(result: &ResultMsg) -> Option<bool> {
    use crate::control::BlockOutcome;
    match result {
        // Every click changed something, and yet it only went round.
        ResultMsg::Verified(Evidence { verdict: Verdict::Confirmed { reason }, .. }) if went_round(reason) => Some(false),
        ResultMsg::Verified(Evidence {
            verdict: Verdict::Confirmed { .. },
            ..
        })
        | ResultMsg::Executed { .. }
        | ResultMsg::Block(BlockOutcome::Completed { .. }) => Some(true),
        // A part of the group worked, so it did not stand still.
        ResultMsg::Block(BlockOutcome::Aborted { completed_steps, .. }) if *completed_steps > 0 => None,
        ResultMsg::Verified(_)
        | ResultMsg::AppliedUnverified { .. }
        | ResultMsg::Failed(_)
        | ResultMsg::Nack { .. }
        | ResultMsg::Block(BlockOutcome::Aborted { .. }) => Some(false),
        _ => None,
    }
}

impl Stronger {
    const AFTER: u8 = 3;
    const LONG_ENOUGH: u8 = 6;

    pub fn new(profile: &ProfileConfig) -> Self {
        Self::with(crate::pace::stronger_model(), profile.model.as_deref())
    }

    fn with(model: Option<String>, chosen: Option<&str>) -> Self {
        let other = model.filter(|model| Some(model.as_str()) != chosen);
        Self(other.map(|model| {
            Arc::new(Helper {
                model,
                ..Helper::default()
            })
        }))
    }

    fn note(&self, result: &ResultMsg) {
        let Some(helper) = self.0.as_ref().filter(|h| !h.refused.load(Ordering::Relaxed)) else {
            return;
        };
        let Some(worked) = worked(result) else {
            return;
        };
        let (up, down) = if worked { (&helper.fruitful, &helper.fruitless) } else { (&helper.fruitless, &helper.fruitful) };
        down.store(0, Ordering::Relaxed);
        let count = up.load(Ordering::Relaxed).saturating_add(1);
        up.store(count, Ordering::Relaxed);
        let on = helper.on.load(Ordering::Relaxed);
        if !on && !worked && count >= Self::AFTER {
            helper.on.store(true, Ordering::Relaxed);
            helper.turns.fetch_add(1, Ordering::Relaxed);
            loose::led_by(Some(&helper.model));
            crate::diary::note(format!("{count} steps without any effect. The stronger model {} takes over.", helper.model));
        } else if on && worked && count >= Self::LONG_ENOUGH && helper.turns.load(Ordering::Relaxed) < 2 {
            helper.on.store(false, Ordering::Relaxed);
            loose::led_by(None);
            crate::diary::note("It goes on again. Back to the chosen model.");
        }
    }

    fn now(&self) -> Option<&str> {
        let helper = self.0.as_ref()?;
        (helper.on.load(Ordering::Relaxed) && !helper.refused.load(Ordering::Relaxed)).then_some(&helper.model)
    }

    /// Its service is overloaded. True the second time: the chosen model still works, so do not wait.
    fn busy(&self) -> bool {
        self.0.as_ref().filter(|_| self.now().is_some()).is_some_and(|helper| helper.busy.fetch_add(1, Ordering::Relaxed) > 0)
    }

    /// The service does not have it, or it cannot take this conversation. The chosen model goes on.
    fn refuse(&self) -> bool {
        let Some(helper) = self.0.as_ref().filter(|_| self.now().is_some()) else {
            return false;
        };
        helper.refused.store(true, Ordering::Relaxed);
        loose::led_by(None);
        crate::diary::note(format!("The stronger model {} did not accept the request. The chosen model goes on.", helper.model));
        true
    }
}

impl Effort {
    pub fn new(profile: &ProfileConfig) -> Self {
        let asked = profile.reasoning_effort.as_deref().map(str::trim);
        let asked = asked.filter(|s| !s.is_empty());
        // A level the DeskPilot window chose for speed, not one from the settings file.
        let quick = crate::pace::effort().is_some_and(|chosen| asked == Some(&chosen));
        Self::with(asked, quick)
    }

    fn with(asked: Option<&str>, quick: bool) -> Self {
        let quick = quick && matches!(asked, Some("none" | "minimal" | "low"));
        Self {
            asked: asked.map(str::to_owned),
            refused: Default::default(),
            harder: quick.then(Default::default),
        }
    }

    fn note(&self, result: &ResultMsg) {
        let Some(harder) = &self.harder else { return };
        let count = harder.fruitless.load(Ordering::Relaxed);
        let next = match (result, worked(result)) {
            // A second look at once, not only after several more rounds.
            (ResultMsg::Verified(Evidence { verdict: Verdict::Confirmed { reason }, .. }), _) if went_round(reason) => 2,
            // Waiting or moving the mouse proves nothing, but the step that was thought through is over.
            (ResultMsg::Executed { .. }, _) => count.saturating_add(self.stuck().into()),
            (ResultMsg::Block(_), None) | (_, Some(true)) => 0,
            (_, Some(false)) => count.saturating_add(1),
            (_, None) => count.saturating_add(self.stuck().into()),
        };
        harder.fruitless.store(next, Ordering::Relaxed);
    }

    /// After two fruitless actions one step is thought through, then again after every three more.
    fn stuck(&self) -> bool {
        self.harder.as_ref().is_some_and(|harder| {
            let count = harder.fruitless.load(Ordering::Relaxed);
            count >= 2 && (count - 2) % 3 == 0 && !harder.refused.load(Ordering::Relaxed)
        })
    }

    /// First the level asked for, then "low", then the model's own.
    fn now(&self) -> Option<&str> {
        if self.stuck() {
            return Some("medium");
        }
        match (self.asked.as_deref(), self.refused.load(Ordering::Relaxed)) {
            (Some("low"), 1) => None,
            (asked, 0) => asked,
            (Some(_), 1) => Some("low"),
            _ => None,
        }
    }

    fn refuse(&self) -> bool {
        if self.stuck() {
            self.harder
                .as_ref()
                .unwrap()
                .refused
                .store(true, Ordering::Relaxed);
            return true;
        }
        let before = self.now().map(str::to_owned);
        before.is_some() && {
            self.refused.fetch_add(1, Ordering::Relaxed);
            true
        }
    }
}

/// What only one service or model family understands.
#[derive(Clone, Default)]
pub(in crate::models) struct Extras {
    fields: Vec<(&'static str, Value)>,
    /// This model reuses what it has read before only where the request says so.
    marks: bool,
    /// The service refused them. They only save time, so the session goes on without.
    off: Arc<AtomicBool>,
}

impl Extras {
    pub fn new(profile: &ProfileConfig) -> Self {
        // Set by the DeskPilot window for the run it starts.
        Self::with(profile, crate::pace::route().as_deref())
    }

    fn with(profile: &ProfileConfig, route: Option<&str>) -> Self {
        let url = profile
            .endpoint_url()
            .ok()
            .and_then(|s| url::Url::parse(s).ok());
        let host = url.as_ref().and_then(|url| url.host_str());
        let mut fields = Vec::new();
        if host == Some("api.deepseek.com") && profile.thinking == Some(false) {
            fields.push(("thinking", json!({"type":"disabled"})));
        }
        let mut marks = false;
        if host == Some("openrouter.ai") {
            // Keeps a session on the server that already holds its beginning. A random name.
            fields.push(("session_id", json!(uuid::Uuid::new_v4())));
            // At its own setting a model without thinking tends to talk to itself.
            // Those of OpenAI and Anthropic keep to their own, and some refuse the field.
            let model = profile.model.as_deref().unwrap_or_default().trim_start_matches('~');
            if !["openai/", "anthropic/"].iter().any(|own| model.starts_with(own)) {
                fields.push(("temperature", json!(0.2)));
            }
            if let Some(sort @ ("latency" | "throughput")) = route {
                fields.push(("provider", json!({"sort":sort})));
                // The paid fast lane where a service has one, otherwise the normal one.
                fields.push(("service_tier", json!("priority")));
            }
            // Only for measuring: the same company every time, or luck decides.
            if let Ok(only) = std::env::var("DESKPILOT_PROVIDER") {
                fields.retain(|(name, _)| *name != "provider");
                fields.push(("provider", json!({"only":[only]})));
            }
            marks = wants_marks(profile.model.as_deref().unwrap_or_default());
        }
        if host == Some("api.openai.com") && matches!(route, Some("latency" | "throughput")) {
            fields.push(("service_tier", json!("priority")));
        }
        Self {
            fields,
            marks,
            off: Default::default(),
        }
    }

    fn paid(&self) -> bool {
        self.fields.iter().any(|(name, _)| *name == "service_tier")
    }

    fn refuse(&self) -> bool {
        (self.marks || !self.fields.is_empty()) && !self.off.swap(true, Ordering::Relaxed)
    }
}

/// Models that keep the beginning of a conversation only up to a mark.
fn wants_marks(model: &str) -> bool {
    model.trim_start_matches('~').starts_with("anthropic/")
        || (model.starts_with("qwen/") && ["-max", "-plus", "-flash"].iter().any(|size| model.contains(size)))
}

/// Marks the end of what the next request repeats word for word. The newest picture is not part of
/// it: it is taken out of the conversation once a newer one arrives.
pub(super) fn mark_repeated(messages: &mut [Value]) {
    // The list of controls goes away together with its picture.
    let picture =
        |part: &Value| part["type"] == "image_url" || part["type"] == "image" || listed(part);
    let shown = |message: &Value| {
        message["content"]
            .as_array()
            .is_some_and(|parts| parts.iter().any(picture))
    };
    let end = messages
        .iter()
        .rposition(shown)
        .map_or(messages.len(), |at| at + 1);
    // Words beside the picture, if any, otherwise the message before it.
    for message in messages[..end].iter_mut().rev() {
        if let Some(text) = message["content"].as_str().filter(|text| !text.is_empty()) {
            message["content"] = json!([{"type":"text","text":text}]);
        }
        let parts = message["content"].as_array_mut();
        if let Some(part) =
            parts.and_then(|parts| parts.iter_mut().rev().find(|part| !picture(part)))
        {
            part["cache_control"] = json!({"type":"ephemeral"});
            return;
        }
    }
}

/// In the place of a picture that is not sent again.
const OMITTED: &str = "[prior screenshot omitted]";

/// The list that `attach_list` put beside a picture.
pub(super) fn listed(part: &Value) -> bool {
    part["text"].as_str().is_some_and(|text| text.starts_with(listing::HEAD))
}

#[derive(Default)]
pub(in crate::models) struct Reply {
    pub text: String,
    pub reasoning: Option<String>,
    pub calls: BTreeMap<u64, Call>,
    pub blocks: BTreeMap<u64, anthropic::Block>,
    pub truncated: bool,
    pub protocol_error: Option<String>,
}

#[derive(Default)]
pub(in crate::models) struct Call {
    pub id: String,
    pub name: String,
    pub arguments: String,
    pub extra_content: Option<Value>,
}

impl Call {
    pub fn args(&self) -> Result<Value, ModelError> {
        trace::json("arguments", Some(self), self.arguments.len(), || {
            serde_json::from_str(&self.arguments)
        })
        .map_err(|_| invalid_response())
    }
}

impl Chat {
    pub(in crate::models) fn new_with_motor(
        profile: &ProfileConfig,
        api_key: Option<&str>,
        motor: super::MotorMode,
        vision: media::Vision,
    ) -> Result<Self, ModelError> {
        let protocol = match profile.adapter.as_str() {
            "deepseek-chat" => Protocol::DeepSeek(deepseek::Mode::new(profile)),
            "openai-compat" | "cerebras" => Protocol::OpenAI {
                effort: Effort::new(profile),
                disable_thinking: disable_thinking(profile),
                extras: Extras::new(profile),
                stronger: Stronger::new(profile),
                backup: Backup::new(profile),
            },
            "anthropic" => Protocol::Anthropic {
                thinking_budget: anthropic::thinking_budget(profile)?,
            },
            "ollama" => Protocol::Ollama {
                think: ollama::think(profile)?,
            },
            _ => return Err(ModelError::Config("Unknown brain adapter".into())),
        };
        let header = if matches!(protocol, Protocol::Anthropic { .. }) {
            "x-api-key"
        } else {
            "authorization"
        };
        if matches!(
            profile.adapter.as_str(),
            "cerebras" | "anthropic" | "ollama"
        ) && profile.model_id().is_none()
        {
            return Err(ModelError::Config(format!(
                "{} requires a model",
                profile.adapter
            )));
        }
        let transport = Transport::new(profile.endpoint_url()?, api_key, header)?;
        Self::create(protocol, transport, profile, motor, vision)
    }
}

impl Codec for Protocol {
    type Reply = Reply;
    const CHAT: bool = true;

    fn drain_usage(&self) -> bool {
        !matches!(self, Self::Anthropic { .. } | Self::Ollama { .. })
    }
    fn fall_back(&self, error: &ModelError, passing: bool) -> bool {
        match (self, error) {
            (Self::OpenAI { backup, .. }, ModelError::Transport(reason)) => backup.failed(reason, passing),
            (Self::OpenAI { backup, .. }, _) if passing => backup.failed("", passing),
            _ => false,
        }
    }
    fn other(&self) -> bool {
        matches!(self, Self::OpenAI { stronger, backup, .. } if backup.now().or_else(|| stronger.now()).is_some())
    }
    fn note(&self, result: &ResultMsg) {
        if let Self::OpenAI { effort, stronger, backup, .. } = self {
            // A result means that the model had answered.
            backup.worked();
            effort.note(result);
            stronger.note(result);
        }
    }
    fn model(&self) -> Option<String> {
        match self {
            Self::OpenAI { stronger, .. } => stronger.now().map(str::to_owned),
            _ => None,
        }
    }
    fn adapt(&self, error: &ModelError) -> bool {
        if let (Self::OpenAI { stronger, .. }, ModelError::Transport(reason)) = (self, error)
            && (["HTTP 400", "HTTP 402", "HTTP 403", "HTTP 404", "HTTP 422"].iter().any(|code| reason.starts_with(code))
                || ["HTTP 429", "HTTP 5"].iter().any(|code| reason.starts_with(code)) && stronger.busy())
            && stronger.refuse()
        {
            return true;
        }
        matches!((self, error), (Self::OpenAI { effort, extras, .. }, ModelError::Transport(reason))
            if (reason.starts_with("HTTP 400") || reason.starts_with("HTTP 422"))
                && (effort.refuse() || extras.refuse())
                // An account may not be allowed to use the fast lane.
                || reason.starts_with("HTTP 403") && extras.paid() && extras.refuse())
    }
    fn user(&self, text: &str) -> Value {
        json!({"role":"user","content":text})
    }
    fn answers(&self, items: Vec<Value>) -> Vec<Value> {
        if matches!(self, Self::Anthropic { .. }) {
            vec![json!({"role":"user","content":items})]
        } else {
            items
        }
    }
    fn merge_user(&self, last: &Value, first: &mut Value) -> Result<bool, ModelError> {
        // A completed Anthropic tool result already occupies the next user slot.
        // Stage the replacement until the provider reply passes validation.
        if matches!(self, Protocol::Anthropic { .. })
            && last["role"] == "user"
            && first["role"] == "user"
        {
            let mut blocks = last["content"]
                .as_array()
                .ok_or_else(invalid_response)?
                .clone();
            match first["content"].take() {
                Value::Array(parts) => blocks.extend(parts),
                Value::String(text) => blocks.push(json!({"type":"text","text":text})),
                _ => return Err(invalid_response()),
            }
            first["content"] = Value::Array(blocks);
            return Ok(true);
        }
        Ok(false)
    }
    fn answer(&self, call: &Call, result: &Value) -> Value {
        match self {
            Protocol::Anthropic { .. } => {
                json!({"type":"tool_result","tool_use_id":call.id,"content":result.to_string()})
            }
            Protocol::Ollama { .. } => {
                json!({"role":"tool","tool_name":call.name,"content":result.to_string()})
            }
            _ => json!({"role":"tool","tool_call_id":call.id,"content":result.to_string()}),
        }
    }

    fn attach_image(
        &self,
        turn: &mut Vec<Value>,
        data: String,
        detail: &str,
    ) -> Result<(), ModelError> {
        let last = turn.last_mut().ok_or_else(invalid_response)?;
        let part = match self {
            Self::Ollama { .. } => {
                match last["images"].as_array_mut() {
                    Some(images) => images.push(json!(data)),
                    None => last["images"] = json!([data]),
                }
                return Ok(());
            }
            Self::Anthropic { .. } => json!({"type":"image","source":{
                "type":"base64","media_type":"image/jpeg","data":data
            }}),
            Self::DeepSeek(_) | Self::OpenAI { .. } => json!({"type":"image_url","image_url":{
                "url":format!("data:image/jpeg;base64,{data}"),"detail":detail
            }}),
        };
        // Chat Completions only permits text on tools, while DeepSeek
        // supports an image part directly alongside the tool result.
        if matches!(self, Self::OpenAI { .. }) && last["role"] == "tool" {
            turn.push(json!({"role":"user","content":[part]}));
        } else if let Some(blocks) = last["content"].as_array_mut() {
            blocks.push(part);
        } else {
            let text = last["content"].take();
            last["content"] = json!([{"type":"text","text":text},part]);
        }
        Ok(())
    }

    /// Words that belong to the picture that was attached last.
    fn attach_list(&self, turn: &mut [Value], text: String) {
        if let Some(blocks) = turn.last_mut().and_then(|last| last["content"].as_array_mut()) {
            blocks.push(json!({"type":"text","text":text}));
        }
    }

    fn slower(&self, request: reqwest::RequestBuilder) -> Option<reqwest::RequestBuilder> {
        if !matches!(self, Self::OpenAI { .. }) {
            return None;
        }
        let (client, request) = request.build_split();
        let mut request = request.ok()?;
        let mut payload: Value = serde_json::from_slice(request.body()?.as_bytes()?).ok()?;
        // `thinking` of DeepSeek's own service stays: with it on, that one wants the thoughts of every earlier step.
        if let Some(fields) = payload.as_object_mut() {
            fields.remove("chat_template_kwargs");
        }
        payload["reasoning_effort"] = json!("low");
        payload["tool_choice"] = json!("none");
        payload["max_tokens"] = json!(2000);
        let body = serde_json::to_vec(&payload).ok()?;
        request.headers_mut().remove(reqwest::header::CONTENT_LENGTH);
        *request.body_mut() = Some(body.into());
        Some(reqwest::RequestBuilder::from_parts(client, request))
    }

    fn has_picture(&self, message: &Value) -> bool {
        message["content"].as_array().is_some_and(|parts| {
            parts.iter().any(|part| part["type"] == "image_url" || part["type"] == "image")
        })
    }

    fn remember(&self, turn: &mut [Value], kept: Vec<(String, String)>) {
        // To the screen, not to the answer after it: a model can not have sent a picture, and strict
        // services refuse the whole request.
        let Some(last) = turn.iter_mut().rfind(|message| message["role"] == "user") else {
            return;
        };
        if matches!(self, Self::Ollama { .. }) {
            return;
        }
        let mut parts = match last["content"].take() {
            Value::Array(parts) => parts,
            Value::String(text) => vec![json!({"type":"text","text":text})],
            _ => Vec::new(),
        };
        parts.retain(|part| part["text"] != OMITTED);
        for (label, data) in kept {
            parts.push(json!({"type":"text","text":label}));
            parts.push(if matches!(self, Self::Anthropic { .. }) {
                json!({"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":data}})
            } else {
                json!({"type":"image_url","image_url":{"url":format!("data:image/jpeg;base64,{data}"),"detail":"auto"}})
            });
        }
        last["content"] = Value::Array(parts);
    }

    fn prune_images(&self, messages: &mut [Value]) {
        for message in messages {
            match self {
                Self::DeepSeek(_) | Self::OpenAI { .. } => {
                    if let Some(Value::Array(blocks)) = message.get_mut("content") {
                        let before = blocks.len();
                        blocks.retain(|part| part["type"] != "image_url" && !listed(part));
                        if blocks.len() < before && blocks.is_empty() {
                            message["content"] = json!(OMITTED);
                        } else if let [part] = blocks.as_mut_slice()
                            && part["type"] == "text"
                            && part["text"].is_string()
                        {
                            message["content"] = part["text"].take();
                        }
                    }
                }
                Self::Anthropic { .. } => {
                    if let Some(Value::Array(blocks)) = message.get_mut("content") {
                        let before = blocks.len();
                        blocks.retain(|part| part["type"] != "image" && !listed(part));
                        if blocks.len() < before && blocks.is_empty() {
                            blocks.push(json!({"type":"text","text":OMITTED}));
                        }
                    }
                }
                Self::Ollama { .. } => {
                    if let Some(object) = message.as_object_mut() {
                        object.remove("images");
                    }
                }
            }
        }
    }

    fn request(
        &self,
        cfg: &Settings,
        declarations: Vec<Value>,
        epoch: &HttpEpoch,
        messages: &[Value],
        turn: &[Value],
    ) -> reqwest::RequestBuilder {
        let mut payload = json!({
            "stream":true,
            "messages":messages.iter().chain(turn).collect::<Vec<_>>(),
        });
        if let Some(model) = &cfg.model {
            payload["model"] = json!(model);
        }
        if !epoch.prefix.is_empty() {
            payload["messages"]
                .as_array_mut()
                .unwrap()
                .insert(0, json!({"role":"user","content":epoch.prefix}));
        }
        let path = match self {
            Self::Anthropic { thinking_budget } => {
                return anthropic::request(
                    &cfg.transport,
                    payload,
                    declarations,
                    *thinking_budget,
                    cfg.cache.anthropic_breakpoint == Some(true),
                );
            }
            Self::Ollama { think } => {
                if let Some(keep) = &cfg.cache.keep_alive {
                    payload["keep_alive"] = json!(keep);
                }
                if let Some(think) = think {
                    payload["think"] = think.clone();
                }
                "/api/chat"
            }
            Self::OpenAI {
                disable_thinking,
                effort,
                extras,
                stronger,
                backup,
            } => {
                let helper = backup.now().or_else(|| stronger.now());
                if let Some(model) = helper {
                    payload["model"] = json!(model);
                }
                if *disable_thinking {
                    payload["chat_template_kwargs"] = json!({"enable_thinking":false});
                }
                // A stronger model may think a little. Many do not know "none".
                if let Some(effort) = helper.map(|_| "low").or(effort.now()) {
                    payload["reasoning_effort"] = json!(effort);
                }
                if !extras.off.load(Ordering::Relaxed) {
                    for (name, value) in &extras.fields {
                        payload[*name] = value.clone();
                    }
                    if helper.map_or(extras.marks, wants_marks) {
                        mark_repeated(payload["messages"].as_array_mut().unwrap());
                    }
                }
                openai_compat::cache(&mut payload, &cfg.cache);
                payload["stream_options"] = json!({"include_usage":true});
                "/chat/completions"
            }
            Self::DeepSeek(mode) => {
                mode.configure(&mut payload);
                "/chat/completions"
            }
        };
        payload["tools"] = declarations
            .into_iter()
            .map(|f| json!({"type":"function","function":f}))
            .collect();
        cfg.transport.post(path).json(&payload)
    }

    fn absorb(&self, reply: &mut Reply, record: Value) -> Result<bool, AttemptError> {
        let offset = reply.text.len();
        let done = match self {
            Self::Anthropic { .. } => anthropic::absorb(reply, &record)?,
            Self::Ollama { .. } => ollama::absorb(reply, &record)?,
            _ => openai_compat::absorb(reply, &record)?,
        };
        if reply.truncated {
            reply.text.truncate(offset);
        }
        Ok(done)
    }

    fn text(reply: &Reply) -> &str {
        &reply.text
    }
    fn step(reply: &Reply) -> &str {
        reply.calls.values().next_back().map_or("", |call| &call.arguments)
    }
    fn finish(&self, reply: Reply, completed: bool, done: bool) -> Result<Assistant, ModelError> {
        if reply.truncated {
            return Err(ModelError::Protocol("Incomplete chat completion".into()));
        }
        if let Some(error) = &reply.protocol_error {
            return Err(ModelError::Protocol(error.clone()));
        }
        if !(completed || (done && (!reply.text.is_empty() || !reply.calls.is_empty()))) {
            return Err(ModelError::Protocol(
                "Chat stream ended before completion".into(),
            ));
        }
        let mut assistant = match self {
            Self::Anthropic { .. } => anthropic::assistant(&reply)?,
            Self::Ollama { .. } => ollama::assistant(&reply)?,
            _ => openai_compat::assistant(&reply),
        };
        if let Self::DeepSeek(mode) = self {
            mode.remember(&mut assistant, reply.reasoning)?;
        }
        Ok(Assistant {
            text: reply.text,
            calls: reply.calls.into_values().collect(),
            items: vec![assistant],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_fields_go_only_to_the_service_that_knows_them() {
        let extras = |endpoint: &str, thinking: &str, route| {
            let profile: ProfileConfig = toml::from_str(&format!(
                "adapter='openai-compat'\nmodel='m'\nendpoint='{endpoint}'\n{thinking}"
            ))
            .unwrap();
            let mut fields = Extras::with(&profile, route).fields;
            let session = fields.iter().position(|(name, _)| *name == "session_id");
            assert_eq!(
                session.is_some(),
                endpoint.starts_with("https://openrouter.ai/")
            );
            session.map(|at| fields.remove(at));
            let calm = fields.iter().position(|(name, _)| *name == "temperature");
            assert_eq!(calm.is_some(), session.is_some());
            calm.map(|at| fields.remove(at));
            fields
        };
        let router = "https://openrouter.ai/api/v1";
        let fast = ("service_tier", json!("priority"));
        let sorted = vec![("provider", json!({"sort":"latency"})), fast.clone()];
        assert_eq!(extras(router, "", Some("latency")), sorted);
        let openai = "https://api.openai.com/v1";
        assert_eq!(extras(openai, "", Some("throughput")), [fast]);
        assert!(extras(openai, "", None).is_empty());
        assert!(extras(router, "thinking=false", None).is_empty());
        assert!(extras(router, "", Some("cheap")).is_empty());
        assert!(extras("https://openrouter.ai.example.com/v1", "", Some("latency")).is_empty());
        let deepseek = "https://api.deepseek.com/v1";
        let off = vec![("thinking", json!({"type":"disabled"}))];
        assert_eq!(extras(deepseek, "thinking=false", Some("latency")), off);
        assert!(extras(deepseek, "", None).is_empty());
    }

    #[test]
    fn only_models_that_need_marks_get_them() {
        for (model, marks) in [
            ("anthropic/claude-opus-5.6", true),
            ("~anthropic/claude-sonnet-latest", true),
            ("qwen/qwen4-max", true),
            ("qwen/qwen4-35b-a3b", false),
            ("google/gemini-3.8-flash", false),
        ] {
            let profile: ProfileConfig = toml::from_str(&format!(
                "adapter='openai-compat'\nmodel='{model}'\nendpoint='https://openrouter.ai/api/v1'"
            ))
            .unwrap();
            let extras = Extras::with(&profile, None);
            assert_eq!(extras.marks, marks, "{model}");
            let calm = extras.fields.iter().any(|(name, _)| *name == "temperature");
            assert_eq!(calm, !model.contains("anthropic"), "{model}");
        }
        // Given up once, and only when there is something to give up.
        assert!(!Extras::default().refuse());
        let some = Extras {
            marks: true,
            ..Default::default()
        };
        assert!(some.refuse() && !some.clone().refuse());
    }

    #[test]
    fn the_mark_sits_right_before_the_newest_picture() {
        let picture = json!({"type":"image_url","image_url":{"url":"data:"}});
        // The list of controls leaves with its picture, so the mark goes before both.
        let list = json!({"type":"text","text":format!("{} 1 Save", listing::HEAD)});
        let mut with_list = vec![
            json!({"role":"system","content":"rules"}),
            json!({"role":"user","content":[picture.clone(), list]}),
        ];
        mark_repeated(&mut with_list);
        assert!(with_list[0]["content"][0]["cache_control"].is_object(), "{with_list:?}");
        assert!(!with_list[1].to_string().contains("cache_control"));
        let marked =
            |text: &str| json!([{"type":"text","text":text,"cache_control":{"type":"ephemeral"}}]);
        let call = json!({"role":"assistant","content":"","tool_calls":[]});
        let mut messages = vec![
            json!({"role":"user","content":"task"}),
            call.clone(),
            json!({"role":"tool","content":"done"}),
            json!({"role":"user","content":[picture]}),
        ];
        let before = messages.clone();
        mark_repeated(&mut messages);
        assert_eq!(messages[2]["content"], marked("done"));
        assert_eq!(
            [&messages[..2], &messages[3..]],
            [&before[..2], &before[3..]]
        );

        let mut first =
            vec![json!({"role":"user","content":[{"type":"text","text":"task"},picture]})];
        mark_repeated(&mut first);
        assert_eq!(first[0]["content"], json!([marked("task")[0], picture]));

        let mut plain = vec![json!({"role":"user","content":"task"}), call];
        mark_repeated(&mut plain);
        assert_eq!(plain[0]["content"], marked("task"));
        mark_repeated(&mut []);
    }

    #[test]
    fn a_backup_model_takes_over_when_the_chosen_one_does_not_answer() {
        let make = || Backup::with(Some("spare".into()), Some("small"));
        let backup = make();
        // Two hiccups are nothing, and an answer in between starts the count anew.
        assert!(!backup.failed("HTTP 503: busy", true) && !backup.failed("", true));
        backup.worked();
        assert!(!backup.failed("", true) && !backup.failed("", true) && backup.now().is_none());
        assert!(backup.failed("HTTP 429: busy", true));
        assert_eq!(backup.now(), Some("spare"));
        // It fails too: the chosen one goes on, and there is no going back and forth.
        assert!(!backup.failed("", true) && !backup.failed("", true) && backup.failed("", true));
        assert!(backup.now().is_none());
        assert!((0..9).all(|_| !backup.failed("", true)));
        // Not there at all: at once. A bad key or no credit: never.
        assert!(make().failed("HTTP 404: no such model", false));
        for reason in ["HTTP 401: key", "HTTP 402: credit", "HTTP 400: bad"] {
            assert!(!make().failed(reason, false), "{reason}");
        }
        assert!(Backup::with(Some("small".into()), Some("small")).0.is_none());
        loose::led_by(None);
    }

    #[test]
    fn a_stronger_model_takes_over_while_nothing_works() {
        let result = |ok: bool| if ok {
            ResultMsg::Block(crate::control::BlockOutcome::Completed { completed_steps: 1 })
        } else {
            ResultMsg::Failed("nothing".into())
        };
        let strong = Stronger::with(Some("big".into()), Some("small"));
        let go = |ok: bool, times: usize| {
            (0..times).for_each(|_| strong.note(&result(ok)));
            strong.now().map(str::to_owned)
        };
        let big = Some("big".to_owned());
        assert_eq!(go(false, 2), None);
        assert_eq!(go(true, 1), None);
        assert_eq!(go(false, 2), None);
        assert_eq!(go(false, 1), big);
        assert_eq!(go(true, 5), big);
        assert_eq!(go(true, 1), None);
        // Stuck once more: it stays.
        assert_eq!(go(false, 3), big);
        assert_eq!(go(true, 20), big);
        assert!(!strong.busy() && strong.busy(), "one overload may pass");
        assert!(strong.refuse() && !strong.busy());
        assert!(strong.now().is_none() && !strong.refuse());
        (0..5).for_each(|_| strong.note(&result(false)));
        assert!(strong.now().is_none());

        for (other, chosen) in [(None, "small"), (Some("small".to_owned()), "small")] {
            let none = Stronger::with(other, Some(chosen));
            (0..9).for_each(|_| none.note(&result(false)));
            assert!(none.now().is_none());
        }
    }

    #[test]
    fn a_stuck_model_thinks_harder_for_single_steps() {
        let result = |ok: bool| {
            let reason = String::new();
            ResultMsg::Verified(Evidence {
                observation_id: 1,
                verdict: if ok {
                    Verdict::Confirmed { reason }
                } else {
                    Verdict::Uncertain { reason }
                },
                elapsed: Default::default(),
            })
        };
        let effort = Effort::with(Some("none"), true);
        let levels: Vec<_> = [true, false, false, false, false, false, true, false, false]
            .into_iter()
            .map(|ok| {
                effort.note(&result(ok));
                effort.now().unwrap().to_owned()
            })
            .collect();
        let (none, medium) = ("none", "medium");
        assert_eq!(
            levels,
            [none, none, medium, none, none, medium, none, none, medium]
        );
        // A group of steps that worked ends it too. Before, every step after it stayed slow.
        effort.note(&ResultMsg::Block(crate::control::BlockOutcome::Completed { completed_steps: 3 }));
        assert_eq!(effort.now(), Some(none));
        (0..2).for_each(|_| effort.note(&result(false)));
        assert_eq!(effort.now(), Some(medium));
        // Clicks that all "worked" but only went round get a second look at once.
        effort.note(&result(true));
        effort.note(&ResultMsg::Verified(Evidence {
            observation_id: 1,
            verdict: Verdict::Confirmed { reason: format!("Changed. {} again", crate::control::circle::WENT) },
            elapsed: Default::default(),
        }));
        assert_eq!(effort.now(), Some(medium));
        // A model without that level keeps its own from then on.
        assert!(effort.refuse());
        assert_eq!(effort.now(), Some(none));

        for (asked, quick) in [(Some("none"), false), (Some("high"), true), (None, true)] {
            let effort = Effort::with(asked, quick);
            (0..2).for_each(|_| effort.note(&result(false)));
            assert_eq!(effort.now(), asked);
        }
    }
}
