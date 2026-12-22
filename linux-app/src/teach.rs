//! Linux X11 Teach recorder: dedicated XI2 raw mouse+key listener + 300 ms rolling
//! in-memory screenshot buffer (last 2 frames) with red click-ring JPEG encoding.
//!
//! Strict privacy rules (HANDOFF.md 5a):
//! - NEVER record typed characters; only record that typing occurred.
//! - Record named keys and Ctrl/Alt/Super shortcuts (Ctrl+Alt counts as typing).
//! - Keep all screenshots strictly in RAM; NEVER write frames to disk.
//! - Pause discards waiting frames; Cancel discards everything.
use deskpilot_app_core::teach::{Lesson, LessonStep, MAX_WIDTH};
#[cfg(target_os = "linux")]
use deskpilot_app_core::teach::{EventKind, LessonEvent};
use image::{ImageBuffer, ImageFormat, Rgb, RgbImage, imageops::FilterType};
use std::{
    io::Cursor,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
    time::Instant,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TeachState {
    #[default]
    Off,
    Watching,
    Paused,
    Writing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TeachKeyAction {
    Ignore,
    Typed,
    Named(String),
}

/// Pure key classification enforcing HANDOFF.md 5a privacy rules.
/// - Modifier keys alone are ignored.
/// - Ctrl+Alt + any key counts as Typed (international characters like @, €).
/// - Named keys (Enter, Tab, Escape, Backspace, Delete, arrows, F1-F12, Home/End/PageUp/PageDown)
///   and Ctrl/Alt/Super shortcuts are recorded by name.
/// - All other printable keys emit ONLY `TeachKeyAction::Typed` (zero characters stored).
pub fn classify_teach_key(
    named_key: Option<&str>,
    shortcut_letter: Option<char>,
    ctrl: bool,
    alt: bool,
    super_key: bool,
    shift: bool,
) -> TeachKeyAction {
    // Ctrl+Alt is AltGr / international typing on many layouts -> treat as Typed, never shortcut.
    if ctrl && alt {
        return TeachKeyAction::Typed;
    }
    let has_mod = ctrl || alt || super_key;
    if has_mod {
        let base = if let Some(n) = named_key {
            Some(n.to_owned())
        } else {
            shortcut_letter.map(|c| c.to_ascii_uppercase().to_string())
        };
        if let Some(base) = base {
            let mut parts = Vec::new();
            if ctrl {
                parts.push("Ctrl");
            }
            if alt {
                parts.push("Alt");
            }
            if super_key {
                parts.push("Super");
            }
            if shift {
                parts.push("Shift");
            }
            parts.push(&base);
            return TeachKeyAction::Named(parts.join("+"));
        }
        return TeachKeyAction::Ignore;
    }
    if let Some(n) = named_key {
        return TeachKeyAction::Named(n.to_owned());
    }
    TeachKeyAction::Typed
}

/// Encodes an RGB24 frame strictly in memory as JPEG (max width 1280), optionally drawing
/// a red ring on the click coordinate (in original screen pixel coordinates).
pub fn encode_frame_jpeg(
    rgb: Vec<u8>,
    width: u32,
    height: u32,
    click: Option<(i32, i32)>,
) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || rgb.len() != (width as usize * height as usize * 3) {
        return None;
    }
    let img: RgbImage = ImageBuffer::from_raw(width, height, rgb)?;
    let (mut scaled, scale) = if width > MAX_WIDTH {
        let s = MAX_WIDTH as f32 / width as f32;
        let nh = ((height as f32 * s).round() as u32).max(1);
        (image::imageops::resize(&img, MAX_WIDTH, nh, FilterType::Triangle), s)
    } else {
        (img, 1.0_f32)
    };

    if let Some((cx, cy)) = click {
        let rx = (cx as f32 * scale).round() as i32;
        let ry = (cy as f32 * scale).round() as i32;
        draw_red_ring(&mut scaled, rx, ry, 18, 3);
    }

    let mut out = Cursor::new(Vec::new());
    scaled.write_to(&mut out, ImageFormat::Jpeg).ok()?;
    Some(out.into_inner())
}

fn draw_red_ring(img: &mut RgbImage, cx: i32, cy: i32, radius: i32, thickness: i32) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let outer = (radius + thickness / 2) as f32;
    let inner = (radius - thickness / 2).max(1) as f32;
    let min_x = (cx - radius - thickness).max(0);
    let max_x = (cx + radius + thickness).min(w - 1);
    let min_y = (cy - radius - thickness).max(0);
    let max_y = (cy + radius + thickness).min(h - 1);
    let red = Rgb([239, 44, 44]);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = (x - cx) as f32;
            let dy = (y - cy) as f32;
            let d = (dx * dx + dy * dy).sqrt();
            if d >= inner && d <= outer {
                img.put_pixel(x as u32, y as u32, red);
            }
        }
    }
}

