//! Single floating X11 pill window and screenshot capture-exclusion registration.
//!
//! - Strictly ONE pill (the engine draws none of its own; its question before a step such as
//!   Delete is a card of this pill).
//! - Excluded from X11 screenshots via DeskDive's `ExternalPillRegistration` (XComposite +
//!   synchronized unmap/remap fallback).
//! - Mic icon is always drawn as a microphone, with a slashed circle ONLY when muted.
use crate::{
    activity::Tone,
    model::{Card, CardKind},
    teach::TeachState,
    theme::Palette,
};
use egui::{Color32, CornerRadius, Frame, Margin, Pos2, Rect, RichText, Stroke, Vec2};

pub const PILL_WINDOW_TITLE: &str = "DeskPilot AI Pill";

pub fn main_window_title() -> String {
    format!("DeskPilot AI {}", crate::model::APP_VERSION)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PillActions {
    pub drag: bool,
    pub edit: bool,
    pub entry_run: bool,
    pub toggle_repeat: bool,
    pub mic: bool,
    pub text_only: bool,
    pub pause: bool,
    pub resume: bool,
    pub stop: bool,
    /// Confirm or Cancel on the card that asks before a step.
    pub confirm: Option<bool>,
    /// The person did their part of the task.
    pub ready: bool,
    /// Go on without that part, or leave a scheduled task out today.
    pub skip: bool,
    /// Leave the task as it is.
    pub leave: bool,
    /// Take the words on the card as an instruction.
    pub do_it: bool,
    /// Something was typed in the box.
    pub typed: bool,
    pub open_main: bool,
    pub close_card: bool,
    pub card_hovered: bool,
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
    #[cfg(target_os = "linux")]
    checked: Option<std::time::Instant>,
}

impl Default for PillExclusion {
    fn default() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            reg: None,
            #[cfg(target_os = "linux")]
            last_visible: false,
            #[cfg(target_os = "linux")]
            checked: None,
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
                if self.checked.is_none_or(|at| at.elapsed().as_millis() >= 500) {
                    self.checked = Some(std::time::Instant::now());
                    reg.keep_above();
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

/// What the pill shows.
pub struct PillView<'a> {
    pub status: &'a str,
    pub dot: Color32,
    pub repeating: bool,
    pub muted: bool,
    pub mic_level: f32,
    /// A task runs, or the next round of one waits.
    pub busy: bool,
    pub paused: bool,
    pub voice: bool,
    pub can_edit: bool,
    pub teach: TeachState,
    pub entry_open: bool,
    pub card: Option<&'a Card>,
    pub confirm: Option<&'a str>,
}

pub const PILL_WIDTH: f32 = 470.0;
const BAR: f32 = 48.0;
const ENTRY: f32 = 42.0;
const CARD: f32 = 168.0;

impl PillView<'_> {
    pub fn height(&self) -> f32 {
        let entry = if self.entry_open { ENTRY } else { 0.0 };
        let card = if self.card.is_some() || self.confirm.is_some() { CARD } else { 0.0 };
        BAR + entry + card
    }
}

fn button(ui: &mut egui::Ui, p: &Palette, text: &str, fill: Color32, tip: &str) -> bool {
    add_button(ui, p, text, fill, tip).clicked()
}

/// Stop counts from the press on. The pill hides for every picture of the screen, and a release
/// that falls into that moment never arrives.
fn stop_button(ui: &mut egui::Ui, p: &Palette, tip: &str) -> bool {
    // A name of its own: the microphone comes to this place at once, and the release of this very
    // press would count as a click on it.
    let stop = ui.push_id("stop", |ui| add_button(ui, p, "■ Stop", p.danger, tip)).inner;
    let pressed = ui.input(|i| i.pointer.primary_pressed());
    stop.clicked() || pressed && stop.is_pointer_button_down_on()
}

fn add_button(ui: &mut egui::Ui, p: &Palette, text: &str, fill: Color32, tip: &str) -> egui::Response {
    let color = if fill == p.input { p.text_primary } else { Color32::WHITE };
    let button = egui::Button::new(RichText::new(text).size(11.5).color(color))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(14));
    ui.add(button).on_hover_text(tip)
}

pub fn tone_color(p: &Palette, tone: Tone) -> Color32 {
    match tone {
        Tone::Ok => p.ok,
        Tone::Warn => p.warn,
        Tone::Bad => p.danger,
        Tone::Accent => p.accent,
        Tone::Quiet => p.text_muted,
    }
}

