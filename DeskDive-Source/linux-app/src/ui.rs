//! DeskPilot AI Stage 3 unified window (0.7.0 layout in egui/eframe).
use crate::{
    engine::{self, ActiveRun, EngineEvent, RunPace},
    front,
    model::{
        APP_VERSION, AppModel, BottomTab, HIGH_END_MODELS, HealthLevel, LogKind, QUICK_MODELS,
        RepeatNextAction, RunMode, VOICE_SESSION,
    },
    pill::{self, PILL_WINDOW_TITLE, PillActions, PillExclusion},
    sound::Player,
    teach::{TeachRecorder, TeachState},
    theme::{self, Palette},
    voice::{
        LiveVoiceOp, SpeechChoice, VoiceTransition, draw_mic_level_meter,
        transition_to_text_only, transition_to_voice,
    },
    watchdog::{EmergencyWatchdog, StopTrigger},
};
use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use deskpilot_app_core::{
    catalog,
    repeat::{REPEAT_CHOICES, WAIT_CHOICES},
    speed,
    state::{MAX_NOTE, MAX_SKILLS},
};
use std::time::{Duration, Instant};
use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Stroke, TextEdit,
    Vec2,
};
use std::sync::mpsc;

mod flow;
mod panels;
#[cfg(test)]
mod picture;
mod plan;
mod tools;
mod tour;

pub struct DeskPilotApp {
    model: AppModel,
    tx: mpsc::Sender<EngineEvent>,
    rx: mpsc::Receiver<EngineEvent>,
    active_run: Option<ActiveRun>,
    watchdog: Option<EmergencyWatchdog>,
    watchdog_started: Instant,
    teach_recorder: Option<TeachRecorder>,
    teach_describe_cancel: Option<Arc<AtomicBool>>,
    tools: tools::Tools,
    pill_exclusion: PillExclusion,
    theme_applied: Option<bool>,
    startup_health_sent: bool,
    /// Our main window, to be shown again when the task is over.
    return_to: Option<u32>,
    sounds: Player,
    /// Shift+Space wants to start this once Shift is up, or at the latest then.
    start_when_shift_is_up: Option<(String, Instant)>,
    card_hovered: bool,
    /// When something was last typed into a task box.
    typed_at: Option<Instant>,
    /// When the screen was last kept from going dark.
    woken: Option<Instant>,
    /// The picture of a run that is shown: which one, and the picture itself.
    replay_shown: Option<(std::path::PathBuf, Option<egui::TextureHandle>)>,
    replay_at: usize,
    /// It plays, and shows the next picture at this time.
    replay_plays: Option<Instant>,
    /// Where the pill was before it made room for its card at the lower edge of the screen.
    pill_lifted: Option<f32>,
    pill_height: f32,
    /// What tests started instead of a real engine: the task, spoken or not, and its other end.
    #[cfg(test)]
    launched: Vec<(String, bool, engine::FakeRun)>,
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
        if let Some(problem) = engine::key_file_problem() {
            model.push_log(LogKind::Error, problem);
        }
        model.refresh_voice_availability();
        let (tx, rx) = mpsc::channel();
        let facts = model.facts(&engine::config_text());
        model.journal.write("PROGRAM", "==== DeskPilot started ====");
        for fact in facts {
            model.journal.write("PROGRAM", &fact);
        }
        let folder = model.state_path.parent().map(Into::into).unwrap_or_default();
        let say = std::sync::Mutex::new(tx.clone());
        let sounds = Player::start(folder, Arc::new(move |text| {
            let _ = say.lock().map(|tx| tx.send(EngineEvent::Note("SOUND", text)));
        }));
        Self {
            model,
            tx,
            rx,
            active_run: None,
            watchdog: None,
            watchdog_started: Instant::now(),
            teach_recorder: None,
            teach_describe_cancel: None,
            tools: tools::Tools::default(),
            pill_exclusion: PillExclusion::default(),
            theme_applied: None,
            startup_health_sent: false,
            return_to: None,
            sounds,
            start_when_shift_is_up: None,
            card_hovered: false,
            typed_at: None,
            woken: None,
            replay_shown: None,
            replay_at: 1,
            replay_plays: None,
            pill_lifted: None,
            pill_height: 48.0,
            #[cfg(test)]
            launched: Vec::new(),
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
        // If it lost the screen, or could not reach it, try again every few seconds. Without it
        // Escape does nothing.
        if let Some(wd) = &self.watchdog
            && (!wd.is_dead() || self.watchdog_started.elapsed() < Duration::from_secs(5))
        {
            return;
        }
        self.watchdog_started = Instant::now();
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
        // Save the chosen model first. Without that the task would run with another one.
        if !self.choose_model() {
            return;
        }
        let mut raw_prompt = self.model.prompt.trim().to_owned();
        if crate::activity::same_again(&raw_prompt)
            && let Some(last) = self.model.state.prompts.first().cloned()
        {
            self.model.push_log(LogKind::System, "Doing the last task again.");
            self.model.prompt.clone_from(&last);
            raw_prompt = last;
        }
        // Only for the task that goes on, and for all its rounds.
        self.model.handover = std::mem::take(&mut self.model.next_handover);
        let round_prompt = match self.model.plan_run(&raw_prompt) {
            Ok(p) => p,
            Err(e) => {
                self.model.push_log(LogKind::Error, e);
                return;
            }
        };
        self.prepare_stop_keys();
        self.model.begin_run(&raw_prompt);
        self.launch_engine_session(round_prompt, ctx);
    }

    fn choose_model(&mut self) -> bool {
        match engine::apply_provider_model(&self.model.provider_id, &self.model.model_slug) {
            Ok(_) => true,
            Err(e) => {
                self.model.push_log(
                    LogKind::Error,
                    format!("Not started, because the chosen model could not be saved: {e}"),
                );
                false
            }
        }
    }

    fn prepare_stop_keys(&mut self) {
        if let Some(wd) = &self.watchdog {
            wd.clear_trigger();
        }
        if !self.watchdog_armed() {
            self.model.push_log(
                LogKind::Error,
                "The Escape stop key is not working right now. Use a Stop button to stop this run.",
            );
        }
    }

    fn start_voice_session(&mut self, ctx: &egui::Context) {
        if self.model.is_running_or_waiting() || self.model.is_teaching() {
            return;
        }
        self.model.refresh_voice_availability();
        if !self.model.voice_availability.ready {
            // In the console alone nobody sees it, and the button seems to do nothing.
            let why = self.model.voice_availability.summary.clone();
            self.model.push_log(LogKind::Warn, format!("VOICE: {why}"));
            self.model.show_card("VOICE CANNOT START", &why, crate::activity::Tone::Warn, false, 30);
            self.model.status_text = "VOICE NOT READY".into();
            return;
        }
        if !self.choose_model() {
            return;
        }
        self.prepare_stop_keys();
        self.model.handover.clear();
        self.model.next_handover.clear();
        self.model.run_mode = RunMode::VoiceMode;
        self.model.pending_text_only = false;
        self.model.pending_voice_after_stop = false;
        self.model.stop_requested = false;
        self.model.stop_source.clear();
        self.model.begin_run(VOICE_SESSION);
        self.model.status_text = "LISTENING".into();
        self.launch_engine_session(String::new(), ctx);
    }

    fn handle_voice_mode_click(&mut self, ctx: &egui::Context) {
        if self.model.is_teaching() {
            self.model
                .push_log(LogKind::System, "Finish or cancel Teach before switching to Voice Mode.");
            return;
        }
        if self.model.repeat_waiting_until.is_some() {
            // Between two rounds nothing is running that could report its end.
            self.model.end_repeat_series("switched to Voice Mode");
            self.model.status_text = "STOPPED".into();
        }
        let active = self.model.is_running_or_waiting() || self.active_run.is_some();
        let currently_voice = self.model.run_mode == RunMode::VoiceMode;
        match transition_to_voice(active, currently_voice, self.model.pending_text_only) {
            // Changes the mode only if listening can start. Otherwise typed tasks would not run.
            VoiceTransition::SwitchIdle { .. } => self.start_voice_session(ctx),
            VoiceTransition::GracefulStopThenVoice => {
                self.model.pending_voice_after_stop = true;
                // No further rounds, even if this one is just finishing.
                self.model.stop_requested = true;
                self.model.push_log(
                    LogKind::System,
                    "VOICE: Stopping the current typed task gracefully, then starting Voice Mode...",
                );
                self.model.status_text = "SWITCHING TO VOICE...".into();
                // Ordinary graceful stop (not emergency). The run stays, so that Stop and Escape
                // can still force it.
                if let Some(run) = &self.active_run {
                    run.stop();
                }
            }
            VoiceTransition::ResumeVoiceListening => self.listen_again(),
            VoiceTransition::TextOnlyGraceful | VoiceTransition::Noop => {}
        }
    }

    fn listen_again(&mut self) {
        self.model.pending_text_only = false;
        self.model.muted = false;
        if let Some(run) = &self.active_run {
            run.send_voice_op(LiveVoiceOp::VoiceAgain);
        }
        self.model.push_log(LogKind::System, "VOICE: Listening again.");
    }

