//! What the window does with each message of the engine, and with the pill and the two start keys.
//! Program.cs, Card.cs and Toggle.cs do the same on Windows.
use super::*;
use crate::{
    activity::{self, Tone},
    model::Figures,
    pill::PillView,
    sound::Sound,
};
use deskpilot_app_core::{catalog, skills, speed::list_name, stats};
use std::time::{SystemTime, UNIX_EPOCH};

const GO_ON: &str = "Continue the same task from where you paused. Stop if complete or blocked.";

fn millis() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

impl DeskPilotApp {
    pub(super) fn engine_event(&mut self, event: EngineEvent, ctx: &egui::Context) {
        let m = &mut self.model;
        match event {
            EngineEvent::State { state, pause } => self.new_state(state, pause, ctx),
            EngineEvent::Answer(piece) => m.hear(&piece),
            EngineEvent::Turn(result) => {
                m.rechecking = false;
                m.reported = true;
                m.flush();
                m.show_reply(&result);
                if m.repeat_rounds == 0 {
                    self.speak(&result);
                }
                self.model.forget_reply();
            }
            EngineEvent::Checking => {
                m.flush();
                m.rechecking = true;
                m.show_reply("completed");
                m.push_log(
                    LogKind::System,
                    "The answer is ready. Checking once that nothing was missed; you can stop now if it is.",
                );
            }
            EngineEvent::Step(step) => {
                m.rechecking = false;
                m.flush();
                let (line, row) = activity::step(&step);
                m.journal.write("STEP", &line);
                m.live_progress = format!("{}  ({})", row.text, row.word);
                m.add_row(row);
            }
            EngineEvent::Network { waiting, text } => {
                let kind = if waiting { LogKind::Warn } else { LogKind::System };
                m.push_log(kind, format!("NETWORK: {text}"));
                m.network(waiting);
            }
            EngineEvent::Note(tag, text) => {
                let kind = if matches!(tag, "CLICK" | "CONFIRM") { LogKind::Warn } else { LogKind::System };
                m.push_log(kind, format!("{tag}: {text}"));
            }
            EngineEvent::Diary(text) => {
                m.journal.write("ENGINE", &text);
                m.passed_over(&text, self.card_hovered);
            }
            EngineEvent::Heard(text) => {
                m.flush();
                m.push_log(LogKind::System, format!("VOICE: Heard: {text}"));
                m.row(Tone::Accent, format!("You said: {text}"), false);
            }
            EngineEvent::Click if m.click_sound => self.sounds.play(Sound::Click),
            // Longer than the click, so an open microphone could take it for somebody speaking.
            EngineEvent::Swing
                if m.saber_sound && (m.run_mode != RunMode::VoiceMode || m.mic_off()) =>
            {
                self.sounds.play(Sound::Swing);
            }
            EngineEvent::Rejected(what) => {
                m.continuing = false;
                m.journal.write("REJECTED", &format!("{what} in state {}", m.phase));
                m.push_log(LogKind::Warn, "That is not available right now.");
            }
            EngineEvent::Confirm(question) => {
                if let Some(question) = &question {
                    m.push_log(LogKind::Warn, format!("CONFIRM: Waiting for your click: {question}"));
                    let kind = egui::UserAttentionType::Critical;
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(kind));
                }
                m.confirm = question;
            }
            EngineEvent::Error(text) => {
                m.rechecking = false;
                let text = if text == "Model deadline exceeded" {
                    "The AI did not answer within the time limit.".into()
                } else {
                    text
                };
                m.last_error.clone_from(&text);
                m.push_log(LogKind::Error, text);
            }
            EngineEvent::Found(found) => {
                let text = found.text(&m.key_saved);
                if !text.is_empty() && m.found != found {
                    m.push_log(LogKind::System, text);
                }
                m.found = found;
                if m.provider_id == catalog::OLLAMA && !m.found.models.is_empty() && !m.found.models.contains(&m.model_slug) {
                    m.model_slug = m.found.models[0].clone();
                }
            }
            EngineEvent::Models => m.new_models = crate::model::read_new_models(&m.state_path),
            EngineEvent::Picked { save: None, file } => m.import_skill(&file),
            EngineEvent::Picked { save: Some(text), file } => m.write_skill(&file, &text),
            _ => {}
        }
    }

    fn new_state(&mut self, state: String, pause: Option<String>, _ctx: &egui::Context) {
        let m = &mut self.model;
        let from = if m.phase.is_empty() { "start" } else { &m.phase };
        let cause = pause.as_ref().map(|c| format!(", cause {c}")).unwrap_or_default();
        m.journal.write("PHASE", &format!("{from} -> {state}{cause}"));
        let asked = m.phase == "reviewing";
        m.phase = state;
        m.offline = 0;
        let running = m.phase == "running";
        m.rechecking &= running;
        m.worked |= running;
        if running && !m.rechecking || m.phase == "editing" {
            m.last_error.clear();
            m.hide_card();
        }
        if m.phase == "editing" {
            m.entry.clone_from(&m.active_prompt);
            m.entry_open = true;
            m.entry_focus = true;
        } else {
            m.entry.clear();
            m.entry_open = false;
        }
        match &*m.phase {
            "paused" => self.paused(pause, asked),
            "ready" | "listening" if m.continuing => {
                m.continuing = false;
                self.send_op(LiveVoiceOp::Command(GO_ON.into()));
            }
            _ => {}
        }
    }

    fn paused(&mut self, cause: Option<String>, asked: bool) {
        let m = &mut self.model;
        m.flush();
        let cause = cause.unwrap_or_default();
        match &*cause {
            // Only a click on Confirm leads to this pause: the screen moved on before the step
            // could run. Nothing was done, so let the AI look again.
            "Review(TargetChanged)" => {
                m.push_log(LogKind::Warn, "The screen changed before the confirmed step could run. Looking again and carrying on.");
                self.resume();
                return;
            }
            "Review(Expired)" => m.push_log(LogKind::Warn, "CONFIRM: Nobody confirmed in time, so that step was not done. Press Resume to let the AI try it again."),
            "Operator" if asked => m.push_log(LogKind::Warn, "CONFIRM: That step was cancelled and was not done. Press Resume to let the AI try it again."),
            "" => m.push_log(LogKind::Warn, "Paused. Press Resume to go on."),
            cause => m.push_log(LogKind::Warn, format!("Paused ({cause}). Press Resume to go on.")),
        }
        // The person's own Pause needs no explanation.
        if cause != "Operator" {
            let text = if cause == "Review(Expired)" {
                "Nobody confirmed in time, so that step was not done.".into()
            } else if !m.last_error.is_empty() {
                activity::friendly(&m.last_error)
            } else if cause.is_empty() {
                "The task is waiting.".into()
            } else {
                format!("The task is waiting. Reason: {cause}.")
            };
            m.show_card("PAUSED", &text, Tone::Warn, true, 0);
        }
    }

    pub(super) fn send_op(&self, op: LiveVoiceOp) {
        let Some(run) = &self.active_run else { return };
        match op {
            // The AI goes on working after these, so its program has to be in front again.
            LiveVoiceOp::Command(_) | LiveVoiceOp::Resume | LiveVoiceOp::CancelEdit => run.send_behind(op),
            op => run.send_voice_op(op),
        }
    }

    pub(super) fn resume(&mut self) {
        self.model.hide_card();
        if self.model.phase == "paused" {
            self.model.continuing = true;
            self.send_op(LiveVoiceOp::Resume);
        }
    }

    pub(super) fn pause(&mut self) {
        self.model.continuing = false;
        self.send_op(LiveVoiceOp::Pause);
    }

    /// Looks at the clock for tasks at a set time.
    pub(super) fn clock(&mut self, ctx: &egui::Context) {
        if self.model.planned.is_empty() && self.model.soon.is_none() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(if self.model.soon.is_some() { 250 } else { 1000 }));
        let Some(now) = crate::model::moment() else { return };
        let typing = self.typed_at.is_some_and(|at| at.elapsed() < Duration::from_secs(60));
        let filming = self.filming();
        let start = self.model.schedule_tick(&now, |m| {
            let quick = m.busy(false, typing);
            quick.or_else(|| filming.then_some("the screen is being recorded")).or_else(|| m.busy(crate::front::locked(), typing))
        });
        if let Some(task) = start {
            self.start_planned(task, ctx);
        }
    }

    /// Once and typed, whatever is chosen for the person's own tasks. What they typed stays.
    pub(super) fn start_planned(&mut self, task: String, ctx: &egui::Context) {
        let m = &mut self.model;
        let voice = m.run_mode == RunMode::VoiceMode;
        m.run_mode = RunMode::TextOnly;
        let prompt = std::mem::replace(&mut m.prompt, task);
        let times = std::mem::replace(&mut m.repeat_choice, "Once".into());
        self.start_task(ctx);
        self.model.prompt = prompt;
        self.model.repeat_choice = times;
        if voice && self.active_run.is_none() {
            self.model.run_mode = RunMode::VoiceMode;
        }
    }

    /// The screen does not go dark while a task works, or between the rounds of one.
    pub(super) fn stay_awake(&mut self) {
        let m = &self.model;
        let works = m.run_mode != RunMode::VoiceMode || matches!(&*m.phase, "running" | "reviewing");
        if m.keep_awake
            && m.is_running_or_waiting()
            && works
            && self.woken.is_none_or(|at| at.elapsed() > Duration::from_secs(40))
        {
            self.woken = Some(Instant::now());
            crate::front::stay_awake();
        }
    }

    /// The task that is in the box of the pill.
    pub(super) fn run_entry(&mut self, ctx: &egui::Context) {
        let text = self.model.entry.trim().to_owned();
        if text.is_empty() {
            return;
        }
        if self.model.phase == "editing" {
            self.model.active_prompt.clone_from(&text);
            self.model.repeat_base_prompt.clone_from(&text);
            self.model.forget_reply();
            self.model.push_log(LogKind::System, format!("The task is now: {text}"));
            self.send_op(LiveVoiceOp::Command(text));
        } else if !self.model.is_running_or_waiting() {
            self.model.prompt = text;
            self.start_task(ctx);
        }
    }

    pub(super) fn hush(&self) {
        self.sounds.play(Sound::Quiet);
    }

    fn speak(&mut self, result: &str) {
        let m = &self.model;
        let voice = m.run_mode == RunMode::VoiceMode;
        // On the way to Text Only nobody listens for an answer any more.
        if !m.speak_replies || voice && m.pending_text_only {
            return;
        }
        let text = skills::scrub(&activity::spoken(&m.reply, result, voice)).into_owned();
        if !text.is_empty() {
            self.sounds.play(Sound::Say(text));
        }
    }

    /// Shift+Space while nothing runs: starts what is typed, listens, or opens the box to type.
    pub(super) fn start_key(&mut self, ctx: &egui::Context) {
        if self.model.run_mode == RunMode::VoiceMode {
            self.start_voice_session(ctx);
            return;
        }
        let in_front = ctx.input(|i| i.focused);
        let text = activity::to_start(&self.model.entry, &self.model.prompt, in_front);
        if !text.is_empty() {
            self.start_when_shift_is_up = Some((text, Instant::now() + Duration::from_millis(1500)));
        } else if self.model.show_hud {
            self.model.entry_open = true;
            self.model.entry_focus = true;
            ctx.send_viewport_cmd_to(Self::pill_id(), egui::ViewportCommand::Focus);
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    pub(super) fn start_waiting_task(&mut self, ctx: &egui::Context) {
        let Some((text, until)) = self.start_when_shift_is_up.take() else { return };
        let held = self.watchdog.as_ref().is_some_and(EmergencyWatchdog::shift_down);
        if held && Instant::now() < until {
            self.start_when_shift_is_up = Some((text, until));
            ctx.request_repaint_after(Duration::from_millis(15));
        } else if !self.model.is_running_or_waiting() {
            self.model.prompt = text;
            self.start_task(ctx);
        }
    }

    /// A key that starts something, or stops what runs.
    pub(super) fn key(&mut self, key: StopTrigger, ctx: &egui::Context) {
        let active = self.model.is_running_or_waiting() || self.active_run.is_some();
        match key {
            StopTrigger::Toggle if !self.model.shift_space || self.model.is_teaching() => {}
            StopTrigger::Toggle if !active => self.start_key(ctx),
            StopTrigger::Speak if !active => self.handle_voice_mode_click(ctx),
            StopTrigger::Speak => {}
            key if active => self.stop_task_with_source(ctx, key.label()),
            _ => {}
        }
    }

    /// Reads what the finished run did and cost from the engine's records.
    pub(super) fn count_run(&mut self) {
        let m = &mut self.model;
        let Some(folder) = engine::config_folder() else { return };
        let folder = engine::telemetry_dir(&folder);
        let (from, to) = (m.run_began_ms, millis() + 1000);
        let Some(run) = stats::RunStats::read(&folder, from, to) else { return };
        let list = std::fs::read(m.model_list_path()).unwrap_or_default();
        let price = price(&list, &list_name(&m.provider_id, &m.model_slug));
        let summary = format!("{} steps, {}/{} clicks landed", run.steps, run.landed, run.clicks);
        m.push_log(
            LogKind::System,
            format!("Run summary: {summary}, {} key/typing steps, {} failed steps.", run.keys, run.failed),
        );
        m.figures = Figures {
            summary,
            clicks: Some(run.clicks.into()),
            landed: Some(run.landed.into()),
            cost: stats::cost(&folder, from, to, price, Some(&run.session)),
            steps: run.lines,
        };
    }

    pub(super) fn save_debug_report(&mut self) {
        let config = engine::config_text();
        let facts = self.model.facts(&config);
        let tasks: Vec<_> = self.model.state.runs.iter().take(6).map(|r| {
            let clicks = match (r.landed, r.clicks) {
                (Some(landed), Some(all)) => format!("{landed}/{all}"),
                _ => "unknown".into(),
            };
            let task = deskpilot_app_core::text::preview(&r.prompt, 120);
            format!("{} | {} | {} | {} | clicks {clicks} | {task}", r.at, r.result, r.duration, r.model)
        }).collect();
        match self.model.journal.save_report(&facts, &tasks) {
            Ok(file) => {
                self.model.push_log(LogKind::System, format!("DEBUG: Debug report saved: {}. It holds your tasks and the AI's answers, but no keys. Give this one file to any AI.", file.display()));
                open_folder(file.parent());
            }
            Err(e) => self.model.push_log(LogKind::Error, format!("DEBUG: {e}")),
        }
    }

    pub(super) fn pill_id() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("deskpilot-floating-pill")
    }

    pub(super) fn render_floating_pill(&mut self, ctx: &egui::Context, p: &Palette) -> PillActions {
        // A question that nobody can see could not be answered.
        if !self.model.show_hud && self.model.confirm.is_none() {
            self.pill_exclusion.sync(false);
            self.model.entry_open = false;
            return PillActions::default();
        }
        let m = &mut self.model;
        let hovered = std::mem::take(&mut self.card_hovered);
        if let Some(until) = m.card.as_ref().and_then(|c| c.until) {
            if Instant::now() >= until && !hovered {
                m.hide_card();
            } else {
                let left = until.saturating_duration_since(Instant::now());
                ctx.request_repaint_after(left.max(Duration::from_millis(200)));
            }
        }
        let status = m.pill_status_label();
        let waiting = m.is_teaching()
            || m.repeat_waiting_until.is_some()
            || m.confirm.is_some()
            || matches!(&*m.phase, "paused" | "editing")
            || m.offline > 0;
        let dot = if waiting {
            p.warn
        } else if m.running {
            p.accent
        } else if m.status_text == "FAILED" || m.status_text == "STOPPED" {
            p.danger
        } else {
            p.ok
        };
        let (card, confirm) = (m.card.clone(), m.confirm.clone());
        let view = PillView {
            status: &status,
            dot,
            repeating: m.is_repeating(),
            muted: m.mic_off(),
            mic_level: m.mic_level,
            busy: m.is_running_or_waiting(),
            paused: m.phase == "paused",
            voice: m.run_mode == RunMode::VoiceMode,
            can_edit: matches!(&*m.phase, "running" | "paused" | "editing"),
            teach: m.teach_state,
            entry_open: m.entry_open && !m.is_teaching(),
            card: card.as_ref(),
            confirm: confirm.as_deref(),
        };
        let focus = std::mem::take(&mut m.entry_focus);
        let entry = &mut m.entry;
        let mut actions = PillActions::default();
        let mut lifted = self.pill_lifted;
        let height = self.pill_height.min(view.height());
        let mut used = height;
        ctx.show_viewport_immediate(
            Self::pill_id(),
            egui::ViewportBuilder::default()
                .with_title(PILL_WINDOW_TITLE)
                .with_inner_size([pill::PILL_WIDTH, height])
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
                        actions = pill::render_pill_ui(ui, p, &view, entry, focus);
                        used = (ui.min_rect().height() + 4.0).ceil();
                    });
                if actions.drag {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    lifted = None;
                }
                if focus {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                keep_on_screen(ctx, height, &mut lifted);
            },
        );
        self.pill_lifted = lifted;
        // The window is as high as what is in it, from the next frame on.
        if used != self.pill_height {
            self.pill_height = used;
            ctx.request_repaint();
        }
        self.card_hovered = actions.card_hovered;
        // The AI's pictures leave the pill out.
        self.pill_exclusion.sync(true);
        actions
    }

    pub(super) fn pill_actions(&mut self, act: PillActions, ctx: &egui::Context) {
        if act.typed {
            self.typed_at = Some(Instant::now());
        }
        if act.skip && self.model.soon.is_some() || act.close_card && self.model.soon.is_some() {
            self.model.skip_soon();
        } else if (act.ready || act.skip)
            && let Some(task) = self.model.take_turn(act.ready)
        {
            self.model.run_mode = RunMode::TextOnly;
            self.model.prompt = task;
            self.start_task(ctx);
        }
        if act.leave {
            self.model.hide_card();
            if self.model.turn.take().is_some() {
                self.model.push_log(LogKind::System, "Left as it is.");
            }
        }
        if act.do_it
            && let Some(words) = self.model.take_ignored()
        {
            self.model.push_log(LogKind::System, format!("New instruction: {words}"));
            self.send_op(LiveVoiceOp::Command(words));
        }
        if act.close_card || act.open_main {
            self.model.hide_card();
        }
        if act.open_main {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if let Some(yes) = act.confirm
            && let Some(run) = &self.active_run
        {
            run.decide(yes, self.tx.clone(), ctx.clone());
        }
        if act.pause {
            self.pause();
        }
        if act.resume {
            self.resume();
        }
        if act.edit {
            if self.model.phase == "editing" {
                self.send_op(LiveVoiceOp::CancelEdit);
            } else if self.model.running {
                self.send_op(LiveVoiceOp::Edit);
            } else {
                self.model.entry_open = !self.model.entry_open;
                self.model.entry_focus = self.model.entry_open;
            }
        }
        if act.entry_run {
            self.run_entry(ctx);
        }
        if act.mic {
            if self.model.running && self.model.run_mode == RunMode::VoiceMode {
                self.handle_toggle_mute();
            } else {
                self.handle_voice_mode_click(ctx);
            }
        }
        if act.text_only {
            self.handle_text_only_click();
        }
    }

    /// Nothing more to hear or to answer.
    pub(super) fn quiet_end(&mut self, result: &str) {
        if result == "failed" && !self.model.reported {
            self.model.show_reply("failed");
        }
        if result == "stopped" {
            self.model.hide_card();
            self.speak("stopped");
        }
    }
}

