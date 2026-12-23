//! Single floating X11 pill window and screenshot capture-exclusion registration.
//!
//! - Strictly ONE pill (the engine uses NoopOverlay so its built-in pill never opens).
//! - Excluded from X11 screenshots via DeskDive's `ExternalPillRegistration` (XComposite +
//!   synchronized unmap/remap fallback).
//! - Mic icon is always drawn as a microphone, with a slashed circle ONLY when muted.
use crate::theme::Palette;
use egui::{Color32, CornerRadius, Frame, Margin, Pos2, Rect, RichText, Stroke, Vec2};

pub const PILL_WINDOW_TITLE: &str = "DeskPilot AI Pill";

pub fn main_window_title() -> String {
    format!("DeskPilot AI {}", crate::model::APP_VERSION)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PillActions {
    pub toggle_repeat: bool,
    pub toggle_mute: bool,
    pub stop: bool,
    pub teach_start: bool,
    pub teach_done: bool,
    pub teach_pause: bool,
    pub teach_cancel: bool,
}

/// Manages X11 capture-exclusion registration for the floating pill viewport window.
pub struct PillExclusion {
    #[cfg(target_os = "linux")]
    reg: Option<deskdive::desktop::x11::ExternalPillRegistration>,
    #[cfg(target_os = "linux")]
    last_visible: bool,
}

impl Default for PillExclusion {
    fn default() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            reg: None,
            #[cfg(target_os = "linux")]
            last_visible: false,
        }
    }
}

impl PillExclusion {
    /// Ensures the pill window is registered with DeskDive's X11 HUD capture-exclusion registry.
    pub fn sync(&mut self, visible: bool) -> bool {
        #[cfg(target_os = "linux")]
        {
            if visible && self.reg.is_none() {
                if let Some(win) = find_x11_window_by_title(PILL_WINDOW_TITLE) {
                    if let Ok(reg) = deskdive::desktop::x11::ExternalPillRegistration::register(win)
                    {
                        self.reg = Some(reg);
                        self.last_visible = true;
                        return true;
                    }
                }
            }
            if !visible {
                // egui destroys the deferred viewport X11 window when hidden, so drop the stale
                // registration and re-register the newly created X11 window ID when shown again.
                if let Some(reg) = self.reg.take() {
                    reg.set_visible(false);
                    drop(reg);
                }
                self.last_visible = false;
                return false;
            }
            if let Some(reg) = &self.reg {
                if self.last_visible != visible {
                    reg.set_visible(visible);
                    self.last_visible = visible;
                }
                return true;
            }
            false
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = visible;
            false
        }
    }

    pub fn is_registered(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.reg.is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }
}

#[cfg(target_os = "linux")]
fn find_x11_window_by_title(target: &str) -> Option<u32> {
    use x11rb::{connection::Connection as _, protocol::xproto::{AtomEnum, ConnectionExt as _}};
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots[screen].root;
    let net_wm_name = conn
        .intern_atom(true, b"_NET_WM_NAME")
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.atom)
        .unwrap_or(x11rb::NONE);
    let wm_name: u32 = AtomEnum::WM_NAME.into();

    let matches = |win: u32| -> bool {
        for atom in [net_wm_name, wm_name] {
            if atom == x11rb::NONE {
                continue;
            }
            if let Some(reply) = conn
                .get_property(false, win, atom, AtomEnum::ANY, 0, 256)
                .ok()
                .and_then(|c| c.reply().ok())
            {
                if let Ok(s) = std::str::from_utf8(&reply.value) {
                    if s.trim_end_matches('\0') == target {
                        return true;
                    }
                }
            }
        }
        false
    };

    // Walk root children and one level of WM wrapper frames.
    let tree = conn.query_tree(root).ok()?.reply().ok()?;
    for &w in &tree.children {
        if matches(w) {
            return Some(w);
        }
        if let Some(sub) = conn.query_tree(w).ok().and_then(|c| c.reply().ok()) {
            for &child in &sub.children {
                if matches(child) {
                    return Some(child);
                }
            }
        }
    }
    None
}

