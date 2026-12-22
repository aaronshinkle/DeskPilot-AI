//! DeskPilot AI Stage 3 unified window (0.7.0 layout in egui/eframe).
use crate::{
    engine::{self, ActiveRun, EngineEvent},
    model::{
        APP_VERSION, AppModel, BottomTab, HIGH_END_MODELS, HealthLevel, LogKind, QUICK_MODELS,
        RunMode,
    },
    theme::{self, Palette},
};
use deskpilot_app_core::catalog;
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
        let (tx, rx) = mpsc::channel();
        Self {
            model,
            tx,
            rx,
            active_run: None,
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

    fn start_task(&mut self, ctx: &egui::Context) {
        let prompt = self.model.prompt.trim().to_owned();
        if prompt.is_empty() || self.model.running {
            return;
        }
        // Persist current provider/model before starting.
        let _ = engine::apply_provider_model(&self.model.provider_id, &self.model.model_slug);
        self.model.begin_run(&prompt);
        match ActiveRun::start(prompt, self.tx.clone(), ctx.clone()) {
            Ok(run) => self.active_run = Some(run),
            Err(e) => {
                self.model.push_log(LogKind::Error, e.clone());
                self.model.finish_run("failed", &e);
            }
        }
    }

    fn stop_task(&mut self) {
        if let Some(run) = self.active_run.take() {
            self.model.push_log(LogKind::System, "■ Emergency Stop requested.");
            run.stop();
        }
    }

    fn drain_events(&mut self) {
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
                EngineEvent::Finished { result, summary } => {
                    self.active_run = None;
                    self.model.finish_run(&result, &summary);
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
        egui::Window::new("API Keys")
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
                ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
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
}

impl eframe::App for DeskPilotApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.theme_applied != Some(self.model.light_mode) {
            theme::apply(ctx, self.model.light_mode);
            self.theme_applied = Some(self.model.light_mode);
        }
        if !self.startup_health_sent {
            self.startup_health_sent = true;
            self.trigger_health_check(ctx);
        }
        self.drain_events();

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

                        ui.add_space(10.0);
                        // Mode + Action Buttons Row
                        ui.horizontal_wrapped(|ui| {
                            ui.radio_value(&mut self.model.run_mode, RunMode::TextOnly, "Text Only");
                            ui.radio_value(&mut self.model.run_mode, RunMode::VoiceMode, "Voice Mode")
                                .on_hover_text("Microphone & Whisper voice arrive in Stage 5");
                            if ui
                                .checkbox(&mut self.model.show_hud, "Show HUD Pill")
                                .on_hover_text("Floating X11 pill arrives in Stage 4")
                                .changed()
                            {
                                self.model.save_state();
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let stop_btn = egui::Button::new(
                                    RichText::new("■  EMERGENCY STOP")
                                        .strong()
                                        .size(13.0)
                                        .color(Color32::WHITE),
                                )
                                .fill(if self.model.running {
                                    p.danger
                                } else {
                                    p.danger_bg
                                })
                                .corner_radius(CornerRadius::same(10))
                                .min_size(Vec2::new(170.0, 36.0));
                                if ui.add_enabled(self.model.running, stop_btn).clicked() {
                                    self.stop_task();
                                }

                                let can_run =
                                    !self.model.running && !self.model.prompt.trim().is_empty();
                                let run_btn = egui::Button::new(
                                    RichText::new("▶  Run Task")
                                        .strong()
                                        .size(13.5)
                                        .color(Color32::WHITE),
                                )
                                .fill(p.accent)
                                .corner_radius(CornerRadius::same(10))
                                .min_size(Vec2::new(135.0, 36.0));
                                if ui.add_enabled(can_run, run_btn).clicked() {
                                    run_now = true;
                                }
                            });
                        });
                    });

                    ui.add_space(12.0);

                    // === BOTTOM CARD: LIVE OUTPUT CONSOLE & RUN HISTORY ===
                    Self::card_frame(&p).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(
                                    self.model.active_tab == BottomTab::Console,
                                    RichText::new("LIVE OUTPUT CONSOLE").size(11.0).strong(),
                                )
                                .clicked()
                            {
                                self.model.active_tab = BottomTab::Console;
                            }
                            if ui
                                .selectable_label(
                                    self.model.active_tab == BottomTab::History,
                                    RichText::new(format!(
                                        "RUN HISTORY ({})",
                                        self.model.state.runs.len()
                                    ))
                                    .size(11.0)
                                    .strong(),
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
                                            .min_scrolled_height(180.0)
                                            .max_height(240.0)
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
                                    .min_scrolled_height(180.0)
                                    .max_height(240.0)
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
        self.stop_task();
        self.model.save_state();
    }
}
