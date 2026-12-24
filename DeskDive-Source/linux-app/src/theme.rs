//! Theme palette synced with DeskPilot AI 0.7.0 (app-core::catalog::COLOURS).
use deskpilot_app_core::catalog::colour;
use egui::{Color32, CornerRadius, Stroke, Visuals};

pub fn hex(dark_hex: &str, light: bool) -> Color32 {
    let raw = colour(dark_hex, light).trim_start_matches('#');
    let bytes = |i| u8::from_str_radix(&raw[i..i + 2], 16).unwrap_or(0);
    if raw.len() == 8 {
        Color32::from_rgba_unmultiplied(bytes(2), bytes(4), bytes(6), bytes(0))
    } else if raw.len() == 6 {
        Color32::from_rgb(bytes(0), bytes(2), bytes(4))
    } else {
        Color32::GRAY
    }
}

pub struct Palette {
    pub bg: Color32,
    pub card: Color32,
    pub input: Color32,
    pub border: Color32,
    pub border_subtle: Color32,
    pub text_primary: Color32,
    pub text_body: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_bg: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub danger_bg: Color32,
    pub pill_bg: Color32,
}

impl Palette {
    pub fn for_mode(light: bool) -> Self {
        Self {
            bg: hex("#111114", light),
            card: hex("#1A1A1F", light),
            input: hex("#0C0C0F", light),
            border: hex("#2C2C34", light),
            border_subtle: hex("#26262D", light),
            text_primary: hex("#FAFAFA", light),
            text_body: hex("#D4D4D8", light),
            text_muted: hex("#A1A1AA", light),
            accent: hex("#8B7CFF", light),
            accent_bg: hex("#25213F", light),
            ok: hex("#10B981", light),
            warn: hex("#F59E0B", light),
            danger: hex("#EF4444", light),
            danger_bg: hex("#450A0A", light),
            pill_bg: hex("#16161B", light),
        }
    }
}

pub fn apply(ctx: &egui::Context, light: bool) {
    let p = Palette::for_mode(light);
    let mut visuals = if light {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.card;
    visuals.extreme_bg_color = p.input;
    visuals.faint_bg_color = p.pill_bg;
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.widgets.noninteractive.bg_fill = p.card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_body);
    // Tick boxes and slider rails. They must stand out from the card also when they are empty.
    visuals.widgets.inactive.bg_fill = p.text_muted.gamma_multiply(0.45);
    visuals.widgets.inactive.weak_bg_fill = p.pill_bg;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    visuals.widgets.hovered.bg_fill = p.accent_bg;
    visuals.widgets.hovered.weak_bg_fill = p.accent_bg;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    visuals.widgets.active.bg_fill = p.accent;
    visuals.widgets.active.weak_bg_fill = p.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);
    visuals.selection.bg_fill = p.accent_bg;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    ctx.set_visuals(visuals);
    ctx.all_styles_mut(|s| s.spacing.button_padding = egui::vec2(8.0, 3.0));
}
