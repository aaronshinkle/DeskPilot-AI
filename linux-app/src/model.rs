//! Pure UI state, presets, history, and CLI/GUI dispatch logic (unit-testable without a display).
use deskpilot_app_core::{
    catalog,
    state::{MAX_PRESETS, MAX_PROMPTS, MAX_RUNS, RunEntry, State},
    text::preset_label,
};
use serde_json::json;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

pub const APP_VERSION: &str = env!("DESKPILOT_VERSION");

/// Quick model buttons matching DeskPilot AI 0.7.0.
pub const QUICK_MODELS: &[(&str, &str)] = &[
    ("Kimi K3.1 Pro", "moonshotai/kimi-k3.1-pro"),
    ("DeepSeek Flash", "deepseek/deepseek-v4.1-flash-1214"),
    ("Gemini 3.8 Flash", "google/gemini-3.8-flash"),
];

/// High-end model buttons matching DeskPilot AI 0.7.0.
pub const HIGH_END_MODELS: &[(&str, &str)] = &[
    ("Claude Opus 5.6", "anthropic/claude-opus-5.6"),
    ("Claude Fable 5.2", "anthropic/claude-fable-5.2"),
    ("GPT-6.3 Astra", "openai/gpt-6.3-astra"),
    ("Gemini 4 Carbon", "google/gemini-4-carbon"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    TextOnly,
    VoiceMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottomTab {
    Console,
    History,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HealthLevel {
    Checking,
    Ok,
    Check,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HealthStatus {
    pub level: HealthLevel,
    pub label: String,
    pub detail: String,
}

impl Default for HealthStatus {
    fn default() -> Self {
        Self {
            level: HealthLevel::Checking,
            label: "HEALTH: CHECKING...".into(),
            detail: "Checking X11 display, API key, and provider reachability...".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogKind {
    Info,
    Answer,
    Error,
    System,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub kind: LogKind,
    pub text: String,
}

pub struct AppModel {
    pub state: State,
    pub state_path: PathBuf,
    pub light_mode: bool,
    pub provider_id: String,
    pub model_slug: String,
    pub prompt: String,
    pub run_mode: RunMode,
    pub show_hud: bool,
    pub auto_scroll: bool,
    pub health: HealthStatus,
    pub running: bool,
    pub active_prompt: String,
    pub run_started: Option<Instant>,
    pub status_text: String,
    pub live_progress: String,
    pub logs: Vec<LogLine>,
    pub active_tab: BottomTab,
    pub show_api_keys: bool,
    pub key_inputs: HashMap<String, String>,
    pub key_saved: HashMap<String, bool>,
    pub key_notice: String,
    pub config_notice: String,
}

/// Returns true when the binary should open the GUI window instead of running a CLI subcommand.
pub fn should_launch_gui(args: &[String]) -> bool {
    match args.len() {
        0 | 1 => true,
        2 => args[1] == "--gui",
        _ => false,
    }
}

/// Simple UTC ISO-8601 timestamp without external date crates.
pub fn timestamp_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let h = rem / 3600;
    let m = (rem % 3600) / 60;
    let s = rem % 60;
    // Civil date from days since 1970-01-01 (Howard Hinnant algorithm).
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

impl AppModel {
    pub fn load(state_path: PathBuf) -> Self {
        let mut logs = Vec::new();
        let state = match State::load(&state_path) {
            Ok(s) => {
                if !s.note.is_empty() {
                    logs.push(LogLine {
                        kind: LogKind::System,
                        text: s.note.clone(),
                    });
                }
                s
            }
            Err(e) => {
                logs.push(LogLine {
                    kind: LogKind::Error,
                    text: format!("Could not load settings ({}): {e}", state_path.display()),
                });
                State::default()
            }
        };

        let light_mode = state.get("theme", "dark").eq_ignore_ascii_case("light");
        let provider_id = state.get("provider", "openrouter");
        let default_model = catalog::service(&provider_id)
            .map(|s| s.default)
            .unwrap_or("google/gemini-3.8-flash");
        let model_slug = state.get("model", default_model);
        let show_hud = state.flag("showHud", true);
        let auto_scroll = state.flag("autoScroll", true);

        logs.push(LogLine {
            kind: LogKind::System,
            text: format!(
                "DeskPilot AI {APP_VERSION} ready. Settings: {}",
                state_path.display()
            ),
        });

        Self {
            state,
            state_path,
            light_mode,
            provider_id,
            model_slug,
            prompt: String::new(),
            run_mode: RunMode::TextOnly,
            show_hud,
            auto_scroll,
            health: HealthStatus::default(),
            running: false,
            active_prompt: String::new(),
            run_started: None,
            status_text: "AGENT READY".into(),
            live_progress: String::new(),
            logs,
            active_tab: BottomTab::Console,
            show_api_keys: false,
            key_inputs: HashMap::new(),
            key_saved: HashMap::new(),
            key_notice: String::new(),
            config_notice: String::new(),
        }
    }

    pub fn push_log(&mut self, kind: LogKind, text: impl Into<String>) {
        let text = text.into();
        if text.is_empty() {
            return;
        }
        if self.logs.len() >= 1000 {
            self.logs.drain(0..200);
        }
        self.logs.push(LogLine { kind, text });
    }

    pub fn toggle_theme(&mut self) {
        self.light_mode = !self.light_mode;
        self.save_state();
    }

    pub fn select_provider(&mut self, provider_id: &str) {
        if self.provider_id != provider_id {
            self.provider_id = provider_id.to_owned();
            if let Some(svc) = catalog::service(provider_id) {
                if !catalog::fits(&self.model_slug, Some(svc)) {
                    self.model_slug = svc.default.to_owned();
                }
            }
            self.save_state();
        }
    }

    pub fn select_model_preset(&mut self, slug: &str) {
        self.provider_id = "openrouter".into();
        self.model_slug = slug.to_owned();
        self.save_state();
    }

    pub fn save_current_prompt_as_preset(&mut self) -> bool {
        let text = self.prompt.trim();
        if text.is_empty() || self.state.presets.len() >= MAX_PRESETS {
            return false;
        }
        if self.state.presets.iter().any(|(_, p)| p == text) {
            return false;
        }
        let label = preset_label(text);
        self.state.presets.push((label, text.to_owned()));
        self.save_state();
        true
    }

    pub fn begin_run(&mut self, prompt: &str) {
        let clean = prompt.trim().to_owned();
        if !clean.is_empty() {
            self.state.prompts.retain(|p| p != &clean);
            self.state.prompts.insert(0, clean.clone());
            self.state.prompts.truncate(MAX_PROMPTS);
        }
        self.running = true;
        self.active_prompt = clean.clone();
        self.run_started = Some(Instant::now());
        self.status_text = "RUNNING...".into();
        self.live_progress = "Starting in-process engine...".into();
        self.push_log(LogKind::System, format!("▶ Starting task: {clean}"));
        self.save_state();
    }

    pub fn finish_run(&mut self, result: &str, summary: &str) {
        let elapsed = self
            .run_started
            .map(|t| format!("{:.1}s", t.elapsed().as_secs_f32()))
            .unwrap_or_else(|| "0.0s".into());
        let prompt = self.active_prompt.clone();
        if !prompt.is_empty() {
            let entry = RunEntry {
                at: timestamp_iso(),
                prompt,
                result: result.to_owned(),
                duration: elapsed.clone(),
                summary: summary.chars().take(240).collect(),
                last: summary.chars().take(120).collect(),
                model: format!("{}/{}", self.provider_id, self.model_slug),
                replay: String::new(),
                steps: vec![],
                voice: self.run_mode == RunMode::VoiceMode,
                clicks: None,
                landed: None,
                cost: None,
                frames: 0,
            };
            self.state.runs.insert(0, entry);
            self.state.runs.truncate(MAX_RUNS);
        }
        self.running = false;
        self.run_started = None;
        self.status_text = match result {
            "completed" => "AGENT READY".into(),
            "stopped" => "STOPPED".into(),
            "needs_input" => "NEEDS INPUT".into(),
            _ => "FAILED".into(),
        };
        self.live_progress.clear();
        self.push_log(
            LogKind::System,
            format!("■ Finished ({result}) in {elapsed}"),
        );
        self.save_state();
    }

    pub fn last_run_summary(&self) -> String {
        match self.state.runs.first() {
            Some(r) => format!("Last run: {} ({}, {})", r.result, r.duration, r.model),
            None => "Last run: none yet".into(),
        }
    }

    pub fn save_state(&mut self) {
        self.state.data.insert(
            "theme".into(),
            json!(if self.light_mode { "light" } else { "dark" }),
        );
        self.state
            .data
            .insert("provider".into(), json!(self.provider_id));
        self.state
            .data
            .insert("model".into(), json!(self.model_slug));
        self.state
            .data
            .insert("showHud".into(), json!(self.show_hud));
        self.state
            .data
            .insert("autoScroll".into(), json!(self.auto_scroll));
        let now = timestamp_iso();
        if let Err(e) = self.state.save(&self.state_path, &now) {
            self.push_log(
                LogKind::Error,
                format!("Failed to save {}: {e}", self.state_path.display()),
            );
        }
    }

    pub fn available_models(&self) -> Vec<&'static catalog::Model> {
        let svc = catalog::service(&self.provider_id);
        if let Some(s) = svc {
            if !s.models.is_empty() {
                return s.models.iter().collect();
            }
        }
        catalog::MODELS
            .iter()
            .filter(|m| catalog::fits(m.slug, svc))
            .collect()
    }

    pub fn state_file_exists(&self) -> bool {
        Path::new(&self.state_path).exists()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn cli_vs_gui_dispatch_rules() {
        assert!(should_launch_gui(&[]));
        assert!(should_launch_gui(&["deskpilot".into()]));
        assert!(should_launch_gui(&["deskpilot".into(), "--gui".into()]));
        assert!(!should_launch_gui(&[
            "deskpilot".into(),
            "--version".into()
        ]));
        assert!(!should_launch_gui(&["deskpilot".into(), "doctor".into()]));
        assert!(!should_launch_gui(&[
            "deskpilot".into(),
            "self-check".into()
        ]));
        assert!(!should_launch_gui(&[
            "deskpilot".into(),
            "run".into(),
            "--text-only".into()
        ]));
    }

    #[test]
    fn theme_and_model_presets_persist_and_preserve_unknown_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        fs::write(
            &path,
            r#"{"theme":"dark","customFutureFlag":{"keep":true},"presets":[{"label":"Test","prompt":"Do X"}]}"#,
        )
        .unwrap();

        let mut m = AppModel::load(path.clone());
        assert!(!m.light_mode);
        m.toggle_theme();
        assert!(m.light_mode);

        m.select_model_preset(HIGH_END_MODELS[0].1);
        assert_eq!(m.provider_id, "openrouter");
        assert_eq!(m.model_slug, "anthropic/claude-opus-5.6");

        let reloaded = AppModel::load(path);
        assert!(reloaded.light_mode);
        assert_eq!(reloaded.model_slug, "anthropic/claude-opus-5.6");
        assert_eq!(
            reloaded.state.data["customFutureFlag"],
            json!({"keep": true})
        );
        assert_eq!(reloaded.state.presets.len(), 1);
    }

    #[test]
    fn run_history_and_prompt_presets_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let mut m = AppModel::load(path.clone());
        m.prompt = "Describe my Linux desktop".into();
        assert!(m.save_current_prompt_as_preset());
        assert!(!m.save_current_prompt_as_preset()); // duplicate ignored

        m.begin_run("Describe my Linux desktop");
        assert!(m.running);
        assert_eq!(m.status_text, "RUNNING...");

        m.finish_run("completed", "Found XFCE panel and DeskPilot window.");
        assert!(!m.running);
        assert_eq!(m.status_text, "AGENT READY");
        assert_eq!(m.state.runs.len(), 1);
        assert!(m.last_run_summary().contains("completed"));

        let reloaded = AppModel::load(path);
        assert_eq!(reloaded.state.runs.len(), 1);
        assert_eq!(reloaded.state.runs[0].prompt, "Describe my Linux desktop");
        assert_eq!(reloaded.state.runs[0].result, "completed");
    }

    #[test]
    fn quick_and_high_end_model_buttons_match_catalog() {
        assert_eq!(QUICK_MODELS.len(), 3);
        assert_eq!(HIGH_END_MODELS.len(), 4);
        for (_, slug) in QUICK_MODELS.iter().chain(HIGH_END_MODELS.iter()) {
            assert!(
                catalog::MODELS.iter().any(|m| m.slug == *slug),
                "missing from catalog: {slug}"
            );
        }
    }
}