/// Near the lower edge of the screen, the pill makes room for its card and goes back afterwards.
fn keep_on_screen(ctx: &egui::Context, height: f32, lifted: &mut Option<f32>) {
    let (at, screen) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().monitor_size));
    let (Some(at), Some(screen)) = (at, screen) else { return };
    let move_to = |y: f32| {
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(at.min.x, y)));
    };
    match *lifted {
        Some(y) if y + height <= screen.y => {
            *lifted = None;
            move_to(y);
        }
        None if at.min.y > 0.0 && at.min.y < screen.y && at.min.y + height > screen.y => {
            *lifted = Some(at.min.y);
            move_to((screen.y - height).max(0.0));
        }
        _ => {}
    }
}

/// Dollars for a token in and a token out, from the saved list of OpenRouter.
pub(super) fn price(list: &[u8], name: &str) -> Option<(f64, f64)> {
    let list: serde_json::Value = serde_json::from_slice(list).ok()?;
    let short = name.split(':').next().unwrap_or_default();
    let find = |name: &str| list.as_array()?.iter().find(|m| m["id"].as_str() == Some(name));
    let model = find(name).or_else(|| find(short))?;
    Some((model["p"].as_f64()?, model["c"].as_f64()?))
}

pub(super) fn open_folder(folder: Option<&std::path::Path>) {
    if let Some(folder) = folder
        && cfg!(all(target_os = "linux", not(test)))
    {
        let _ = std::process::Command::new("xdg-open").arg(folder).spawn();
    }
}