    fn handle_text_only_click(&mut self) {
        if self.model.pending_voice_after_stop {
            // Changed their mind while the typed task was still stopping.
            self.model.pending_voice_after_stop = false;
            self.model.status_text = "STOPPING...".into();
            self.model
                .push_log(LogKind::System, "VOICE: Staying in Text Only.");
            return;
        }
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
                // Not "muted": the next spoken session must be able to hear again.
                self.model.pending_text_only = true;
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
        if self.model.pending_text_only {
            // The microphone shows as off, so a click on it means "on".
            self.listen_again();
            return;
        }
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
        let problem = rec.last_error();
        let steps = rec.finish();
        if let Some(problem) = &problem {
            self.model
                .push_log(LogKind::Error, format!("TEACH: {problem}"));
        }
        if steps.is_empty() {
            self.model.teach_state = TeachState::Off;
            self.model.status_text = "AGENT READY".into();
            if problem.is_none() {
                self.model.push_log(
                    LogKind::System,
                    "TEACH: No actions were recorded. Try clicking through the task outside DeskPilot.",
                );
            }
            return;
        }
        // The write-up uses the saved model, so save the one that is shown.
        if !self.choose_model() {
            self.model.teach_state = TeachState::Off;
            self.model.status_text = "AGENT READY".into();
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
        self.hush();
        for fact in self.model.facts(&engine::config_text()).into_iter().skip(2) {
            self.model.journal.write("RUN", &fact);
        }
        // The person sees their own words in the lists, without this.
        let mut prompt = prompt;
        prompt.push_str(&self.model.handover);
        let notes = self.model.notes_for(&prompt);
        let voice = self.model.run_mode == RunMode::VoiceMode;
        let list = self.model.model_list_path();
        let mut run_pace =
            RunPace::new(self.model.speed, &self.model.provider_id, &self.model.model_slug, &list);
        run_pace.extras = self.model.extras.clone();
        self.model.replay = engine::config_folder()
            .filter(|_| self.model.record_replays)
            .map(|dir| crate::replay::new_folder(&dir.join("replays")));
        run_pace.replay = self.model.replay.clone();
        run_pace.stronger =
            crate::model::stronger_for(&self.model.stronger, &self.model.provider_id, &self.model.model_slug);
        run_pace.backup =
            crate::model::stronger_for(&self.model.backup, &self.model.provider_id, &self.model.model_slug);
        run_pace.names = self.model.names();
        run_pace.learned = self.model.remembers().then(|| self.model.learned().file().to_owned());
        // For the next run. This one uses the list that is there.
        engine::spawn_model_list(list, engine::WEEK, self.tx.clone(), ctx.clone());
        let level = match &*run_pace.effort {
            "" => "the model decides",
            "none" => "off",
            level => level,
        };
        let label = speed::speed(self.model.speed).label;
        if self.model.repeat_rounds == 0 || self.model.repeat_round <= 1 {
            self.model
                .push_log(LogKind::Info, format!("Thinking level: {level} (Speed: {label})."));
        }
        #[cfg(test)]
        {
            let _ = (&notes, ctx, run_pace);
            let (run, fake) = ActiveRun::fake();
            self.active_run = Some(run);
            self.launched.push((prompt, voice, fake));
        }
        #[cfg(not(test))]
        match ActiveRun::start(
            prompt,
            notes,
            voice,
            self.model.speech_choice,
            run_pace,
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

    fn stop_task_with_source(&mut self, ctx: &egui::Context, source: &str) {
        if !self.model.is_running_or_waiting() && self.active_run.is_none() {
            return;
        }
        self.model.stop_requested = true;
        self.model.stop_source = source.to_owned();
        // Stop means stop: no microphone afterwards.
        self.model.pending_voice_after_stop = false;
        self.model.push_log(
            LogKind::System,
            format!("■ Stop ({source}). Letting go of the mouse and the keyboard..."),
        );
        self.hush();
        if let Some(run) = &self.active_run {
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
                EngineEvent::WatchdogStop(key) => self.key(key, ctx),
                EngineEvent::ForceStopped(source) => {
                    self.model.push_log(
                        LogKind::System,
                        format!("■ Emergency stop 250 ms fallback triggered ({source})."),
                    );
                    self.end_run(
                        ctx,
                        "stopped",
                        &format!("Force-stopped via {source} (250 ms fallback)"),
                        true,
                    );
                }
                EngineEvent::MicLevel(level) => {
                    self.model.mic_level = if self.model.mic_off() { 0.0 } else { level };
                }
                // Cancelled while the answer was already on its way.
                EngineEvent::TeachDraft { .. } | EngineEvent::TeachError(_)
                    if self.model.teach_state != TeachState::Writing => {}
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
                    self.end_run(ctx, &result, &summary, false)
                }
                other => self.engine_event(other, ctx),
            }
        }
    }

    /// The one place where a run ends, whether the engine reported it or was given up on.
    fn end_run(&mut self, ctx: &egui::Context, result: &str, summary: &str, forced: bool) {
        if let Some(run) = self.active_run.take() {
            self.return_to = self.return_to.or(run.back_to());
        }
        self.model.mic_level = 0.0;
        let switch_to_voice = std::mem::take(&mut self.model.pending_voice_after_stop);
        let stopped = forced
            || self
                .watchdog
                .as_ref()
                .is_some_and(|w| w.trigger() != StopTrigger::None);
        let armed = self.watchdog_armed();
        self.model.flush();
        self.count_run();
        // The answer was there. Only our own check whether everything is done was cut short.
        let result = if result == "stopped" && self.model.rechecking && !forced && self.model.repeat_rounds == 0 {
            "completed"
        } else {
            result
        };
        self.quiet_end(result);
        let next = self
            .model
            .finish_run_with_repeat(result, summary, stopped, armed);
        if let Some(dir) = engine::config_folder() {
            self.model.clean_replays(&dir.join("replays"));
        }
        // Only now: the history entry above says whether this was a spoken session.
        if std::mem::take(&mut self.model.pending_text_only) {
            self.model.run_mode = RunMode::TextOnly;
        }
        match next {
            RepeatNextAction::Wait(secs) => self.model.push_log(
                LogKind::System,
                format!("Next repeat round in {secs}s (stop keys remain armed)..."),
            ),
            RepeatNextAction::Done(_) if switch_to_voice => self.start_voice_session(ctx),
            RepeatNextAction::Done(_) => {}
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
        let mut chosen = false;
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
                    // What works without a key comes first, once it was found.
                    let found = self.model.found.clone();
                    let first = |s: &&catalog::Service| s.keyless() && found.ready(s, &HashMap::new());
                    let services = catalog::SERVICES.iter();
                    for svc in services.clone().filter(first).chain(services.filter(|s| !first(s))) {
                        let saved = self.model.key_saved.get(svc.id).copied().unwrap_or(false);
                        if svc.keyless() {
                            Self::card_frame(p).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(svc.label).strong().size(13.0).color(p.text_primary));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let ready = self.model.found.ready(svc, &self.model.key_saved);
                                        let col = if ready { p.ok } else { p.text_muted };
                                        ui.label(RichText::new(self.model.found.state(svc)).size(11.5).strong().color(col));
                                    });
                                });
                                chosen |= self.keyless(ui, svc, p);
                            });
                            ui.add_space(6.0);
                            continue;
                        }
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
        self.model.show_api_keys = open && !chosen;
        if chosen {
            self.apply_selected_model(ctx);
        }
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
                if !self.model.skills_note.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(&self.model.skills_note).size(12.0).strong().color(p.accent));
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
                            self.import_button(ui, ctx);
                        });
                    });
                    ui.add_space(6.0);

                    let mut remove_idx: Option<usize> = None;
                    let mut export_idx: Option<usize> = None;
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
                                    if ui.button("Export").on_hover_text("Save as a SKILL.md file").clicked() {
                                        export_idx = Some(idx);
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
                    } else if let Some(i) = export_idx {
                        self.export_skill(i, ctx);
                    }

                    ui.add_space(12.0);
                    self.skill_file_list(ui, p);

                    ui.add_space(12.0);
                    ui.label(RichText::new("Names You Say").strong().size(13.0).color(p.text_primary));
                    ui.label(
                        RichText::new("People, places and websites that speech recognition gets wrong, with commas between them. When DeskPilot hears something very similar, it writes the name from here. They stay on this computer.")
                            .size(12.0)
                            .color(p.text_muted),
                    );
                    ui.add(
                        TextEdit::multiline(&mut self.model.draft_names)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .char_limit(4000)
                            .hint_text("Drudge Report, Nauvoo, Brigham Young"),
                    );

                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Remembered Tasks").strong().size(13.0).color(p.text_primary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let any = !self.model.draft_ways.is_empty();
                            if ui.add_enabled(any, egui::Button::new("Forget All")).clicked() {
                                let all = std::mem::take(&mut self.model.draft_ways);
                                self.model.forgotten.extend(all.into_iter().map(|way| way.task));
                            }
                        });
                    });
                    ui.label(
                        RichText::new(
                            "When a task of several steps is done, the AI notes the quickest way to do it again. The note stays on this computer and goes to the AI only with the same or a very similar task. It also notes how to get on with a website that did not work as expected, and gets that on the next visit.",
                        )
                        .size(12.0)
                        .color(p.text_muted),
                    );
                    ui.checkbox(&mut self.model.draft_remember, "Remember how tasks were done and how websites work");
                    ui.add_space(6.0);
                    if self.model.draft_ways.is_empty() {
                        ui.label(RichText::new("Nothing remembered yet.").size(12.0).color(p.text_muted));
                    }
                    let mut forget: Option<usize> = None;
                    for (i, way) in self.model.draft_ways.iter().enumerate() {
                        Self::card_frame(p).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                    if ui.button("Forget").clicked() {
                                        forget = Some(i);
                                    }
                                    ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&way.task).strong().color(p.text_primary),
                                            )
                                            .wrap(),
                                        );
                                    });
                                });
                            });
                            let how = if way.site.is_empty() {
                                way.how.clone()
                            } else {
                                format!("• {}", way.how.replace('\n', "\n• "))
                            };
                            ui.label(RichText::new(how).size(12.0).color(p.text_muted));
                        });
                        ui.add_space(6.0);
                    }
                    if let Some(i) = forget {
                        let way = self.model.draft_ways.remove(i);
                        self.model.forgotten.insert(way.task);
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

}