/// Handle to a live Teach recording session.
pub struct TeachRecorder {
    started: Instant,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    clicks: Arc<AtomicUsize>,
    event_count: Arc<AtomicUsize>,
    lesson: Arc<Mutex<Lesson>>,
    error: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl TeachRecorder {
    pub fn start() -> Self {
        let paused = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let clicks = Arc::new(AtomicUsize::new(0));
        let event_count = Arc::new(AtomicUsize::new(0));
        let lesson = Arc::new(Mutex::new(Lesson::new()));
        let error = Arc::new(Mutex::new(None));
        let started = Instant::now();

        #[cfg(target_os = "linux")]
        let thread = {
            let paused_t = paused.clone();
            let stop_t = stop.clone();
            let clicks_t = clicks.clone();
            let count_t = event_count.clone();
            let lesson_t = lesson.clone();
            let error_t = error.clone();
            std::thread::Builder::new()
                .name("deskpilot-x11-teach".into())
                .spawn(move || {
                    linux_x11::record_loop(
                        started,
                        paused_t,
                        stop_t,
                        clicks_t,
                        count_t,
                        lesson_t,
                        error_t,
                    );
                })
                .ok()
        };

        #[cfg(not(target_os = "linux"))]
        let thread: Option<JoinHandle<()>> = None;

        Self {
            started,
            paused,
            stop,
            clicks,
            event_count,
            lesson,
            error,
            thread,
        }
    }

    pub fn set_paused(&self, value: bool) {
        self.paused.store(value, Ordering::Release);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn clicks(&self) -> usize {
        self.clicks.load(Ordering::Acquire)
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    pub fn is_full(&self) -> bool {
        let count = self.event_count.load(Ordering::Acquire);
        self.elapsed_ms() >= deskpilot_app_core::teach::MAX_MINUTES * 60_000
            || count >= deskpilot_app_core::teach::MAX_EVENTS
    }

    pub fn last_error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|g| g.clone())
    }

    /// Stops recording and discards all recorded events and in-memory frames.
    pub fn cancel(mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
        if let Ok(mut g) = self.lesson.lock() {
            *g = Lesson::new();
        }
    }

    /// Stops recording and returns the human-readable steps with in-memory JPEGs.
    pub fn finish(mut self) -> Vec<LessonStep> {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
        self.lesson
            .lock()
            .map(|g| g.steps())
            .unwrap_or_default()
    }
}

impl Drop for TeachRecorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_x11 {
    use super::*;
    use std::time::Duration;
    use x11rb::{
        connection::Connection,
        protocol::{
            Event,
            xinput::{ConnectionExt as _, Device, EventMask, XIEventMask},
            xproto::{self, ConnectionExt as _, ImageFormat as XImageFormat},
        },
        rust_connection::RustConnection,
    };

    struct Frame {
        rgb: Vec<u8>,
        width: u32,
        height: u32,
    }

