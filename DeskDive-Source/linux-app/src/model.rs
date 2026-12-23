//! Pure UI state, presets, history, Memory & Skills, Repeat series, and CLI/GUI dispatch logic
//! (unit-testable without a display).
use crate::{
    teach::TeachState,
    voice::{SpeechChoice, VoiceAvailability, probe_availability},
};
use deskpilot_app_core::{
    catalog,
    repeat::{
        self, ENDLESS, KEEP_ROUNDS, MAX_ROUNDS, parse_times, repeat_end, round_name, round_prompt,
        trim_series_history,
    },
    skills, speed,
    state::{MAX_PRESETS, MAX_PROMPTS, MAX_RUNS, MAX_SKILLS, RunEntry, State},
    teach::extract_check_lines,
    text::preset_label,
};
use deskdive::learned::{Learned, Way};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const APP_VERSION: &str = env!("DESKPILOT_VERSION");

/// Quick model buttons, the same as on Windows.
pub const QUICK_MODELS: &[(&str, &str)] = &[
    ("GPT-6.1 Terra", "openai/gpt-6.1-terra"),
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RepeatNextAction {
    Wait(u32),
    Done(Option<String>),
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
    pub muted: bool,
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

    // Memory & Skills modal state
    pub show_skills: bool,
    pub draft_rules: String,
    pub draft_remember: bool,
    pub draft_ways: Vec<Way>,
    /// Deleted in the open window, not yet saved.
    pub forgotten: BTreeSet<String>,
    pub draft_skills: Vec<(String, String)>,
    pub skills_error: String,

    // Repeat mode state (typed tasks only)
    pub repeat_choice: String,
    pub repeat_wait_secs: u32,
    pub repeat_round: i32,
    pub repeat_rounds: i32,
    pub repeat_failures: u32,
    pub repeat_finished: u32,
    pub repeat_series: String,
    pub repeat_last_round: String,
    pub repeat_base_prompt: String,
    pub repeat_waiting_until: Option<Instant>,
    pub stop_requested: bool,
    pub stop_source: String,
    series_counter: u64,

    /// The Speed setting, one of `speed::SPEEDS`.
    pub speed: &'static str,

    // Stage 5 Voice state
    pub speech_choice: SpeechChoice,
    pub voice_availability: VoiceAvailability,
    pub mic_level: f32,
    pub pending_voice_after_stop: bool,
    pub pending_text_only: bool,

    // Teach state
    pub teach_state: TeachState,
    pub teach_clicks: usize,
    pub teach_check_lines: Vec<String>,
    pub teach_draft_unsaved: bool,

    /// The settings file is there but could not be read. It is then left alone.
    pub settings_locked: bool,
    #[cfg(test)]
    pub fake_voice: Option<bool>,
}

/// Returns true when the binary should open the GUI window instead of running a CLI subcommand.
/// Shown as the task of a spoken session.
pub const VOICE_SESSION: &str = "Voice session";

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
        let mut settings_locked = false;
        let mut state = match State::load(&state_path) {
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
                    text: format!(
                        "Could not read your settings and history ({}): {e}. The file is left as it is, so changes made now are not saved. Close DeskPilot, fix the file and open it again.",
                        state_path.display()
                    ),
                });
                settings_locked = true;
                State::default()
            }
        };

        // Up to 0.8.0.6 a spoken session was remembered as if it were a typed task.
        state.prompts.retain(|p| p != VOICE_SESSION);

        let light_mode = state.get("theme", "dark").eq_ignore_ascii_case("light");
        let provider_id = state.get("provider", "openrouter");
        let default_model = catalog::service(&provider_id)
            .map(|s| s.default)
            .unwrap_or("google/gemini-3.8-flash");
        let model_slug = state.get("model", default_model);
        let show_hud = state.flag("showHud", true);
        let auto_scroll = state.flag("autoScroll", true);
        let muted = state.flag("muted", false);
        // Up to 0.8.0.7 there was only a Fast Mode switch. Switched off meant "let the model decide".
        let before = if state.flag("fastMode", true) { "fastest" } else { "careful" };
        let speed = speed::speed(&state.get("pace", before)).id;
        let speech_choice = SpeechChoice::from_id(&state.get("speechChoice", "small"));
        let voice_availability = probe_availability(speech_choice, false);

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
            muted,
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
            show_skills: false,
            draft_rules: String::new(),
            draft_remember: true,
            draft_ways: Vec::new(),
            forgotten: BTreeSet::new(),
            draft_skills: Vec::new(),
            skills_error: String::new(),
            repeat_choice: "Once".into(),
            repeat_wait_secs: 1,
            repeat_round: 0,
            repeat_rounds: 0,
            repeat_failures: 0,
            repeat_finished: 0,
            repeat_series: String::new(),
            repeat_last_round: String::new(),
            repeat_base_prompt: String::new(),
            repeat_waiting_until: None,
            stop_requested: false,
            stop_source: String::new(),
            series_counter: 0,
            speed,
            speech_choice,
            voice_availability,
            mic_level: 0.0,
            pending_voice_after_stop: false,
            pending_text_only: false,
            teach_state: TeachState::Off,
            teach_clicks: 0,
            teach_check_lines: Vec::new(),
            teach_draft_unsaved: false,
            settings_locked,
            #[cfg(test)]
            fake_voice: None,
        }
    }

    /// The microphone is off: muted, or on the way to Text Only.
    pub fn mic_off(&self) -> bool {
        self.muted || self.pending_text_only
    }

    pub fn push_log(&mut self, kind: LogKind, text: impl Into<String>) {
        let text = text.into();
        if text.is_empty() {
            return;
        }
        let text = skills::scrub(&text).into_owned();
        if self.logs.len() >= 1000 {
            self.logs.drain(0..200);
        }
        self.logs.push(LogLine { kind, text });
    }

    pub fn toggle_theme(&mut self) {
        self.light_mode = !self.light_mode;
        self.save_state();
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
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

    // === Memory & Skills ===

    pub fn open_skills_modal(&mut self) {
        self.draft_rules = self.state.rules.clone();
        self.draft_skills = self.state.skills.clone();
        self.skills_error.clear();
        self.teach_check_lines.clear();
        self.teach_draft_unsaved = false;
        self.show_skills = true;
        self.draft_learned();
    }

    /// The list of how tasks were done, beside the window's own settings.
    pub fn learned(&self) -> Learned {
        Learned::new(self.state_path.with_file_name("learned.json"))
    }

    pub fn remembers(&self) -> bool {
        self.state.data.get("learn").and_then(Value::as_bool).unwrap_or(true)
    }

    fn draft_learned(&mut self) {
        self.draft_remember = self.remembers();
        self.forgotten.clear();
        self.draft_ways = self.learned().all().unwrap_or_else(|error| {
            self.skills_error = format!("The remembered tasks could not be read: {error}");
            Vec::new()
        });
        self.draft_ways.reverse();
    }

    /// Opens an unsaved Teach draft in the Memory & Skills modal so the user can review CHECK: lines before saving.
    pub fn open_teach_draft(&mut self, name: String, steps: String) {
        // An open window may hold changes that are not saved yet.
        if !self.show_skills {
            self.draft_rules = self.state.rules.clone();
            self.draft_skills = self.state.skills.clone();
            self.draft_learned();
        }
        self.teach_check_lines = extract_check_lines(&steps);
        self.teach_draft_unsaved = true;
        // With all places taken, saving asks to remove one. Never replace a skill unasked.
        self.draft_skills.push((name, steps));
        self.skills_error.clear();
        self.show_skills = true;
    }

    pub fn refresh_voice_availability(&mut self) {
        #[cfg(test)]
        if let Some(ready) = self.fake_voice {
            self.voice_availability.ready = ready;
            return;
        }
        let has_or = self.key_saved.get("openrouter").copied().unwrap_or(false);
        self.voice_availability = probe_availability(self.speech_choice, has_or);
    }

    pub fn set_speech_choice(&mut self, choice: SpeechChoice) {
        if self.speech_choice != choice {
            self.speech_choice = choice;
            self.refresh_voice_availability();
            self.save_state();
        }
    }

    pub fn is_teaching(&self) -> bool {
        self.teach_state != TeachState::Off
    }

    pub fn add_draft_skill(&mut self) {
        if self.draft_skills.len() < MAX_SKILLS {
            self.draft_skills.push((String::new(), String::new()));
            self.skills_error.clear();
        }
    }

    pub fn save_skills_modal(&mut self) -> Result<(), String> {
        let mut candidate = self.draft_skills.clone();
        let rules = self.draft_rules.trim().to_owned();
        match skills::check_skills(&rules, &mut candidate) {
            Ok(()) => {
                if let Err(error) = self.learned().forget(&self.forgotten) {
                    self.skills_error = format!("The remembered tasks could not be changed: {error}");
                    return Err(self.skills_error.clone());
                }
                self.forgotten.clear();
                self.state.data.insert("learn".into(), self.draft_remember.into());
                self.state.rules = rules;
                self.state.skills = candidate;
                self.skills_error.clear();
                self.show_skills = false;
                self.save_state();
                self.push_log(
                    LogKind::Info,
                    format!(
                        "Saved Memory & Skills ({} standing chars, {} skill{}).",
                        self.state.rules.chars().count(),
                        self.state.skills.len(),
                        if self.state.skills.len() == 1 { "" } else { "s" }
                    ),
                );
                Ok(())
            }
            Err(e) => {
                self.skills_error = e.clone();
                Err(e)
            }
        }
    }

    pub fn current_notes(&self) -> String {
        skills::notes(&self.state.rules, &self.state.skills)
    }

    pub fn skills_badge_count(&self) -> usize {
        self.state.skills.len() + usize::from(!self.state.rules.trim().is_empty())
    }

    // === Repeat Mode ===

    pub fn is_repeating(&self) -> bool {
        self.repeat_rounds != 0 && !(self.repeat_rounds > 0 && self.repeat_round >= self.repeat_rounds)
    }

    pub fn is_running_or_waiting(&self) -> bool {
        self.running || self.repeat_waiting_until.is_some()
    }

    fn next_series_id(&mut self) -> String {
        self.series_counter += 1;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        format!("series-{nanos}-{}", self.series_counter)
    }

    /// Plans a new run (single or repeated) and returns the actual prompt for round 1.
    pub fn plan_run(&mut self, base_prompt: &str) -> Result<String, String> {
        let clean = base_prompt.trim().to_owned();
        if clean.is_empty() {
            return Err("Type a task first.".into());
        }
        self.repeat_round = 0;
        self.repeat_rounds = 0;
        self.repeat_failures = 0;
        self.repeat_finished = 0;
        self.repeat_series.clear();
        self.repeat_last_round.clear();
        self.repeat_base_prompt = clean.clone();
        self.repeat_waiting_until = None;
        self.stop_requested = false;
        self.stop_source.clear();

        let n = parse_times(&self.repeat_choice);
        if self.run_mode == RunMode::VoiceMode {
            if n != 1 {
                self.push_log(
                    LogKind::System,
                    "Repeat works with typed tasks, so this spoken session runs once.",
                );
            }
            return Ok(clean);
        }
        if n == 0 {
            return Err(format!(
                "Repeat needs a number from 1 to {MAX_ROUNDS}, \"Once\" or \"Until I stop it\"."
            ));
        }
        if n == 1 {
            return Ok(clean);
        }

        self.repeat_rounds = n;
        self.repeat_round = 1;
        self.repeat_series = self.next_series_id();
        self.push_log(
            LogKind::System,
            format!(
                "{} Stop, Escape, or Ctrl+Alt+Shift+Escape ends the whole series. Each round starts a fresh engine session.",
                if n == ENDLESS {
                    "Repeating until you stop it.".to_owned()
                } else {
                    format!("Repeating {n} times.")
                }
            ),
        );
        Ok(round_prompt(&clean, self.repeat_round, self.repeat_rounds, ""))
    }

    /// Applies an updated Repeat selector value while a typed task is already running.
    pub fn apply_live_repeat_change(&mut self) {
        if !self.running || self.run_mode == RunMode::VoiceMode || self.stop_requested {
            return;
        }
        let n = parse_times(&self.repeat_choice);
        if n == 0 {
            self.push_log(
                LogKind::Error,
                format!(
                    "Repeat needs a number from 1 to {MAX_ROUNDS}, \"Once\" or \"Until I stop it\". Nothing was changed."
                ),
            );
            return;
        }
        if self.repeat_rounds == 0 {
            if n == 1 {
                return;
            }
            self.repeat_round = 1;
            self.repeat_series = self.next_series_id();
        }
        let now = if n == ENDLESS {
            ENDLESS
        } else {
            n.max(self.repeat_round)
        };
        if now == self.repeat_rounds {
            return;
        }
        self.repeat_rounds = now;
        let msg = if now == ENDLESS {
            "This task now repeats until you stop it.".to_owned()
        } else if self.repeat_round >= now {
            "Repeating stops after this round.".to_owned()
        } else {
            format!("This task now runs {now} rounds in all.")
        };
        self.push_log(LogKind::System, msg);
    }

    /// Prepares the prompt for the next round of an active repeat series.
    pub fn begin_next_repeat_round(&mut self) -> String {
        self.repeat_waiting_until = None;
        self.repeat_round += 1;
        let prompt = round_prompt(
            &self.repeat_base_prompt,
            self.repeat_round,
            self.repeat_rounds,
            &self.repeat_last_round,
        );
        self.begin_run(&self.repeat_base_prompt.clone());
        prompt
    }

    pub fn begin_run(&mut self, display_prompt: &str) {
        let clean = display_prompt.trim().to_owned();
        // A spoken session has no task text that could be repeated.
        if !clean.is_empty() && self.run_mode != RunMode::VoiceMode {
            self.state.prompts.retain(|p| p != &clean);
            self.state.prompts.insert(0, clean.clone());
            self.state.prompts.truncate(MAX_PROMPTS);
        }
        self.running = true;
        self.active_prompt = clean.clone();
        self.run_started = Some(Instant::now());
        self.status_text = if self.repeat_rounds != 0 {
            round_name(self.repeat_round, self.repeat_rounds).to_uppercase()
        } else {
            "RUNNING...".into()
        };
        self.live_progress = "Starting in-process engine...".into();
        let label = if self.repeat_rounds != 0 {
            format!(
                "▶ Starting {} — {clean}",
                round_name(self.repeat_round, self.repeat_rounds)
            )
        } else {
            format!("▶ Starting task: {clean}")
        };
        self.push_log(LogKind::System, label);
        self.save_state();
    }

    /// Finishes the current engine session, updates history (with 10-round cap for series),
    /// and returns whether Repeat should wait for the next round or end.
    pub fn finish_run_with_repeat(
        &mut self,
        result: &str,
        summary: &str,
        watchdog_triggered: bool,
        watchdog_armed: bool,
    ) -> RepeatNextAction {
        // A spoken session that Text Only closed.
        let result = if result == "ended" { "completed" } else { result };
        let summary = &*skills::scrub(summary);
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
                series: self.repeat_series.clone(),
                clicks: None,
                landed: None,
                cost: None,
                frames: 0,
            };
            self.state.runs.insert(0, entry);
            if !self.repeat_series.is_empty() {
                trim_series_history(&mut self.state.runs, &self.repeat_series, KEEP_ROUNDS);
            }
            self.state.runs.truncate(MAX_RUNS);
        }
        self.running = false;
        self.run_started = None;
        self.live_progress.clear();
        self.push_log(
            LogKind::System,
            format!("■ Finished ({result}) in {elapsed}"),
        );

        if self.repeat_rounds != 0 {
            if result == "failed" {
                self.repeat_failures += 1;
            } else {
                self.repeat_failures = 0;
            }
            if result == "completed" {
                self.repeat_finished += 1;
            }
            self.repeat_last_round = repeat::format_last_round(summary);

            let stopped = self.stop_requested || watchdog_triggered;
            if let Some(reason) = repeat_end(
                result,
                stopped,
                watchdog_armed,
                summary,
                self.repeat_failures,
                self.repeat_round,
                self.repeat_rounds,
            ) {
                self.end_repeat_series(&reason);
                self.status_text = match result {
                    "completed" => "AGENT READY".into(),
                    "stopped" => "STOPPED".into(),
                    "needs_input" => "NEEDS INPUT".into(),
                    _ => "FAILED".into(),
                };
                self.save_state();
                return RepeatNextAction::Done(Some(reason));
            }

            let wait = self.repeat_wait_secs.max(1);
            self.repeat_waiting_until = Some(Instant::now() + Duration::from_secs(wait as u64));
            self.status_text = format!("NEXT IN {wait}s");
            self.save_state();
            return RepeatNextAction::Wait(wait);
        }

        self.status_text = match result {
            "completed" => "AGENT READY".into(),
            "stopped" => "STOPPED".into(),
            "needs_input" => "NEEDS INPUT".into(),
            _ => "FAILED".into(),
        };
        self.save_state();
        RepeatNextAction::Done(None)
    }

    pub fn finish_run(&mut self, result: &str, summary: &str) {
        let _ = self.finish_run_with_repeat(result, summary, false, true);
    }

    pub fn end_repeat_series(&mut self, reason: &str) {
        if self.repeat_rounds != 0 {
            let total_str = if self.repeat_rounds > 0 {
                format!(" of {}", self.repeat_rounds)
            } else {
                String::new()
            };
            self.push_log(
                LogKind::System,
                format!(
                    "Repeat ended after {} finished round{}{total_str}: {reason}. Repeat is set back to Once.",
                    self.repeat_finished,
                    if self.repeat_finished == 1 { "" } else { "s" }
                ),
            );
        }
        self.repeat_waiting_until = None;
        self.repeat_round = 0;
        self.repeat_rounds = 0;
        self.repeat_failures = 0;
        self.repeat_finished = 0;
        self.repeat_series.clear();
        self.repeat_last_round.clear();
        self.repeat_choice = "Once".into();
    }

    /// Pill Repeat button logic matching RepeatNow() in Repeat.cs.
    /// Returns `Some(prompt)` if clicking it should immediately start a repeating run.
    pub fn pill_repeat_clicked(&mut self) -> Option<String> {
        if self.run_mode == RunMode::VoiceMode || self.is_teaching() {
            return None;
        }
        if self.running && self.stop_requested {
            // Already stopping. "Until I stop it" would only take effect in the next task.
            return None;
        }
        if !self.is_running_or_waiting() {
            let candidate = if !self.prompt.trim().is_empty() {
                self.prompt.trim().to_owned()
            } else if let Some(last) = self.state.prompts.first() {
                last.clone()
            } else {
                self.push_log(LogKind::System, "Type a task first, then click Repeat.");
                return None;
            };
            if parse_times(&self.repeat_choice) < 2 {
                self.repeat_choice = "Until I stop it".into();
            }
            self.prompt = candidate.clone();
            return Some(candidate);
        }
        if self.repeat_waiting_until.is_some() {
            self.stop_requested = true;
            self.end_repeat_series("you stopped it");
            self.status_text = "STOPPED".into();
            return None;
        }
        self.repeat_choice = if !self.is_repeating() {
            "Until I stop it".into()
        } else {
            "Once".into()
        };
        self.apply_live_repeat_change();
        None
    }

    pub fn pill_status_label(&self) -> String {
        match self.teach_state {
            TeachState::Watching => {
                return format!("Teaching ({} click{})", self.teach_clicks, if self.teach_clicks == 1 { "" } else { "s" });
            }
            TeachState::Paused => return "Teach paused".into(),
            TeachState::Writing => return "Writing skill...".into(),
            TeachState::Off => {}
        }
        if let Some(until) = self.repeat_waiting_until {
            let left = until
                .saturating_duration_since(Instant::now())
                .as_secs()
                .max(1);
            return format!("Next in {left}s");
        }
        if self.running {
            if self.repeat_rounds != 0 {
                return round_name(self.repeat_round, self.repeat_rounds);
            }
            return "Running...".into();
        }
        match self.status_text.as_str() {
            "AGENT READY" => "Ready".into(),
            "STOPPED" => "Stopped".into(),
            "NEEDS INPUT" => "Needs input".into(),
            "FAILED" => "Failed".into(),
            other => other.to_owned(),
        }
    }

    pub fn last_run_summary(&self) -> String {
        match self.state.runs.first() {
            Some(r) => format!("Last run: {} ({}, {})", r.result, r.duration, r.model),
            None => "Last run: none yet".into(),
        }
    }

    pub fn set_speed(&mut self, id: &str) {
        let chosen = speed::speed(id);
        self.speed = chosen.id;
        let later = if self.is_running_or_waiting() { " Takes effect at the next task." } else { "" };
        self.push_log(
            LogKind::Info,
            format!("Speed: {}. {}{later}", chosen.label, chosen.hint),
        );
        self.save_state();
    }

    /// OpenRouter's model list, kept next to the settings.
    pub fn model_list_path(&self) -> PathBuf {
        self.state_path.with_file_name("model-prices.json")
    }

    pub fn save_state(&mut self) {
        if self.settings_locked {
            return;
        }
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
        self.state
            .data
            .insert("pace".into(), json!(self.speed));
        self.state
            .data
            .insert("speechChoice".into(), json!(self.speech_choice.id()));
        self.state.data.insert("muted".into(), json!(self.muted));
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
        assert!(!m.save_current_prompt_as_preset());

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
        assert_eq!(QUICK_MODELS.len(), 4);
        assert_eq!(HIGH_END_MODELS.len(), 4);
        for (_, slug) in QUICK_MODELS.iter().chain(HIGH_END_MODELS.iter()) {
            assert!(
                catalog::MODELS.iter().any(|m| m.slug == *slug),
                "missing from catalog: {slug}"
            );
        }
    }

    #[test]
    fn remembered_tasks_are_forgotten_only_when_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let mut m = AppModel::load(path.clone());
        assert!(m.remembers());
        let tasks = ["water the garden plants", "file the monthly report"];
        for task in tasks {
            assert!(m.learned().keep(task, "Open the program and press Start.").unwrap());
        }
        m.open_skills_modal();
        assert_eq!(m.draft_ways[0].task, tasks[1], "newest first");
        m.forgotten.insert(tasks[0].into());
        m.draft_remember = false;
        // Closed without saving: nothing happens.
        m.open_skills_modal();
        assert!(m.draft_ways.len() == 2 && m.forgotten.is_empty() && m.draft_remember);
        m.forgotten.insert(tasks[0].into());
        m.draft_remember = false;
        m.save_skills_modal().unwrap();
        assert_eq!(m.learned().all().unwrap().len(), 1);
        assert!(!AppModel::load(path).remembers());
    }

    #[test]
    fn skills_modal_rejects_secrets_and_persists_valid_notes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let mut m = AppModel::load(path.clone());
        m.open_skills_modal();
        m.draft_rules = "password = supersecret".into();
        assert!(m.save_skills_modal().is_err());
        assert!(!m.skills_error.is_empty());

        m.draft_rules = "Always double-check before clicking Send.".into();
        m.draft_skills = vec![("Morning Check".into(), "Open mail and read top 3.".into())];
        assert!(m.save_skills_modal().is_ok());
        let notes = m.current_notes();
        assert!(notes.contains("Always double-check before clicking Send."));
        assert!(notes.contains("Skill \"Morning Check\""));

        let reloaded = AppModel::load(path);
        assert_eq!(reloaded.state.rules, "Always double-check before clicking Send.");
        assert_eq!(reloaded.state.skills.len(), 1);
    }

    #[test]
    fn repeat_series_caps_history_at_ten_and_stops_on_nothing_left() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let mut m = AppModel::load(path);
        m.repeat_choice = "Until I stop it".into();
        m.repeat_wait_secs = 1;
        let first = m.plan_run("Process next item").unwrap();
        assert!(first.contains("round 1 of a repeated task"));
        m.begin_run("Process next item");

        for i in 1..=12 {
            let next = m.finish_run_with_repeat("completed", &format!("Done item {i}"), false, true);
            assert_eq!(next, RepeatNextAction::Wait(1));
            let _ = m.begin_next_repeat_round();
        }
        assert_eq!(m.state.runs.len(), KEEP_ROUNDS);

        let done = m.finish_run_with_repeat("completed", "All done NOTHING_LEFT", false, true);
        assert_eq!(
            done,
            RepeatNextAction::Done(Some("the AI says nothing is left to do".into()))
        );
        assert_eq!(m.repeat_choice, "Once");
        assert_eq!(m.repeat_rounds, 0);
    }

    #[test]
    fn speed_and_speech_choice_persist_in_gui_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let mut m = AppModel::load(path.clone());
        assert_eq!(m.speed, "fastest");
        assert_eq!(m.speech_choice, SpeechChoice::Small);

        m.set_speed("turbo");
        m.set_speech_choice(SpeechChoice::Online);
        m.save_state();

        let reloaded = AppModel::load(path);
        assert_eq!(reloaded.speed, "turbo");
        assert_eq!(reloaded.speech_choice, SpeechChoice::Online);
    }

    #[test]
    fn the_old_fast_mode_switch_becomes_a_speed() {
        for (saved, speed) in [
            (r#"{"fastMode":true}"#, "fastest"),
            (r#"{"fastMode":false}"#, "careful"),
            (r#"{"fastMode":false,"pace":"balanced"}"#, "balanced"),
            (r#"{"pace":"warp"}"#, "fastest"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("gui-state.json");
            fs::write(&path, saved).unwrap();
            let mut m = AppModel::load(path.clone());
            assert_eq!(m.speed, speed, "{saved}");
            // An older DeskPilot still finds its own switch.
            m.save_state();
            let kept = fs::read_to_string(path).unwrap();
            assert_eq!(kept.contains("fastMode"), saved.contains("fastMode"));
        }
    }

    #[test]
    fn teach_draft_opens_unsaved_in_skills_modal_with_check_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let mut m = AppModel::load(path);
        m.teach_state = TeachState::Watching;
        m.teach_clicks = 3;
        assert_eq!(m.pill_status_label(), "Teaching (3 clicks)");

        m.open_teach_draft(
            "Download Report".into(),
            "Goal: Get report.\n1. Click Export.\nCHECK: Pick CSV or PDF?".into(),
        );
        assert!(m.show_skills);
        assert!(m.teach_draft_unsaved);
        assert_eq!(m.teach_check_lines, vec!["CHECK: Pick CSV or PDF?"]);
        assert!(m.state.skills.is_empty(), "draft must remain unsaved until Save is clicked");
        assert_eq!(m.draft_skills.len(), 1);
    }

    #[test]
    fn gpt_6_1_terra_in_dropdown() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = AppModel::load(dir.path().join("gui-state.json"));
        let or_models = m.available_models();
        assert!(or_models.iter().any(|x| x.slug == "openai/gpt-6.1-terra"));
        assert!(or_models.iter().any(|x| x.slug == "openai/gpt-6.1-terra-pro"));

        m.select_provider("openai");
        let oai_models = m.available_models();
        assert!(oai_models.iter().any(|x| x.slug == "openai/gpt-6.1-terra"));
        assert!(oai_models.iter().any(|x| x.slug == "openai/gpt-6.1-terra-pro"));
    }
}
