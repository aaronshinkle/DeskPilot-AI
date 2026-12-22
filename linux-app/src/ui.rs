//! DeskPilot AI Stage 3 unified window (0.7.0 layout in egui/eframe).
use crate::{
    engine::{self, ActiveRun, EngineEvent},
    model::{
        APP_VERSION, AppModel, BottomTab, HIGH_END_MODELS, HealthLevel, LogKind, QUICK_MODELS,
        RepeatNextAction, RunMode,
    },
    pill::{self, PILL_WINDOW_TITLE, PillActions, PillExclusion},
    teach::{TeachRecorder, TeachState},
    theme::{self, Palette},
    voice::{
        LiveVoiceOp, SpeechChoice, VoiceTransition, draw_mic_level_meter,
        transition_to_text_only, transition_to_voice,
    },
    watchdog::{EmergencyWatchdog, StopTrigger},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use deskpilot_app_core::{
    catalog,
    repeat::{REPEAT_CHOICES, WAIT_CHOICES},
    state::{MAX_NOTE, MAX_SKILLS},
};
use std::time::{Duration, Instant};
use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Stroke, TextEdit,
    Vec2,
};
use std::sync::mpsc;

pub struct DeskPilotApp {
    model: AppModel,
    tx: mpsc::Sender<EngineEvent>,
    rx: mpsc::Receiver<EngineEvent>,
    active_run: Option<ActiveRun>,
    watchdog: Option<EmergencyWatchdog>,
    teach_recorder: Option<TeachRecorder>,
    teach_describe_cancel: Option<Arc<AtomicBool>>,
    pill_exclusion: PillExclusion,
    theme_applied: Option<bool>,
    startup_health_sent: bool,
}

impl DeskPilotApp {
    pub fn new(state_path: std::path::PathBuf) -> Self {
        let mut model = AppModel::load(state_path);
        // Ensure deskdive.toml exists on first launch with standing settings intact.
        match engine::ensure_config() {
            Ok((path, cfg)) => {
                let provider = cfg.routing.brain.provider().to_owned();
                if catalog::service(&provider).is_some() {
                    model.provider_id = provider;
                }
                let brain_model = match &cfg.routing.brain {
                    deskdive::config::RoleRoute::WithModel { model, .. } => Some(model.clone()),
                    deskdive::config::RoleRoute::Named(_) => None,
                };
                if let Some(m) = brain_model.or_else(|| {
                    cfg.providers
                        .get(&model.provider_id)
                        .and_then(|p| p.model.clone())
                }) {
                    model.model_slug = m;
                }
                model.push_log(
                    LogKind::Info,
                    format!("Loaded engine config: {}", path.display()),
                );
            }
            Err(e) => {
                model.push_log(LogKind::Error, format!("Engine config warning: {e}"));
            }
        }
        model.key_saved = engine::refresh_key_status();
        model.refresh_voice_availability();
        let (tx, rx) = mpsc::channel();
        Self {
            model,
            tx,
            rx,
            active_run: None,
            watchdog: None,
            teach_recorder: None,
            teach_describe_cancel: None,
            pill_exclusion: PillExclusion::default(),
            theme_applied: None,
            startup_health_sent: false,
        }
    }

    fn trigger_health_check(&mut self, ctx: &egui::Context) {
        self.model.health = crate::model::HealthStatus::default();
        self.model.key_saved = engine::refresh_key_status();
        engine::spawn_health_check(
            self.model.provider_id.clone(),
            self.tx.clone(),
            ctx.clone(),
        );
    }

    fn apply_selected_model(&mut self, ctx: &egui::Context) {
        match engine::apply_provider_model(&self.model.provider_id, &self.model.model_slug) {
            Ok(msg) => {
                self.model.config_notice = msg.clone();
                self.model.push_log(LogKind::Info, msg);
                self.model.save_state();
                self.trigger_health_check(ctx);
            }
            Err(e) => {
                self.model.config_notice = format!("Error: {e}");
                self.model.push_log(LogKind::Error, format!("Model apply failed: {e}"));
            }
        }
    }

    fn ensure_watchdog(&mut self, ctx: &egui::Context) {
        if self.watchdog.is_some() {
            return;
        }
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        let wd = EmergencyWatchdog::start(move |trigger| {
            let _ = tx.send(EngineEvent::WatchdogStop(trigger));
            ctx_clone.request_repaint();
        });
        self.watchdog = Some(wd);
    }

    fn watchdog_armed(&self) -> bool {
        self.watchdog
            .as_ref()
            .map(|w| w.is_armed())
            .unwrap_or(false)
    }

    fn start_task(&mut self, ctx: &egui::Context) {
        if self.model.is_running_or_waiting() || self.model.is_teaching() {
            return;
        }
        if self.model.run_mode == RunMode::VoiceMode {
            self.start_voice_session(ctx);
            return;
        }
        let raw_prompt = self.model.prompt.trim().to_owned();
        let round_prompt = match self.model.plan_run(&raw_prompt) {
            Ok(p) => p,
            Err(e) => {
                self.model.push_log(LogKind::Error, e);
                return;
            }
        };
        if let Some(wd) = &self.watchdog {
            wd.clear_trigger();
        }
        // Persist current provider/model before starting.
        let _ = engine::apply_provider_model(&self.model.provider_id, &self.model.model_slug);
        self.model.begin_run(&raw_prompt);
        self.launch_engine_session(round_prompt, ctx);
    }

    fn start_voice_session(&mut self, ctx: &egui::Context) {
        if self.model.is_running_or_waiting() || self.model.is_teaching() {
            return;
        }
        self.model.refresh_voice_availability();
        if !self.model.voice_availability.ready {
            self.model
                .push_log(LogKind::System, format!("VOICE: {}", self.model.voice_availability.summary));
            return;
        }
        if let Some(wd) = &self.watchdog {
            wd.clear_trigger();
        }
        let _ = engine::apply_provider_model(&self.model.provider_id, &self.model.model_slug);
        self.model.run_mode = RunMode::VoiceMode;
        self.model.pending_text_only = false;
        self.model.pending_voice_after_stop = false;
        self.model.begin_run("Voice session");
        self.model.status_text = "LISTENING".into();
        self.launch_engine_session(String::new(), ctx);
    }