    fn capture_root(conn: &RustConnection, root: u32, width: u16, height: u16) -> Option<Frame> {
        let reply = conn
            .get_image(XImageFormat::Z_PIXMAP, root, 0, 0, width, height, !0)
            .ok()?
            .reply()
            .ok()?;
        let data = reply.data;
        let pixels = width as usize * height as usize;
        if data.len() < pixels * 4 {
            return None;
        }
        // X11 24/32-bit ZPixmap is BGRX on little-endian x86_64.
        let mut rgb = Vec::with_capacity(pixels * 3);
        for chunk in data.chunks_exact(4).take(pixels) {
            rgb.push(chunk[2]);
            rgb.push(chunk[1]);
            rgb.push(chunk[0]);
        }
        Some(Frame {
            rgb,
            width: width as u32,
            height: height as u32,
        })
    }

    fn point_in_deskpilot_window(conn: &RustConnection, root: u32, px: i32, py: i32) -> bool {
        let net_wm_name = conn
            .intern_atom(true, b"_NET_WM_NAME")
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.atom)
            .unwrap_or(x11rb::NONE);
        let wm_name: u32 = x11rb::protocol::xproto::AtomEnum::WM_NAME.into();
        let is_deskpilot = |w: u32| -> bool {
            for atom in [net_wm_name, wm_name] {
                if atom == x11rb::NONE {
                    continue;
                }
                if let Some(reply) = conn
                    .get_property(false, w, atom, x11rb::protocol::xproto::AtomEnum::ANY, 0, 128)
                    .ok()
                    .and_then(|c| c.reply().ok())
                {
                    if let Ok(s) = std::str::from_utf8(&reply.value) {
                        if s.trim_end_matches('\0').starts_with("DeskPilot AI") {
                            return true;
                        }
                    }
                }
            }
            false
        };
        let contains = |w: u32| -> bool {
            let Some(attrs) = conn.get_window_attributes(w).ok().and_then(|c| c.reply().ok()) else {
                return false;
            };
            if attrs.map_state != x11rb::protocol::xproto::MapState::VIEWABLE {
                return false;
            }
            let Some(geom) = conn.get_geometry(w).ok().and_then(|c| c.reply().ok()) else {
                return false;
            };
            let Some(pos) = conn.translate_coordinates(w, root, 0, 0).ok().and_then(|c| c.reply().ok()) else {
                return false;
            };
            let wx = pos.dst_x as i32;
            let wy = pos.dst_y as i32;
            px >= wx && px < wx + geom.width as i32 && py >= wy && py < wy + geom.height as i32
        };
        let Some(tree) = conn.query_tree(root).ok().and_then(|c| c.reply().ok()) else {
            return false;
        };
        for &w in &tree.children {
            if is_deskpilot(w) && contains(w) {
                return true;
            }
            if let Some(sub) = conn.query_tree(w).ok().and_then(|c| c.reply().ok()) {
                for &child in &sub.children {
                    if is_deskpilot(child) && contains(child) {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn active_window_title(conn: &RustConnection, root: u32) -> String {
        let Some(net_active) = conn
            .intern_atom(false, b"_NET_ACTIVE_WINDOW")
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return String::new();
        };
        let Some(net_name) = conn
            .intern_atom(false, b"_NET_WM_NAME")
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return String::new();
        };
        let Some(utf8) = conn
            .intern_atom(false, b"UTF8_STRING")
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return String::new();
        };
        let Some(prop) = conn
            .get_property(false, root, net_active.atom, xproto::AtomEnum::WINDOW, 0, 1)
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return String::new();
        };
        let Some(win) = prop.value32().and_then(|mut it| it.next()).filter(|&w| w != 0) else {
            return String::new();
        };
        if let Some(name_prop) = conn
            .get_property(false, win, net_name.atom, utf8.atom, 0, 64)
            .ok()
            .and_then(|c| c.reply().ok())
            && !name_prop.value.is_empty()
        {
            return String::from_utf8_lossy(&name_prop.value).trim().to_owned();
        }
        if let Some(wm_name) = conn
            .get_property(
                false,
                win,
                xproto::AtomEnum::WM_NAME,
                xproto::AtomEnum::STRING,
                0,
                64,
            )
            .ok()
            .and_then(|c| c.reply().ok())
        {
            return String::from_utf8_lossy(&wm_name.value).trim().to_owned();
        }
        String::new()
    }

