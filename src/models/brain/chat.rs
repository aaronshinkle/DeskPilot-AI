//! Message, tool and image formats for Chat, Messages and Ollama.
use super::{
    ModelError, ProfileConfig, anthropic, deepseek,
    history::HttpEpoch,
    media, ollama, openai_compat, trace,
    transport::{AttemptError, Transport, disable_thinking, invalid_response},
};
use crate::models::exchange::bounded::{Assistant, Client, Codec, Settings};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    sync::{Mutex, OnceLock},
};

pub(in crate::models) type Chat = Client<Protocol>;

const OPENROUTER_MANDATORY_TOKEN_BOOST: u64 = 2048;

fn mandatory_reasoning_cache() -> &'static Mutex<HashSet<String>> {
    static CACHE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashSet::new()))
}

fn cache_key(model: Option<&str>) -> String {
    model.unwrap_or_default().trim().to_ascii_lowercase()
}

pub(in crate::models) fn is_openrouter_mandatory_reasoning(model: Option<&str>) -> bool {
    let key = cache_key(model);
    mandatory_reasoning_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&key)
}

pub(in crate::models) fn mark_openrouter_mandatory_reasoning(model: Option<&str>) -> bool {
    let key = cache_key(model);
    mandatory_reasoning_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key)
}

/// Applies thinking/reasoning fields for OpenAI-compatible and OpenRouter endpoints.
/// On OpenRouter with Fast Mode (`disable_thinking = true`, no explicit `effort`):
/// - Sends `"reasoning": {"enabled": false}` by default.
/// - If the model is cached as requiring mandatory reasoning, sends
///   `"reasoning": {"effort": "low", "exclude": true}` and raises `max_tokens` by +2048 if set.
pub(in crate::models) fn apply_openai_reasoning(
    payload: &mut Value,
    is_openrouter: bool,
    disable_thinking: bool,
    effort: Option<&str>,
    model: Option<&str>,
) {
    if is_openrouter {
        if let Some(effort) = effort {
            payload["reasoning_effort"] = json!(effort);
        } else if disable_thinking {
            if is_openrouter_mandatory_reasoning(model) {
                payload["reasoning"] = json!({"effort": "low", "exclude": true});
                if let Some(max_tokens) = payload.get("max_tokens").and_then(Value::as_u64) {
                    payload["max_tokens"] =
                        json!(max_tokens.saturating_add(OPENROUTER_MANDATORY_TOKEN_BOOST));
                }
            } else {
                payload["reasoning"] = json!({"enabled": false});
            }
        }
    } else {
        if disable_thinking {
            payload["chat_template_kwargs"] = json!({"enable_thinking": false});
        }
        if let Some(effort) = effort {
            payload["reasoning_effort"] = json!(effort);
        }
    }
}

#[derive(Clone)]
pub(in crate::models) enum Protocol {
    DeepSeek(deepseek::Mode),
    OpenAI {
        effort: Option<String>,
        disable_thinking: bool,
        is_openrouter: bool,
    },
    Anthropic {
        thinking_budget: Option<u32>,
    },
    Ollama {
        think: Option<Value>,
    },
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
            "openai-compat" | "cerebras" => {
                let effort = profile
                    .reasoning_effort
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let is_openrouter = profile
                    .endpoint_url()
                    .ok()
                    .and_then(|s| url::Url::parse(s).ok())
                    .is_some_and(|u| u.host_str() == Some("openrouter.ai"));
                Protocol::OpenAI {
                    effort,
                    disable_thinking: disable_thinking(profile),
                    is_openrouter,
                }
            }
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
                last["images"] = json!([data]);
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

