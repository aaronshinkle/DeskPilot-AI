//! Stage 5 Voice state, speech choice selector, graceful availability probe,
//! Voice Mode / Text Only transitions, and mic level meter.
use egui::{Color32, CornerRadius, Rect, Vec2};
use std::path::Path;

pub const ONLINE_SPEECH_NAME: &str = "deskpilot-online-speech";
pub const ONLINE_SPEECH_TOML: &str = r#"
[providers.deskpilot-online-speech]
kind = "openai-transcribe"
endpoint = "https://openrouter.ai/api/v1"
model = "mistralai/voxtral-small-transcribe-3-1"
credential_name = "openrouter"
transcription_language = "en"
"#;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpeechChoice {
    #[default]
    Small,
    Large,
    Online,
}

impl SpeechChoice {
    pub const ALL: &'static [SpeechChoice] = &[
        SpeechChoice::Small,
        SpeechChoice::Large,
        SpeechChoice::Online,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Large => "large",
            Self::Online => "online",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Small (Local Whisper)",
            Self::Large => "Large (Local Whisper)",
            Self::Online => "Online (OpenRouter Voxtral)",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "large" => Self::Large,
            "online" => Self::Online,
            _ => Self::Small,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceAvailability {
    pub ready: bool,
    pub summary: String,
}

fn find_on_path(bin: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return true;
        }
        #[cfg(windows)]
        if dir.join(format!("{bin}.exe")).is_file() {
            return true;
        }
    }
    false
}

/// Checks gracefully whether the chosen speech backend & microphone capture tool are available
/// without requiring root or crashing if missing.
pub fn probe_availability(choice: SpeechChoice, has_openrouter_key: bool) -> VoiceAvailability {
    let has_mic_tool = if cfg!(target_os = "linux") {
        find_on_path("arecord")
            || find_on_path("pw-record")
            || find_on_path("parec")
            || Path::new("/proc/asound/cards").exists()
    } else {
        true
    };

    if !has_mic_tool {
        return VoiceAvailability {
            ready: false,
            summary: "Microphone capture tool (arecord) not found on PATH. Install alsa-utils or use Text Only.".into(),
        };
    }

    match choice {
        SpeechChoice::Online => {
            if has_openrouter_key {
                VoiceAvailability {
                    ready: true,
                    summary: "Online speech ready (OpenRouter Voxtral).".into(),
                }
            } else {
                VoiceAvailability {
                    ready: false,
                    summary: "Online speech needs an OpenRouter API key (open API Keys to add one).".into(),
                }
            }
        }
        SpeechChoice::Small | SpeechChoice::Large => {
            let has_whisper = find_on_path("whisper-server")
                || find_on_path("whisper-cli")
                || std::env::var("DESKPILOT_WHISPER_URL")
                    .ok()
                    .is_some_and(|v| !v.trim().is_empty());
            if has_whisper {
                VoiceAvailability {
                    ready: true,
                    summary: format!("{} ready.", choice.label()),
                }
            } else {
                VoiceAvailability {
                    ready: false,
                    summary: format!(
                        "Local whisper-server not installed yet for {}. Switch to Online (OpenRouter Voxtral) or start whisper-server.",
                        choice.label()
                    ),
                }
            }
        }
    }
}

/// Commands sent live to a running in-process engine session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveVoiceOp {
    SetMuted(bool),
    TextOnly,
    VoiceAgain,
}

/// Pure transition result when the user clicks Voice Mode or Text Only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceTransition {
    /// Idle: switch mode & start listening immediately (Voice Mode) or stay idle (Text Only).
    SwitchIdle { start_voice: bool },
    /// A typed task is running: perform an ordinary graceful stop, then start Voice Mode.
    GracefulStopThenVoice,
    /// Already in Voice Mode and previously switched to Text Only: re-enable mic.
    ResumeVoiceListening,
    /// In Voice Mode: mute mic immediately; let active task finish before closing voice session.
    TextOnlyGraceful,
    /// No action needed.
    Noop,
}

pub fn transition_to_voice(
    active: bool,
    currently_voice: bool,
    pending_text_only: bool,
) -> VoiceTransition {
    if !active {
        return VoiceTransition::SwitchIdle { start_voice: true };
    }
    if currently_voice {
        if pending_text_only {
            VoiceTransition::ResumeVoiceListening
        } else {
            VoiceTransition::Noop
        }
    } else {
        VoiceTransition::GracefulStopThenVoice
    }
}

pub fn transition_to_text_only(
    active: bool,
    currently_voice: bool,
    pending_text_only: bool,
) -> VoiceTransition {
    if !active {
        return VoiceTransition::SwitchIdle { start_voice: false };
    }
    if !currently_voice || pending_text_only {
        VoiceTransition::Noop
    } else {
        VoiceTransition::TextOnlyGraceful
    }
}

/// Draws a compact horizontal microphone level meter (0.0..=1.0). Shows flat when muted.
pub fn draw_mic_level_meter(ui: &mut egui::Ui, level: f32, muted: bool, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let painter = ui.painter();
    let bg = Color32::from_rgb(38, 44, 58);
    painter.rect_filled(rect, CornerRadius::same(3), bg);
    let shown = if muted { 0.0 } else { level.clamp(0.0, 1.0) };
    if shown > 0.01 {
        let fill_w = (rect.width() * shown).max(2.0);
        let fill_rect = Rect::from_min_size(rect.min, Vec2::new(fill_w, rect.height()));
        let col = if shown > 0.8 {
            Color32::from_rgb(245, 158, 11)
        } else {
            Color32::from_rgb(34, 197, 94)
        };
        painter.rect_filled(fill_rect, CornerRadius::same(3), col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_choice_roundtrips_ids_and_defaults_to_small() {
        for c in SpeechChoice::ALL {
            assert_eq!(SpeechChoice::from_id(c.id()), *c);
        }
        assert_eq!(SpeechChoice::from_id(""), SpeechChoice::Small);
        assert_eq!(SpeechChoice::from_id("unknown"), SpeechChoice::Small);
        assert_eq!(SpeechChoice::from_id("ONLINE"), SpeechChoice::Online);
    }

    #[test]
    fn voice_mode_and_text_only_transitions_match_handoff_rules() {
        // Idle -> Voice Mode starts listening
        assert_eq!(
            transition_to_voice(false, false, false),
            VoiceTransition::SwitchIdle { start_voice: true }
        );
        // Active typed task -> Voice Mode does ordinary graceful stop then voice
        assert_eq!(
            transition_to_voice(true, false, false),
            VoiceTransition::GracefulStopThenVoice
        );
        // Active voice task -> Text Only mutes immediately and lets task finish
        assert_eq!(
            transition_to_text_only(true, true, false),
            VoiceTransition::TextOnlyGraceful
        );
        // Calling Text Only again is a no-op
        assert_eq!(
            transition_to_text_only(true, true, true),
            VoiceTransition::Noop
        );
        // Clicking Voice Mode while pending Text Only resumes listening
        assert_eq!(
            transition_to_voice(true, true, true),
            VoiceTransition::ResumeVoiceListening
        );
    }

    #[test]
    fn online_speech_toml_parses_as_valid_deskdive_provider() {
        let cfg = deskdive::config::AppConfig::from_toml_str(&format!(
            "version = 1\n[ui]\nmotion_trail = true\n{ONLINE_SPEECH_TOML}"
        ))
        .unwrap();
        assert!(cfg.providers.contains_key(ONLINE_SPEECH_NAME));
    }
}
