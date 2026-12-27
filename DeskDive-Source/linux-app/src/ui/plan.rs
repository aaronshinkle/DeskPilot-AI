//! The Schedule window, skill files, and the AIs that need no key.
use super::*;
use deskpilot_app_core::{skill_files, text::preview};
use std::path::{Path, PathBuf};

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Asks for a file with the dialog of the desktop. `save`: the name to suggest for a new one.
/// None: closed without a choice.
fn ask_file(save: Option<&str>) -> Result<Option<PathBuf>, String> {
    let mut ask = std::process::Command::new("zenity");
    ask.args(["--file-selection", "--title=DeskPilot AI"]);
    match save {
        Some(name) => ask.args(["--save", "--confirm-overwrite", &format!("--filename={name}")]),
        None => ask.arg("--file-filter=Skill files | *.md"),
    };
    let done = ask.stdin(std::process::Stdio::null()).output().map_err(|_| "The file window could not be opened, because the program zenity is missing. Use Open Folder instead.".to_owned())?;
    let file = String::from_utf8_lossy(&done.stdout).trim_end_matches(['\r', '\n']).to_owned();
    Ok((done.status.success() && !file.is_empty()).then(|| file.into()))
}

impl AppModel {
    /// A skill file the person picked. It is a draft until they click Save.
    pub(super) fn import_skill(&mut self, file: &Path) {
        let skill = skill_files::read(file);
        self.skills_error = if !skill.problem.is_empty() {
            format!("This file cannot be used. {}", skill.problem)
        } else if skill.steps.chars().count() > MAX_NOTE {
            format!("\"{}\" is too long to edit here. Put its folder into the skills folder instead (Open Folder).", skill.name)
        } else if self.draft_skills.len() >= MAX_SKILLS {
            format!("Only {MAX_SKILLS} skills are allowed.")
        } else {
            self.draft_skills.push((skill.name, skill.steps));
            self.skills_note = "Read the steps first: the AI will follow them. Then click Save.".into();
            return;
        };
        self.skills_note.clear();
    }

    /// Writes a skill as a file where the person said.
    pub(super) fn write_skill(&mut self, file: &Path, text: &str) {
        match std::fs::write(file, text) {
            Ok(()) => {
                self.skills_error.clear();
                self.skills_note = format!("Saved as {}", file.display());
            }
            Err(e) => self.skills_error = format!("Could not save {}: {e}", file.display()),
        }
    }
}

