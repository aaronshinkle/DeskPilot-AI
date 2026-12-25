//! Stage 5 Voice state, speech choice selector, graceful availability probe,
//! Voice Mode / Text Only transitions, and mic level meter.
use egui::{Color32, CornerRadius, Rect, Vec2};
use std::{
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

/// Where the default settings expect local speech recognition.
pub const WHISPER_URL: &str = "http://127.0.0.1:18767/v1";

/// Another address for local speech recognition, if the person has set one.
pub fn whisper_url() -> Option<String> {
    std::env::var("DESKPILOT_WHISPER_URL")
        .ok()
        .map(|url| url.trim().to_owned())
        .filter(|url| !url.is_empty())
}

/// Whether something answers at this address. Only this computer is tried.
pub fn answers(url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else {
        return false;
    };
    if !matches!(host, "127.0.0.1" | "localhost" | "[::1]") {
        // A server elsewhere: trying it here could freeze the window.
        return true;
    }
    (host.trim_matches(['[', ']']), port)
        .to_socket_addrs()
        .is_ok_and(|mut all| {
            all.any(|a| TcpStream::connect_timeout(&a, Duration::from_millis(200)).is_ok())
        })
}

pub const ONLINE_SPEECH_NAME: &str = "deskpilot-online-speech";
pub const ONLINE_SPEECH_TOML: &str = r#"
[providers.deskpilot-online-speech]
kind = "openai-transcribe"
endpoint = "https://openrouter.ai/api/v1"
model = "mistralai/voxtral-small-transcribe-3-1"
credential_name = "openrouter"
transcription_language = "en"
"#;

pub const LOCAL_SPEECH_NAME: &str = "deskpilot-local-speech";
/// Used when the settings file names no speech service of its own.
pub const LOCAL_SPEECH_TOML: &str = r#"
[providers.deskpilot-local-speech]
kind = "openai-transcribe"
endpoint = "http://127.0.0.1:18767/v1"
model = "whisper-1"
transcription_language = "en"
"#;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpeechChoice {
    Parakeet,
    #[default]
    Small,
    Large,
    Online,
}

impl SpeechChoice {
    pub const ALL: &'static [SpeechChoice] = &[
        SpeechChoice::Parakeet,
        SpeechChoice::Small,
        SpeechChoice::Large,
        SpeechChoice::Online,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Parakeet => "parakeet",
            Self::Small => "small",
            Self::Large => "large",
            Self::Online => "online",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Parakeet => "Parakeet (on this computer)",
            Self::Small => "Small (Local Whisper)",
            Self::Large => "Large (Local Whisper)",
            Self::Online => "Online (OpenRouter Voxtral)",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Parakeet => "Fast and good with names. English only. Your voice stays here",
            Self::Small => "Fast, but often wrong with names. Your voice stays here",
            Self::Large => "Better with names, but slower. Your voice stays here",
            Self::Online => "Sends your voice to OpenRouter and costs a little",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "parakeet" => Self::Parakeet,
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
    // The engine records with arecord and nothing else.
    let has_mic_tool = !cfg!(target_os = "linux") || find_on_path("arecord");
    let local = whisper_url().unwrap_or_else(|| WHISPER_URL.into());
    // Tests do not look for a real server.
    #[cfg(test)]
    let local = local.replace("http://", "");
    let installed = whisper_url().is_none() && crate::whisper::installed(choice);
    // Nor for speech that was downloaded on this computer.
    #[cfg(test)]
    let installed = { let _ = installed; false };
    availability(choice, has_openrouter_key, has_mic_tool, &local, installed)
}

fn availability(
    choice: SpeechChoice,
    has_openrouter_key: bool,
    has_mic_tool: bool,
    local: &str,
    installed: bool,
) -> VoiceAvailability {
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
        SpeechChoice::Parakeet | SpeechChoice::Small | SpeechChoice::Large => {
            // Voice Mode starts an installed one. Otherwise it has to be running already.
            if installed || answers(local) {
                VoiceAvailability {
                    ready: true,
                    summary: format!("{} ready. Your voice stays on this computer.", choice.label()),
                }
            } else {
                VoiceAvailability {
                    ready: false,
                    summary: if whisper_url().is_some() {
                        format!(
                            "{} is not running at {local}. Choose Online (OpenRouter Voxtral), or start a Whisper server there.",
                            choice.label()
                        )
                    } else {
                        crate::whisper::missing(choice)
                    },
                }
            }
        }
    }
}

/// Commands sent live to a running in-process engine session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveVoiceOp {
    /// Something else to do, instead of the running task.
    Command(String),
    Pause,
    Resume,
    /// Holds the task while the person changes its text.
    Edit,
    CancelEdit,
    SetMuted(bool),
    TextOnly,
    VoiceAgain,
}

impl LiveVoiceOp {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Command(_) => "a new instruction",
            Self::Pause => "Pause",
            Self::Resume => "Resume",
            Self::Edit | Self::CancelEdit => "Edit",
            Self::SetMuted(_) => "the microphone",
            Self::TextOnly => "Text Only",
            Self::VoiceAgain => "Voice Mode",
        }
    }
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
    fn missing_microphone_server_or_key_is_said_before_listening_starts() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/v1", listener.local_addr().unwrap().port());
        for choice in [SpeechChoice::Parakeet, SpeechChoice::Small, SpeechChoice::Large] {
            assert!(availability(choice, false, true, &url, false).ready);
        }
        drop(listener);
        assert!(availability(SpeechChoice::Small, false, true, &url, true).ready, "DeskPilot starts it");
        let off = availability(SpeechChoice::Small, true, true, &url, false);
        assert!(!off.ready && off.summary.contains("not installed") && off.summary.contains("Online"));
        assert!(!availability(SpeechChoice::Small, true, true, "not an address", false).ready);

        assert!(availability(SpeechChoice::Online, true, true, &url, false).ready);
        let no_key = availability(SpeechChoice::Online, false, true, &url, true);
        assert!(!no_key.ready && no_key.summary.contains("API key"));

        for choice in SpeechChoice::ALL {
            let no_mic = availability(*choice, true, false, &url, true);
            assert!(!no_mic.ready && no_mic.summary.contains("alsa-utils"));
        }
    }

    #[test]
    fn online_speech_toml_parses_as_valid_deskdive_provider() {
        let cfg = deskdive::config::AppConfig::from_toml_str(&format!(
            "version = 1\n[ui]\nmotion_trail = true\n{ONLINE_SPEECH_TOML}"
        ))
        .unwrap();
        assert!(cfg.providers.contains_key(ONLINE_SPEECH_NAME));
        let cfg = deskdive::config::AppConfig::from_toml_str(&format!(
            "version = 1\n[routing]\nspeech = \"disabled\"\n{LOCAL_SPEECH_TOML}"
        ))
        .unwrap();
        assert!(cfg.providers.contains_key(LOCAL_SPEECH_NAME));
        assert_eq!(cfg.routing.speech.provider(), "disabled");
    }
}