/// Draws the pill, its box and its card. Buttons are there only when they make sense.
pub fn render_pill_ui(ui: &mut egui::Ui, p: &Palette, v: &PillView, entry: &mut String, focus: bool) -> PillActions {
    let mut act = PillActions::default();
    ui.spacing_mut().item_spacing.y = 4.0;
    let bar = Rect::from_min_size(ui.max_rect().min, Vec2::new(ui.available_width(), BAR - 4.0));
    // Everything that is not a button moves the pill, once the mouse moves. With `drag` alone a press
    // on a button began a move as well: the window manager kept the release, and the next click
    // on the pill was lost.
    if ui.interact(bar, ui.id().with("grip"), egui::Sense::click_and_drag()).drag_started() {
        act.drag = true;
    }
    Frame::new()
        .fill(p.pill_bg)
        .stroke(Stroke::new(1.2_f32, p.border))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(Margin::symmetric(12, 5))
        .show(ui, |ui| {
            ui.set_height(BAR - 16.0);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.5, v.dot);
                let status = RichText::new(v.status).strong().size(12.5).color(p.text_primary);
                ui.add(egui::Label::new(status).selectable(false));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    buttons(ui, p, v, &mut act);
                });
            });
        });
    if v.entry_open {
        ui.horizontal(|ui| {
            let hint = if v.busy { "Change the task" } else { "Type a task" };
            let edit = egui::TextEdit::singleline(entry)
                .id(egui::Id::new("pill-entry"))
                .hint_text(hint)
                .margin(Margin::symmetric(8, 6))
                .desired_width(ui.available_width() - 74.0);
            let box_ = ui.add(edit);
            act.typed = box_.changed();
            if focus {
                box_.request_focus();
            }
            // One line, so Enter also takes the focus away.
            act.entry_run |= box_.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            act.entry_run |= button(ui, p, "Run", p.accent, "Run this task (Enter)");
        });
    }
    if let Some(question) = v.confirm {
        card(ui, p, "CONFIRM THIS STEP?", question, p.warn, |ui| {
            if button(ui, p, "Confirm", p.accent, "Do this step") {
                act.confirm = Some(true);
            }
            if button(ui, p, "Cancel", p.input, "Do not do it. The task pauses") {
                act.confirm = Some(false);
            }
            ui.label(RichText::new("Nothing happens without your click.").size(11.0).color(p.text_muted));
        });
    } else if let Some(c) = v.card {
        act.card_hovered = card(ui, p, &c.title, &c.text, tone_color(p, c.tone), |ui| {
            match c.kind {
                CardKind::Plain => {}
                CardKind::Resume => act.resume |= button(ui, p, "Resume", p.accent, "Go on with the task"),
                CardKind::Turn => {
                    act.ready = button(ui, p, "Ready", p.accent, "I did my part, go on with the task");
                    act.skip = button(ui, p, "Skip", p.input, "Go on with the task without this part");
                    act.leave = button(ui, p, "Stop", p.input, "Leave the task as it is");
                }
                CardKind::Soon => act.skip = button(ui, p, "Skip", p.input, "Do not do it today"),
                CardKind::Ignored => act.do_it = button(ui, p, "Do it", p.accent, "Take these words as an instruction"),
            }
            act.open_main |= button(ui, p, "Open DeskPilot", p.input, "Show the main window");
            act.close_card |= button(ui, p, "Close", p.input, "Close this card");
        });
    }
    act
}

/// True while the mouse is over it.
fn card(ui: &mut egui::Ui, p: &Palette, title: &str, text: &str, tone: Color32, below: impl FnOnce(&mut egui::Ui)) -> bool {
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.2_f32, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(11.0).strong().color(tone));
            egui::ScrollArea::vertical().max_height(88.0).min_scrolled_height(88.0).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new(text).size(12.5).color(p.text_primary));
            });
            ui.add_space(2.0);
            ui.horizontal(below);
        })
        .response
        .contains_pointer()
}