    fn map_keysym(keysym: u32) -> (Option<&'static str>, Option<char>, Option<&'static str>) {
        // Returns (named_key, shortcut_letter, modifier_name)
        match keysym {
            0xFFE3 | 0xFFE4 => (None, None, Some("ctrl")),
            0xFFE9 | 0xFFEA => (None, None, Some("alt")),
            0xFFE1 | 0xFFE2 => (None, None, Some("shift")),
            0xFFEB | 0xFFEC => (None, None, Some("super")),
            0xFF0D | 0xFF8D => (Some("Enter"), None, None),
            0xFF09 => (Some("Tab"), None, None),
            0xFF1B => (Some("Escape"), None, None),
            0xFF08 => (Some("Backspace"), None, None),
            0xFFFF => (Some("Delete"), None, None),
            0xFF50 => (Some("Home"), None, None),
            0xFF57 => (Some("End"), None, None),
            0xFF55 => (Some("PageUp"), None, None),
            0xFF56 => (Some("PageDown"), None, None),
            0xFF51 => (Some("Left"), None, None),
            0xFF52 => (Some("Up"), None, None),
            0xFF53 => (Some("Right"), None, None),
            0xFF54 => (Some("Down"), None, None),
            0xFFBE => (Some("F1"), None, None),
            0xFFBF => (Some("F2"), None, None),
            0xFFC0 => (Some("F3"), None, None),
            0xFFC1 => (Some("F4"), None, None),
            0xFFC2 => (Some("F5"), None, None),
            0xFFC3 => (Some("F6"), None, None),
            0xFFC4 => (Some("F7"), None, None),
            0xFFC5 => (Some("F8"), None, None),
            0xFFC6 => (Some("F9"), None, None),
            0xFFC7 => (Some("F10"), None, None),
            0xFFC8 => (Some("F11"), None, None),
            0xFFC9 => (Some("F12"), None, None),
            0x20 => (None, Some(' '), None),
            k if (0x61..=0x7A).contains(&k) => (None, char::from_u32(k), None),
            k if (0x41..=0x5A).contains(&k) => (None, char::from_u32(k), None),
            k if (0x30..=0x39).contains(&k) => (None, char::from_u32(k), None),
            _ => (None, None, None),
        }
    }