    fn handle_voice_mode_click(&mut self, ctx: &egui::Context) {
        if self.model.is_teaching() {
            self.model
                .push_log(LogKind::System, "Finish or cancel Teach before switching to Voice Mode.");
            return;
        }
        let active = self.model.is_running_or_waiting() || self.active_run.is_some();
        let currently_voice = self.model.run_mode == RunMode::VoiceMode;
        match transition_to_voice(active, currently_voice, self.model.pending_text_only) {
            VoiceTransition::SwitchIdle { .. } => {
                self.model.run_mode = RunMode::VoiceMode;
                self.start_voice_session(ctx);
            }
            VoiceTransition::GracefulStopThenVoice => {
                self.model.pending_voice_after_stop = true;
                self.model.push_log(
                    LogKind::System,
                    "VOICE: Stopping the current typed task gracefully, then starting Voice Mode...",
                );
                self.model.status_text = "SWITCHING TO VOICE...".into();
                // Ordinary graceful stop (not emergency).
                if let Some(run) = self.active_run.take() {
                    run.stop();
                }
                if self.model.repeat_waiting_until.is_some() {
                    self.model.end_repeat_series("switched to Voice Mode");
                }
            }
            VoiceTransition::ResumeVoiceListening => {
                self.model.pending_text_only = false;
                self.model.muted = false;
                if let Some(run) = &self.active_run {
                    run.send_voice_op(LiveVoiceOp::VoiceAgain);
                }
                self.model.push_log(LogKind::System, "VOICE: Listening again.");
            }
            VoiceTransition::TextOnlyGraceful | VoiceTransition::Noop => {}
        }
    }

    fn handle_text_only_click(&mut self) {
        let active = self.model.is_running_or_waiting() || self.active_run.is_some();
        let currently_voice = self.model.run_mode == RunMode::VoiceMode;
        match transition_to_text_only(active, currently_voice, self.model.pending_text_only) {
            VoiceTransition::SwitchIdle { .. } => {
                self.model.run_mode = RunMode::TextOnly;
                self.model.pending_voice_after_stop = false;
                self.model.pending_text_only = false;
                self.model.mic_level = 0.0;
                self.model.save_state();
            }
            VoiceTransition::TextOnlyGraceful => {
                self.model.pending_text_only = true;
                self.model.muted = true;
                self.model.mic_level = 0.0;
                self.model.push_log(
                    LogKind::System,
                    "VOICE: Text Only — microphone off immediately; any active task finishes first.",
                );
                if let Some(run) = &self.active_run {
                    run.send_voice_op(LiveVoiceOp::TextOnly);
                }
            }
            _ => {}
        }
    }

    fn handle_toggle_mute(&mut self) {
        self.model.toggle_mute();
        if self.model.muted {
            self.model.mic_level = 0.0;
        }
        if let Some(run) = &self.active_run {
            run.send_voice_op(LiveVoiceOp::SetMuted(self.model.muted));
        }
    }

    fn start_teach(&mut self) {
        if self.model.is_running_or_waiting() || self.model.is_teaching() {
            return;
        }
        self.teach_recorder = Some(TeachRecorder::start());
        self.model.teach_state = TeachState::Watching;
        self.model.teach_clicks = 0;
        self.model.status_text = "TEACHING".into();
        self.model.push_log(
            LogKind::System,
            "TEACH: Watching clicks, scrolls, named keys & shortcuts (typed characters are NEVER recorded; frames stay in RAM only).",
        );
    }

    fn toggle_teach_pause(&mut self) {
        if let Some(rec) = &self.teach_recorder {
            let next = !rec.is_paused();
            rec.set_paused(next);
            self.model.teach_state = if next {
                TeachState::Paused
            } else {
                TeachState::Watching
            };
            self.model.push_log(
                LogKind::System,
                if next {
                    "TEACH: Paused (nothing recorded; waiting frames discarded)."
                } else {
                    "TEACH: Watching again."
                },
            );
        }
    }

    fn finish_teach(&mut self, ctx: &egui::Context) {
        let Some(rec) = self.teach_recorder.take() else {
            return;
        };
        let steps = rec.finish();
        if steps.is_empty() {
            self.model.teach_state = TeachState::Off;
            self.model.status_text = "AGENT READY".into();
            self.model.push_log(
                LogKind::System,
                "TEACH: No actions were recorded. Try clicking through the task outside DeskPilot.",
            );
            return;
        }
        self.model.teach_state = TeachState::Writing;
        self.model.status_text = "WRITING SKILL...".into();
        self.model.push_log(
            LogKind::System,
            format!(
                "TEACH: Recorded {} steps. Asking {} to draft a reusable skill (up to 3 min, cancelable)...",
                steps.len(),
                self.model.model_slug
            ),
        );
        let cancel = engine::spawn_describe_lesson(
            steps,
            self.model.model_slug.clone(),
            self.tx.clone(),
            ctx.clone(),
        );
        self.teach_describe_cancel = Some(cancel);
    }

    fn cancel_teach(&mut self) {
        if let Some(rec) = self.teach_recorder.take() {
            rec.cancel();
        }
        if let Some(c) = self.teach_describe_cancel.take() {
            c.store(true, Ordering::Release);
        }
        self.model.teach_state = TeachState::Off;
        self.model.teach_clicks = 0;
        self.model.status_text = "AGENT READY".into();
        self.model
            .push_log(LogKind::System, "TEACH: Cancelled and discarded all frames.");
    }

    fn launch_engine_session(&mut self, prompt: String, ctx: &egui::Context) {
        let notes = self.model.current_notes();
        let voice = self.model.run_mode == RunMode::VoiceMode;
        match ActiveRun::start(
            prompt,
            notes,
            voice,
            self.model.speech_choice,
            self.model.fast_mode,
            self.model.muted,
            self.tx.clone(),
            ctx.clone(),
        ) {
            Ok(run) => self.active_run = Some(run),
            Err(e) => {
                self.model.push_log(LogKind::Error, e.clone());
                let _ = self
                    .model
                    .finish_run_with_repeat("failed", &e, false, self.watchdog_armed());
            }
        }
    }

