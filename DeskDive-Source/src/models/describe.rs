//! One plain question with text and pictures for the configured brain model. No desktop tools are offered.
use super::{
    CapabilityRole, ModelError, SessionMeter, WireProtocol, exchange::usage::Billing,
    motor::vision::Http,
};
use crate::models::{BrainPlan, EnginePresetId, RoutePlan};
use serde_json::{Value, json};
use std::sync::Arc;

/// Text or a base64 JPEG, in reading order.
#[derive(Clone, Debug)]
pub enum DescribePart {
    Text(String),
    Jpeg(String),
}

const MAX_TOKENS: u32 = 8000;
const TIMEOUT_SECS: u64 = 180;

impl RoutePlan {
    pub async fn describe(
        &self,
        app: &crate::config::AppConfig,
        store: &dyn crate::config::CredentialsStore,
        meter: &SessionMeter,
        parts: Vec<DescribePart>,
    ) -> Result<String, ModelError> {
        let BrainPlan::Remote(route) = &self.brain else {
            return Err(ModelError::Config("No AI model is set up".into()));
        };
        let mut provider = app
            .providers
            .get(&route.provider_name)
            .ok_or_else(|| ModelError::Config("Unknown route provider".into()))?
            .clone();
        provider.model = route.model.clone();
        provider.endpoint = Some(route.endpoint.0.clone());
        let mut profile = provider.profile();
        profile.adapter = match (route.protocol, route.engine) {
            (WireProtocol::OpenAiChat, EnginePresetId::DeepSeek) => "deepseek-chat",
            (protocol, _) => protocol.profile_adapter(),
        }
        .into();
        let key = store.resolve(&provider)?.0;
        let key = key.as_ref().map(|s| s.expose());
        // The brain's own usage is written by a session, and there is none here.
        let mut billed = route.clone();
        billed.role = CapabilityRole::Verify;
        billed.timeout_secs = TIMEOUT_SECS;
        let billing = Billing::new(&billed, meter, &Arc::default());
        let (path, body) = request(route.protocol, route.model.as_deref(), parts)?;
        let http = match route.protocol {
            WireProtocol::OpenAiChat => Http::chat(&profile, key)?,
            _ => Http::new(&profile, key, profile.endpoint_url()?)?,
        }
        .with_billing(billing);
        answer(route.protocol, &http.post(path, body).await?)
    }
}

fn request(
    wire: WireProtocol,
    model: Option<&str>,
    parts: Vec<DescribePart>,
) -> Result<(&'static str, Value), ModelError> {
    use DescribePart::{Jpeg, Text};
    let url = |data: String| format!("data:image/jpeg;base64,{data}");
    let list = |f: &dyn Fn(DescribePart) -> Value| parts.iter().cloned().map(f).collect::<Vec<_>>();
    let (path, mut body) = match wire {
        WireProtocol::OpenAiChat => (
            "/chat/completions",
            json!({"stream":false,"messages":[{"role":"user","content":list(&|p| match p {
                Text(t) => json!({"type":"text","text":t}),
                Jpeg(d) => json!({"type":"image_url","image_url":{"url":url(d)}}),
            })}]}),
        ),
        WireProtocol::OpenAiResponses => (
            "/responses",
            json!({"stream":false,"store":false,"input":[{"role":"user","content":list(&|p| match p {
                Text(t) => json!({"type":"input_text","text":t}),
                Jpeg(d) => json!({"type":"input_image","image_url":url(d)}),
            })}]}),
        ),
        WireProtocol::AnthropicMessages => (
            "/messages",
            json!({"stream":false,"max_tokens":MAX_TOKENS,"messages":[{"role":"user","content":list(&|p| match p {
                Text(t) => json!({"type":"text","text":t}),
                Jpeg(d) => json!({"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":d}}),
            })}]}),
        ),
        WireProtocol::GeminiHttp => {
            return Ok((
                "",
                json!({"contents":[{"role":"user","parts":list(&|p| match p {
                    Text(t) => json!({"text":t}),
                    Jpeg(d) => json!({"inlineData":{"mimeType":"image/jpeg","data":d}}),
                })}]}),
            ));
        }
        _ => {
            return Err(ModelError::Config(
                "This AI service cannot describe pictures here".into(),
            ));
        }
    };
    if let Some(model) = model {
        body["model"] = json!(model);
    }
    Ok((path, body))
}

