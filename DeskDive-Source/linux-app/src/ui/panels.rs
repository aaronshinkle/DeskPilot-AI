//! The lower part of the window (Activity, History, Console), one run in full, the scoreboard and
//! the choices.
use super::*;
use crate::{
    activity::{self, Tone},
    model::{BACKUP_MODELS, CLICK_CHECKS, STRONGER_MODELS, stronger_for},
    pill::tone_color,
    sound::Sound,
};
use deskpilot_app_core::state::RunEntry;
use std::collections::BTreeMap;

/// A replay runs four times as fast as the task did.
const EVERY: Duration = Duration::from_millis(250);

fn result_color(p: &Palette, result: &str) -> Color32 {
    match result {
        "completed" => p.ok,
        "stopped" | "needs_input" => p.warn,
        _ => p.danger,
    }
}

fn result_name(result: &str) -> String {
    result.replace("needs_input", "needs you").to_uppercase()
}

/// "12.3s", or "1:05" as the Windows version writes it.
fn seconds(duration: &str) -> f64 {
    let plain = duration.trim_end_matches('s').parse();
    plain.unwrap_or_else(|_| deskpilot_app_core::text::seconds(duration) as f64)
}

fn cost_text(cost: Option<f64>) -> String {
    cost.map(|c| format!("${c:.3}")).unwrap_or_default()
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Score {
    pub runs: i64,
    pub done: i64,
    pub clicks: i64,
    pub landed: i64,
    pub secs: f64,
    pub steps: i64,
    pub step_secs: f64,
    pub priced: i64,
    pub cost: f64,
}

/// How each model has done on this computer. Best clicks first.
pub(super) fn scores(runs: &[RunEntry]) -> Vec<(String, Score)> {
    let mut all = BTreeMap::<String, Score>::new();
    for r in runs {
        let s = all.entry(r.model.clone()).or_default();
        s.runs += 1;
        s.done += i64::from(r.result == "completed");
        s.secs += seconds(&r.duration);
        s.clicks += r.clicks.unwrap_or(0);
        s.landed += r.landed.unwrap_or(0);
        if let Some(cost) = r.cost {
            s.priced += 1;
            s.cost += cost;
        }
        // The time of a spoken task includes listening, so it says nothing about the model.
        let steps = r.summary.split_once(" steps").and_then(|(n, _)| n.parse::<i64>().ok());
        if let Some(steps) = steps.filter(|n| *n > 0 && !r.voice) {
            s.steps += steps;
            s.step_secs += seconds(&r.duration);
        }
    }
    let rate = |s: &Score| if s.clicks > 0 { s.landed as f64 / s.clicks as f64 } else { -1.0 };
    let mut all: Vec<_> = all.into_iter().collect();
    all.sort_by(|a, b| rate(&b.1).total_cmp(&rate(&a.1)).then(b.1.runs.cmp(&a.1.runs)));
    all
}

impl DeskPilotApp {
    pub(super) fn bottom_card(&mut self, ui: &mut egui::Ui, p: &Palette, recheck: &mut bool) {
        Self::card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                let runs = self.model.state.runs.len();
                for (tab, label) in [
                    (BottomTab::Activity, "ACTIVITY".to_owned()),
                    (BottomTab::History, format!("HISTORY ({runs})")),
                    (BottomTab::Console, "CONSOLE".to_owned()),
                ] {
                    let here = self.model.active_tab == tab;
                    let color = if here { p.text_primary } else { p.text_muted };
                    let text = RichText::new(label).size(11.0).strong().color(color);
                    let button = ui.selectable_label(here, text);
                    if tab == BottomTab::History {
                        self.spot("history", button.rect);
                    }
                    if button.clicked() {
                        self.model.active_tab = tab;
                        self.model.save_state();
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.model.active_tab == BottomTab::Console {
                        if ui.button("Clear Log").clicked() {
                            self.model.logs.clear();
                        }
                        if ui.button("Save Log...").on_hover_text("Writes the console into a file in the folder with your settings").clicked() {
                            self.save_log();
                        }
                        if ui.button("Copy Log").clicked() {
                            let lines: Vec<_> = self.model.logs.iter().map(|l| l.text.as_str()).collect();
                            ui.ctx().copy_text(lines.join("\n"));
                        }
                    }
                    if ui
                        .button("Debug Report")
                        .on_hover_text("Saves the story of the last run in one file that any AI can read. It has no keys.")
                        .clicked()
                    {
                        self.save_debug_report();
                    }
                    let doctor = ui.button("Doctor Check").on_hover_text("Tests the display, the key and the AI service");
                    self.spot("doctor", doctor.rect);
                    if doctor.clicked() {
                        *recheck = true;
                    }
                    if ui.button("Files").on_hover_text("Opens the folder with your settings and logs").clicked() {
                        super::flow::open_folder(self.model.state_path.parent());
                    }
                    if ui.button("Scoreboard").on_hover_text("Which models have clicked best here, and what they cost").clicked() {
                        self.model.show_scores = true;
                    }
                    if ui.checkbox(&mut self.model.auto_scroll, "Auto-scroll").changed() {
                        self.model.save_state();
                    }
                });
            });
            ui.add_space(8.0);
            Frame::new()
                .fill(p.input)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    let follow = self.model.auto_scroll && self.model.active_tab != BottomTab::History;
                    // Each tab keeps its own place.
                    ScrollArea::vertical()
                        .id_salt(self.model.active_tab as u8)
                        .min_scrolled_height(220.0)
                        .max_height(260.0)
                        .stick_to_bottom(follow)
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            match self.model.active_tab {
                                BottomTab::Activity => self.activity_tab(ui, p),
                                BottomTab::History => self.history_tab(ui, p),
                                BottomTab::Console => self.console_tab(ui, p),
                            }
                        });
                });
        });
    }

    fn console_tab(&self, ui: &mut egui::Ui, p: &Palette) {
        for line in &self.model.logs {
            let color = match line.kind {
                LogKind::Error => p.danger,
                LogKind::Warn => p.warn,
                LogKind::System => p.accent,
                LogKind::Answer => p.text_primary,
                LogKind::Info => p.text_body,
            };
            ui.label(RichText::new(&line.text).monospace().size(12.0).color(color));
        }
    }

    fn activity_tab(&self, ui: &mut egui::Ui, p: &Palette) {
        if self.model.activity.is_empty() {
            ui.label(RichText::new("Every step of a task shows here.").color(p.text_muted));
        }
        for row in &self.model.activity {
            if row.strong {
                ui.add_space(6.0);
            }
            let line = ui.horizontal_top(|ui| {
                let small = |text: &str, color| RichText::new(text).size(11.5).color(color);
                ui.label(small(&row.time, p.text_muted));
                let (dot, _) = ui.allocate_exact_size(Vec2::new(10.0, 16.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.5, tone_color(p, row.tone));
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if !row.took.is_empty() {
                        ui.label(small(&row.took, p.text_muted));
                        ui.label(small(&row.word, tone_color(p, row.tone)));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                        let color = match row.tone {
                            Tone::Bad | Tone::Warn | Tone::Accent if row.took.is_empty() => {
                                tone_color(p, row.tone)
                            }
                            _ => p.text_primary,
                        };
                        let mut text = RichText::new(&row.text).size(12.5).color(color);
                        if row.strong {
                            text = text.strong();
                        }
                        ui.add(egui::Label::new(text).wrap());
                    });
                });
            });
            if !row.tip.is_empty() {
                line.response.on_hover_text(&row.tip);
            }
        }
    }

    fn history_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if self.model.state.runs.is_empty() {
            ui.label(RichText::new("No tasks yet.").color(p.text_muted));
        }
        let mut open = None;
        for (n, r) in self.model.state.runs.iter().enumerate() {
            let day = r.at.get(..16).unwrap_or(&r.at).replace('T', " ");
            let head = format!("{}   {}   {day}   {}", result_name(&r.result), r.duration, cost_text(r.cost));
            let head = ui.label(RichText::new(head).size(11.0).strong().color(result_color(p, &r.result)));
            let task = deskpilot_app_core::text::preview(&r.prompt, 160);
            let task = ui.label(RichText::new(task).size(12.5).color(p.text_primary));
            let both = head.union(task).interact(egui::Sense::click());
            if both.on_hover_text("Show this run in full").clicked() {
                open = Some(n);
            }
            ui.add_space(6.0);
        }
        if open.is_some() {
            self.model.history_open = open;
            self.replay_at = 1;
            self.replay_plays = None;
        }
    }

    /// One run in full. Returns true when it should run again.
    pub(super) fn render_run(&mut self, ctx: &egui::Context, p: &Palette) -> bool {
        let Some(n) = self.model.history_open else { return false };
        let Some(r) = self.model.state.runs.get(n).cloned() else {
            self.model.history_open = None;
            return false;
        };
        let busy = self.model.is_running_or_waiting() || self.model.is_teaching();
        let (mut open, mut again) = (true, false);
        egui::Window::new("Run History")
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .collapsible(false)
            .auto_sized()
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(610.0);
                ui.label(RichText::new(result_name(&r.result)).strong().color(result_color(p, &r.result)));
                ui.label(RichText::new(&r.prompt).size(14.0).color(p.text_primary));
                let mut facts = vec![r.at.replace('T', " "), r.duration.clone(), r.model.clone()];
                if let (Some(landed), Some(clicks)) = (r.landed, r.clicks) {
                    facts.push(format!("{landed}/{clicks} clicks landed"));
                }
                facts.extend(r.cost.map(|c| format!("about ${c:.4}")));
                ui.label(RichText::new(facts.join("  |  ")).size(11.5).color(p.text_muted));
                ui.separator();
                if r.frames > 0 {
                    self.replay(ui, p, &r);
                }
                let text = if r.frames > 0 { 150.0 } else { 330.0 };
                ScrollArea::vertical().max_height(text).show(ui, |ui| {
                    ui.set_min_width(590.0);
                    let last = activity::without_signals(&r.last);
                    if !last.is_empty() {
                        ui.label(RichText::new(last).color(p.text_body));
                        ui.add_space(8.0);
                    }
                    for (n, step) in r.steps.iter().enumerate() {
                        let line = format!("{}. {step}", n + 1);
                        ui.label(RichText::new(line).monospace().size(12.0).color(p.text_body));
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Load Prompt").clicked() {
                        self.model.prompt.clone_from(&r.prompt);
                        self.model.history_open = None;
                    }
                    if ui.add_enabled(!busy && !r.voice, egui::Button::new("Run Again")).clicked() {
                        self.model.prompt.clone_from(&r.prompt);
                        self.model.history_open = None;
                        again = true;
                    }
                    let way = self.way_for(&r);
                    if ui
                        .add_enabled(way.is_some(), egui::Button::new("Save as Skill"))
                        .on_hover_text("Turns what worked into steps you can check, name and use again")
                        .on_disabled_hover_text("Only for a finished task of several steps that was remembered")
                        .clicked()
                        && let Some(how) = way
                    {
                        let name: Vec<_> = r.prompt.split_whitespace().take(6).collect();
                        let name = name.join(" ").chars().take(60).collect();
                        self.model.history_open = None;
                        self.model.open_teach_draft(name, how);
                    }
                });
            });
        if !open {
            self.model.history_open = None;
        }
        again
    }

    /// One picture of the run, with a slider and a button that plays them.
    fn replay(&mut self, ui: &mut egui::Ui, p: &Palette, r: &RunEntry) {
        let folder = std::path::Path::new(&r.replay);
        let all = r.frames.max(1) as usize;
        self.replay_at = self.replay_at.clamp(1, all);
        ui.horizontal(|ui| {
            let plays = self.replay_plays.is_some();
            if ui.button(if plays { "Hold" } else { "Play" }).clicked() {
                self.replay_plays = (!plays).then(|| Instant::now() + EVERY);
                if !plays && self.replay_at == all {
                    self.replay_at = 1;
                }
            }
            ui.spacing_mut().slider_width = 420.0;
            let slider = egui::Slider::new(&mut self.replay_at, 1..=all).show_value(false);
            if ui.add(slider).changed() {
                self.replay_plays = None;
            }
            ui.label(RichText::new(format!("{} of {all}", self.replay_at)).color(p.text_muted));
        });
        if let Some(next) = self.replay_plays {
            if Instant::now() >= next {
                self.replay_at = (self.replay_at + 1).min(all);
                self.replay_plays = (self.replay_at < all).then(|| Instant::now() + EVERY);
            }
            ui.ctx().request_repaint_after(EVERY / 4);
        }
        let file = crate::replay::picture(folder, self.replay_at);
        if self.replay_shown.as_ref().is_none_or(|(shown, _)| *shown != file) {
            let picture = std::fs::read(&file).ok().and_then(|jpeg| image::load_from_memory(&jpeg).ok()).map(|i| {
                let i = i.to_rgb8();
                let size = [i.width() as usize, i.height() as usize];
                let i = egui::ColorImage::from_rgb(size, &i);
                ui.ctx().load_texture("replay", i, egui::TextureOptions::LINEAR)
            });
            self.replay_shown = Some((file, picture));
        }
        match self.replay_shown.as_ref().and_then(|(_, picture)| picture.as_ref()) {
            Some(picture) => {
                // Smaller in a small window, so that the buttons below stay in it.
                let high = (ui.ctx().screen_rect().height() - 420.0).clamp(120.0, 330.0);
                ui.add(egui::Image::new(picture).max_size(Vec2::new(590.0, high)));
            }
            None => {
                ui.label(RichText::new("This picture is not there any more.").color(p.text_muted));
            }
        }
    }

    fn way_for(&self, r: &RunEntry) -> Option<String> {
        let plain = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        let task = plain(&r.prompt);
        let ways = self.model.learned().all().ok().filter(|_| r.result == "completed")?;
        ways.into_iter().rev().find(|w| plain(&w.task) == task).map(|w| w.how)
    }

    pub(super) fn render_scores(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut open = self.model.show_scores;
        egui::Window::new("Scoreboard")
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .collapsible(false)
            .auto_sized()
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(700.0);
                ui.label(RichText::new("How each model has done on this computer. \"Clicks landed\" counts clicks that the engine saw take effect. \"Per step\" is the time from one step to the next in typed tasks. Best clicks first.").color(p.text_muted));
                ui.add_space(8.0);
                if self.model.state.runs.is_empty() {
                    ui.label("No runs yet. Run a few tasks and come back.");
                    return;
                }
                egui::Grid::new("scores").striped(true).spacing([18.0, 8.0]).show(ui, |ui| {
                    for head in ["MODEL", "RUNS", "FINISHED", "CLICKS LANDED", "PER STEP", "AVG TIME", "AVG COST"] {
                        ui.label(RichText::new(head).size(11.0).strong().color(p.accent));
                    }
                    ui.end_row();
                    for (model, s) in scores(&self.model.state.runs) {
                        let or = |yes: bool, text: String| if yes { text } else { "-".into() };
                        ui.label(RichText::new(model).strong().color(p.text_primary));
                        ui.label(s.runs.to_string());
                        ui.label(format!("{}/{}", s.done, s.runs));
                        let rate = 100.0 * s.landed as f64 / s.clicks.max(1) as f64;
                        ui.label(or(s.clicks > 0, format!("{rate:.0}%  ({}/{})", s.landed, s.clicks)));
                        ui.label(or(s.steps > 0, format!("{:.1} s", s.step_secs / s.steps.max(1) as f64)));
                        ui.label(format!("{:.0} s", s.secs / s.runs as f64));
                        ui.label(or(s.priced > 0, format!("${:.3}", s.cost / s.priced.max(1) as f64)));
                        ui.end_row();
                    }
                });
            });
        self.model.show_scores = open;
    }

    /// The choices for the next task that belong to the model.
    pub(super) fn click_options(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let before = self.model.extras.clone();
        let x = &mut self.model.extras;
        let mut stronger = None;
        let mut backup = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Clicks:").size(11.5).color(p.text_muted));
            let now = CLICK_CHECKS.iter().find(|c| c.0 == x.click_check).unwrap_or(&CLICK_CHECKS[0]);
            egui::ComboBox::from_id_salt("clicks_combo")
                .width(170.0)
                .selected_text(now.1)
                .show_ui(ui, |ui| {
                    for (id, label, hint) in CLICK_CHECKS {
                        if ui.selectable_label(id == now.0, label).on_hover_text(hint).clicked() {
                            x.click_check = id.into();
                        }
                    }
                })
                .response
                .on_hover_text(now.2);
            ui.label(RichText::new("If stuck:").size(11.5).color(p.text_muted));
            let short = |slug: &str| slug.split_once('/').map_or("Keep my model", |(_, name)| name).to_owned();
            let tip = "When three steps in a row have no effect, this model takes over until things work again. It uses the same service and key as your model, and costs more for those steps.";
            egui::ComboBox::from_id_salt("stronger_combo")
                .width(170.0)
                .selected_text(short(&self.model.stronger))
                .show_ui(ui, |ui| {
                    for slug in std::iter::once("").chain(STRONGER_MODELS) {
                        if ui.selectable_label(self.model.stronger == slug, short(slug)).clicked() {
                            stronger = Some(slug);
                        }
                    }
                })
                .response
                .on_hover_text(tip);
            ui.label(RichText::new("If no answer:").size(11.5).color(p.text_muted));
            let name = |slug: &str| slug.split_once('/').map_or("No backup", |(_, name)| name).to_owned();
            egui::ComboBox::from_id_salt("backup_combo")
                .width(170.0)
                .selected_text(name(&self.model.backup))
                .show_ui(ui, |ui| {
                    for slug in std::iter::once("").chain(BACKUP_MODELS) {
                        if ui.selectable_label(self.model.backup == slug, name(slug)).clicked() {
                            backup = Some(slug);
                        }
                    }
                })
                .response
                .on_hover_text("When your model does not answer three times in a row, this one goes on with the task. It uses the same service and key, and has its own price.");
            ui.checkbox(&mut x.read_pages, "Look things up without the browser").on_hover_text("The AI may read public web pages as text. That takes about a second instead of many clicks. It is never signed in, and every page shows in the console.");
            ui.checkbox(&mut x.quick, "Quick clicks (Gemini Decision 2)").on_hover_text("The AI plans several clicks at once by name, and a small fast model from Google finds them. Needs your own Google Gemini key, and Google charges for each use. The names of buttons and links on the screen go to Google.");
        });
        if let Some(slug) = stronger.filter(|slug| *slug != self.model.stronger) {
            self.model.stronger = slug.into();
            self.model.save_state();
            let (kind, text) = if slug.is_empty() {
                (LogKind::Info, "If stuck: keep my model.".to_owned())
            } else if stronger_for(slug, &self.model.provider_id, &self.model.model_slug).is_empty() {
                (LogKind::Warn, format!("If stuck: {slug}. It is not used with your present model, because it needs the same service and must be a different model."))
            } else {
                (LogKind::Info, format!("If stuck: {slug} takes over after three steps without any effect, until things work again. It costs more per step."))
            };
            self.model.push_log(kind, text);
        }
        if let Some(slug) = backup.filter(|slug| *slug != self.model.backup) {
            self.model.backup = slug.into();
            self.model.save_state();
            let later = if self.model.is_running_or_waiting() { " Takes effect at the next task." } else { "" };
            let (kind, text) = if slug.is_empty() {
                (LogKind::Info, format!("If no answer: keep trying my model.{later}"))
            } else if stronger_for(slug, &self.model.provider_id, &self.model.model_slug).is_empty() {
                (LogKind::Warn, format!("If no answer: {slug}. It is not used with your present model, because it needs the same service and must be a different model."))
            } else {
                (LogKind::Info, format!("If no answer: {slug} goes on with the task when your model does not answer three times in a row. It has its own price.{later}"))
            };
            self.model.push_log(kind, text);
        }
        if self.model.extras == before {
            return;
        }
        let later = if self.model.is_running_or_waiting() { " Takes effect at the next task." } else { "" };
        if self.model.extras.quick && !before.quick && !self.model.key_saved.get("gemini").copied().unwrap_or(false) {
            self.model.push_log(LogKind::Warn, "QUICK: Quick clicks need a Google Gemini key. Add one with the API Keys button. Until then clicks work as before.");
        } else {
            self.model.push_log(LogKind::Info, format!("Choices for clicks and pages saved.{later}"));
        }
        self.model.save_state();
    }

    /// The choices about what DeskPilot shows and plays. They count at once.
    pub(super) fn comfort_options(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let m = &mut self.model;
        let mut changed = false;
        let mut test = None;
        let mut pill_at = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("OPTIONS").size(10.5).strong().color(p.text_muted));
            let pill = ui.checkbox(&mut m.show_hud, "Show Pill").on_hover_text("The small bar at the top of the screen. The AI never sees it");
            pill_at = Some(pill.rect);
            changed |= pill.changed();
            let card = ui.checkbox(&mut m.reply_card, "Reply card").on_hover_text("A small card at the pill with the last answer, or with the reason when a task pauses or fails");
            if card.changed() {
                m.hide_card();
                changed = true;
            }
            changed |= ui.checkbox(&mut m.record_replays, "Record replays").on_hover_text("Saves a small picture of the screen every second while a task runs, to look at in the history. They stay on this computer. The newest 20 runs are kept").changed();
            changed |= ui.checkbox(&mut m.shift_space, "Shift+Space starts/stops").on_hover_text("In any window: stops a running task. Otherwise starts what you typed, or opens the box to type a task. In Voice Mode it starts listening. Typing capitals with Shift held does not count.").changed();
            changed |= ui.checkbox(&mut m.keep_awake, "Keep screen awake").on_hover_text("The screen does not go dark while a task runs or repeats. Afterwards everything is as before").changed();
            let speak = ui.checkbox(&mut m.speak_replies, "Speak replies").on_hover_text("After a task, read the answer aloud. A natural voice came with DeskPilot");
            if speak.changed() {
                changed = true;
                if !m.speak_replies {
                    test = Some(Sound::Quiet);
                }
            }
            let click = ui.checkbox(&mut m.click_sound, "Click sound").on_hover_text("Plays a soft tick each time DeskPilot clicks");
            if click.changed() {
                changed = true;
                if m.click_sound {
                    test = Some(Sound::Click);
                }
            }
            let saber = ui.checkbox(&mut m.saber_sound, "Lightsaber sound").on_hover_text("A soft hum each time DeskPilot moves the mouse. Silent while the microphone is open");
            if saber.changed() {
                changed = true;
                if m.saber_sound {
                    test = Some(Sound::Swing);
                }
            }
        });
        if changed {
            m.save_state();
        }
        if let Some(at) = pill_at {
            self.spot("pill", at);
        }
        if let Some(sound) = test {
            self.sounds.play(sound);
        }
    }
}
