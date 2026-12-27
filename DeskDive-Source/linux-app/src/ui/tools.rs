//! Screen recording, the tools that run in a terminal elsewhere, the editor for presets, and the
//! ring with which the tutorial points at a part of the window.
use super::*;
use crate::recorder::{self, Recorder};
use std::{path::PathBuf, sync::Mutex};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Film {
    #[default]
    Idle,
    Starting,
    Running,
    Stopping,
}

#[derive(Default)]
struct Shared {
    film: Film,
    recorder: Option<Recorder>,
    latest: Option<(PathBuf, u64, usize)>,
}

/// One leftover DeskPilot process: its number, when it started by the kernel's count, and its command.
type Stray = (i32, String, String);

#[derive(Default)]
pub(super) struct Tools {
    shared: Arc<Mutex<Shared>>,
    scanned: Option<Instant>,
    presets: Option<String>,
    presets_error: String,
    strays: Vec<Stray>,
    recycle: Option<PathBuf>,
    timeout: Option<String>,
    block: Option<bool>,
    /// Where the parts of the window are that the tutorial points at.
    spots: std::collections::HashMap<&'static str, egui::Rect>,
    pointing: Option<(&'static str, Instant)>,
}

/// How long the ring stays before the tutorial comes back.
const POINT: Duration = Duration::from_secs(4);

/// "Name | task", one per line. The Windows version writes them the same way.
pub(super) fn preset_text(presets: &[(String, String)]) -> String {
    let one = |text: &str| text.replace('\\', "\\\\").replace("\r\n", "\n").replace('\n', "\\n");
    presets.iter().map(|(name, task)| format!("{} | {}", name.replace('|', "/"), one(task))).collect::<Vec<_>>().join("\n")
}

pub(super) fn parse_presets(text: &str) -> Result<Vec<(String, String)>, String> {
    let back = |text: &str| {
        let (mut out, mut rest) = (String::new(), text.trim().chars().peekable());
        while let Some(c) = rest.next() {
            match rest.peek() {
                Some('n') if c == '\\' => out.push('\n'),
                Some('\\') if c == '\\' => out.push('\\'),
                _ => {
                    out.push(c);
                    continue;
                }
            }
            rest.next();
        }
        out.trim().to_owned()
    };
    let mut all = Vec::new();
    for (n, line) in text.lines().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
        let (name, task) = match line.split_once('|') {
            Some((name, task)) => (name.trim().to_owned(), back(task)),
            None => (deskpilot_app_core::text::preset_label(line), back(line)),
        };
        if name.is_empty() || task.is_empty() {
            return Err(format!("Line {} needs a name, a | and a task.", n + 1));
        }
        all.push((name.chars().take(40).collect(), task));
    }
    let most = deskpilot_app_core::state::MAX_PRESETS;
    if all.len() > most { Err(format!("At most {most} presets fit. There are {}.", all.len())) } else { Ok(all) }
}

/// Other DeskPilot processes that carry out a command. One without a command is a window.
#[cfg(target_os = "linux")]
fn strays() -> Vec<Stray> {
    let mine = std::fs::metadata("/proc/self").ok().map(|m| std::os::unix::fs::MetadataExt::uid(&m));
    let me = std::process::id() as i32;
    let mut found = Vec::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<i32>().ok()).filter(|pid| *pid != me) else {
            continue;
        };
        if entry.metadata().ok().map(|m| std::os::unix::fs::MetadataExt::uid(&m)) != mine {
            continue;
        }
        let Some((started, parent)) = started(pid) else { continue };
        let line = std::fs::read(entry.path().join("cmdline")).unwrap_or_default();
        let args: Vec<String> = line.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
        let program = args.first().and_then(|a| a.rsplit('/').next()).unwrap_or_default();
        if parent != me && ["deskpilot", "deskdive"].contains(&program) && args.len() > 1 && args[1] != "--gui" {
            found.push((pid, started, args[1..].join(" ")));
        }
    }
    found
}
#[cfg(not(target_os = "linux"))]
fn strays() -> Vec<Stray> {
    Vec::new()
}

/// When a process started, and its parent.
#[cfg(target_os = "linux")]
fn started(pid: i32) -> Option<(String, i32)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    Some(((*rest.get(19)?).to_owned(), rest.get(1)?.parse().ok()?))
}