    fn stop_task(&mut self) {
        if let Some(run) = self.active_run.take() {
            self.model.stop_requested = true;
            self.model.push_log(LogKind::System, "■ Emergency Stop requested.");
            run.stop();
        }
        if self.model.repeat_waiting_until.is_some() {
            self.model.stop_requested = true;
            self.model.end_repeat_series("you stopped it");
            self.model.status_text = "STOPPED".into();
        }
    }

    fn stop_task_with_source(&mut self, ctx: &egui::Context, source: &str) {
        if !self.model.is_running_or_waiting() && self.active_run.is_none() {
            return;
        }
        self.model.stop_requested = true;
        self.model.stop_source = source.to_owned();
        self.model.push_log(
            LogKind::System,
            format!("■ Emergency stop ({source}) — releasing inputs (250 ms fallback armed)..."),
        );
        if let Some(run) = self.active_run.take() {
            run.stop_with_fallback(source.to_owned(), self.tx.clone(), ctx.clone());
        }
        if self.model.repeat_waiting_until.is_some() {
            self.model.end_repeat_series(&format!("stopped via {source}"));
            self.model.status_text = "STOPPED".into();
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                EngineEvent::Health(h) => {
                    self.model.push_log(
                        LogKind::Info,
                        format!("{} — {}", h.label, h.detail),
                    );
                    self.model.health = h;
                }
                EngineEvent::Status(s) => {
                    self.model.live_progress = s.clone();
                    self.model.push_log(LogKind::Info, s);
                }
                EngineEvent::Log(l) => self.model.push_log(LogKind::Info, l),
                EngineEvent::Answer(a) => self.model.push_log(LogKind::Answer, a),
                EngineEvent::Error(e) => self.model.push_log(LogKind::Error, e),
                EngineEvent::WatchdogStop(trigger) => {
                    if self.model.is_running_or_waiting() || self.active_run.is_some() {
                        self.stop_task_with_source(ctx, trigger.label());
                    }
                }
                EngineEvent::ForceStopped(source) => {
                    if self.model.running {
                        self.active_run = None;
                        self.model.push_log(
                            LogKind::System,
                            format!("■ Emergency stop 250 ms fallback triggered ({source})."),
                        );
                        let _ = self.model.finish_run_with_repeat(
                            "stopped",
                            &format!("Force-stopped via {source} (250 ms fallback)"),
                            true,
                            self.watchdog_armed(),
                        );
                    }
                }
                EngineEvent::MicLevel(level) => {
                    self.model.mic_level = if self.model.muted { 0.0 } else { level };
                }
                EngineEvent::TeachDraft { name, steps } => {
                    self.teach_describe_cancel = None;
                    self.model.teach_state = TeachState::Off;
                    self.model.teach_clicks = 0;
                    self.model.status_text = "AGENT READY".into();
                    self.model.push_log(
                        LogKind::System,
                        format!("TEACH: Draft ready (\"{name}\") — review in Memory & Skills before saving."),
                    );
                    self.model.open_teach_draft(name, steps);
                }
                EngineEvent::TeachError(err) => {
                    self.teach_describe_cancel = None;
                    self.model.teach_state = TeachState::Off;
                    self.model.teach_clicks = 0;
                    self.model.status_text = "AGENT READY".into();
                    self.model.push_log(LogKind::Error, format!("TEACH: {err}"));
                }
                EngineEvent::Finished { result, summary } => {
                    self.active_run = None;
                    self.model.mic_level = 0.0;
                    let switch_to_voice = self.model.pending_voice_after_stop;
                    self.model.pending_voice_after_stop = false;
                    if self.model.pending_text_only {
                        self.model.pending_text_only = false;
                        self.model.run_mode = RunMode::TextOnly;
                    }
                    let wd_triggered = self
                        .watchdog
                        .as_ref()
                        .is_some_and(|w| w.trigger() != StopTrigger::None);
                    let armed = self.watchdog_armed();
                    match self
                        .model
                        .finish_run_with_repeat(&result, &summary, wd_triggered, armed)
                    {
                        RepeatNextAction::Wait(secs) => {
                            self.model.push_log(
                                LogKind::System,
                                format!(
                                    "Next repeat round in {secs}s (stop keys remain armed)..."
                                ),
                            );
                        }
                        RepeatNextAction::Done(_) => {
                            if switch_to_voice {
                                self.start_voice_session(ctx);
                            }
                        }
                    }
                }
            }
        }
    }

    fn card_frame(p: &Palette) -> Frame {
        Frame::new()
            .fill(p.card)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(14))
    }

    fn status_pill(
        ui: &mut egui::Ui,
        p: &Palette,
        dot: Color32,
        text: &str,
        tooltip: &str,
        clickable: bool,
    ) -> bool {
        let mut clicked = false;
        let resp = Frame::new()
            .fill(p.pill_bg)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.0, dot);
                    ui.label(
                        RichText::new(text)
                            .size(11.5)
                            .strong()
                            .color(p.text_body),
                    );
                });
            })
            .response;
        let resp = if clickable {
            resp.interact(egui::Sense::click())
        } else {
            resp
        };
        if clickable && resp.clicked() {
            clicked = true;
        }
        if !tooltip.is_empty() {
            resp.on_hover_text(tooltip);
        }
        clicked
    }

    fn render_api_keys_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.model.show_api_keys {
            return;
        }
        let mut open = self.model.show_api_keys;
        let mut refresh_health = false;
        egui::Window::new("API Keys").anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Keys are stored only in ~/.config/deskdive/env (permissions 0600). They are never displayed, logged, or packaged.",
                    )
                    .size(12.0)
                    .color(p.text_muted),
                );
                if !self.model.key_notice.is_empty() {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(&self.model.key_notice)
                            .size(12.0)
                            .strong()
                            .color(p.accent),
                    );
                }
                ui.add_space(8.0);
                ScrollArea::vertical().max_height(430.0).show(ui, |ui| {
                    for svc in catalog::SERVICES {
                        let saved = self.model.key_saved.get(svc.id).copied().unwrap_or(false);
                        Self::card_frame(p).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(svc.label)
                                        .strong()
                                        .size(13.0)
                                        .color(p.text_primary),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let (badge_txt, badge_col) = if saved {
                                        ("Saved", p.ok)
                                    } else {
                                        ("Not set", p.text_muted)
                                    };
                                    ui.label(
                                        RichText::new(badge_txt)
                                            .size(11.5)
                                            .strong()
                                            .color(badge_col),
                                    );
                                });
                            });
                            ui.add_space(4.0);
                            let mut input_val = self
                                .model
                                .key_inputs
                                .get(svc.id)
                                .cloned()
                                .unwrap_or_default();
                            let mut save_clicked = false;
                            let mut remove_clicked = false;
                            ui.horizontal(|ui| {
                                ui.add(
                                    TextEdit::singleline(&mut input_val)
                                        .password(true)
                                        .desired_width(320.0)
                                        .hint_text(format!("Paste {} key...", svc.id)),
                                );
                                if ui.button("Save Key").clicked() {
                                    save_clicked = true;
                                }
                                if saved && ui.button("Remove").clicked() {
                                    remove_clicked = true;
                                }
                            });
                            if save_clicked {
                                match engine::save_service_key(svc.id, &input_val) {
                                    Ok(()) => {
                                        input_val.clear();
                                        self.model.key_saved = engine::refresh_key_status();
                                        self.model.key_notice =
                                            format!("Saved {} key to private env file.", svc.id);
                                        self.model.push_log(
                                            LogKind::Info,
                                            format!("Updated {} API key.", svc.id),
                                        );
                                        refresh_health = true;
                                    }
                                    Err(e) => {
                                        self.model.key_notice = e;
                                    }
                                }
                            } else if remove_clicked {
                                match engine::remove_service_key(svc.id) {
                                    Ok(()) => {
                                        self.model.key_saved = engine::refresh_key_status();
                                        self.model.key_notice =
                                            format!("Removed {} key.", svc.id);
                                        refresh_health = true;
                                    }
                                    Err(e) => self.model.key_notice = e,
                                }
                            }
                            self.model.key_inputs.insert(svc.id.to_owned(), input_val);
                        });
                        ui.add_space(6.0);
                    }
                });
            });
        self.model.show_api_keys = open;
        if refresh_health {
            self.trigger_health_check(ctx);
        }
    }

    fn render_skills_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.model.show_skills {
            return;
        }
        let mut open = self.model.show_skills;
        let mut save_clicked = false;
        let mut cancel_clicked = false;
        egui::Window::new("Memory & Skills").anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(620.0)
            .default_height(520.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Standing instructions and named skills are stored in gui-state.json and sent to the AI with every task. Do not put passwords or API keys here.",
                    )
                    .size(12.0)
                    .color(p.text_muted),
                );
                if self.model.teach_draft_unsaved {
                    Frame::new()
                        .fill(p.input)
                        .stroke(Stroke::new(1.0_f32, p.accent))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Unsaved Teach draft — review steps below and click Save to keep it.")
                                    .size(12.0)
                                    .strong()
                                    .color(p.accent),
                            );
                            for check in &self.model.teach_check_lines {
                                ui.label(
                                    RichText::new(check)
                                        .size(11.5)
                                        .strong()
                                        .color(p.warn),
                                );
                            }
                        });
                    ui.add_space(6.0);
                }
                if !self.model.skills_error.is_empty() {
                    ui.add_space(6.0);
                    Frame::new()
                        .fill(p.danger_bg)
                        .stroke(Stroke::new(1.0_f32, p.danger))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&self.model.skills_error)
                                    .size(12.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                        });
                }
                ui.add_space(8.0);
                ScrollArea::vertical().max_height(430.0).show(ui, |ui| {
                    let rules_len = self.model.draft_rules.chars().count();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Standing Instructions")
                                .strong()
                                .size(13.0)
                                .color(p.text_primary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let col = if rules_len > MAX_NOTE { p.danger } else { p.text_muted };
                            ui.label(
                                RichText::new(format!("{rules_len} / {MAX_NOTE}"))
                                    .size(11.0)
                                    .color(col),
                            );
                        });
                    });
                    ui.add_space(4.0);
                    ui.add(
                        TextEdit::multiline(&mut self.model.draft_rules)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .hint_text("Rules the AI should follow on every task (e.g., always confirm before sending email)..."),
                    );

                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Named Skills ({} / {MAX_SKILLS})",
                                self.model.draft_skills.len()
                            ))
                            .strong()
                            .size(13.0)
                            .color(p.text_primary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    self.model.draft_skills.len() < MAX_SKILLS,
                                    egui::Button::new("+ Add Skill"),
                                )
                                .clicked()
                            {
                                self.model.add_draft_skill();
                            }
                        });
                    });
                    ui.add_space(6.0);

                    let mut remove_idx: Option<usize> = None;
                    for (idx, (name, steps)) in self.model.draft_skills.iter_mut().enumerate() {
                        Self::card_frame(p).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Name:").size(11.5).color(p.text_muted));
                                ui.add(
                                    TextEdit::singleline(name)
                                        .desired_width(240.0)
                                        .hint_text("Skill name (max 60 chars)"),
                                );
                                let steps_len = steps.chars().count();
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.button("Remove").clicked() {
                                        remove_idx = Some(idx);
                                    }
                                    let col = if steps_len > MAX_NOTE { p.danger } else { p.text_muted };
                                    ui.label(
                                        RichText::new(format!("{steps_len} / {MAX_NOTE}"))
                                            .size(11.0)
                                            .color(col),
                                    );
                                });
                            });
                            ui.add_space(4.0);
                            ui.add(
                                TextEdit::multiline(steps)
                                    .desired_rows(2)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("Steps to follow when this skill is requested by name..."),
                            );
                        });
                        ui.add_space(6.0);
                    }
                    if let Some(i) = remove_idx {
                        self.model.draft_skills.remove(i);
                    }
                });

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let save_btn = egui::Button::new(
                            RichText::new("Save").strong().color(Color32::WHITE),
                        )
                        .fill(p.accent);
                        if ui.add(save_btn).clicked() {
                            save_clicked = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel_clicked = true;
                        }
                    });
                });
            });
        self.model.show_skills = open;
        if cancel_clicked {
            self.model.show_skills = false;
            self.model.skills_error.clear();
        }
        if save_clicked {
            let _ = self.model.save_skills_modal();
        }
    }

    fn render_floating_pill(&mut self, ctx: &egui::Context, p: &Palette) -> PillActions {
        let should_show = self.model.show_hud;
        if !should_show {
            self.pill_exclusion.sync(false);
            return PillActions::default();
        }

        let status_label = self.model.pill_status_label();
        let dot_color = if self.model.is_teaching() {
            p.warn
        } else if self.model.repeat_waiting_until.is_some() {
            p.warn
        } else if self.model.running {
            p.accent
        } else if self.model.status_text == "FAILED" || self.model.status_text == "STOPPED" {
            p.danger
        } else {
            p.ok
        };
        let repeat_active = self.model.is_repeating();
        let muted = self.model.muted;
        let mic_level = self.model.mic_level;
        let running_or_waiting = self.model.is_running_or_waiting();
        let teach_state = self.model.teach_state;
        let mut actions = PillActions::default();

        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("deskpilot-floating-pill"),
            egui::ViewportBuilder::default()
                .with_title(PILL_WINDOW_TITLE)
                .with_inner_size([450.0, 48.0])
                .with_position([540.0, 24.0])
                .with_decorations(false)
                .with_always_on_top()
                .with_resizable(false)
                .with_taskbar(false)
                .with_transparent(false),
            |ctx, _class| {
                egui::CentralPanel::default()
                    .frame(Frame::new().fill(p.bg).inner_margin(Margin::same(2)))
                    .show(ctx, |ui| {
                        actions = pill::render_pill_ui(
                            ui,
                            p,
                            &status_label,
                            dot_color,
                            repeat_active,
                            muted,
                            mic_level,
                            running_or_waiting,
                            teach_state,
                        );
                    });
            },
        );

        // Register the pill window with DeskDive's X11 HUD capture-exclusion registry.
        self.pill_exclusion.sync(true);
        actions
    }

}