fn answer(wire: WireProtocol, reply: &Value) -> Result<String, ModelError> {
    let blocks = |value: &Value| {
        value.as_array().map(|parts| {
            parts
                .iter()
                .filter(|part| part["thought"] != true)
                .filter_map(|part| part["text"].as_str())
                .collect::<String>()
        })
    };
    let (text, cut) = match wire {
        WireProtocol::OpenAiChat => {
            let choice = &reply["choices"][0];
            let content = &choice["message"]["content"];
            (
                content
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| blocks(content)),
                choice["finish_reason"] == "length",
            )
        }
        WireProtocol::OpenAiResponses => (
            reply["output"].as_array().map(|items| {
                items
                    .iter()
                    .filter_map(|item| blocks(&item["content"]))
                    .collect()
            }),
            reply["status"] == "incomplete",
        ),
        WireProtocol::AnthropicMessages => (
            blocks(&reply["content"]),
            reply["stop_reason"] == "max_tokens",
        ),
        _ => {
            let candidate = &reply["candidates"][0];
            (
                blocks(&candidate["content"]["parts"]),
                candidate["finishReason"] == "MAX_TOKENS",
            )
        }
    };
    let text = text.unwrap_or_default();
    if cut || text.trim().is_empty() {
        return Err(ModelError::Protocol(
            if cut {
                "The answer was cut off"
            } else {
                "The AI sent no answer"
            }
            .into(),
        ));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parts() -> Vec<DescribePart> {
        vec![
            DescribePart::Text("one".into()),
            DescribePart::Jpeg("AAA".into()),
            DescribePart::Text("two".into()),
        ]
    }
    #[test]
    fn pictures_keep_their_place_and_no_tools_are_offered() {
        for (wire, path, picture, reply) in [
            (
                WireProtocol::OpenAiChat,
                "/messages/0/content/1/image_url/url",
                "data:image/jpeg;base64,AAA",
                json!({"choices":[{"finish_reason":"stop","message":{"content":"ok"}}]}),
            ),
            (
                WireProtocol::OpenAiResponses,
                "/input/0/content/1/image_url",
                "data:image/jpeg;base64,AAA",
                json!({"status":"completed","output":[{"type":"reasoning"},{"content":[{"text":"ok"}]}]}),
            ),
            (
                WireProtocol::AnthropicMessages,
                "/messages/0/content/1/source/data",
                "AAA",
                json!({"stop_reason":"end_turn","content":[{"type":"thinking"},{"type":"text","text":"ok"}]}),
            ),
            (
                WireProtocol::GeminiHttp,
                "/contents/0/parts/1/inlineData/data",
                "AAA",
                json!({"candidates":[{"content":{"parts":[{"thought":true,"text":"hm"},{"text":"ok"}]}}]}),
            ),
        ] {
            let (_, body) = request(wire, Some("m"), parts()).unwrap();
            assert_eq!(body.pointer(path).unwrap(), picture);
            assert!(body.get("tools").is_none());
            assert_eq!(answer(wire, &reply).unwrap(), "ok");
        }
        assert!(request(WireProtocol::OpenAiRealtime, None, parts()).is_err());
    }
    #[test]
    fn cut_or_empty_answers_are_errors() {
        for reply in [
            json!({"choices":[{"finish_reason":"length","message":{"content":"1. Op"}}]}),
            json!({"choices":[{"finish_reason":"stop","message":{"content":" "}}]}),
            json!({}),
        ] {
            assert!(answer(WireProtocol::OpenAiChat, &reply).is_err());
        }
    }
}