impl DeskPilotApp {
    fn pick_file(&self, ctx: &egui::Context, save: Option<String>) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let event = match ask_file(save.as_ref().map(|_| "SKILL.md")) {
                Ok(None) => return,
                Ok(Some(file)) => EngineEvent::Picked { save, file },
                Err(why) => EngineEvent::Note("MEMORY", why),
            };
            let _ = tx.send(event);
            ctx.request_repaint();
        });
    }

    /// The button "Schedule", with the number of tasks that are on.
    pub(super) fn schedule_button(&mut self, ui: &mut egui::Ui) {
        let n = self.model.planned.iter().filter(|p| p.on).count();
        let label = if n > 0 { format!("Schedule ({n})") } else { "Schedule".into() };
        let button = ui.button(label).on_hover_text("Do a task at a set time on the days you choose, while DeskPilot is open");
        self.spot("schedule", button.rect);
        if button.clicked() {
            let m = &mut self.model;
            m.show_schedule = true;
            m.plan_note.clear();
            if m.plan_task.is_empty() && !m.running {
                m.plan_task = m.state.prompts.first().cloned().unwrap_or_default();
            }
        }
    }

    pub(super) fn render_schedule(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.model.show_schedule {
            return;
        }
        let m = &mut self.model;
        let (mut open, mut add, mut changed, mut gone) = (true, false, false, None);
        let title = |ui: &mut egui::Ui, text: &str| ui.label(RichText::new(text).size(11.0).strong().color(p.accent));
        egui::Window::new("Schedule").anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(560.0)
            .show(ctx, |ui| {
                title(ui, "NEW SCHEDULED TASK");
                ui.label(RichText::new("Works while DeskPilot is open and the computer is on and unlocked. If something is in the way, it waits up to 30 minutes. A card appears 10 seconds before the start, so you can skip it.").size(12.0).color(p.text_muted));
                ui.add_space(6.0);
                ui.add(TextEdit::multiline(&mut m.plan_task).desired_rows(2).desired_width(f32::INFINITY).hint_text("For example: do my morning setup"));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (on, day) in m.plan_days.iter_mut().zip(DAYS) {
                        ui.checkbox(on, day);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("At").size(12.5).color(p.text_muted));
                    let time = ui.add(TextEdit::singleline(&mut m.plan_time).desired_width(90.0).char_limit(10));
                    add = time.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    add |= ui.button("Add").clicked();
                    ui.add(egui::Label::new(RichText::new(&m.plan_note).size(12.0).color(p.warn)).wrap());
                });
                ui.add_space(10.0);
                title(ui, "YOUR SCHEDULE");
                if m.planned.is_empty() {
                    ui.label(RichText::new("Nothing is scheduled.").size(12.5).color(p.text_muted));
                }
                ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for (i, one) in m.planned.iter_mut().enumerate() {
                        Self::card_frame(p).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                changed |= ui.checkbox(&mut one.on, "").on_hover_text("On or off").changed();
                                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                    if ui.button("Delete").clicked() {
                                        gone = Some(i);
                                    }
                                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                        ui.label(RichText::new(one.when()).strong().color(p.text_primary));
                                        ui.add(egui::Label::new(RichText::new(preview(&one.task, 240)).size(12.0).color(p.text_muted)).wrap());
                                    });
                                });
                            });
                        });
                        ui.add_space(6.0);
                    }
                });
            });
        m.show_schedule = open;
        if let Some(i) = gone {
            m.planned.remove(i);
            changed = true;
        }
        if changed {
            m.save_state();
        }
        if add && let Some(now) = crate::model::moment() {
            m.add_planned(&now);
        }
    }

    /// In the window Memory & Skills: skills that came as files.
    pub(super) fn skill_file_list(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Skill Files").strong().size(13.0).color(p.text_primary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Open Folder").clicked() {
                    let folder = self.model.skill_folder();
                    let opened = std::fs::create_dir_all(&folder)
                        .and_then(|()| std::process::Command::new("xdg-open").arg(&folder).spawn());
                    match opened {
                        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
                        Err(e) => self.model.skills_error = format!("Could not open {}: {e}", folder.display()),
                    }
                }
                if ui.button("Refresh").clicked() {
                    self.model.skill_files = skill_files::all(&self.model.skill_folder());
                }
            });
        });
        ui.label(RichText::new("Put a folder with a SKILL.md file in the skills folder and it is used when a task names it or fits its description. Only add files you trust: the AI follows their steps.").size(12.0).color(p.text_muted));
        if self.model.skill_files.is_empty() {
            ui.label(RichText::new("No skill files yet.").size(12.0).color(p.text_muted));
        }
        for file in &self.model.skill_files {
            if file.problem.is_empty() {
                ui.label(RichText::new(&file.name).size(12.5).color(p.text_primary)).on_hover_text(preview(&file.description, 300));
            } else {
                let name = if file.name.is_empty() { &file.folder } else { &file.name };
                ui.label(RichText::new(format!("{name}  -  not used: {}", file.problem)).size(12.5).color(p.warn)).on_hover_text(&file.folder);
            }
        }
    }

    pub(super) fn import_button(&self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if ui.button("Import").on_hover_text("Read a SKILL.md file").clicked() {
            self.pick_file(ctx, None);
        }
    }

    /// Saves the draft skill with this number as a file.
    pub(super) fn export_skill(&mut self, i: usize, ctx: &egui::Context) {
        let Some((name, steps)) = self.model.draft_skills.get(i).cloned() else { return };
        let bad = if name.trim().is_empty() || steps.trim().is_empty() {
            Err("A skill needs a name and steps before it can be exported.".into())
        } else {
            deskpilot_app_core::skills::check_skills("", &mut vec![(name.clone(), steps.clone())])
        };
        match bad {
            Err(why) => self.model.skills_error = why,
            Ok(()) => self.pick_file(ctx, Some(skill_files::write(&name, &steps, ""))),
        }
    }

    /// In the window API Keys: a service that works without one. Returns true once it was chosen.
    pub(super) fn keyless(&mut self, ui: &mut egui::Ui, svc: &'static catalog::Service, p: &Palette) -> bool {
        let ready = self.model.found.ready(svc, &self.model.key_saved);
        let text = match (svc.id, ready) {
            (catalog::CHATGPT, true) => "Uses the ChatGPT sign-in of the Codex program on this computer. Pictures of the screen go to OpenAI. When the limit of your plan is reached, DeskPilot says so and stops.",
            (catalog::CHATGPT, false) => "Works with a ChatGPT plan instead of a key. Install OpenAI's Codex program, run \"codex login\" once in a terminal, then open this window again.",
            (_, true) => "Free, and no picture leaves this computer. It is slower and makes more mistakes than the big models.",
            (_, false) => "Free models on this computer. Install Ollama, get a model that can see pictures and use tools (\"ollama pull qwen3-vl:8b\"), then open this window again.",
        };
        ui.label(RichText::new(text).size(12.0).color(p.text_muted));
        if !ready {
            return false;
        }
        let label = if svc.id == catalog::CHATGPT { "Use my ChatGPT plan".into() } else { format!("Use {}", self.model.found.first(svc)) };
        if !ui.button(label).clicked() {
            return false;
        }
        self.model.select_provider(svc.id);
        self.model.model_slug = self.model.found.first(svc);
        true
    }
}