    pub fn record_loop(
        started: Instant,
        paused: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
        clicks: Arc<AtomicUsize>,
        event_count: Arc<AtomicUsize>,
        lesson: Arc<Mutex<Lesson>>,
        error: Arc<Mutex<Option<String>>>,
    ) {
        let Ok((conn, screen_num)) = RustConnection::connect(None) else {
            if let Ok(mut e) = error.lock() {
                *e = Some("Could not open X11 connection for Teach recorder.".into());
            }
            return;
        };
        let screen = &conn.setup().roots[screen_num];
        let root = screen.root;
        let sw = screen.width_in_pixels;
        let sh = screen.height_in_pixels;

        if conn.xinput_xi_query_version(2, 0).ok().and_then(|c| c.reply().ok()).is_none() {
            if let Ok(mut e) = error.lock() {
                *e = Some("XInput2 extension unavailable for Teach recorder.".into());
            }
            return;
        }

        let mask: u32 = u32::from(XIEventMask::RAW_BUTTON_PRESS)
            | u32::from(XIEventMask::RAW_BUTTON_RELEASE)
            | u32::from(XIEventMask::RAW_KEY_PRESS)
            | u32::from(XIEventMask::RAW_KEY_RELEASE);
        let _ = conn.xinput_xi_select_events(
            root,
            &[EventMask {
                deviceid: u16::from(Device::ALL_MASTER),
                mask: vec![mask.into()],
            }],
        );
        let _ = conn.flush();

        // Load keycode -> keysym mapping once.
        let min_kc = conn.setup().min_keycode;
        let max_kc = conn.setup().max_keycode;
        let keymap = conn
            .get_keyboard_mapping(min_kc, max_kc.saturating_sub(min_kc).saturating_add(1))
            .ok()
            .and_then(|c| c.reply().ok());

        let mut old_frame: Option<Frame> = None;
        let mut last_frame: Option<Frame> = capture_root(&conn, root, sw, sh);
        let mut last_capture = Instant::now();

        let (mut ctrl, mut alt, mut shift, mut super_key) = (false, false, false, false);

        while !stop.load(Ordering::Acquire) {
            let is_paused = paused.load(Ordering::Acquire);
            if is_paused {
                // Pause rule: discard rolling frames in memory.
                old_frame = None;
                last_frame = None;
            } else if last_capture.elapsed() >= Duration::from_millis(300) {
                if let Some(now) = capture_root(&conn, root, sw, sh) {
                    old_frame = last_frame.take();
                    last_frame = Some(now);
                }
                last_capture = Instant::now();
            }

            while let Ok(Some(ev)) = conn.poll_for_event() {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                match ev {
                    Event::XinputRawKeyPress(ref e) | Event::XinputRawKeyRelease(ref e) => {
                        let pressed = matches!(ev, Event::XinputRawKeyPress(_));
                        let kc = e.detail as u8;
                        let keysym = keymap.as_ref().and_then(|km| {
                            if kc < min_kc {
                                return None;
                            }
                            let idx = (kc - min_kc) as usize * km.keysyms_per_keycode as usize;
                            km.keysyms.get(idx).copied()
                        });
                        if let Some(ks) = keysym {
                            let (named, letter, modif) = map_keysym(ks);
                            match modif {
                                Some("ctrl") => {
                                    ctrl = pressed;
                                    continue;
                                }
                                Some("alt") => {
                                    alt = pressed;
                                    continue;
                                }
                                Some("shift") => {
                                    shift = pressed;
                                    continue;
                                }
                                Some("super") => {
                                    super_key = pressed;
                                    continue;
                                }
                                _ => {}
                            }
                            if !pressed || is_paused {
                                continue;
                            }
                            let ms = started.elapsed().as_millis() as u64;
                            let win = active_window_title(&conn, root);
                            if win.starts_with("DeskPilot AI") {
                                continue;
                            }
                            match classify_teach_key(named, letter, ctrl, alt, super_key, shift) {
                                TeachKeyAction::Ignore => {}
                                TeachKeyAction::Typed => {
                                    if let Ok(mut g) = lesson.lock() {
                                        g.push(LessonEvent {
                                            kind: EventKind::Typed,
                                            window: win,
                                            ms,
                                            ..Default::default()
                                        });
                                        event_count.store(g.len(), Ordering::Release);
                                    }
                                }
                                TeachKeyAction::Named(name) => {
                                    if let Ok(mut g) = lesson.lock() {
                                        g.push(LessonEvent {
                                            kind: EventKind::Key,
                                            key: name,
                                            window: win,
                                            ms,
                                            ..Default::default()
                                        });
                                        event_count.store(g.len(), Ordering::Release);
                                    }
                                }
                            }
                        }
                    }
                    Event::XinputRawButtonPress(e) if !is_paused => {
                        let ms = started.elapsed().as_millis() as u64;
                        let (x, y) = conn
                            .query_pointer(root)
                            .ok()
                            .and_then(|c| c.reply().ok())
                            .map(|p| (p.root_x as i32, p.root_y as i32))
                            .unwrap_or((0, 0));
                        // Ignore clicks inside DeskPilot AI windows (Pause/Done/Cancel),
                        // but still record clicks outside DeskPilot AI even before WM focus switches.
                        if point_in_deskpilot_window(&conn, root, x, y) {
                            continue;
                        }
                        let raw_win = active_window_title(&conn, root);
                        let win = if raw_win.starts_with("DeskPilot AI") {
                            String::new()
                        } else {
                            raw_win
                        };
                        match e.detail {
                            1..=3 => {
                                let button = match e.detail {
                                    1 => "left",
                                    2 => "middle",
                                    _ => "right",
                                };
                                let pic = old_frame
                                    .as_ref()
                                    .or(last_frame.as_ref())
                                    .and_then(|f| {
                                        encode_frame_jpeg(
                                            f.rgb.clone(),
                                            f.width,
                                            f.height,
                                            Some((x, y)),
                                        )
                                    });
                                if let Ok(mut g) = lesson.lock() {
                                    g.push(LessonEvent {
                                        kind: EventKind::Down,
                                        button: button.into(),
                                        window: win,
                                        x,
                                        y,
                                        across: x as f64 / (sw.max(1) as f64),
                                        along: y as f64 / (sh.max(1) as f64),
                                        ms,
                                        picture: pic,
                                        ..Default::default()
                                    });
                                    clicks.store(g.clicks(), Ordering::Release);
                                    event_count.store(g.len(), Ordering::Release);
                                }
                            }
                            4..=7 => {
                                let dir = match e.detail {
                                    4 => "up",
                                    5 => "down",
                                    6 => "left",
                                    _ => "right",
                                };
                                if let Ok(mut g) = lesson.lock() {
                                    g.push(LessonEvent {
                                        kind: EventKind::Wheel,
                                        button: dir.into(),
                                        window: win,
                                        x,
                                        y,
                                        ms,
                                        ..Default::default()
                                    });
                                    event_count.store(g.len(), Ordering::Release);
                                }
                            }
                            _ => {}
                        }
                    }
                    Event::XinputRawButtonRelease(e) if !is_paused && (1..=3).contains(&e.detail) => {
                        let ms = started.elapsed().as_millis() as u64;
                        let (x, y) = conn
                            .query_pointer(root)
                            .ok()
                            .and_then(|c| c.reply().ok())
                            .map(|p| (p.root_x as i32, p.root_y as i32))
                            .unwrap_or((0, 0));
                        let button = match e.detail {
                            1 => "left",
                            2 => "middle",
                            _ => "right",
                        };
                        if let Ok(mut g) = lesson.lock() {
                            g.push(LessonEvent {
                                kind: EventKind::Up,
                                button: button.into(),
                                x,
                                y,
                                ms,
                                ..Default::default()
                            });
                            event_count.store(g.len(), Ordering::Release);
                        }
                    }
                    _ => {}
                }
            }

            std::thread::sleep(Duration::from_millis(if is_paused { 80 } else { 25 }));
        }

        // Capture final screen frame strictly in memory for the "Finished" step.
        if let Some(end) = last_frame.or_else(|| capture_root(&conn, root, sw, sh))
            && let Some(jpeg) = encode_frame_jpeg(end.rgb, end.width, end.height, None)
            && let Ok(mut g) = lesson.lock()
        {
            g.push(LessonEvent {
                kind: EventKind::Up,
                button: "end".into(),
                ms: started.elapsed().as_millis() as u64,
                picture: Some(jpeg),
                ..Default::default()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_key_classification_never_records_plain_or_altgr_typing() {
        // Plain printable key -> Typed (no character kept)
        assert_eq!(
            classify_teach_key(None, Some('a'), false, false, false, false),
            TeachKeyAction::Typed
        );
        // Ctrl+Alt (AltGr international @ / €) -> Typed, NOT shortcut
        assert_eq!(
            classify_teach_key(None, Some('q'), true, true, false, false),
            TeachKeyAction::Typed
        );
        // Named key -> Named
        assert_eq!(
            classify_teach_key(Some("Enter"), None, false, false, false, false),
            TeachKeyAction::Named("Enter".into())
        );
        // Ctrl+S shortcut -> Named("Ctrl+S")
        assert_eq!(
            classify_teach_key(None, Some('s'), true, false, false, false),
            TeachKeyAction::Named("Ctrl+S".into())
        );
    }

    #[test]
    fn encode_frame_jpeg_produces_valid_jpeg_with_red_ring_in_memory() {
        let w = 160u32;
        let h = 120u32;
        let rgb = vec![240u8; (w * h * 3) as usize];
        let jpeg = encode_frame_jpeg(rgb, w, h, Some((80, 60))).expect("jpeg bytes");
        assert!(jpeg.starts_with(&[0xFF, 0xD8]));
        assert!(jpeg.ends_with(&[0xFF, 0xD9]));
    }
}