    fn prune_images(&self, messages: &mut [Value]) {
        const OMITTED: &str = "[prior screenshot omitted]";
        for message in messages {
            match self {
                Self::DeepSeek(_) | Self::OpenAI { .. } => {
                    if let Some(Value::Array(blocks)) = message.get_mut("content") {
                        let before = blocks.len();
                        blocks.retain(|part| part["type"] != "image_url");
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
                        blocks.retain(|part| part["type"] != "image");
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
                is_openrouter,
            } => {
                let openrouter = *is_openrouter || cfg.transport.is_openrouter();
                apply_openai_reasoning(
                    &mut payload,
                    openrouter,
                    *disable_thinking,
                    effort.as_deref(),
                    cfg.model.as_deref(),
                );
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

    fn on_mandatory_reasoning(&self, cfg: &Settings) -> bool {
        match self {
            Self::OpenAI {
                is_openrouter,
                disable_thinking: true,
                effort: None,
            } if *is_openrouter || cfg.transport.is_openrouter() => {
                mark_openrouter_mandatory_reasoning(cfg.model.as_deref())
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        Brain, BrainInput, Ctx, brain::MotorMode, brain::transport::is_mandatory_reasoning_body,
    };
    use futures::StreamExt;
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn openrouter_fast_mode_sends_reasoning_disabled_by_default() {
        let mut payload = json!({"stream": true, "messages": []});
        apply_openai_reasoning(
            &mut payload,
            true,
            true,
            None,
            Some("test/openrouter-fast-default-model"),
        );
        assert_eq!(payload["reasoning"], json!({"enabled": false}));
        assert!(payload.get("chat_template_kwargs").is_none());
        assert!(payload.get("reasoning_effort").is_none());
    }

    #[test]
    fn openrouter_preserves_explicit_effort_and_thinking_true() {
        let mut with_effort = json!({"stream": true, "messages": []});
        apply_openai_reasoning(
            &mut with_effort,
            true,
            true,
            Some("high"),
            Some("test/openrouter-explicit-effort"),
        );
        assert_eq!(with_effort["reasoning_effort"], json!("high"));
        assert!(with_effort.get("reasoning").is_none());

        let mut thinking_on = json!({"stream": true, "messages": []});
        apply_openai_reasoning(
            &mut thinking_on,
            true,
            false,
            None,
            Some("test/openrouter-thinking-on"),
        );
        assert!(thinking_on.get("reasoning").is_none());
        assert!(thinking_on.get("reasoning_effort").is_none());
    }

    #[test]
    fn openrouter_mandatory_reasoning_cache_switches_to_low_and_boosts_max_tokens() {
        let model = "test/openrouter-mandatory-cache-model";
        assert!(mark_openrouter_mandatory_reasoning(Some(model)));
        assert!(!mark_openrouter_mandatory_reasoning(Some(model)));

        let mut payload = json!({"stream": true, "max_tokens": 1000, "messages": []});
        apply_openai_reasoning(&mut payload, true, true, None, Some(model));
        assert_eq!(
            payload["reasoning"],
            json!({"effort": "low", "exclude": true})
        );
        assert_eq!(payload["max_tokens"], json!(3048));
    }

    #[test]
    fn mandatory_reasoning_body_detection_requires_http_400_and_keywords() {
        assert!(is_mandatory_reasoning_body(
            400,
            br#"{"error":{"message":"Reasoning is mandatory for this endpoint and cannot be disabled."}}"#
        ));
        assert!(!is_mandatory_reasoning_body(
            500,
            br#"{"error":{"message":"Reasoning is mandatory"}}"#
        ));
        assert!(!is_mandatory_reasoning_body(
            400,
            br#"{"error":{"message":"Invalid model id"}}"#
        ));
    }

    #[tokio::test]
    async fn openrouter_400_mandatory_reasoning_retries_once_and_caches_model() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
        let seen_server = seen.clone();

        let server = tokio::spawn(async move {
            for attempt in 0..3 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let header_end = loop {
                    let n = sock.read(&mut tmp).await.unwrap();
                    if n == 0 {
                        break buf.len();
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                };
                let headers = String::from_utf8_lossy(&buf[..header_end]);
                let content_len: usize = headers
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                while buf.len() < header_end + content_len {
                    let n = sock.read(&mut tmp).await.unwrap();
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let body: Value =
                    serde_json::from_slice(&buf[header_end..header_end + content_len]).unwrap();
                seen_server.lock().unwrap().push(body);

                if attempt == 0 {
                    let err = r#"{"error":{"message":"Reasoning is mandatory for this endpoint and cannot be disabled.","code":400}}"#;
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        err.len(),
                        err
                    );
                    sock.write_all(resp.as_bytes()).await.unwrap();
                } else {
                    let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        sse.len(),
                        sse
                    );
                    sock.write_all(resp.as_bytes()).await.unwrap();
                }
            }
        });

        let model = "test/openrouter-retry-e2e-model";
        let profile: ProfileConfig = serde_json::from_value(json!({
            "adapter": "openai-compat",
            "endpoint": format!("http://{addr}/api/v1"),
            "model": model,
            "thinking": false
        }))
        .unwrap();

        let transport =
            Transport::new(profile.endpoint_url().unwrap(), None, "authorization").unwrap();
        let client = Chat::create(
            Protocol::OpenAI {
                effort: None,
                disable_thinking: true,
                is_openrouter: true,
            },
            transport,
            &profile,
            MotorMode::Direct,
            media::Vision::default(),
        )
        .unwrap();

        let ctx = Ctx {
            budget: None,
            memory: Default::default(),
            execution_mode: Default::default(),
            command_origin: None,
            session_id: "test-openrouter-fast".into(),
            generation_id: 1,
            deadline: tokio::time::Instant::now() + std::time::Duration::from_secs(10),
            cancellation_token: tokio_util::sync::CancellationToken::new(),
        };
        let input = futures::stream::iter([
            BrainInput::Text("hello".into()),
            BrainInput::Text("again".into()),
        ])
        .boxed();
        let mut stream = client.open(ctx, input);
        while let Some(ev) = stream.next().await {
            ev.unwrap();
        }

        server.await.unwrap();
        let reqs = seen.lock().unwrap();
        assert_eq!(
            reqs.len(),
            3,
            "expected 1st attempt (400), retry (200), and cached 2nd turn (200)"
        );
        assert_eq!(reqs[0]["reasoning"], json!({"enabled": false}));
        assert_eq!(
            reqs[1]["reasoning"],
            json!({"effort": "low", "exclude": true})
        );
        assert_eq!(
            reqs[2]["reasoning"],
            json!({"effort": "low", "exclude": true})
        );
    }
}