fn buttons(ui: &mut egui::Ui, p: &Palette, v: &PillView, act: &mut PillActions) {
    // From right to left.
    match v.teach {
        TeachState::Watching | TeachState::Paused => {
            act.teach_cancel = button(ui, p, "Cancel", p.input, "Throw the recording away");
            let hold = v.teach == TeachState::Paused;
            let (text, tip) = if hold { ("Resume", "Watch again") } else { ("Pause", "Hide private parts") };
            act.teach_pause = button(ui, p, text, p.input, tip);
            act.teach_done = button(ui, p, "✔ Done", p.accent, "Let the AI write the steps");
            return;
        }
        TeachState::Writing => {
            act.teach_cancel = button(ui, p, "Cancel", p.danger, "Stop writing");
            return;
        }
        TeachState::Off => {}
    }
    if v.busy {
        act.stop = stop_button(ui, p, "End the task now (Shift+Space, Escape or Ctrl+Alt+Shift+Escape)");
    }
    if v.voice || !v.busy {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
        if response.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(13), p.input);
        }
        // Always a microphone; the slashed circle only when it is muted.
        let color = if v.muted { p.text_muted } else { p.text_primary };
        draw_mic_icon(ui.painter(), rect.shrink(3.0), v.muted, color);
        let tip = match (v.voice && v.busy, v.muted) {
            (true, true) => "Microphone muted. Click to listen again",
            (true, false) => "Listening. Click to mute",
            _ => "Speak a task (Ctrl+Alt+Space)",
        };
        act.mic = response.on_hover_text(tip).clicked();
        if v.voice {
            crate::voice::draw_mic_level_meter(ui, v.mic_level, v.muted, 26.0, 6.0);
            act.text_only = button(ui, p, "Text Only", p.input, "Turn the microphone off");
        }
    }
    if v.busy && v.can_edit {
        let (text, tip) = if v.paused { ("Resume", "Go on with the task") } else { ("Pause", "Hold the task") };
        if button(ui, p, text, if v.paused { p.accent } else { p.input }, tip) {
            act.resume = v.paused;
            act.pause = !v.paused;
        }
    }
    if !v.voice {
        let (fill, tip) = if v.repeating {
            (p.accent, "Repeating. Click to stop after this round")
        } else {
            (p.input, "Do this task over and over until you stop it")
        };
        act.toggle_repeat = button(ui, p, "↻", fill, tip);
    }
    if !v.busy {
        act.teach_start = button(ui, p, "Teach", p.input, "Do a task once, and the AI writes a skill from it");
    }
    if !v.voice && (!v.busy || v.can_edit) {
        let tip = if v.busy { "Change the task" } else { "Type a task" };
        act.edit = button(ui, p, "✏", if v.entry_open { p.accent } else { p.input }, tip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(v: &PillView) -> String {
        let ctx = egui::Context::default();
        let size = Vec2::new(PILL_WIDTH, v.height());
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let p = Palette::for_mode(false);
        let mut words = String::new();
        for _ in 0..2 {
            words.clear();
            let out = ctx.run(input.clone(), |ctx| {
                let frame = Frame::new().inner_margin(Margin::same(2));
                egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                    render_pill_ui(ui, &p, v, &mut String::new(), false);
                });
            });
            for shape in out.shapes {
                // Text that would be cut off at the edge of the pill.
                if let egui::Shape::Text(text) = &shape.shape
                    && !text.galley.text().is_empty()
                {
                    let rect = text.visual_bounding_rect();
                    let scrolls = shape.clip_rect.height() < size.y - 1.0 && v.card.is_some();
                    assert!(rect.max.x <= size.x && rect.min.x >= 0.0, "{} at {rect:?}", text.galley.text());
                    assert!(scrolls || rect.max.y <= size.y, "{} at {rect:?}", text.galley.text());
                    words.push_str(text.galley.text());
                    words.push('\n');
                }
            }
        }
        words
    }

    #[test]
    fn a_press_on_stop_counts_once_and_its_release_starts_nothing() {
        let ctx = egui::Context::default();
        let mut v = PillView {
            status: "Running...",
            dot: Color32::GREEN,
            repeating: false,
            muted: false,
            mic_level: 0.0,
            busy: true,
            paused: false,
            voice: false,
            can_edit: true,
            teach: TeachState::Off,
            entry_open: false,
            card: None,
            confirm: None,
        };
        let size = Vec2::new(PILL_WIDTH, v.height());
        // On Stop, and on the microphone that comes to its place.
        let at = Pos2::new(size.x - 28.0, BAR / 2.0);
        let frame = |v: &PillView, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                events,
                ..Default::default()
            };
            let mut act = PillActions::default();
            let _ = ctx.run(input, |ctx| {
                let frame = Frame::new().inner_margin(Margin::same(2));
                egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                    act = render_pill_ui(ui, &Palette::for_mode(false), v, &mut String::new(), false);
                });
            });
            act
        };
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&v, vec![]);
        frame(&v, vec![egui::Event::PointerMoved(at)]);
        let act = frame(&v, vec![button(true)]);
        assert!(act.stop && !act.drag);
        (v.busy, v.can_edit, v.status) = (false, false, "Ready");
        frame(&v, vec![]);
        let act = frame(&v, vec![button(false)]);
        assert!(!act.mic && !act.stop && !act.teach_start && !act.edit);
        // A click of its own does reach the microphone.
        frame(&v, vec![button(true)]);
        assert!(frame(&v, vec![button(false)]).mic);
    }

    #[test]
    fn everything_fits_and_buttons_are_there_only_when_they_help() {
        let mut v = PillView {
            status: "Ready",
            dot: Color32::GREEN,
            repeating: false,
            muted: false,
            mic_level: 0.5,
            busy: false,
            paused: false,
            voice: false,
            can_edit: false,
            teach: TeachState::Off,
            entry_open: true,
            card: None,
            confirm: None,
        };
        let words = draw(&v);
        assert!(words.contains("Run") && words.contains("Teach") && !words.contains("Stop"));
        (v.busy, v.can_edit, v.status) = (true, true, "Double-checking");
        let words = draw(&v);
        assert!(words.contains("Stop") && words.contains("Pause") && !words.contains("Teach"));
        v.confirm = Some("Delete the folder");
        let words = draw(&v);
        assert!(words.contains("Confirm") && words.contains("Delete the folder"));
        v.confirm = None;
        let card = Card {
            title: "PAUSED".into(),
            text: "long words ".repeat(29),
            tone: Tone::Warn,
            kind: CardKind::Resume,
            until: None,
        };
        (v.card, v.paused, v.voice, v.entry_open) = (Some(&card), true, true, false);
        assert!(draw(&v).contains("Open DeskPilot"));
        for teach in [TeachState::Watching, TeachState::Paused, TeachState::Writing] {
            (v.teach, v.card, v.busy) = (teach, None, false);
            assert!(draw(&v).contains("Cancel"));
        }
    }
}