impl eframe::App for DeskPilotApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.draw(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.close();
        crate::whisper::stop();
    }
}

impl DeskPilotApp {
    fn draw(&mut self, ctx: &egui::Context) {
        if self.theme_applied != Some(self.model.light_mode) {
            theme::apply(ctx, self.model.light_mode);
            self.theme_applied = Some(self.model.light_mode);
        }
        self.ensure_watchdog(ctx);
        if !self.startup_health_sent {
            self.startup_health_sent = true;
            self.trigger_health_check(ctx);
            engine::spawn_model_list(self.model.model_list_path(), engine::HOUR, self.tx.clone(), ctx.clone());
            engine::spawn_found(self.tx.clone(), ctx.clone());
        }
        self.drain_events(ctx);
        self.start_waiting_task(ctx);
        self.clock(ctx);
        self.stay_awake();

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

        // The window comes back once everything is over, not between two rounds of Repeat.
        if self.active_run.is_none()
            && !self.model.is_running_or_waiting()
            && let Some(window) = self.return_to.take()
        {
            front::come_back(window);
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
                            if ui.button("Tour").on_hover_text("The tutorial").clicked() {
                                self.model.tour_open = true;
                            }
                            let keys = ui.button("API Keys");
                            self.spot("keys", keys.rect);
                            if keys.clicked() {
                                self.model.key_saved = engine::refresh_key_status();
                                self.model.key_notice =
                                    engine::key_file_problem().unwrap_or_default();
                                self.model.show_api_keys = true;
                                engine::spawn_found(self.tx.clone(), ctx.clone());
                            }
                            let sk_count = self.model.skills_badge_count();
                            let sk_label = if sk_count > 0 {
                                format!("Memory & Skills ({sk_count})")
                            } else {
                                "Memory & Skills".into()
                            };
                            let skills = ui.button(sk_label);
                            self.spot("skills", skills.rect);
                            if skills.clicked() {
                                self.model.open_skills_modal();
                            }
                            self.schedule_button(ui);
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
                            let models_at = egui::ComboBox::from_id_salt("model_combo")
                                .width(320.0)
                                .selected_text(&self.model.model_slug)
                                .show_ui(ui, |ui| {
                                    for (slug, note) in models {
                                        let line = format!("{slug}  —  {note}");
                                        if ui.selectable_label(self.model.model_slug == slug, line).clicked() {
                                            self.model.model_slug = slug;
                                        }
                                    }
                                });
                            self.spot("model", models_at.response.rect);

                            if ui.button("Apply Model").clicked() {
                                apply_model = true;
                            }
                        });

                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Speed:").size(11.5).color(p.text_muted));
                            let now = speed::speed(self.model.speed);
                            let speed_at = egui::ComboBox::from_id_salt("speed_combo")
                                .width(260.0)
                                .selected_text(now.label)
                                .show_ui(ui, |ui| {
                                    for s in &speed::SPEEDS {
                                        let item = ui.selectable_label(s.id == now.id, s.label);
                                        if item.on_hover_text(s.hint).clicked() {
                                            self.model.set_speed(s.id);
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(now.hint);
                            self.spot("speed", speed_at.rect);
                        });

                        ui.add_space(6.0);
                        self.click_options(ui, &p);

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
                                    RichText::new("Enter runs  •  Shift+Enter: new line")
                                        .size(11.0)
                                        .color(p.text_muted),
                                );
                                ui.menu_button("Earlier tasks", |ui| {
                                    if self.model.state.prompts.is_empty() {
                                        ui.label("No tasks yet.");
                                    }
                                    for task in self.model.state.prompts.clone() {
                                        let short = deskpilot_app_core::text::preview(&task, 70);
                                        if ui.button(short).on_hover_text(&task).clicked() {
                                            // With Ctrl it runs at once, as on Windows.
                                            run_now |= ui.input(|i| i.modifiers.command) && !self.model.running;
                                            self.model.prompt = task;
                                            ui.close_menu();
                                        }
                                    }
                                    if !self.model.state.prompts.is_empty() {
                                        ui.separator();
                                        if ui.button("Clear history").clicked() {
                                            self.model.state.prompts.clear();
                                            self.model.save_state();
                                            ui.close_menu();
                                        }
                                    }
                                });
                            });
                        });
                        ui.add_space(6.0);
                        let resp = ui.add(
                            TextEdit::multiline(&mut self.model.prompt)
                                .desired_rows(3)
                                .return_key(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter))
                                .desired_width(f32::INFINITY)
                                .hint_text("Describe what you want DeskPilot AI to do..."),
                        );
                        self.spot("task", resp.rect);
                        if resp.changed() {
                            self.typed_at = Some(Instant::now());
                        }
                        if resp.has_focus()
                            && ui.input(|i| !i.modifiers.shift && i.key_pressed(egui::Key::Enter))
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
                            ui.add_space(4.0);
                            ui.horizontal(|ui| match &*self.model.phase {
                                "paused" => {
                                    if ui.button("Resume").clicked() {
                                        self.resume();
                                    }
                                }
                                "running" => {
                                    if ui.button("Pause").clicked() {
                                        self.pause();
                                    }
                                }
                                _ => {}
                            });
                            ctx.request_repaint_after(std::time::Duration::from_millis(250));
                        }

                        ui.add_space(8.0);
                        // Presets row
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("PRESETS").size(10.5).strong().color(p.text_muted));
                            let presets = self.model.state.presets.clone();
                            let mut change = None;
                            for (n, (label, text)) in presets.into_iter().enumerate() {
                                let button = ui.button(&label).on_hover_text(&text);
                                button.context_menu(|ui| {
                                    if ui.add_enabled(!self.model.running, egui::Button::new("Run now")).clicked() {
                                        self.model.prompt.clone_from(&text);
                                        run_now = true;
                                        ui.close_menu();
                                    }
                                    if n > 0 && ui.button("Move left").clicked() {
                                        change = Some((n, true));
                                        ui.close_menu();
                                    }
                                    if ui.button("Remove").clicked() {
                                        change = Some((n, false));
                                        ui.close_menu();
                                    }
                                });
                                if n == 0 {
                                    self.spot("presets", button.rect);
                                }
                                if button.clicked() {
                                    run_now |= ui.input(|i| i.modifiers.command) && !self.model.running;
                                    self.model.prompt = text;
                                }
                            }
                            if let Some((n, left)) = change {
                                if left {
                                    self.model.state.presets.swap(n - 1, n);
                                } else {
                                    self.model.state.presets.remove(n);
                                }
                                self.model.save_state();
                            }
                            if ui.button("+ Save Prompt").clicked() {
                                if self.model.save_current_prompt_as_preset() {
                                    self.model.push_log(LogKind::Info, "Saved prompt preset.");
                                }
                            }
                            if ui.button("Edit Presets").on_hover_text("Rename, reorder, change or delete presets").clicked() {
                                self.edit_presets();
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
                                let repeat_at = egui::ComboBox::from_id_salt("repeat_combo")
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
                                self.spot("repeat", repeat_at.response.rect);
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
                                            .on_hover_text(choice.hint())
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
                                self.model.mic_off(),
                                if self.model.mic_off() {
                                    p.text_muted
                                } else {
                                    p.text_primary
                                },
                            );
                            if mic_resp
                                .on_hover_text(if self.model.mic_off() {
                                    "Microphone muted — click to unmute"
                                } else {
                                    "Microphone active — click to mute"
                                })
                                .clicked()
                            {
                                self.handle_toggle_mute();
                            }
                            draw_mic_level_meter(ui, self.model.mic_level, self.model.mic_off(), 48.0, 8.0);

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

                        ui.add_space(6.0);
                        self.comfort_options(ui, &p);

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
                            let voice_at = ui
                                .add(voice_btn)
                                .on_hover_text("Start listening (gracefully stops any typed task first)");
                            self.spot("voice", voice_at.rect);
                            if voice_at.clicked() {
                                self.handle_voice_mode_click(ctx);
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
                                let stop_at = ui.add_enabled(active_or_waiting, stop_btn);
                                self.spot("stop", stop_at.rect);
                                if stop_at.clicked() {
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
                                            let teach_at = ui
                                                .add(teach_btn)
                                                .on_hover_text("Demonstrate a task once so the AI drafts a reusable skill (typed chars never recorded; frames kept in RAM only)");
                                            self.spot("teach", teach_at.rect);
                                            if teach_at.clicked() {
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
                                                RichText::new("✔ Done")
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

                    // === WHAT HAPPENS: activity, history and console ===
                    self.bottom_card(ui, &p, &mut recheck_health);

                    ui.add_space(12.0);
                    self.tools_card(ui, &p);
                    self.draw_pointer(ui, &p);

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
        self.render_schedule(ctx, &p);
        self.render_scores(ctx, &p);
        self.render_tools(ctx, &p);
        self.render_tour(ctx, &p);
        run_now |= self.render_run(ctx, &p);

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
        self.pill_actions(pill_actions, ctx);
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

    fn close(&mut self) {
        if self.model.is_teaching() {
            self.cancel_teach();
        }
        // The program must not end while the AI still holds a key or mouse button down.
        if let Some(run) = self.active_run.take() {
            run.stop_and_wait(Duration::from_millis(1500));
        }
        // Takes a moment, so only now: nothing moves the mouse any more.
        self.end_film();
        if self.model.running {
            let _ = self.model.finish_run_with_repeat(
                "stopped",
                "DeskPilot was closed while this was running",
                true,
                false,
            );
        }
        if let Some(mut wd) = self.watchdog.take() {
            wd.stop();
        }
        self.pill_exclusion.sync(false);
        self.model.save_state();
        self.model.journal.write("PROGRAM", "==== DeskPilot closed normally ====");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CardKind;
    use deskpilot_app_core::{schedule::{Moment, Planned}, skill_files::{self, SkillFile}};
    use std::sync::MutexGuard;

    /// A window without a screen, engine or microphone, and with its own empty settings.
    struct Test {
        app: DeskPilotApp,
        ctx: egui::Context,
        dir: tempfile::TempDir,
        _config: MutexGuard<'static, ()>,
    }

    impl Test {
        fn new() -> Self {
            let config = engine::CONFIG.lock().unwrap_or_else(|e| e.into_inner());
            let dir = tempfile::tempdir().unwrap();
            let ctx = egui::Context::default();
            let mut app = DeskPilotApp::new(dir.path().join("gui-state.json"));
            app.startup_health_sent = true;
            app.model.fake_voice = Some(true);
            app.model.muted = false;
            app.ensure_watchdog(&ctx);
            // On Linux it first connects to the screen (xvfb-run gives the tests one). A person never
            // starts a task that soon.
            let until = Instant::now() + Duration::from_secs(3);
            while !app.watchdog_armed() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            Self {
                app,
                ctx,
                dir,
                _config: config,
            }
        }
        fn run(&mut self, task: &str) {
            self.app.model.prompt = task.into();
            self.app.start_task(&self.ctx);
        }
        fn voice(&mut self) {
            self.app.handle_voice_mode_click(&self.ctx);
        }
        fn stop(&mut self) {
            self.app.stop_task_with_source(&self.ctx, "Escape key");
        }
        /// The newest run reports its end, as the engine does.
        fn finish(&mut self, result: &str) {
            let (_, _, fake) = self.app.launched.last().unwrap();
            if fake.end.finish() {
                let _ = self.app.tx.send(EngineEvent::Finished {
                    result: result.into(),
                    summary: "done".into(),
                });
            }
            self.app.drain_events(&self.ctx);
        }
        fn send(&mut self, event: EngineEvent) {
            let _ = self.app.tx.send(event);
            self.app.drain_events(&self.ctx);
        }
        fn state(&mut self, state: &str) {
            self.send(EngineEvent::State { state: state.into(), pause: None });
        }
        /// The engine paused for this reason.
        fn pause(&mut self, cause: &str) {
            let pause = (!cause.is_empty()).then(|| cause.into());
            self.send(EngineEvent::State { state: "paused".into(), pause });
        }
        fn log(&self) -> String {
            self.app.model.journal.lines().join("\n")
        }
        /// Commands reach the engine by way of a short thread.
        fn next_op(&mut self) -> Option<LiveVoiceOp> {
            for _ in 0..200 {
                if let Some(op) = self.ops().into_iter().next() {
                    return Some(op);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            None
        }
        fn wait_for_force(&mut self) {
            std::thread::sleep(Duration::from_millis(450));
            self.app.drain_events(&self.ctx);
        }
        /// For each start: was it a spoken session?
        fn started(&self) -> Vec<bool> {
            self.app.launched.iter().map(|l| l.1).collect()
        }
        fn results(&self) -> Vec<&str> {
            let runs = &self.app.model.state.runs;
            runs.iter().map(|r| r.result.as_str()).collect()
        }
        fn ops(&mut self) -> Vec<LiveVoiceOp> {
            let ops = &mut self.app.launched.last_mut().unwrap().2.ops;
            std::iter::from_fn(|| ops.try_recv().ok()).collect()
        }
        /// As if our window had stepped aside when the newest run started.
        fn stepped_aside(&self) {
            let (_, _, fake) = self.app.launched.last().unwrap();
            fake.back_to.store(7, Ordering::Release);
        }
        fn draw(&mut self) {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(1180.0, 820.0),
                )),
                ..Default::default()
            };
            let ctx = self.ctx.clone();
            let out = ctx.run(input, |ctx| self.app.draw(ctx));
            assert!(!out.shapes.is_empty());
        }
    }

    /// Not a check by itself: somebody has to look at the pictures.
    #[test]
    #[ignore = "writes pictures of the window into the folder DESKPILOT_PICTURES"]
    fn pictures() {
        let folder = std::path::PathBuf::from(std::env::var("DESKPILOT_PICTURES").unwrap());
        let mut t = Test::new();
        let step = |label: &str, result: &str| {
            EngineEvent::Step(serde_json::json!({"action":"click","label":label,"clicks":1,"result":result,"thinking_ms":1400,"acting_ms":300}))
        };
        t.app.model.speech_choice = crate::voice::SpeechChoice::Online;
        t.run("Open the report and tell me the total");
        t.state("running");
        t.send(step("Reports", "verified"));
        t.send(EngineEvent::Note("CLICK", "The AI wanted \"Next\", but there is \"Back\" at that place.".into()));
        t.send(step("Back", "unverified"));
        t.send(step("Quarter 4", "failed"));
        t.send(EngineEvent::Answer("The total is 4,210 dollars.\nTASK_COMPLETE".into()));
        t.finish("completed");
        t.app.model.state.runs[0].clicks = Some(3);
        let replay = t.dir.path().join("replay");
        std::fs::create_dir(&replay).unwrap();
        for n in 1..=12 {
            let shade: Vec<u8> = (0..1280 * 720).flat_map(|i| [(i / 5120) as u8, 90, (n * 20) as u8]).collect();
            let jpeg = crate::teach::encode_frame_jpeg(&shade, 1280, 720, Some((400, 300))).unwrap();
            std::fs::write(crate::replay::picture(&replay, n), jpeg).unwrap();
        }
        t.app.model.state.runs[0].replay = replay.display().to_string();
        t.app.model.state.runs[0].frames = 12;
        t.app.model.state.runs[0].steps = vec!["click \"Reports\" -> verified".into(); 9];
        t.app.model.state.runs[0].landed = Some(2);
        t.app.model.state.runs[0].cost = Some(0.013);
        t.app.model.show_hud = false;
        let mut size = [1000, 1180];
        let ctx = t.ctx.clone();
        let mut painter = picture::Painter::default();
        let mut shoot = |t: &mut Test, name: &str, size: [usize; 2]| {
            for (n, last) in [false, false, false, true].into_iter().enumerate() {
                let screen = Vec2::new(size[0] as f32, size[1] as f32);
                let input = egui::RawInput {
                    time: Some(n as f64),
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, screen)),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| t.app.draw(ctx));
                painter.learn(&out.textures_delta);
                if last {
                    painter.save(&ctx, out, size, &folder.join(format!("{name}.jpg")));
                }
            }
        };
        for light in [false, true] {
            t.app.model.light_mode = light;
            let look = if light { "light" } else { "dark" };
            for tab in [BottomTab::Activity, BottomTab::Console, BottomTab::History] {
                t.app.model.tour_open = false;
                t.app.model.active_tab = tab;
                shoot(&mut t, &format!("{look}-{tab:?}"), size);
            }
            for wide in [720, 800, 960] {
                shoot(&mut t, &format!("{look}-wide-{wide}"), [wide, 900]);
            }
            size = [960, 720];
            for (name, page) in [("tour", 3), ("tour-voice", 6)] {
                t.app.model.tour_open = true;
                t.app.model.tour_page = page;
                shoot(&mut t, &format!("{look}-{name}"), size);
            }
            t.app.model.tour_open = false;
            t.app.model.show_scores = true;
            shoot(&mut t, &format!("{look}-scores"), size);
            t.app.model.show_scores = false;
            let now = Moment::new("2026-12-28", "07:00:00").unwrap();
            t.app.model.planned = vec![
                Planned::new("Do my morning setup", "8:00 am", [true, true, true, true, true, false, false], &now).unwrap(),
                Planned::new("Open the weather page and tell me whether it will rain today", "17:30", [true; 7], &now).unwrap(),
            ];
            t.app.model.show_schedule = true;
            shoot(&mut t, &format!("{look}-schedule"), size);
            t.app.model.show_schedule = false;
            t.app.model.found = crate::found::Found { codex: true, ollama: true, models: vec!["qwen3-vl:8b".into()], claude: true };
            t.app.model.show_api_keys = true;
            shoot(&mut t, &format!("{look}-keys"), size);
            t.app.model.show_api_keys = false;
            t.app.model.open_skills_modal();
            t.app.model.draft_skills = vec![("morning setup".into(), "Open the mail and the calendar.".into())];
            t.app.model.skill_files = vec![
                SkillFile { name: "weekly report".into(), description: "Writes the report".into(), ..Default::default() },
                SkillFile { folder: "old".into(), problem: "It has no name.".into(), ..Default::default() },
            ];
            shoot(&mut t, &format!("{look}-skills"), size);
            t.app.model.show_skills = false;
            t.app.model.history_open = Some(0);
            shoot(&mut t, &format!("{look}-run"), size);
            t.app.model.history_open = None;
            size = [1000, 1180];
        }
        // The pill in its different states, one under the other.
        let card = crate::model::Card {
            title: "REPLY".into(),
            text: "The total is 4,210 dollars. It is in the last line of the report for quarter 4.".into(),
            tone: crate::activity::Tone::Ok,
            kind: crate::model::CardKind::Plain,
            until: None,
        };
        for light in [false, true] {
            let ctx = egui::Context::default();
            let mut painter = picture::Painter::default();
            theme::apply(&ctx, light);
            let p = Palette::for_mode(light);
            for round in 0..2 {
                let size = [480, 1000];
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(480.0, 1000.0))),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().frame(Frame::new().fill(p.bg)).show(ctx, |ui| {
                        let mut y = 4.0;
                        for (n, status) in ["Ready", "Typed", "Working", "Paused", "Listening", "Muted", "Confirm?", "Watching"].iter().enumerate() {
                            let view = pill::PillView {
                                status,
                                dot: p.ok,
                                repeating: n == 2,
                                muted: n == 5,
                                mic_level: 0.6,
                                busy: (2..7).contains(&n),
                                paused: n == 3,
                                voice: n == 4 || n == 5,
                                can_edit: n == 2 || n == 3,
                                teach: if n == 7 { TeachState::Watching } else { TeachState::Off },
                                entry_open: n == 1,
                                card: (n == 3).then_some(&card),
                                confirm: (n == 6).then_some("Click \"Delete\" in Files"),
                            };
                            let at = egui::Rect::from_min_size(egui::pos2(4.0, y), Vec2::new(pill::PILL_WIDTH, view.height()));
                            y += view.height() + 10.0;
                            ui.scope_builder(egui::UiBuilder::new().max_rect(at).id_salt(n), |ui| {
                                pill::render_pill_ui(ui, &p, &view, &mut "Open the report".to_owned(), false);
                            });
                        }
                    });
                });
                painter.learn(&out.textures_delta);
                if round == 1 {
                    let file = folder.join(if light { "pill-light.jpg" } else { "pill-dark.jpg" });
                    painter.save(&ctx, out, size, &file);
                }
            }
        }
    }

    #[test]
    fn a_forced_stop_leaves_one_entry_and_never_touches_the_next_run() {
        let mut t = Test::new();
        t.run("first");
        t.stop();
        t.stop();
        t.wait_for_force();
        assert_eq!(t.results(), ["stopped"]);
        assert!(!t.app.model.running && t.app.active_run.is_none());

        t.run("second");
        // The first engine wakes up late.
        assert!(!t.app.launched[0].2.end.finish());
        t.app.drain_events(&t.ctx);
        assert!(t.app.model.running && t.app.active_run.is_some());
        assert!(!*t.app.launched[1].2.cancel.borrow());
        t.finish("completed");
        assert_eq!(t.results(), ["completed", "stopped"]);
    }

    #[test]
    fn a_quick_engine_reports_its_own_stop_once() {
        let mut t = Test::new();
        t.run("task");
        t.stop();
        assert!(*t.app.launched[0].2.cancel.borrow());
        t.finish("stopped");
        t.wait_for_force();
        assert_eq!(t.results(), ["stopped"]);
        assert_eq!(t.app.model.status_text, "STOPPED");
    }

    #[test]
    fn voice_mode_stops_a_typed_task_first_and_then_listens() {
        let mut t = Test::new();
        t.run("task");
        t.voice();
        assert!(*t.app.launched[0].2.cancel.borrow());
        assert_eq!(t.started(), [false], "not before the task has ended");
        t.finish("stopped");
        assert_eq!(t.started(), [false, true]);
        assert_eq!(t.app.model.run_mode, RunMode::VoiceMode);
    }

    #[test]
    fn stopping_during_the_switch_leaves_the_microphone_off() {
        for forced in [false, true] {
            let mut t = Test::new();
            t.run("task");
            t.voice();
            t.stop();
            if forced {
                t.wait_for_force();
            } else {
                t.finish("stopped");
            }
            assert_eq!(t.started(), [false], "forced: {forced}");
            assert_eq!(t.app.model.run_mode, RunMode::TextOnly);
            assert_eq!(t.results(), ["stopped"]);
        }
        // Text Only during the switch means the same.
        let mut t = Test::new();
        t.run("task");
        t.voice();
        t.app.handle_text_only_click();
        t.finish("stopped");
        assert_eq!(t.started(), [false]);
    }

    #[test]
    fn voice_mode_between_two_rounds_listens_at_once_and_ends_the_repeating() {
        let mut t = Test::new();
        t.app.model.repeat_choice = "5".into();
        t.run("task");
        t.finish("completed");
        assert!(t.app.model.repeat_waiting_until.is_some());
        t.voice();
        assert_eq!(t.started(), [false, true]);
        assert!(t.app.model.repeat_waiting_until.is_none());
        t.stop();
        t.finish("stopped");

        // During a round that is just finishing: no further round, and voice is not forgotten.
        drop(t);
        let mut t = Test::new();
        t.app.model.repeat_choice = "5".into();
        t.run("task");
        t.voice();
        t.finish("completed");
        assert_eq!(t.started(), [false, true]);
        assert!(t.app.model.repeat_waiting_until.is_none());
    }

    #[test]
    fn text_only_turns_the_microphone_off_only_for_this_session() {
        let mut t = Test::new();
        t.voice();
        t.app.handle_text_only_click();
        assert_eq!(t.ops(), [LiveVoiceOp::TextOnly]);
        assert!(t.app.model.mic_off() && !t.app.model.muted);
        // Somebody spoke, so this counts as a run.
        t.state("running");
        // Whatever the microphone still reports is not shown.
        let _ = t.app.tx.send(EngineEvent::MicLevel(0.9));
        t.finish("ended");
        assert_eq!(t.app.model.mic_level, 0.0);
        assert_eq!(t.app.model.run_mode, RunMode::TextOnly);
        assert_eq!(t.app.model.status_text, "AGENT READY");
        assert_eq!(t.results(), ["completed"]);
        assert!(t.app.model.state.runs[0].voice);

        t.voice();
        assert!(!t.app.model.mic_off(), "the next session can hear");

        // Changing one's mind: Voice Mode or the microphone button.
        for by_button in [false, true] {
            t.app.handle_text_only_click();
            t.ops();
            if by_button {
                t.app.handle_toggle_mute();
            } else {
                t.voice();
            }
            assert_eq!(t.ops(), [LiveVoiceOp::VoiceAgain]);
            assert!(!t.app.model.mic_off());
        }
        t.app.handle_toggle_mute();
        assert_eq!(t.ops(), [LiveVoiceOp::SetMuted(true)]);
        assert!(t.app.model.mic_off());
    }

    #[test]
    fn without_a_working_microphone_typed_tasks_still_run() {
        let mut t = Test::new();
        t.app.model.fake_voice = Some(false);
        t.voice();
        assert_eq!(t.app.model.run_mode, RunMode::TextOnly);
        // The person is told at the pill, not only in the console.
        let card = t.app.model.card.as_ref().expect("a card that says why");
        assert!(card.title.contains("VOICE") && card.text.contains("Online"), "{}", card.text);
        t.run("task");
        assert_eq!(t.started(), [false]);
        // The same when it only turns out after the typed task was stopped.
        t.voice();
        t.finish("stopped");
        assert_eq!(t.started(), [false]);
        assert_eq!(t.app.model.run_mode, RunMode::TextOnly);
    }

    #[test]
    fn a_spoken_session_is_never_repeated_as_a_task() {
        let mut t = Test::new();
        t.run("the real task");
        t.finish("completed");
        t.voice();
        t.stop();
        t.finish("stopped");
        assert_eq!(t.app.model.state.prompts, ["the real task"]);
        t.app.handle_text_only_click();
        t.app.model.prompt.clear();
        assert_eq!(
            t.app.model.pill_repeat_clicked().as_deref(),
            Some("the real task")
        );

        // Left over from an older version.
        t.app.model.state.prompts.insert(0, VOICE_SESSION.into());
        t.app.model.save_state();
        let again = AppModel::load(t.dir.path().join("gui-state.json"));
        assert_eq!(again.state.prompts, ["the real task"]);
    }

    #[test]
    fn repeat_pressed_while_stopping_does_not_make_the_next_task_endless() {
        let mut t = Test::new();
        t.run("task");
        t.stop();
        assert!(t.app.model.pill_repeat_clicked().is_none());
        t.finish("stopped");
        assert_eq!(t.app.model.repeat_choice, "Once");
    }

    #[test]
    fn the_task_does_not_start_when_the_model_cannot_be_saved() {
        let mut t = Test::new();
        t.app.model.model_slug = "  ".into();
        t.run("task");
        assert!(t.started().is_empty() && !t.app.model.running);
        assert!(t.app.model.logs.last().unwrap().text.contains("Not started"));
        assert!(t.app.model.state.prompts.is_empty());
    }

    #[test]
    fn closing_during_a_run_stops_it_and_keeps_the_history() {
        let mut t = Test::new();
        t.run("task");
        let start = Instant::now();
        t.app.close();
        assert!(start.elapsed() < Duration::from_secs(4));
        assert!(*t.app.launched[0].2.cancel.borrow());
        let saved = AppModel::load(t.dir.path().join("gui-state.json"));
        assert_eq!(saved.state.runs.len(), 1);
        assert_eq!(saved.state.runs[0].result, "stopped");
    }

    #[test]
    fn a_draft_that_arrives_after_cancel_is_ignored() {
        let mut t = Test::new();
        let draft = || EngineEvent::TeachDraft {
            name: "New".into(),
            steps: "1. Do it".into(),
        };
        t.app.model.teach_state = TeachState::Writing;
        t.app.cancel_teach();
        t.app.tx.send(draft()).unwrap();
        t.app.drain_events(&t.ctx);
        assert!(!t.app.model.show_skills && t.app.model.draft_skills.is_empty());

        // With every place taken, and changes in the open window: nothing is lost.
        for i in 0..MAX_SKILLS {
            let skill = (format!("Skill {i}"), "Steps".to_owned());
            t.app.model.state.skills.push(skill);
        }
        t.app.model.open_skills_modal();
        t.app.model.draft_rules = "not saved yet".into();
        t.app.model.teach_state = TeachState::Writing;
        t.app.tx.send(draft()).unwrap();
        t.app.drain_events(&t.ctx);
        assert_eq!(t.app.model.draft_rules, "not saved yet");
        assert_eq!(t.app.model.draft_skills.len(), MAX_SKILLS + 1);
        assert_eq!(t.app.model.draft_skills[MAX_SKILLS - 1].0, "Skill 19");
        assert!(t.app.model.save_skills_modal().unwrap_err().contains("at most"));
        t.app.model.draft_skills.remove(0);
        t.app.model.save_skills_modal().unwrap();
        assert_eq!(t.app.model.state.skills.last().unwrap().0, "New");
    }

    /// Another program holding the file must not cost anybody their history.
    #[test]
    fn settings_that_cannot_be_read_are_never_overwritten() {
        let mut t = Test::new();
        t.run("keep me");
        t.finish("completed");
        let path = t.dir.path().join("gui-state.json");
        let before = std::fs::read(&path).unwrap();
        let mut blocked = {
            #[cfg(windows)]
            let _hold = {
                use std::os::windows::fs::OpenOptionsExt;
                std::fs::OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&path)
                    .unwrap()
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0)).unwrap();
            }
            AppModel::load(path.clone())
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if !blocked.settings_locked {
                return; // Running as root, who can read everything.
            }
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(blocked.settings_locked);
        blocked.toggle_theme();
        blocked.save_state();
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn a_key_in_an_error_message_is_never_shown_or_saved() {
        let mut t = Test::new();
        let key = concat!("sk-", "or-v1-abcdefgh12345678");
        t.run("task");
        let _ = t.app.tx.send(EngineEvent::Error(format!("Bad key {key}")));
        t.app.launched[0].2.end.finish();
        let _ = t.app.tx.send(EngineEvent::Finished {
            result: "failed".into(),
            summary: format!("Service said: {key} is wrong"),
        });
        t.app.drain_events(&t.ctx);
        assert!(t.app.model.logs.iter().all(|l| !l.text.contains("abcdefgh")));
        let saved = std::fs::read_to_string(t.dir.path().join("gui-state.json")).unwrap();
        assert!(!saved.contains("abcdefgh") && saved.contains("[hidden key]"));
    }

    /// Draws the real window and the pill in every state, in both themes.
    #[test]
    fn every_state_can_be_drawn() {
        let mut t = Test::new();
        for _ in 0..2 {
            t.app.model.toggle_theme();
            t.draw();
            t.app.model.show_api_keys = true;
            t.draw();
            t.app.model.show_api_keys = false;
            t.app.model.open_teach_draft("Caf\u{e9} \u{2192}".into(), "1. Go\nCHECK: sure?".into());
            t.draw();
            t.app.model.show_skills = false;
            t.app.model.show_schedule = true;
            t.draw();
            t.app.model.show_schedule = false;
            for state in [TeachState::Watching, TeachState::Paused, TeachState::Writing] {
                t.app.model.teach_state = state;
                t.draw();
            }
            t.app.model.teach_state = TeachState::Off;
            t.app.model.repeat_choice = "3".into();
            t.run("a task");
            t.draw();
            t.finish("completed");
            t.draw();
            t.stop();
            t.draw();
            t.app.model.active_tab = BottomTab::History;
            t.draw();
            for tab in [BottomTab::Activity, BottomTab::Console] {
                t.app.model.active_tab = tab;
                t.draw();
            }
            t.app.model.show_scores = true;
            t.app.model.history_open = Some(0);
            t.draw();
            assert!(t.app.model.show_scores && t.app.model.history_open == Some(0));
            t.app.model.show_scores = false;
            t.app.model.history_open = None;
            t.app.model.tour_open = true;
            for page in 0..tour::COUNT {
                t.app.model.tour_page = page;
                t.draw();
                assert_eq!(t.app.model.tour_page, page);
            }
            t.app.model.tour_open = false;
            t.voice();
            let _ = t.app.tx.send(EngineEvent::MicLevel(0.7));
            t.draw();
            assert_eq!(t.app.model.mic_level, 0.7);
            t.app.handle_text_only_click();
            t.draw();
            t.finish("ended");
            t.app.model.show_hud = false;
            t.draw();
            t.app.model.show_hud = true;
        }
    }

    /// The whole way of an answer: pieces, the question whether all is done, the card, the history.
    #[test]
    fn an_answer_shows_on_the_card_in_the_activity_and_in_the_log() {
        let mut t = Test::new();
        t.run("look it up");
        t.state("running");
        t.send(EngineEvent::Step(serde_json::json!({"action":"click","label":"Next","clicks":1,"result":"verified","thinking_ms":900,"acting_ms":300})));
        for piece in ["It is ", "42.\n", "TASK_COMPLETE"] {
            t.send(EngineEvent::Answer(piece.into()));
        }
        t.send(EngineEvent::Checking);
        assert_eq!(t.app.model.pill_status_label(), "Double-checking");
        assert_eq!(t.app.model.card.as_ref().unwrap().text, "It is 42.");
        t.draw();
        // Stopping now only ends our own check.
        t.stop();
        t.finish("stopped");
        assert_eq!(t.results(), ["completed"]);
        let rows: Vec<_> = t.app.model.activity.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(rows, ["Starting task: look it up", "Clicked \u{201C}Next\u{201D}", "It is 42."]);
        let log = t.log();
        for line in [
            "RUN      ---- run 1 starts, typed ----",
            "PHASE    start -> running",
            "STEP     click \"Next\" -> verified, waited for the AI 900 ms, action 300 ms",
            "AI       It is 42. / TASK_COMPLETE",
            "RUN      ---- run ends: completed (Escape key) ----",
        ] {
            assert!(log.contains(line), "{line} is not in\n{log}");
        }
        let answers = t.app.model.logs.iter().filter(|l| l.kind == LogKind::Answer);
        assert_eq!(answers.count(), 1, "the pieces stay together");
    }

    #[test]
    fn a_pause_says_why_and_resume_goes_on_with_the_same_task() {
        let mut t = Test::new();
        t.run("a long task");
        t.state("running");
        t.app.pause();
        assert_eq!(t.next_op(), Some(LiveVoiceOp::Pause));
        t.pause("Operator");
        assert!(t.app.model.card.is_none(), "the person knows why");
        assert_eq!(t.app.model.pill_status_label(), "Paused");
        t.state("running");
        t.pause("NoProgress");
        let card = t.app.model.card.clone().unwrap();
        assert!(card.kind == CardKind::Resume && card.text.contains("NoProgress"));
        t.draw();
        t.app.resume();
        assert_eq!(t.next_op(), Some(LiveVoiceOp::Resume));
        t.state("ready");
        let Some(LiveVoiceOp::Command(text)) = t.next_op() else { panic!("it did not go on") };
        assert!(text.starts_with("Continue the same task"));
        // The screen moved on under a confirmed step: look again without asking.
        t.state("reviewing");
        t.pause("Review(TargetChanged)");
        assert_eq!(t.next_op(), Some(LiveVoiceOp::Resume));
        assert!(t.app.model.running && t.results().is_empty());
    }

    /// The AI stops for something only the person can do. They do it, and the same task goes on.
    #[test]
    fn your_turn_goes_on_with_the_same_task() {
        let mut t = Test::new();
        let ctx = t.ctx.clone();
        let ready = PillActions { ready: true, ..Default::default() };
        t.run("book the room");
        t.state("running");
        t.send(EngineEvent::Answer("Please sign in first. NEEDS_INPUT".into()));
        t.send(EngineEvent::Turn("needs_input".into()));
        t.finish("needs_input");
        let card = t.app.model.card.clone().unwrap();
        assert_eq!((&*card.title, card.kind), ("YOUR TURN", CardKind::Turn));
        t.draw();
        // Something else was typed in the meantime.
        t.app.model.prompt = "another idea".into();
        t.app.pill_actions(ready, &ctx);
        let (prompt, _, _) = t.app.launched.last().unwrap();
        assert!(prompt.starts_with("book the room\n(You already worked on this task"), "{prompt}");
        assert!(prompt.contains("Please sign in first.") && prompt.contains("done their part now"), "{prompt}");
        assert!(t.app.model.card.is_none() && t.app.model.running);
        assert_eq!(t.app.model.state.prompts[0], "book the room", "the person never sees the addition");
        t.send(EngineEvent::Answer("Still a sign-in page. NEEDS_INPUT".into()));
        t.send(EngineEvent::Turn("needs_input".into()));
        t.finish("needs_input");
        t.app.pill_actions(PillActions { skip: true, ..Default::default() }, &ctx);
        assert!(t.app.launched.last().unwrap().0.contains("leave that part out"));
        t.send(EngineEvent::Turn("needs_input".into()));
        t.finish("needs_input");
        t.app.pill_actions(PillActions { leave: true, ..Default::default() }, &ctx);
        t.app.pill_actions(ready, &ctx);
        assert_eq!(t.started().len(), 3, "Stop leaves it");
        // The next task knows nothing of all that.
        t.run("something else");
        assert_eq!(t.app.launched.last().unwrap().0, "something else");
        t.finish("completed");
    }

    #[test]
    fn words_that_were_ignored_show_at_the_pill_and_can_still_be_done() {
        let mut t = Test::new();
        let ctx = t.ctx.clone();
        let heard = |words: &str| EngineEvent::Diary(format!("Not acted on, as it was not a clear instruction: \"{words}\""));
        let do_it = PillActions { do_it: true, ..Default::default() };
        t.voice();
        t.state("ready");
        t.send(heard("hello"));
        assert!(t.app.model.card.is_none(), "one word is talk in the room");
        t.send(heard("the second one there"));
        let card = t.app.model.card.clone().unwrap();
        assert!(card.kind == CardKind::Ignored && card.text.contains("\u{201C}the second one there\u{201D}"));
        assert!(t.app.model.activity.iter().any(|r| r.text.starts_with("Ignored: ")));
        t.draw();
        t.app.pill_actions(do_it, &ctx);
        assert_eq!(t.next_op(), Some(LiveVoiceOp::Command("the second one there".into())));
        assert!(t.app.model.card.is_none());
        // Other words take their place: a click right then was meant for the first ones.
        t.send(heard("that one here"));
        t.send(heard("no the other one"));
        t.app.pill_actions(do_it, &ctx);
        assert!(t.app.model.card.is_some() && t.ops().is_empty());
        // The mouse is on the card: it stays as it is.
        t.app.card_hovered = true;
        t.send(heard("somebody talks on"));
        assert_eq!(t.app.model.ignored, "no the other one");
        t.stop();
        t.finish("stopped");
        assert!(t.app.model.take_ignored().is_none());
    }

    #[test]
    fn a_task_at_a_set_time_waits_counts_down_and_starts_once() {
        let mut t = Test::new();
        let at = |time: &str| Moment::new("2026-12-28", time).unwrap();
        t.app.model.plan_task = "do my morning setup".into();
        t.app.model.add_planned(&at("07:00:00"));
        assert_eq!((t.app.model.planned.len(), &*t.app.model.plan_note), (1, ""));
        assert!(t.app.model.schedule_tick(&at("07:59:59"), |_| panic!("not due yet")).is_none());
        // In the way: said once.
        for _ in 0..2 {
            assert!(t.app.model.schedule_tick(&at("08:00:01"), |_| Some("the screen is locked")).is_none());
        }
        assert_eq!(t.log().matches("is due and waits, because the screen is locked").count(), 1);
        assert!(t.app.model.schedule_tick(&at("08:01:00"), |m| m.busy(false, false)).is_none());
        let card = t.app.model.card.clone().unwrap();
        assert_eq!((&*card.title, card.kind), ("SCHEDULED TASK IN 10 S", CardKind::Soon));
        t.draw();
        // The ten seconds are over.
        t.app.model.soon.as_mut().unwrap().1 = Instant::now();
        let task = t.app.model.schedule_tick(&at("08:01:10"), |m| m.busy(false, false)).unwrap();
        assert_eq!(task, "do my morning setup");
        t.app.model.prompt = "half a thought".into();
        t.app.model.repeat_choice = "5".into();
        t.app.start_planned(task, &t.ctx.clone());
        assert_eq!(t.app.launched.last().unwrap().0, "do my morning setup", "once, although 5 rounds are chosen");
        assert_eq!((&*t.app.model.prompt, &*t.app.model.repeat_choice), ("half a thought", "5"));
        t.finish("completed");
        assert!(t.app.model.schedule_tick(&at("08:02:00"), |_| panic!("done for today")).is_none());
        // Kept, also that it was done.
        let kept = AppModel::load(t.app.model.state_path.clone()).planned;
        assert_eq!(kept, t.app.model.planned);
        // The next day the computer is switched on too late.
        let late = Moment::new("2026-12-29", "09:00:00").unwrap();
        assert!(t.app.model.schedule_tick(&late, |_| panic!("too late")).is_none());
        assert!(t.log().contains("Not started today") && t.log().contains("DeskPilot was not open"));
    }

    #[test]
    fn a_scheduled_task_can_be_skipped() {
        let mut t = Test::new();
        let now = crate::model::moment().unwrap();
        t.app.model.planned = vec![Planned::new("water the plants", "00:00", [true; 7], &now).unwrap()];
        // As if it had been planned long ago, and its time is now.
        t.app.model.soon = Some((t.app.model.planned[0].clone(), Instant::now() + Duration::from_secs(9)));
        t.app.pill_actions(PillActions { skip: true, ..Default::default() }, &t.ctx.clone());
        assert!(t.app.model.soon.is_none() && t.started().is_empty());
        assert!(t.log().contains("Skipped for today: water the plants"));
    }

    #[test]
    fn services_without_a_key_work_and_their_names_stay_apart() {
        let mut t = Test::new();
        t.send(EngineEvent::Found(crate::found::Found { codex: true, ollama: true, models: vec!["eyes:8b".into()], claude: false }));
        assert!(t.log().contains("Found on this computer: Codex (your ChatGPT plan), Ollama with eyes:8b"));
        let m = &mut t.app.model;
        m.select_provider(catalog::OLLAMA);
        assert_eq!(m.model_slug, "eyes:8b");
        assert_eq!(m.available_models(), [("eyes:8b".to_owned(), "on this computer, free".to_owned())]);
        engine::apply_provider_model(catalog::OLLAMA, "eyes:8b").unwrap();
        let config = engine::config_text();
        assert!(config.contains("eyes:8b") && config.contains("127.0.0.1:11434"), "{config}");
        m.select_provider("openrouter");
        assert!(m.model_slug.contains('/'), "{}", m.model_slug);
        m.select_provider(catalog::CHATGPT);
        assert!(!m.model_slug.contains(':'), "{}", m.model_slug);
        // OpenAI itself does not know the name with its own name in front.
        engine::apply_provider_model("openai", "openai/gpt-6.1-terra").unwrap();
        let config = deskdive::config::AppConfig::from_toml_str(&engine::config_text()).unwrap();
        assert_eq!(config.providers["openai"].model.as_deref(), Some("gpt-6.1-terra"));
    }

    #[test]
    fn skills_come_from_files_and_go_into_files() {
        let mut t = Test::new();
        let folder = t.app.model.skill_folder().join("report");
        std::fs::create_dir_all(&folder).unwrap();
        let text = skill_files::write("weekly report", "Open the sheet and add up the hours.", "");
        std::fs::write(folder.join("SKILL.md"), &text).unwrap();
        t.run("write the weekly report");
        assert!(t.log().contains("Skill files for this task: weekly report"), "{}", t.log());
        t.finish("completed");
        assert!(!t.app.model.notes_for("open the weather").contains("add up the hours"));
        t.app.model.open_skills_modal();
        assert_eq!(t.app.model.skill_files.len(), 1);
        t.send(EngineEvent::Picked { save: None, file: folder.join("SKILL.md") });
        assert_eq!(t.app.model.draft_skills[0].0, "weekly report");
        let out = t.dir.path().join("out.md");
        t.send(EngineEvent::Picked { save: Some(text.clone()), file: out.clone() });
        assert_eq!(std::fs::read_to_string(out).unwrap(), text);
        t.send(EngineEvent::Picked { save: None, file: t.dir.path().join("none.md") });
        assert!(t.app.model.skills_error.starts_with("This file cannot be used."));
    }

    #[test]
    fn a_running_task_can_be_changed_on_the_pill() {
        let mut t = Test::new();
        t.run("sort the pictures");
        t.state("running");
        t.app.pill_actions(PillActions { edit: true, ..Default::default() }, &t.ctx.clone());
        assert_eq!(t.next_op(), Some(LiveVoiceOp::Edit));
        t.state("editing");
        assert!(t.app.model.entry_open && t.app.model.entry == "sort the pictures");
        t.draw();
        t.app.model.entry = "sort the music".into();
        t.app.run_entry(&t.ctx.clone());
        assert_eq!(t.next_op(), Some(LiveVoiceOp::Command("sort the music".into())));
        t.state("running");
        assert!(!t.app.model.entry_open);
        t.finish("completed");
        assert_eq!(t.app.model.state.runs[0].prompt, "sort the music");
        assert_eq!(t.started().len(), 1, "it stays one run");
    }

    #[test]
    fn a_step_that_needs_the_person_asks_on_the_pill_even_when_the_pill_is_off() {
        let mut t = Test::new();
        t.app.model.show_hud = false;
        t.run("clean up");
        t.state("reviewing");
        t.send(EngineEvent::Confirm(Some("Delete the folder".into())));
        assert_eq!(t.app.model.pill_status_label(), "Confirm?");
        t.draw();
        assert!(t.log().contains("CONFIRM  WARNING: Waiting for your click: Delete the folder"));
        t.send(EngineEvent::Confirm(None));
        t.pause("Review(Expired)");
        assert!(t.app.model.confirm.is_none() && t.log().contains("Nobody confirmed in time"));
        t.stop();
        t.finish("stopped");
    }

    #[test]
    fn shift_and_space_starts_only_what_the_person_sees_and_stops_everything() {
        let mut t = Test::new();
        let ctx = t.ctx.clone();
        t.app.model.prompt = "an old task in the big window".into();
        t.app.key(StopTrigger::Toggle, &ctx);
        // Our window is not in front here, so the box on the pill opens instead.
        assert!(t.app.model.entry_open && t.started().is_empty());
        t.app.model.entry = "new task".into();
        t.app.key(StopTrigger::Toggle, &ctx);
        t.draw();
        assert_eq!(t.app.launched[0].0, "new task");
        t.app.key(StopTrigger::Toggle, &ctx);
        assert!(*t.app.launched[0].2.cancel.borrow());
        t.finish("stopped");
        assert!(t.log().contains("run ends: stopped (Shift+Space)"));
        t.app.model.shift_space = false;
        t.app.model.entry = "another".into();
        t.app.key(StopTrigger::Toggle, &ctx);
        t.draw();
        assert_eq!(t.started().len(), 1, "switched off");
        t.app.key(StopTrigger::Speak, &ctx);
        assert_eq!(t.started(), [false, true], "Ctrl+Alt+Space listens");
    }

    #[test]
    fn trouble_with_the_connection_is_shown_the_second_time_and_goes_away() {
        let mut t = Test::new();
        t.run("task");
        t.state("running");
        let mut trouble = |waiting| {
            t.send(EngineEvent::Network { waiting, text: "The AI service was silent".into() });
            (t.app.model.card.is_some(), t.app.model.pill_status_label())
        };
        assert_eq!(trouble(true), (false, "Reconnecting".into()));
        assert_eq!(trouble(true), (true, "Reconnecting".into()));
        assert_eq!(trouble(false), (false, "Running...".into()));
        t.send(EngineEvent::Error("Model returned HTTP 401 Unauthorized".into()));
        t.finish("failed");
        assert!(t.app.model.card.as_ref().unwrap().text.contains("API key"));
        assert_eq!(t.results(), ["failed"]);
    }

    #[test]
    fn what_a_run_did_and_cost_is_in_the_history_and_on_the_scoreboard() {
        let mut t = Test::new();
        t.run("task");
        let folder = engine::telemetry_dir(&engine::config_folder().unwrap());
        std::fs::create_dir_all(&folder).unwrap();
        let at = t.app.model.run_began_ms + 1;
        let steps = r#"[{"action":"click","disposition":"verified"},{"action":"click","disposition":"failed"}]"#;
        let files = ["history-test.jsonl", "usage-test.jsonl"].map(|f| folder.join(f));
        std::fs::write(&files[0], format!(r#"{{"timestamp_ms":{at},"session_id":"a","steps":{steps}}}"#)).unwrap();
        std::fs::write(&files[1], format!(r#"{{"timestamp_ms":{at},"session_id":"a","micro_usd":12000}}"#)).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        t.finish("completed");
        for file in files {
            std::fs::remove_file(file).unwrap();
        }
        let run = &t.app.model.state.runs[0];
        assert_eq!((run.clicks, run.landed, run.cost), (Some(2), Some(1), Some(0.012)));
        assert_eq!(run.summary, "2 steps, 1/2 clicks landed");
        let scores = panels::scores(&t.app.model.state.runs);
        assert_eq!((scores[0].1.runs, scores[0].1.steps, scores[0].1.landed), (1, 2, 1));
        assert_eq!(flow::price(br#"[{"id":"a/b","p":0.1,"c":0.2}]"#, "a/b:free"), Some((0.1, 0.2)));
    }

    #[test]
    fn the_choices_are_saved_and_come_back() {
        let mut t = Test::new();
        let m = &mut t.app.model;
        assert!(m.reply_card && m.click_sound && m.saber_sound && m.shift_space && m.speak_replies);
        assert_eq!(m.extras, engine::Extras::default());
        (m.saber_sound, m.shift_space, m.extras.quick) = (false, false, true);
        m.extras.click_check = "stop".into();
        m.active_tab = BottomTab::Console;
        m.save_state();
        let again = AppModel::load(m.state_path.clone());
        assert!(!again.saber_sound && !again.shift_space && again.click_sound && again.extras.quick);
        assert_eq!((&*again.extras.click_check, again.active_tab), ("stop", BottomTab::Console));
        t.app.save_debug_report();
        assert!(t.app.model.logs.last().unwrap().text.contains("Debug report saved"));
    }

    #[test]
    fn our_window_comes_back_once_everything_is_over() {
        let mut t = Test::new();
        t.run("task");
        t.stepped_aside();
        t.draw();
        assert_eq!(t.app.return_to, None, "not while the task runs");
        t.finish("completed");
        assert_eq!(t.app.return_to, Some(7));
        t.draw();
        assert_eq!(t.app.return_to, None, "shown again");

        // Between two rounds it stays away.
        t.app.model.repeat_choice = "3 times".into();
        t.app.model.repeat_wait_secs = 60;
        t.run("again");
        if t.app.model.repeat_rounds != 0 {
            t.stepped_aside();
            t.finish("completed");
            t.draw();
            assert!(t.app.model.repeat_waiting_until.is_some());
            assert_eq!(t.app.return_to, Some(7));
            t.stop();
            t.draw();
            assert_eq!(t.app.return_to, None);
        } else {
            panic!("Repeat did not start: {}", t.app.model.repeat_choice);
        }
    }

    #[test]
    fn choosing_a_speed_is_shown_saved_and_used_for_the_next_task() {
        let mut t = Test::new();
        for s in &speed::SPEEDS {
            t.app.model.set_speed(s.id);
            t.draw();
            t.run("task");
            t.finish("completed");
        }
        let said: Vec<_> = t
            .app
            .model
            .logs
            .iter()
            .filter_map(|l| l.text.strip_prefix("Thinking level: "))
            .collect();
        assert_eq!(
            said,
            [
                "low (Speed: Fastest (least thinking)).",
                "low (Speed: Fastest + fast lane (can cost double)).",
                "low (Speed: Balanced (a little)).",
                "the model decides (Speed: Careful (model decides)).",
            ]
        );
        let saved = std::fs::read_to_string(t.dir.path().join("gui-state.json")).unwrap();
        assert!(saved.contains("\"pace\"") && saved.contains("careful"));
    }
}