#[cfg(target_os = "linux")]
fn end((pid, when, _): &Stray) -> bool {
    // The number may belong to another program by now.
    started(*pid).is_some_and(|(now, _)| now == *when) && unsafe { libc::kill(*pid, libc::SIGTERM) } == 0
}
#[cfg(not(target_os = "linux"))]
fn end(_: &Stray) -> bool {
    false
}

impl DeskPilotApp {
    /// Remembers where this part of the window is, for the tutorial.
    pub(super) fn spot(&mut self, name: &'static str, at: egui::Rect) {
        self.tools.spots.insert(name, at);
    }

    pub(super) fn point_at(&mut self, name: &'static str) {
        self.model.tour_open = false;
        self.tools.pointing = Some((name, Instant::now()));
    }

    /// Scrolls to the part and draws a ring around it. To be called inside the scrolled area.
    pub(super) fn draw_pointer(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let Some((name, since)) = self.tools.pointing else { return };
        let Some(at) = self.tools.spots.get(name).copied() else {
            self.tools.pointing = None;
            self.model.tour_open = true;
            return;
        };
        let gone = since.elapsed();
        if gone < Duration::from_millis(600) {
            ui.scroll_to_rect(at, Some(Align::Center));
        }
        let pressed = gone > Duration::from_millis(400) && ui.input(|i| i.pointer.any_pressed());
        if gone > POINT || pressed {
            self.tools.pointing = None;
            // A click on the thing itself means the person wants to use it now.
            self.model.tour_open = !pressed;
            return;
        }
        let beat = (gone.as_secs_f32() * 5.0).sin().abs();
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("tour-ring"));
        let stroke = Stroke::new(2.5 + 1.5 * beat, p.accent);
        ui.ctx().layer_painter(layer).rect_stroke(at.expand(5.0 + 4.0 * beat), CornerRadius::same(10), stroke, egui::StrokeKind::Outside);
        ui.ctx().request_repaint_after(Duration::from_millis(30));
    }

    pub(super) fn filming(&self) -> bool {
        self.shared().film != Film::Idle
    }

    fn recordings() -> Option<PathBuf> {
        engine::config_folder().map(|dir| dir.join("recordings"))
    }

    fn scan(&mut self, ctx: &egui::Context) {
        self.tools.scanned = Some(Instant::now());
        let (shared, ctx, folder) = (self.tools.shared.clone(), ctx.clone(), Self::recordings());
        std::thread::spawn(move || {
            let latest = folder.and_then(|folder| recorder::latest(&folder));
            shared.lock().unwrap_or_else(|e| e.into_inner()).latest = latest;
            ctx.request_repaint();
        });
    }

    fn film(&mut self, on: bool, ctx: &egui::Context) {
        let Some(folder) = Self::recordings() else { return };
        self.shared().film = if on { Film::Starting } else { Film::Stopping };
        let (shared, tx, ctx) = (self.tools.shared.clone(), self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let say = |text: String| drop(tx.send(EngineEvent::Note("RECORD", text)));
            let lock = || shared.lock().unwrap_or_else(|e| e.into_inner());
            if on {
                match Recorder::start(&folder) {
                    Ok(recorder) => {
                        say(format!("Recording the screen, without sound. Films are saved in {}.", folder.display()));
                        let mut shared = lock();
                        (shared.recorder, shared.film) = (Some(recorder), Film::Running);
                    }
                    Err(why) => {
                        say(why);
                        lock().film = Film::Idle;
                    }
                }
            } else {
                let recorder = lock().recorder.take();
                if let Some(recorder) = recorder {
                    say(format!("Saved {}.", recorder.stop().display()));
                }
                lock().film = Film::Idle;
            }
            let latest = recorder::latest(&folder);
            lock().latest = latest;
            ctx.request_repaint();
        });
    }

    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.tools.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// DeskPilot closes: the film is finished first, so that it can be played.
    pub(super) fn end_film(&mut self) {
        let recorder = self.shared().recorder.take();
        if let Some(recorder) = recorder {
            recorder.stop();
        }
    }

    /// Runs a command of this same program and shows what it says in the console.
    fn command(&mut self, tag: &'static str, args: &'static [&'static str], ctx: &egui::Context) {
        self.model.active_tab = BottomTab::Console;
        self.model.push_log(LogKind::System, format!("{tag}: Running {}...", args.join(" ")));
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let say = |text: String| drop(tx.send(EngineEvent::Note(tag, text)));
            let done = std::env::current_exe().and_then(|exe| {
                std::process::Command::new(exe).args(args).stdin(std::process::Stdio::null()).output()
            });
            match done {
                Ok(done) => {
                    let text = [String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr)].join("\n");
                    let text = deskpilot_app_core::text::clean_block(&text);
                    text.lines().filter(|line| !line.trim().is_empty()).for_each(|line| say(line.trim_end().to_owned()));
                    say(if done.status.success() { "Finished.".into() } else { format!("Ended: {}.", done.status) });
                }
                Err(why) => say(format!("Could not run: {why}")),
            }
            ctx.request_repaint();
        });
    }

    fn terminal(&mut self) {
        if self.model.is_running_or_waiting() {
            self.model.push_log(LogKind::Warn, "TUI: Finish or stop the current run first.");
            return;
        }
        let done = std::env::current_exe().and_then(|exe| {
            std::process::Command::new("x-terminal-emulator").arg("-e").arg(exe).arg("ui").spawn()
        });
        match done {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
                self.model.push_log(LogKind::Info, "TUI: Opened the terminal view in its own window.");
            }
            Err(why) => self.model.push_log(LogKind::Error, format!("TUI: No terminal could be opened: {why}")),
        }
    }

    pub(super) fn tools_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let ctx = ui.ctx().clone();
        if self.tools.scanned.is_none_or(|at| at.elapsed() > Duration::from_secs(20)) && !cfg!(test) {
            self.scan(&ctx);
        }
        let (film, since, latest) = {
            let mut shared = self.shared();
            if shared.film == Film::Running && !shared.recorder.as_ref().is_some_and(Recorder::runs) {
                // ffmpeg ended by itself, for example because the disk is full.
                shared.recorder = None;
                shared.film = Film::Idle;
            }
            (shared.film, shared.recorder.as_ref().map(|r| r.since), shared.latest.clone())
        };
        let head = |text: &str| RichText::new(text).size(11.0).strong().color(p.accent);
        let frame = Self::card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(head("SCREEN RECORDING"));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let start = egui::Button::new("Start Recording");
                if ui.add_enabled(film == Film::Idle, start).on_hover_text("Films the whole screen, without sound. The film stays on this computer").clicked() {
                    self.film(true, &ctx);
                }
                if ui.add_enabled(film == Film::Running, egui::Button::new("■  Stop Recording")).clicked() {
                    self.film(false, &ctx);
                }
                let (text, color) = match film {
                    Film::Idle => ("IDLE".into(), p.text_muted),
                    Film::Starting => ("STARTING...".into(), p.warn),
                    Film::Stopping => ("SAVING...".into(), p.warn),
                    Film::Running => {
                        ctx.request_repaint_after(Duration::from_millis(500));
                        let secs = since.map_or(0, |at| at.elapsed().as_secs());
                        (format!("RECORDING {}", deskpilot_app_core::text::clock(secs)), p.danger)
                    }
                };
                ui.label(RichText::new(text).size(11.5).strong().color(color));
                ui.separator();
                if ui.button("Recordings Folder").clicked()
                    && let Some(folder) = Self::recordings()
                {
                    let _ = std::fs::create_dir_all(&folder);
                    super::flow::open_folder(Some(&folder));
                }
                if ui.add_enabled(latest.is_some(), egui::Button::new("Open Latest")).clicked() {
                    super::flow::open_folder(latest.as_ref().map(|l| l.0.as_path()));
                }
                let trash = ui.add_enabled(latest.is_some() && film == Film::Idle, egui::Button::new("Recycle Latest"));
                if trash.on_hover_text("Moves the newest recording to the trash, never for good").clicked() {
                    self.tools.recycle = latest.as_ref().map(|l| l.0.clone());
                }
            });
            let text = match &latest {
                Some((file, bytes, count)) => format!(
                    "Latest: {}   ·   {}   ·   {count} in the folder",
                    file.file_name().unwrap_or_default().to_string_lossy(),
                    recorder::size(*bytes)
                ),
                None => "No recordings yet".into(),
            };
            ui.label(RichText::new(text).size(11.0).color(p.text_muted));
            ui.add_space(8.0);
            ui.label(head("UTILITIES & DIAGNOSTICS"));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let usage = ui.button("Usage / Cost").on_hover_text("What the AI services were used for, and what it cost");
                self.spot("usage", usage.rect);
                if usage.clicked() {
                    self.command("USAGE", &["usage"], &ctx);
                }
                if ui.button("Agent History").on_hover_text("The sessions that the engine has recorded").clicked() {
                    self.command("HISTORY", &["history"], &ctx);
                }
                if ui.button("Terminal UI").on_hover_text("Opens DeskPilot's terminal view in a new window").clicked() {
                    self.terminal();
                }
                if ui.button("Open Config").on_hover_text("Opens the settings file in your text editor. Changes count at the next task").clicked() {
                    match engine::ensure_config() {
                        Ok((file, _)) => super::flow::open_folder(Some(&file)),
                        Err(why) => self.model.push_log(LogKind::Error, format!("CONFIG: {why}")),
                    }
                }
                if ui.button("Kill Stuck DeskPilot").on_hover_text("Finds DeskPilot programs that no window looks after, and asks before it ends them").clicked() {
                    self.tools.strays = strays();
                    if self.tools.strays.is_empty() {
                        self.model.push_log(LogKind::Info, "KILL: No leftover DeskPilot programs are running.");
                    }
                }
                ui.separator();
                self.timeout_field(ui, p);
                self.block_box(ui);
            });
        });
        self.spot("tools", frame.response.rect);
    }

    /// How long to wait for the AI. In the settings file, like on Windows.
    fn timeout_field(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.label(RichText::new("Timeout").size(11.5).color(p.text_muted));
        let stored = self.tools.timeout.get_or_insert_with(|| {
            let known = engine::ensure_config().ok().and_then(|(_, config)| config.control.model_timeout_secs);
            known.map(|n| n.to_string()).unwrap_or_default()
        });
        let field = ui.add(TextEdit::singleline(stored).desired_width(46.0).hint_text("usual"));
        let field = field.on_hover_text("How many seconds one answer of the AI may take (5 to 3600). Enter saves it");
        if !(field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
            return;
        }
        let done = match stored.trim().parse::<u64>() {
            Ok(secs @ 5..=3600) => engine::set_control("model_timeout_secs", &secs.to_string()).map(|()| format!("CONFIG: The AI may take {secs} seconds for one answer.")),
            _ => Err("The timeout must be a whole number of seconds from 5 to 3600.".into()),
        };
        match done {
            Ok(text) => self.model.push_log(LogKind::Info, text),
            Err(why) => {
                self.tools.timeout = None;
                self.model.push_log(LogKind::Warn, format!("CONFIG: {why}"));
            }
        }
    }

    fn block_box(&mut self, ui: &mut egui::Ui) {
        let mut on = *self.tools.block.get_or_insert_with(|| {
            engine::ensure_config().is_ok_and(|(_, config)| config.control.action_block_enabled)
        });
        let tip = "The AI may send several steps at once with every Speed setting. The two fastest settings do so anyway";
        if !ui.checkbox(&mut on, "Action Block").on_hover_text(tip).changed() {
            return;
        }
        match engine::set_control("action_block_enabled", if on { "true" } else { "false" }) {
            Ok(()) => {
                self.tools.block = Some(on);
                self.model.push_log(LogKind::Info, format!("CONFIG: Action Block is {}. It counts from the next task.", if on { "on" } else { "off" }));
            }
            Err(why) => self.model.push_log(LogKind::Error, format!("CONFIG: {why}")),
        }
    }

    pub(super) fn save_log(&mut self) {
        let lines: Vec<_> = self.model.logs.iter().map(|l| l.text.as_str()).collect();
        let name = crate::model::local_time().get(..19).unwrap_or("now").replace([':', 'T'], "-");
        let file = self.model.state_path.with_file_name(format!("console-{name}.txt"));
        match std::fs::write(&file, lines.join("\n")) {
            Ok(()) => self.model.push_log(LogKind::Info, format!("Saved the log: {}", file.display())),
            Err(why) => self.model.push_log(LogKind::Error, format!("The log could not be saved: {why}")),
        }
    }

    pub(super) fn edit_presets(&mut self) {
        self.tools.presets = Some(preset_text(&self.model.state.presets));
        self.tools.presets_error.clear();
    }

    /// The small windows that belong to the tools.
    pub(super) fn render_tools(&mut self, ctx: &egui::Context, p: &Palette) {
        let window = |title: &str| {
            egui::Window::new(title.to_owned()).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).collapsible(false).auto_sized()
        };
        if let Some(mut text) = self.tools.presets.take() {
            let (mut open, mut save, mut cancel) = (true, false, false);
            window("Edit Presets").open(&mut open).show(ctx, |ui| {
                ui.set_width(600.0);
                ui.label(RichText::new("One preset per line: a name, a | and the task. Move lines to change the order. \\n stands for a new line in the task.").color(p.text_muted));
                ui.add_space(6.0);
                ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    ui.add(TextEdit::multiline(&mut text).desired_rows(12).desired_width(f32::INFINITY));
                });
                if !self.tools.presets_error.is_empty() {
                    ui.label(RichText::new(&self.tools.presets_error).color(p.danger));
                }
                ui.horizontal(|ui| {
                    save = ui.button("Save Presets").clicked();
                    if ui.button("Load Defaults").clicked() {
                        let all: Vec<_> = deskpilot_app_core::catalog::PRESETS.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect();
                        text = preset_text(&all);
                    }
                    cancel = ui.button("Cancel").clicked();
                });
            });
            let mut keep = open && !cancel;
            if save {
                match parse_presets(&text) {
                    Ok(all) => {
                        self.model.push_log(LogKind::Info, format!("Saved {} preset(s).", all.len()));
                        self.model.state.presets = all;
                        self.model.save_state();
                        keep = false;
                    }
                    Err(why) => self.tools.presets_error = why,
                }
            }
            self.tools.presets = keep.then_some(text);
        }
        if !self.tools.strays.is_empty() {
            let (mut open, mut yes, mut no) = (true, false, false);
            window("Kill Stuck DeskPilot").open(&mut open).show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label("End these programs? This window does not use them, but another DeskPilot window or a terminal may.");
                for (pid, _, args) in self.tools.strays.iter().take(10) {
                    ui.label(RichText::new(format!("{pid}   {}", deskpilot_app_core::text::preview(args, 70))).monospace());
                }
                ui.horizontal(|ui| {
                    yes = ui.button("End them").clicked();
                    no = ui.button("Cancel").clicked();
                });
            });
            if yes {
                let all = std::mem::take(&mut self.tools.strays);
                let done = all.iter().filter(|stray| end(stray)).count();
                self.model.push_log(LogKind::Info, format!("KILL: Ended {done} of {}.", all.len()));
            } else if no || !open {
                self.tools.strays.clear();
            }
        }
        if let Some(file) = self.tools.recycle.clone() {
            let (mut open, mut yes, mut no) = (true, false, false);
            window("Recycle Latest").open(&mut open).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label("Move this recording to the trash?");
                ui.label(RichText::new(file.display().to_string()).monospace());
                ui.horizontal(|ui| {
                    yes = ui.button("Move to trash").clicked();
                    no = ui.button("Cancel").clicked();
                });
            });
            if yes {
                let (kind, text) = match recorder::recycle(&file) {
                    Ok(()) => (LogKind::Info, "FILES: Moved the recording to the trash.".to_owned()),
                    Err(why) => (LogKind::Error, format!("FILES: It could not be moved to the trash: {why}")),
                };
                self.model.push_log(kind, text);
                self.scan(ctx);
            }
            if yes || no || !open {
                self.tools.recycle = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_survive_being_edited_as_text() {
        let all = vec![
            ("Mail".to_owned(), "Open the mail\nthen read | it".to_owned()),
            ("Path".to_owned(), "Open C:\\new and /tmp".to_owned()),
        ];
        assert_eq!(parse_presets(&preset_text(&all)).unwrap(), all);
        assert!(parse_presets("  \n").unwrap().is_empty());
        assert_eq!(parse_presets("Open the calculator").unwrap()[0].1, "Open the calculator");
        assert!(parse_presets("Name |  ").unwrap_err().contains("Line 1"));
    }
}
