//! Online speech recognition. Local speech goes through the window's relay, which reports what was
//! heard, drops noise captions and ignores DeskPilot's own voice. This does the same for online speech.
use deskdive::models::{Ctx, Input, Output, Pcm, Speech, SpeechEvent};
use futures::StreamExt;
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// DeskPilot is speaking, so the microphone hears DeskPilot.
pub static HUSH: AtomicBool = AtomicBool::new(false);
pub const ONLINE_NAME: &str = "deskpilot-online-speech";
pub const ONLINE: &str = r#"
[providers.deskpilot-online-speech]
kind = "openai-transcribe"
endpoint = "https://openrouter.ai/api/v1"
model = "mistralai/voxtral-small-transcribe-3-1"
credential_name = "openrouter"
transcription_language = "en"
"#;

/// The window's relay knows by the address that these are not words of the user.
pub fn played() -> deskdive::models::ProfileConfig {
    serde_json::from_value(json!({
        "adapter": "openai-transcribe",
        "endpoint": "http://127.0.0.1:18767/pc/v1",
        "model": "whisper-1",
    }))
    .expect("a fixed profile")
}

pub struct Online {
    pub inner: Arc<dyn Speech>,
    pub run: u64,
}
impl Speech for Online {
    fn open(&self, ctx: Ctx, pcm: Input<Pcm>) -> Output<SpeechEvent> {
        let run = self.run;
        self.inner
            .open(ctx, pcm)
            .map(move |event| match event {
                Ok(SpeechEvent::Final(text)) => {
                    if HUSH.load(Ordering::Acquire) {
                        return Ok(SpeechEvent::Final(String::new()));
                    }
                    let noise = noise(&text);
                    if let Some(run) = crate::lookup(run)
                        && !text.trim().is_empty()
                    {
                        let mark = if noise { "~" } else { "" };
                        run.emit(json!({"event":"heard","text":format!("{mark}{}", text.trim())}));
                    }
                    Ok(SpeechEvent::Final(if noise { String::new() } else { text }))
                }
                other => other,
            })
            .boxed()
    }
}

fn noise(text: &str) -> bool {
    let text = text.trim();
    let caption = (text.starts_with('[') && text.ends_with(']'))
        || (text.starts_with('(') && text.ends_with(')'));
    let words = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    caption
        || matches!(
            words.as_str(),
            "" | "you" | "thank you" | "thanks for watching" | "thank you for watching" | "bye"
                | "uh" | "um" | "hmm" | "mhm" | "mm hmm"
        )
}

#[cfg(test)]
mod tests {
    #[test]
    fn captions_and_stock_phrases_are_noise_but_requests_are_not() {
        for text in ["", " ... ", "[BLANK_AUDIO]", "(music)", "Thank you.", "Bye!"] {
            assert!(super::noise(text), "{text}");
        }
        for text in ["Go to you", "stop", "Thank you, now open Notepad", "drudgereport.com"] {
            assert!(!super::noise(text), "{text}");
        }
    }
    #[test]
    fn the_profile_for_the_sound_of_the_pc_is_valid() {
        assert!(deskdive::models::speech::build(&super::played(), None).is_ok());
    }
    #[test]
    fn the_online_provider_is_valid_beside_existing_settings() {
        let app = deskdive::config::AppConfig::from_toml_str(&format!(
            "version = 1\n[ui]\nmotion_trail = true\n{}",
            super::ONLINE
        ))
        .unwrap();
        assert!(app.providers.contains_key(super::ONLINE_NAME));
    }
}