impl eframe::App for DeskPilotApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.theme_applied != Some(self.model.light_mode) {
            theme::apply(ctx, self.model.light_mode);
            self.theme_applied = Some(self.model.light_mode);
        }
        self.ensure_watchdog(ctx);
        if !self.startup_health_sent {
            self.startup_health_sent = true;
            self.trigger_health_check(ctx);
        }
        self.drain_events(ctx);

        // Between-rounds Repeat countdown with stop-key watchdog acting as bridge.
        if let Some(until) = self.model.repeat_waiting_until {
            let trigger = self
                .watchdog
                .as_ref()
                .map(|w| w.trigger())
                .unwrap_or(StopTrigger::None);
            if trigger != StopTrigger::None || self.model.stop_requested {
                let src = if trigger != StopTrigger::None {
                    trigger.label()
                } else {
                    "Stop button"
                };
                self.model.end_repeat_series(&format!("stopped via {src}"));
                self.model.status_text = "STOPPED".into();
            } else if Instant::now() >= until {
                let next_prompt = self.model.begin_next_repeat_round();
                self.launch_engine_session(next_prompt, ctx);
            } else {
                let left = until
                    .saturating_duration_since(Instant::now())
                    .as_secs()
                    .max(1);
                self.model.status_text = format!("NEXT IN {left}s");
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }

        let p = Palette::for_mode(self.model.light_mode);
        let mut run_now = false;
        let mut recheck_health = false;
        let mut apply_model = false;

        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    // === HEADER BAR ===
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("DeskPilot AI")
                                        .size(22.0)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                Frame::new()
                                    .fill(p.accent_bg)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!("v{APP_VERSION} Linux"))
                                                .size(11.0)
                                                .strong()
                                                .color(p.accent),
                                        );
                                    });
                            });
                            ui.label(
                                RichText::new("Desktop Agent Control Center  •  Unified Rust App")
                                    .size(12.0)
                                    .color(p.text_muted),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let theme_label = if self.model.light_mode {
                                "Dark mode"
                            } else {
                                "Light mode"
                            };
                            if ui.button(theme_label).clicked() {
                                self.model.toggle_theme();
                            }
                            if ui.button("API Keys").clicked() {
                                self.model.key_saved = engine::refresh_key_status();
                                self.model.key_notice.clear();
                                self.model.show_api_keys = true;
                            }
                            let sk_count = self.model.skills_badge_count();
                            let sk_label = if sk_count > 0 {
                                format!("Memory & Skills ({sk_count})")
                            } else {
                                "Memory & Skills".into()
                            };
                            if ui.button(sk_label).clicked() {
                                self.model.open_skills_modal();
                            }
                        });
                    });

                    ui.add_space(10.0);

                    // === STATUS PILLS ROW ===
                    ui.horizontal_wrapped(|ui| {
                        let health_dot = match self.model.health.level {
                            HealthLevel::Ok => p.ok,
                            HealthLevel::Check => p.warn,
                            HealthLevel::Checking => p.text_muted,
                        };
                        if Self::status_pill(
                            ui,
                            &p,
                            health_dot,
                            &self.model.health.label,
                            &format!("{} (click to re-check)", self.model.health.detail),
                            true,
                        ) {
                            recheck_health = true;
                        }
                        let model_label = format!(
                            "MODEL: {} / {}",
                            self.model.provider_id, self.model.model_slug
                        );
                        Self::status_pill(ui, &p, p.accent, &model_label, "Active brain model", false);
                        let status_dot = if self.model.running {
                            p.warn
                        } else if self.model.status_text == "FAILED" {
                            p.danger
                        } else {
                            p.ok
                        };
                        Self::status_pill(ui, &p, status_dot, &self.model.status_text, "", false);
                    });

                    ui.add_space(12.0);

                    // === AI PROVIDER & MODEL CARD ===
                    Self::card_frame(&p).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("AI PROVIDER & MODEL")
                                    .size(11.0)
                                    .strong()
                                    .color(p.accent),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(self.model.last_run_summary())
                                        .size(11.0)
                                        .color(p.text_muted),
                                );
                            });
                        });
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            let current_svc = catalog::service(&self.model.provider_id)
                                .map(|s| s.id)
                                .unwrap_or("openrouter");
                            egui::ComboBox::from_id_salt("provider_combo")
                                .width(150.0)
                                .selected_text(current_svc)
                                .show_ui(ui, |ui| {
                                    for svc in catalog::SERVICES {
                                        if ui
                                            .selectable_label(
                                                self.model.provider_id == svc.id,
                                                svc.label,
                                            )
                                            .clicked()
                                        {
                                            self.model.select_provider(svc.id);
                                        }
                                    }
                                });

                            let models = self.model.available_models();
                            egui::ComboBox::from_id_salt("model_combo")
                                .width(320.0)
                                .selected_text(&self.model.model_slug)
                                .show_ui(ui, |ui| {
                                    for m in models {
                                        if ui
                                            .selectable_label(
                                                self.model.model_slug == m.slug,
                                                format!("{}  —  {}", m.slug, m.note),
                                            )
                                            .clicked()
                                        {
                                            self.model.model_slug = m.slug.to_owned();
                                        }
                                    }
                                });

                            if ui.button("Apply Model").clicked() {
                                apply_model = true;
                            }
                            if ui
                                .checkbox(&mut self.model.fast_mode, "⚡ Fast Mode")
                                .on_hover_text(
                                    "OpenRouter Auto Fast Mode: sends reasoning: {enabled: false} and automatically falls back to effort: low + exclude: true for mandatory-reasoning models",
                                )
                                .changed()
                            {
                                self.model.save_state();
                            }
                        });

                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Quick:").size(11.5).color(p.text_muted));
                            for (label, slug) in QUICK_MODELS {
                                let selected = self.model.model_slug == *slug;
                                if ui.selectable_label(selected, *label).clicked() {
                                    self.model.select_model_preset(slug);
                                    apply_model = true;
                                }
                            }
                        });
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("High-end:").size(11.5).color(p.text_muted));
                            for (label, slug) in HIGH_END_MODELS {
                                let selected = self.model.model_slug == *slug;
                                if ui.selectable_label(selected, *label).clicked() {
                                    self.model.select_model_preset(slug);
                                    apply_model = true;
                                }
                            }
                        });
                    });

                    ui.add_space(12.0);

                    // === TASK PROMPT CARD ===
                    Self::card_frame(&p).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("TASK PROMPT")
                                    .size(11.0)
                                    .strong()
                                    .color(p.accent),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new("Ctrl+Enter to Run")
                                        .size(11.0)
                                        .color(p.text_muted),
                                );
                            });
                        });
                        ui.add_space(6.0);
                        let resp = ui.add(
                            TextEdit::multiline(&mut self.model.prompt)
                                .desired_rows(3)
                                .desired_width(f32::INFINITY)
                                .hint_text("Describe what you want DeskPilot AI to do..."),
                        );
                        if resp.has_focus()
                            && ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter))
                            && !self.model.running
                        {
                            run_now = true;
                        }

                        if self.model.running {
                            ui.add_space(8.0);
                            Frame::new()
                                .fill(p.accent_bg)
                                .stroke(Stroke::new(1.0_f32, p.accent))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    let secs = self
                                        .model
                                        .run_started
                                        .map(|t| t.elapsed().as_secs())
                                        .unwrap_or(0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("NOW RUNNING")
                                                .size(10.5)
                                                .strong()
                                                .color(p.accent),
                                        );
                                        ui.label(
                                            RichText::new(&self.model.active_prompt)
                                                .size(12.5)
                                                .color(p.text_primary),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!("{secs}s"))
                                                        .size(11.5)
                                                        .color(p.text_muted),
                                                );
                                            },
                                        );
                                    });
                                    if !self.model.live_progress.is_empty() {
                                        ui.label(
                                            RichText::new(&self.model.live_progress)
                                                .size(11.5)
                                                .color(p.text_body),
                                        );
                                    }
                                });
                            ctx.request_repaint_after(std::time::Duration::from_millis(250));
                        }

                        ui.add_space(8.0);
                        // Presets row
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("PRESETS").size(10.5).strong().color(p.text_muted));
                            let presets = self.model.state.presets.clone();
                            for (label, text) in presets {
                                if ui.button(&label).on_hover_text(&text).clicked() {
                                    self.model.prompt = text;
                                }
                            }
                            if ui.button("+ Save Prompt").clicked() {
                                if self.model.save_current_prompt_as_preset() {
                                    self.model.push_log(LogKind::Info, "Saved prompt preset.");
                                }
                            }
                        });

                        ui.add_space(8.0);
                        // Repeat controls row (typed tasks only)
                        let repeat_enabled =
                            !(self.model.running && self.model.run_mode == RunMode::VoiceMode);
                        ui.add_enabled_ui(repeat_enabled, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("REPEAT")
                                        .size(10.5)
                                        .strong()
                                        .color(p.text_muted),
                                );
                                let mut repeat_changed = false;
                                egui::ComboBox::from_id_salt("repeat_combo")
                                    .width(130.0)
                                    .selected_text(&self.model.repeat_choice)
                                    .show_ui(ui, |ui| {
                                        for choice in REPEAT_CHOICES {
                                            if ui
                                                .selectable_label(
                                                    self.model.repeat_choice == *choice,
                                                    *choice,
                                                )
                                                .clicked()
                                            {
                                                self.model.repeat_choice = (*choice).to_owned();
                                                repeat_changed = true;
                                            }
                                        }
                                    });
                                let custom_resp = ui.add(
                                    TextEdit::singleline(&mut self.model.repeat_choice)
                                        .desired_width(90.0)
                                        .hint_text("1..1000"),
                                );
                                if custom_resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    repeat_changed = true;
                                }
                                if repeat_changed && self.model.running {
                                    self.model.apply_live_repeat_change();
                                }

                                ui.label(
                                    RichText::new("WAIT")
                                        .size(10.5)
                                        .strong()
                                        .color(p.text_muted),
                                );
                                let wait_label = WAIT_CHOICES
                                    .iter()
                                    .find(|(_, s)| *s == self.model.repeat_wait_secs)
                                    .map(|(l, _)| *l)
                                    .unwrap_or("No wait");
                                egui::ComboBox::from_id_salt("repeat_wait_combo")
                                    .width(135.0)
                                    .selected_text(wait_label)
                                    .show_ui(ui, |ui| {
                                        for (label, secs) in WAIT_CHOICES {
                                            if ui
                                                .selectable_label(
                                                    self.model.repeat_wait_secs == *secs,
                                                    *label,
                                                )
                                                .clicked()
                                            {
                                                self.model.repeat_wait_secs = *secs;
                                            }
                                        }
                                    });
                            });
                        });

                        ui.add_space(6.0);
                        // Stage 5 Voice row: Speech choice selector + Mic mute/level + availability status
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new("SPEECH")
                                    .size(10.5)
                                    .strong()
                                    .color(p.text_muted),
                            );
                            egui::ComboBox::from_id_salt("speech_choice_combo")
                                .width(200.0)
                                .selected_text(self.model.speech_choice.label())
                                .show_ui(ui, |ui| {
                                    for choice in SpeechChoice::ALL {
                                        if ui
                                            .selectable_label(
                                                self.model.speech_choice == *choice,
                                                choice.label(),
                                            )
                                            .clicked()
                                        {
                                            self.model.set_speech_choice(*choice);
                                        }
                                    }
                                });

                            // Mic mute button (always mic icon; slashed circle ONLY when muted) + level meter
                            let (mic_rect, mic_resp) =
                                ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::click());
                            pill::draw_mic_icon(
                                ui.painter(),
                                mic_rect.shrink(2.0),
                                self.model.muted,
                                if self.model.muted {
                                    p.text_muted
                                } else {
                                    p.text_primary
                                },
                            );
                            if mic_resp
                                .on_hover_text(if self.model.muted {
                                    "Microphone muted — click to unmute"
                                } else {
                                    "Microphone active — click to mute"
                                })
                                .clicked()
                            {
                                self.handle_toggle_mute();
                            }
                            draw_mic_level_meter(ui, self.model.mic_level, self.model.muted, 48.0, 8.0);

                            let avail_col = if self.model.voice_availability.ready {
                                p.ok
                            } else {
                                p.text_muted
                            };
                        });
                        let avail_col = if self.model.voice_availability.ready {
                            p.ok
                        } else if self.model.speech_choice == SpeechChoice::Online {
                            p.warn
                        } else {
                            p.text_muted
                        };
                        ui.label(
                            RichText::new(&self.model.voice_availability.summary)
                                .size(11.0)
                                .color(avail_col),
                        );

                        ui.add_space(8.0);
                        // Mode + Teach + Action Buttons Row
                        ui.horizontal_wrapped(|ui| {
                            let is_text = self.model.run_mode == RunMode::TextOnly;
                            let text_btn = egui::Button::new(
                                RichText::new("Text Only")
                                    .size(12.0)
                                    .color(if is_text { Color32::WHITE } else { p.text_primary }),
                            )
                            .fill(if is_text { p.accent } else { p.input })
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(8));
                            if ui
                                .add(text_btn)
                                .on_hover_text("Turn microphone off immediately; any running voice task finishes first")
                                .clicked()
                            {
                                self.handle_text_only_click();
                            }

                            let is_voice = self.model.run_mode == RunMode::VoiceMode;
                            let voice_btn = egui::Button::new(
                                RichText::new("Voice Mode")
                                    .size(12.0)
                                    .color(if is_voice { Color32::WHITE } else { p.text_primary }),
                            )
                            .fill(if is_voice { p.accent } else { p.input })
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(8));
                            if ui
                                .add(voice_btn)
                                .on_hover_text("Start listening (gracefully stops any typed task first)")
                                .clicked()
                            {
                                self.handle_voice_mode_click(ctx);
                            }

                            if ui
                                .checkbox(&mut self.model.show_hud, "Show HUD Pill")
                                .on_hover_text(
                                    "Show single floating X11 pill (excluded from screenshots via DeskDive X11 HUD registry)",
                                )
                                .changed()
                            {
                                self.model.save_state();
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let active_or_waiting = self.model.is_running_or_waiting();
                                let teaching = self.model.is_teaching();

                                let stop_btn = egui::Button::new(
                                    RichText::new("■  EMERGENCY STOP")
                                        .strong()
                                        .size(13.0)
                                        .color(if active_or_waiting {
                                            Color32::WHITE
                                        } else {
                                            p.danger
                                        }),
                                )
                                .fill(if active_or_waiting {
                                    p.danger
                                } else {
                                    p.danger_bg
                                })
                                .corner_radius(CornerRadius::same(10))
                                .min_size(Vec2::new(165.0, 36.0));
                                if ui.add_enabled(active_or_waiting, stop_btn).clicked() {
                                    self.stop_task_with_source(ctx, "Stop button");
                                }

                                let can_run = !active_or_waiting
                                    && !teaching
                                    && (self.model.run_mode == RunMode::VoiceMode
                                        || !self.model.prompt.trim().is_empty());
                                let run_btn = egui::Button::new(
                                    RichText::new("▶  Run Task")
                                        .strong()
                                        .size(13.5)
                                        .color(Color32::WHITE),
                                )
                                .fill(p.accent)
                                .corner_radius(CornerRadius::same(10))
                                .min_size(Vec2::new(125.0, 36.0));
                                if ui.add_enabled(can_run, run_btn).clicked() {
                                    run_now = true;
                                }

                                // Teach button (visible whenever idle, including Voice Mode)
                                if !active_or_waiting {
                                    match self.model.teach_state {
                                        TeachState::Off => {
                                            let teach_btn = egui::Button::new(
                                                RichText::new("🎓 Teach")
                                                    .strong()
                                                    .size(12.5)
                                                    .color(p.text_primary),
                                            )
                                            .fill(p.input)
                                            .stroke(Stroke::new(1.0_f32, p.border))
                                            .corner_radius(CornerRadius::same(10))
                                            .min_size(Vec2::new(92.0, 36.0));
                                            if ui
                                                .add(teach_btn)
                                                .on_hover_text("Demonstrate a task once so the AI drafts a reusable skill (typed chars never recorded; frames kept in RAM only)")
                                                .clicked()
                                            {
                                                self.start_teach();
                                            }
                                        }
                                        TeachState::Watching | TeachState::Paused => {
                                            if ui.button("Cancel").clicked() {
                                                self.cancel_teach();
                                            }
                                            let p_lbl = if self.model.teach_state == TeachState::Paused {
                                                "Resume"
                                            } else {
                                                "Pause"
                                            };
                                            if ui.button(p_lbl).clicked() {
                                                self.toggle_teach_pause();
                                            }
                                            let done_btn = egui::Button::new(
                                                RichText::new("✓ Done")
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(p.accent);
                                            if ui.add(done_btn).clicked() {
                                                self.finish_teach(ctx);
                                            }
                                        }
                                        TeachState::Writing => {
                                            if ui.button("Cancel Write-up").clicked() {
                                                self.cancel_teach();
                                            }
                                        }
                                    }
                                }
                            });
                        });
                    });

                    ui.add_space(12.0);

                    // === BOTTOM CARD: LIVE OUTPUT CONSOLE & RUN HISTORY ===
                    Self::card_frame(&p).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let console_sel = self.model.active_tab == BottomTab::Console;
                            if ui
                                .selectable_label(
                                    console_sel,
                                    RichText::new("LIVE OUTPUT CONSOLE")
                                        .size(11.0)
                                        .strong()
                                        .color(if console_sel {
                                            p.text_primary
                                        } else {
                                            p.text_muted
                                        }),
                                )
                                .clicked()
                            {
                                self.model.active_tab = BottomTab::Console;
                            }
                            let history_sel = self.model.active_tab == BottomTab::History;
                            if ui
                                .selectable_label(
                                    history_sel,
                                    RichText::new(format!(
                                        "RUN HISTORY ({})",
                                        self.model.state.runs.len()
                                    ))
                                    .size(11.0)
                                    .strong()
                                    .color(if history_sel {
                                        p.text_primary
                                    } else {
                                        p.text_muted
                                    }),
                                )
                                .clicked()
                            {
                                self.model.active_tab = BottomTab::History;
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Clear Log").clicked() {
                                    self.model.logs.clear();
                                }
                                if ui.button("Doctor Check").clicked() {
                                    recheck_health = true;
                                }
                                if ui
                                    .checkbox(&mut self.model.auto_scroll, "Auto-scroll")
                                    .changed()
                                {
                                    self.model.save_state();
                                }
                            });
                        });

                        ui.add_space(8.0);
                        match self.model.active_tab {
                            BottomTab::Console => {
                                Frame::new()
                                    .fill(p.input)
                                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ScrollArea::vertical()
                                            .min_scrolled_height(125.0)
                                            .max_height(165.0)
                                            .stick_to_bottom(self.model.auto_scroll)
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                for line in &self.model.logs {
                                                    let col = match line.kind {
                                                        LogKind::Error => p.danger,
                                                        LogKind::System => p.accent,
                                                        LogKind::Answer => p.text_primary,
                                                        LogKind::Info => p.text_body,
                                                    };
                                                    ui.label(
                                                        RichText::new(&line.text)
                                                            .monospace()
                                                            .size(12.0)
                                                            .color(col),
                                                    );
                                                }
                                            });
                                    });
                            }
                            BottomTab::History => {
                                ScrollArea::vertical()
                                    .min_scrolled_height(125.0)
                                    .max_height(165.0)
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        if self.model.state.runs.is_empty() {
                                            ui.label(
                                                RichText::new("No runs recorded yet.")
                                                    .color(p.text_muted),
                                            );
                                        } else {
                                            let runs = self.model.state.runs.clone();
                                            for r in runs {
                                                Frame::new()
                                                    .fill(p.input)
                                                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                                    .corner_radius(CornerRadius::same(8))
                                                    .inner_margin(Margin::same(8))
                                                    .show(ui, |ui| {
                                                        ui.horizontal(|ui| {
                                                            let col = match r.result.as_str() {
                                                                "completed" => p.ok,
                                                                "stopped" => p.warn,
                                                                _ => p.danger,
                                                            };
                                                            ui.label(
                                                                RichText::new(r.result.to_uppercase())
                                                                    .size(10.5)
                                                                    .strong()
                                                                    .color(col),
                                                            );
                                                            ui.label(
                                                                RichText::new(&r.prompt)
                                                                    .size(12.5)
                                                                    .color(p.text_primary),
                                                            );
                                                            ui.with_layout(
                                                                Layout::right_to_left(Align::Center),
                                                                |ui| {
                                                                    if ui.small_button("Use").clicked()
                                                                    {
                                                                        self.model.prompt =
                                                                            r.prompt.clone();
                                                                    }
                                                                    ui.label(
                                                                        RichText::new(format!(
                                                                            "{} • {}",
                                                                            r.duration, r.model
                                                                        ))
                                                                        .size(11.0)
                                                                        .color(p.text_muted),
                                                                    );
                                                                },
                                                            );
                                                        });
                                                    });
                                                ui.add_space(4.0);
                                            }
                                        }
                                    });
                            }
                        }
                    });

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "DeskPilot AI {APP_VERSION} • takeover_on_input=hotkey_only • shell_confirm=never • uia_enabled=false"
                            ))
                            .size(11.0)
                            .color(p.text_muted),
                        );
                    });
                });
            });

        self.render_api_keys_modal(ctx, &p);
        self.render_skills_modal(ctx, &p);

        // Poll live Teach recorder click count and auto-finish if 15 min / 400 events reached.
        let mut teach_auto_finish = false;
        if let Some(rec) = &self.teach_recorder {
            self.model.teach_clicks = rec.clicks();
            if rec.is_full() {
                teach_auto_finish = true;
            }
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if teach_auto_finish {
            self.model.push_log(
                LogKind::System,
                "TEACH: Reached limit (15 minutes or 400 events) — drafting skill now.",
            );
            self.finish_teach(ctx);
        }

        let pill_actions = self.render_floating_pill(ctx, &p);
        if pill_actions.stop {
            self.stop_task_with_source(ctx, "Pill Stop button");
        }
        if pill_actions.toggle_mute {
            self.handle_toggle_mute();
        }
        if pill_actions.toggle_repeat {
            if self.model.pill_repeat_clicked().is_some() {
                run_now = true;
            }
        }
        if pill_actions.teach_start {
            self.start_teach();
        }
        if pill_actions.teach_done {
            self.finish_teach(ctx);
        }
        if pill_actions.teach_pause {
            self.toggle_teach_pause();
        }
        if pill_actions.teach_cancel {
            self.cancel_teach();
        }

        if recheck_health {
            self.trigger_health_check(ctx);
        }
        if apply_model {
            self.apply_selected_model(ctx);
        }
        if run_now {
            self.start_task(ctx);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.cancel_teach();
        self.stop_task();
        if let Some(mut wd) = self.watchdog.take() {
            wd.stop();
        }
        self.pill_exclusion.sync(false);
        self.model.save_state();
    }
}