/// Draws a crisp vector microphone icon. Draws a slashed circle ONLY when `muted` is true.
pub fn draw_mic_icon(painter: &egui::Painter, rect: Rect, muted: bool, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new((s * 0.10).max(1.4), color);

    // Microphone capsule
    let cap_w = s * 0.28;
    let cap_h = s * 0.42;
    let cap_rect = Rect::from_center_size(Pos2::new(c.x, c.y - s * 0.12), Vec2::new(cap_w, cap_h));
    painter.rect_filled(cap_rect, CornerRadius::same((cap_w * 0.5) as u8), color);

    // U-shaped pickup arc around bottom of capsule
    let arc_r = s * 0.26;
    let arc_cy = c.y - s * 0.04;
    let mut pts = Vec::with_capacity(11);
    for i in 0..=10 {
        let angle = std::f32::consts::PI * (i as f32 / 10.0); // 0..PI (bottom semicircle)
        pts.push(Pos2::new(
            c.x + arc_r * angle.cos(),
            arc_cy + arc_r * angle.sin(),
        ));
    }
    painter.add(egui::Shape::line(pts, stroke));

    // Stem & base
    let stem_top = Pos2::new(c.x, arc_cy + arc_r);
    let stem_bot = Pos2::new(c.x, c.y + s * 0.36);
    painter.line_segment([stem_top, stem_bot], stroke);
    painter.line_segment(
        [
            Pos2::new(c.x - s * 0.18, stem_bot.y),
            Pos2::new(c.x + s * 0.18, stem_bot.y),
        ],
        stroke,
    );

    // Slashed circle ONLY when muted
    if muted {
        let r = s * 0.44;
        let slash_color = Color32::from_rgb(239, 68, 68);
        let slash_stroke = Stroke::new((s * 0.11).max(1.6), slash_color);
        painter.circle_stroke(c, r, slash_stroke);
        let d = r * 0.707;
        painter.line_segment(
            [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
            slash_stroke,
        );
    }
}

/// Renders the compact floating pill contents inside the pill viewport.
#[allow(clippy::too_many_arguments)]
pub fn render_pill_ui(
    ui: &mut egui::Ui,
    p: &Palette,
    status_label: &str,
    dot_color: Color32,
    repeat_active: bool,
    muted: bool,
    mic_level: f32,
    running_or_waiting: bool,
    teach_state: crate::teach::TeachState,
) -> PillActions {
    let mut actions = PillActions::default();

    Frame::new()
        .fill(p.pill_bg)
        .stroke(Stroke::new(1.2_f32, p.border))
        .corner_radius(CornerRadius::same(22))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                // Status dot
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(dot_rect.center(), 4.5, dot_color);

                ui.label(
                    RichText::new(status_label)
                        .strong()
                        .size(12.5)
                        .color(p.text_primary),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    match teach_state {
                        crate::teach::TeachState::Watching | crate::teach::TeachState::Paused => {
                            let cancel_btn = egui::Button::new(
                                RichText::new("Cancel").size(11.5).color(p.text_primary),
                            )
                            .fill(p.input)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(14));
                            if ui.add(cancel_btn).clicked() {
                                actions.teach_cancel = true;
                            }

                            let pause_txt = if teach_state == crate::teach::TeachState::Paused {
                                "Resume"
                            } else {
                                "Pause"
                            };
                            let pause_btn = egui::Button::new(
                                RichText::new(pause_txt).size(11.5).color(p.text_primary),
                            )
                            .fill(p.input)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(14));
                            if ui.add(pause_btn).clicked() {
                                actions.teach_pause = true;
                            }

                            let done_btn = egui::Button::new(
                                RichText::new("✓ Done")
                                    .strong()
                                    .size(12.0)
                                    .color(Color32::WHITE),
                            )
                            .fill(p.accent)
                            .corner_radius(CornerRadius::same(14));
                            if ui.add(done_btn).clicked() {
                                actions.teach_done = true;
                            }
                        }
                        crate::teach::TeachState::Writing => {
                            let cancel_btn = egui::Button::new(
                                RichText::new("Cancel").size(11.5).color(Color32::WHITE),
                            )
                            .fill(p.danger)
                            .corner_radius(CornerRadius::same(14));
                            if ui.add(cancel_btn).clicked() {
                                actions.teach_cancel = true;
                            }
                        }
                        crate::teach::TeachState::Off => {
                            // Stop button
                            let stop_btn = egui::Button::new(
                                RichText::new("■ Stop")
                                    .strong()
                                    .size(12.0)
                                    .color(Color32::WHITE),
                            )
                            .fill(if running_or_waiting {
                                p.danger
                            } else {
                                Color32::from_rgb(120, 45, 50)
                            })
                            .corner_radius(CornerRadius::same(14));
                            if ui
                                .add(stop_btn)
                                .on_hover_text("Stop task & repeat series (or press Escape / Ctrl+Alt+Shift+Escape)")
                                .clicked()
                            {
                                actions.stop = true;
                            }

                            // Compact mic level bar + Mic/Mute button (always mic icon; slashed circle ONLY when muted)
                            crate::voice::draw_mic_level_meter(ui, mic_level, muted, 26.0, 6.0);
                            let (mic_rect, mic_resp) =
                                ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
                            let mic_bg = if mic_resp.hovered() {
                                p.input
                            } else {
                                Color32::TRANSPARENT
                            };
                            ui.painter()
                                .rect_filled(mic_rect, CornerRadius::same(13), mic_bg);
                            draw_mic_icon(
                                ui.painter(),
                                mic_rect.shrink(3.0),
                                muted,
                                if muted { p.text_muted } else { p.text_primary },
                            );
                            if mic_resp
                                .on_hover_text(if muted {
                                    "Microphone muted — click to unmute"
                                } else {
                                    "Microphone active — click to mute"
                                })
                                .clicked()
                            {
                                actions.toggle_mute = true;
                            }

                            // Teach button: visible whenever idle (including Voice Mode)
                            if !running_or_waiting {
                                let teach_btn = egui::Button::new(
                                    RichText::new("Teach").size(11.5).color(p.text_primary),
                                )
                                .fill(p.input)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .corner_radius(CornerRadius::same(14));
                                if ui
                                    .add(teach_btn)
                                    .on_hover_text("Record a task once so the AI drafts a reusable skill")
                                    .clicked()
                                {
                                    actions.teach_start = true;
                                }
                            }

                            // Repeat toggle button
                            let rep_color = if repeat_active {
                                p.accent
                            } else {
                                p.text_muted
                            };
                            let rep_btn = egui::Button::new(
                                RichText::new("↻ Repeat")
                                    .size(11.5)
                                    .color(if repeat_active { Color32::WHITE } else { rep_color }),
                            )
                            .fill(if repeat_active { p.accent } else { p.input })
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(14));
                            if ui
                                .add(rep_btn)
                                .on_hover_text(if repeat_active {
                                    "Repeat active — click to stop repeating after this round"
                                } else {
                                    "Repeat typed task until stopped"
                                })
                                .clicked()
                            {
                                actions.toggle_repeat = true;
                            }
                        }
                    }
                });
            });
        });

    actions
}
