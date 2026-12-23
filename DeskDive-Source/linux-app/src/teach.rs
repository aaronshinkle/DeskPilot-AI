//! Linux X11 Teach recorder. One thread listens for clicks and keys (XI2 raw events), another
//! keeps the last two pictures, one every 300 ms, and draws a red ring where a click was.
//!
//! Strict privacy rules (HANDOFF.md 5a):
//! - NEVER record typed characters; only record that typing occurred.
//! - Record named keys and Ctrl/Alt/Super shortcuts (Ctrl+Alt counts as typing).
//! - Keep all screenshots strictly in RAM; NEVER write frames to disk.
//! - Pause discards waiting frames; Cancel discards everything.
//! - Clicks on DeskPilot itself are not recorded, and its pill is covered in the pictures.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]
use deskpilot_app_core::teach::{EventKind, Lesson, LessonStep, MAX_WIDTH};
#[cfg(target_os = "linux")]
use deskpilot_app_core::teach::LessonEvent;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Super,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    Modifier(Modifier),
    /// Caps Lock, AltGr, volume keys and the like. On their own they do and type nothing.
    Silent,
    Named(&'static str),
    /// Only used for shortcuts such as Ctrl+S.
    Letter(char),
    Other,
}

/// What an X11 key symbol means for Teach.
pub fn keysym_kind(keysym: u32) -> KeyKind {
    KeyKind::Named(match keysym {
        0xFFE3 | 0xFFE4 => return KeyKind::Modifier(Modifier::Ctrl),
        0xFFE9 | 0xFFEA => return KeyKind::Modifier(Modifier::Alt),
        0xFFE1 | 0xFFE2 => return KeyKind::Modifier(Modifier::Shift),
        0xFFEB | 0xFFEC => return KeyKind::Modifier(Modifier::Super),
        // No key, Pause, Scroll Lock, compose and language keys, Num Lock, the other modifiers,
        // AltGr and layout switches, media keys.
        0 | 0xFF13..=0xFF15 | 0xFF20..=0xFF3F | 0xFF7E | 0xFF7F | 0xFFE5..=0xFFEE
        | 0xFE01..=0xFE13 | 0x1008_FF00..=0x1008_FFFF => return KeyKind::Silent,
        0xFF0D | 0xFF8D => "Enter",
        0xFF09 | 0xFE20 => "Tab",
        0xFF1B => "Escape",
        0xFF08 => "Backspace",
        0xFFFF => "Delete",
        0xFF50 => "Home",
        0xFF57 => "End",
        0xFF55 => "PageUp",
        0xFF56 => "PageDown",
        0xFF51 => "Left",
        0xFF52 => "Up",
        0xFF53 => "Right",
        0xFF54 => "Down",
        0xFFBE => "F1",
        0xFFBF => "F2",
        0xFFC0 => "F3",
        0xFFC1 => "F4",
        0xFFC2 => "F5",
        0xFFC3 => "F6",
        0xFFC4 => "F7",
        0xFFC5 => "F8",
        0xFFC6 => "F9",
        0xFFC7 => "F10",
        0xFFC8 => "F11",
        0xFFC9 => "F12",
        0x20 | 0x30..=0x39 | 0x41..=0x5A | 0x61..=0x7A => {
            return char::from_u32(keysym).map_or(KeyKind::Other, KeyKind::Letter);
        }
        _ => return KeyKind::Other,
    })
}

/// Which modifier keys are down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_key: bool,
}

impl Modifiers {
    pub fn set(&mut self, which: Modifier, down: bool) {
        *match which {
            Modifier::Ctrl => &mut self.ctrl,
            Modifier::Alt => &mut self.alt,
            Modifier::Shift => &mut self.shift,
            Modifier::Super => &mut self.super_key,
        } = down;
    }
    pub fn any(self) -> bool {
        self.ctrl || self.alt || self.shift || self.super_key
    }
    /// Lets go of everything the keyboard's own state (an X11 modifier mask) says is up.
    /// Never presses anything, so in doubt a key counts as typing and is not written down.
    pub fn keep_only(&mut self, mask: u16) {
        self.shift &= mask & 0x01 != 0;
        self.ctrl &= mask & 0x04 != 0;
        self.alt &= mask & 0x08 != 0;
        self.super_key &= mask & 0x40 != 0;
    }
}

/// X11 buttons 1 to 3 are clicks, 4 to 7 the wheel. Others are not recorded.
pub fn button_kind(button: u32) -> Option<(EventKind, &'static str)> {
    Some(match button {
        1 => (EventKind::Down, "left"),
        2 => (EventKind::Down, "middle"),
        3 => (EventKind::Down, "right"),
        4 => (EventKind::Wheel, "up"),
        5 => (EventKind::Wheel, "down"),
        6 => (EventKind::Wheel, "left"),
        7 => (EventKind::Wheel, "right"),
        _ => return None,
    })
}

/// X11 pictures with 24 or 32 bits have the colours in the order blue, green, red, unused.
pub fn rgb_from_bgrx(data: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let pixels = width as usize * height as usize;
    if pixels == 0 || data.len() < pixels * 4 {
        return None;
    }
    let mut rgb = Vec::with_capacity(pixels * 3);
    for p in data.chunks_exact(4).take(pixels) {
        rgb.extend_from_slice(&[p[2], p[1], p[0]]);
    }
    Some(rgb)
}

/// Paints a part of a picture grey. Parts outside the picture are ignored.
pub fn cover_area(
    rgb: &mut [u8],
    width: u32,
    height: u32,
    (x, y, w, h): (i32, i32, u32, u32),
) {
    let clip = |at: i64, max: u32| at.clamp(0, i64::from(max)) as usize;
    let (left, right) = (
        clip(x.into(), width),
        clip(i64::from(x) + i64::from(w), width),
    );
    for row in clip(y.into(), height)..clip(i64::from(y) + i64::from(h), height) {
        let start = row * width as usize;
        if let Some(part) = rgb.get_mut((start + left) * 3..(start + right) * 3) {
            part.fill(128);
        }
    }
}

/// Encodes an RGB24 frame strictly in memory as JPEG (max width 1280), optionally drawing
/// a red ring on the click coordinate (in original screen pixel coordinates).
pub fn encode_frame_jpeg(
    rgb: &[u8],
    width: u32,
    height: u32,
    click: Option<(i32, i32)>,
) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || rgb.len() != (width as usize * height as usize * 3) {
        return None;
    }
    let img: ImageBuffer<Rgb<u8>, &[u8]> = ImageBuffer::from_raw(width, height, rgb)?;
    let (mut scaled, scale): (RgbImage, f32) = if width > MAX_WIDTH {
        let s = MAX_WIDTH as f32 / width as f32;
        let nh = ((height as f32 * s).round() as u32).max(1);
        (image::imageops::resize(&img, MAX_WIDTH, nh, FilterType::Triangle), s)
    } else {
        (
            RgbImage::from_raw(width, height, rgb.to_vec())?,
            1.0_f32,
        )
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
            let shared = linux_x11::Shared {
                started,
                paused: paused.clone(),
                stop: stop.clone(),
                clicks: clicks.clone(),
                event_count: event_count.clone(),
                lesson: lesson.clone(),
                error: error.clone(),
            };
            std::thread::Builder::new()
                .name("deskpilot-x11-teach".into())
                .spawn(move || linux_x11::record_loop(shared))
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
    use crate::pill::{PILL_WINDOW_TITLE, main_window_title};
    use std::{
        collections::HashSet,
        sync::mpsc::{self, RecvTimeoutError},
        time::Duration,
    };
    use x11rb::{
        connection::Connection,
        protocol::{
            Event,
            xinput::{ConnectionExt as _, Device, EventMask, XIEventMask},
            xproto::{AtomEnum, ConnectionExt as _, GetKeyboardMappingReply, ImageFormat as XImageFormat, MapState},
        },
        rust_connection::RustConnection,
    };

    const EVERY: Duration = Duration::from_millis(300);

    struct Frame {
        rgb: Vec<u8>,
        width: u32,
        height: u32,
        at: Instant,
    }

    /// The last two pictures, so a click gets the screen as it was just before it.
    #[derive(Default)]
    struct Frames {
        old: Option<Arc<Frame>>,
        last: Option<Arc<Frame>>,
    }

    impl Frames {
        fn before(&self, click: Instant) -> Option<Arc<Frame>> {
            let early = click.checked_sub(Duration::from_millis(20));
            match (&self.old, &self.last) {
                (_, Some(last)) if early.is_some_and(|t| last.at <= t) => Some(last.clone()),
                (Some(old), _) => Some(old.clone()),
                (None, last) => last.clone(),
            }
        }
    }

    /// What the listening thread hands to the picture thread. Everything slow happens there.
    struct Noted {
        event: LessonEvent,
        frame: Option<Arc<Frame>>,
    }

    struct Names {
        pid: u32,
        net_wm_pid: u32,
        net_wm_name: u32,
        net_active_window: u32,
    }

    impl Names {
        fn load(conn: &RustConnection) -> Self {
            let atom = |name: &[u8]| {
                conn.intern_atom(false, name)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .map_or(x11rb::NONE, |r| r.atom)
            };
            Self {
                pid: std::process::id(),
                net_wm_pid: atom(b"_NET_WM_PID"),
                net_wm_name: atom(b"_NET_WM_NAME"),
                net_active_window: atom(b"_NET_ACTIVE_WINDOW"),
            }
        }

        fn title(&self, conn: &RustConnection, window: u32) -> String {
            [self.net_wm_name, AtomEnum::WM_NAME.into()]
                .into_iter()
                .filter(|&atom| atom != x11rb::NONE)
                .find_map(|atom| {
                    let reply = conn
                        .get_property(false, window, atom, AtomEnum::ANY, 0, 128)
                        .ok()?
                        .reply()
                        .ok()?;
                    let text = String::from_utf8_lossy(&reply.value);
                    let text = text.trim_matches(['\0', ' ']);
                    (!text.is_empty()).then(|| text.to_owned())
                })
                .unwrap_or_default()
        }

        /// Our own windows, by process. A folder or web page called "DeskPilot AI" is not one of them.
        fn ours(&self, conn: &RustConnection, window: u32) -> bool {
            let pid = conn
                .get_property(false, window, self.net_wm_pid, AtomEnum::CARDINAL, 0, 1)
                .ok()
                .and_then(|c| c.reply().ok())
                .and_then(|r| r.value32().and_then(|mut v| v.next()));
            match pid {
                Some(pid) => pid == self.pid,
                None => {
                    let title = self.title(conn, window);
                    title == PILL_WINDOW_TITLE || title == main_window_title()
                }
            }
        }

        /// The window on top at the pointer with everything inside its frame.
        fn at_pointer(&self, conn: &RustConnection, root: u32) -> Option<(i32, i32, Vec<u32>)> {
            let pointer = conn.query_pointer(root).ok()?.reply().ok()?;
            let mut windows = Vec::new();
            if pointer.child != x11rb::NONE {
                windows.push(pointer.child);
                if let Some(tree) = conn
                    .query_tree(pointer.child)
                    .ok()
                    .and_then(|c| c.reply().ok())
                {
                    windows.extend(tree.children);
                }
            }
            Some((pointer.root_x.into(), pointer.root_y.into(), windows))
        }

        fn active(&self, conn: &RustConnection, root: u32) -> Option<u32> {
            let reply = conn
                .get_property(false, root, self.net_active_window, AtomEnum::WINDOW, 0, 1)
                .ok()?
                .reply()
                .ok()?;
            reply.value32()?.next().filter(|&w| w != x11rb::NONE)
        }
    }

    /// Takes a picture of the whole screen, without our own pill.
    fn capture(
        conn: &RustConnection,
        names: &Names,
        root: u32,
        width: u16,
        height: u16,
    ) -> Option<Frame> {
        let at = Instant::now();
        let data = conn
            .get_image(XImageFormat::Z_PIXMAP, root, 0, 0, width, height, !0)
            .ok()?
            .reply()
            .ok()?
            .data;
        let (width, height) = (u32::from(width), u32::from(height));
        let mut rgb = rgb_from_bgrx(&data, width, height)?;
        for (x, y, w, h) in pill_areas(conn, names, root) {
            cover_area(&mut rgb, width, height, (x, y, w, h));
        }
        Some(Frame {
            rgb,
            width,
            height,
            at,
        })
    }

    fn pill_areas(conn: &RustConnection, names: &Names, root: u32) -> Vec<(i32, i32, u32, u32)> {
        let children = |window| {
            conn.query_tree(window)
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|t| t.children)
                .unwrap_or_default()
        };
        let area = |window| {
            let shown = conn.get_window_attributes(window).ok()?.reply().ok()?;
            if shown.map_state != MapState::VIEWABLE
                || names.title(conn, window) != PILL_WINDOW_TITLE
                || !names.ours(conn, window)
            {
                return None;
            }
            let size = conn.get_geometry(window).ok()?.reply().ok()?;
            let at = conn
                .translate_coordinates(window, root, 0, 0)
                .ok()?
                .reply()
                .ok()?;
            Some((
                at.dst_x.into(),
                at.dst_y.into(),
                size.width.into(),
                size.height.into(),
            ))
        };
        children(root)
            .into_iter()
            .flat_map(|top| std::iter::once(top).chain(children(top)))
            .filter_map(area)
            .collect()
    }

    struct Keymap {
        first: u8,
        map: GetKeyboardMappingReply,
    }

    impl Keymap {
        fn load(conn: &RustConnection) -> Option<Self> {
            let first = conn.setup().min_keycode;
            let count = conn.setup().max_keycode.saturating_sub(first).saturating_add(1);
            let map = conn.get_keyboard_mapping(first, count).ok()?.reply().ok()?;
            Some(Self { first, map })
        }
        fn keysym(&self, code: u32) -> Option<u32> {
            let at = code.checked_sub(self.first.into())? as usize;
            self.map
                .keysyms
                .get(at * usize::from(self.map.keysyms_per_keycode))
                .copied()
        }
    }

    pub(super) struct Shared {
        pub started: Instant,
        pub paused: Arc<AtomicBool>,
        pub stop: Arc<AtomicBool>,
        pub clicks: Arc<AtomicUsize>,
        pub event_count: Arc<AtomicUsize>,
        pub lesson: Arc<Mutex<Lesson>>,
        pub error: Arc<Mutex<Option<String>>>,
    }

    impl Shared {
        fn fail(&self, text: impl Into<String>) {
            if let Ok(mut error) = self.error.lock() {
                error.get_or_insert(text.into());
            }
        }
    }

    /// Takes the pictures and writes the lesson. Listens on a second thread, so that a slow
    /// picture never delays or misplaces a click.
    pub(super) fn record_loop(shared: Shared) {
        let Ok((conn, screen)) = RustConnection::connect(None) else {
            return shared.fail("Could not open the screen for Teach.");
        };
        let screen = &conn.setup().roots[screen];
        let (root, width, height) = (
            screen.root,
            screen.width_in_pixels,
            screen.height_in_pixels,
        );
        let names = Names::load(&conn);
        let frames = Mutex::new(Frames::default());
        let (tx, rx) = mpsc::channel::<Noted>();

        std::thread::scope(|scope| {
            let (shared, frames) = (&shared, &frames);
            scope.spawn(move || {
                if let Err(e) = listen(shared, frames, tx, (width, height)) {
                    shared.fail(e);
                }
            });
            let mut next = Instant::now();
            loop {
                if shared.paused.load(Ordering::Acquire) {
                    *frames.lock().unwrap() = Frames::default();
                } else if Instant::now() >= next {
                    if let Some(now) = capture(&conn, &names, root, width, height) {
                        let mut frames = frames.lock().unwrap();
                        // Pause may have been pressed while the picture was being taken.
                        if !shared.paused.load(Ordering::Acquire) {
                            frames.old = frames.last.take();
                            frames.last = Some(Arc::new(now));
                        }
                    }
                    next = Instant::now() + EVERY;
                }
                let wait = next
                    .saturating_duration_since(Instant::now())
                    .clamp(Duration::from_millis(5), EVERY);
                match rx.recv_timeout(wait) {
                    Ok(mut noted) => {
                        if let Some(frame) = &noted.frame {
                            noted.event.picture = encode_frame_jpeg(
                                &frame.rgb,
                                frame.width,
                                frame.height,
                                Some((noted.event.x, noted.event.y)),
                            );
                        }
                        let mut lesson = shared.lesson.lock().unwrap();
                        lesson.push(noted.event);
                        shared.clicks.store(lesson.clicks(), Ordering::Release);
                        shared.event_count.store(lesson.len(), Ordering::Release);
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    // The listening thread has ended and everything it noted is written down.
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        // Nothing is shown from a pause: then there is no last picture.
        if !shared.paused.load(Ordering::Acquire)
            && let Some(end) = frames.into_inner().ok().and_then(|f| f.last)
            && let Some(picture) = encode_frame_jpeg(&end.rgb, end.width, end.height, None)
            && let Ok(mut lesson) = shared.lesson.lock()
        {
            lesson.push(LessonEvent {
                kind: EventKind::Up,
                button: "end".into(),
                ms: shared.started.elapsed().as_millis() as u64,
                picture: Some(picture),
                ..Default::default()
            });
        }
    }

    fn listen(
        shared: &Shared,
        frames: &Mutex<Frames>,
        tx: mpsc::Sender<Noted>,
        (width, height): (u16, u16),
    ) -> Result<(), String> {
        let lost = |_| "The connection to the screen was lost, so Teach stopped.".to_owned();
        let (conn, screen) = RustConnection::connect(None)
            .map_err(|e| format!("Could not open the screen for Teach: {e}"))?;
        let root = conn.setup().roots[screen].root;
        let names = Names::load(&conn);

        // From 2.1 on, clicks and keys also arrive while a menu is open. With 2.0 they do not:
        // menu clicks would be missing, and a missed Ctrl release would turn typing into "Ctrl+A".
        let version = conn
            .xinput_xi_query_version(2, 2)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|v| (v.major_version, v.minor_version));
        if version.is_none_or(|v| v < (2, 1)) {
            return Err("Teach needs XInput 2.1 or newer on this computer.".into());
        }
        let mask = XIEventMask::RAW_BUTTON_PRESS
            | XIEventMask::RAW_BUTTON_RELEASE
            | XIEventMask::RAW_KEY_PRESS
            | XIEventMask::RAW_KEY_RELEASE;
        conn.xinput_xi_select_events(
            root,
            &[EventMask {
                deviceid: u16::from(Device::ALL_MASTER),
                mask: vec![mask],
            }],
        )
        .ok()
        .and_then(|c| c.check().ok())
        .ok_or("Teach could not listen for clicks and keys.")?;

        let mut keymap = Keymap::load(&conn);
        let mut held = Modifiers::default();
        // Buttons whose press was recorded, with the button that went down.
        let mut pressed: HashSet<u32> = HashSet::new();
        let mut checked = Instant::now();

        while !shared.stop.load(Ordering::Acquire) {
            let paused = shared.paused.load(Ordering::Acquire);
            if paused {
                pressed.clear();
            }
            let mut quiet = true;
            while let Some(event) = conn.poll_for_event().map_err(lost)? {
                quiet = false;
                let now = Instant::now();
                let note = |event: LessonEvent, frame| {
                    let ms = now.duration_since(shared.started).as_millis() as u64;
                    let _ = tx.send(Noted {
                        event: LessonEvent { ms, ..event },
                        frame,
                    });
                };
                match event {
                    Event::MappingNotify(_) => keymap = Keymap::load(&conn).or(keymap.take()),
                    Event::XinputRawKeyPress(ref e) | Event::XinputRawKeyRelease(ref e) => {
                        let down = matches!(event, Event::XinputRawKeyPress(_));
                        let Some(kind) = keymap.as_ref().and_then(|m| m.keysym(e.detail)).map(keysym_kind)
                        else {
                            continue;
                        };
                        if let KeyKind::Modifier(which) = kind {
                            held.set(which, down);
                            continue;
                        }
                        if !down || paused || kind == KeyKind::Silent {
                            continue;
                        }
                        let window = names.active(&conn, root);
                        if window.is_some_and(|w| names.ours(&conn, w)) {
                            continue;
                        }
                        let window = window.map(|w| names.title(&conn, w)).unwrap_or_default();
                        let (named, letter) = match kind {
                            KeyKind::Named(name) => (Some(name), None),
                            KeyKind::Letter(c) => (None, Some(c)),
                            _ => (None, None),
                        };
                        let (kind, key) = match classify_teach_key(
                            named, letter, held.ctrl, held.alt, held.super_key, held.shift,
                        ) {
                            TeachKeyAction::Ignore => continue,
                            TeachKeyAction::Typed => (EventKind::Typed, String::new()),
                            TeachKeyAction::Named(name) => (EventKind::Key, name),
                        };
                        note(LessonEvent { kind, key, window, ..Default::default() }, None);
                    }
                    Event::XinputRawButtonPress(e) if !paused => {
                        let Some((x, y, windows)) = names.at_pointer(&conn, root) else {
                            continue;
                        };
                        if windows.iter().any(|&w| names.ours(&conn, w)) {
                            continue;
                        }
                        let window = windows
                            .iter()
                            .map(|&w| names.title(&conn, w))
                            .find(|t| !t.is_empty())
                            .unwrap_or_default();
                        let Some((kind, button)) = button_kind(e.detail) else {
                            continue;
                        };
                        let frame = (kind == EventKind::Down)
                            .then(|| {
                                pressed.insert(e.detail);
                                frames.lock().unwrap().before(now)
                            })
                            .flatten();
                        note(
                            LessonEvent {
                                kind,
                                button: button.into(),
                                window,
                                x,
                                y,
                                across: f64::from(x) / f64::from(width.max(1)),
                                along: f64::from(y) / f64::from(height.max(1)),
                                ..Default::default()
                            },
                            frame,
                        );
                    }
                    // Only for a press that was recorded, not for one on our own windows.
                    Event::XinputRawButtonRelease(e) if pressed.remove(&e.detail) => {
                        if let (Some((x, y, _)), Some((_, button))) =
                            (names.at_pointer(&conn, root), button_kind(e.detail))
                        {
                            note(
                                LessonEvent {
                                    kind: EventKind::Up,
                                    button: button.into(),
                                    x,
                                    y,
                                    ..Default::default()
                                },
                                None,
                            );
                        }
                    }
                    _ => {}
                }
            }
            if quiet {
                // If a release was ever missed, the keyboard itself knows better.
                if held.any() && checked.elapsed() >= Duration::from_millis(200) {
                    checked = Instant::now();
                    if let Some(p) = conn.query_pointer(root).ok().and_then(|c| c.reply().ok()) {
                        held.keep_only(u16::from(p.mask));
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        Ok(())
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

    /// Every key on the keyboard with every combination of held keys: a character is only ever
    /// written down as part of a shortcut with Ctrl, Alt or Super, and never with Ctrl+Alt.
    #[test]
    fn no_key_symbol_ever_reveals_what_was_typed() {
        let symbols = (0..=0xFFFFu32).chain(0x0100_0000..0x0100_2000);
        for keysym in symbols {
            let (named, letter) = match keysym_kind(keysym) {
                KeyKind::Modifier(_) | KeyKind::Silent => continue,
                KeyKind::Named(n) => (Some(n), None),
                KeyKind::Letter(c) => (None, Some(c)),
                KeyKind::Other => (None, None),
            };
            for shift in [false, true] {
                for (ctrl, alt) in [(false, false), (true, true)] {
                    let action = classify_teach_key(named, letter, ctrl, alt, false, shift);
                    match action {
                        TeachKeyAction::Typed => {}
                        TeachKeyAction::Named(n) => {
                            assert_eq!(Some(n.as_str()), named, "{keysym:#x}")
                        }
                        TeachKeyAction::Ignore => panic!("{keysym:#x} was lost"),
                    }
                }
            }
        }
    }

    #[test]
    fn lock_and_layout_keys_are_not_typing() {
        // Caps Lock, Num Lock, AltGr, Scroll Lock, Meta, volume up.
        for keysym in [0xFFE5, 0xFF7F, 0xFE03, 0xFF14, 0xFFE7, 0x1008_FF13] {
            assert_eq!(keysym_kind(keysym), KeyKind::Silent, "{keysym:#x}");
        }
        assert_eq!(keysym_kind(0x61), KeyKind::Letter('a'));
        assert_eq!(keysym_kind(0x20AC), KeyKind::Other);
        assert_eq!(keysym_kind(0xFE20), KeyKind::Named("Tab"));
    }

    /// A Ctrl release that never arrived must not turn a password into "Ctrl+H, Ctrl+U, ...".
    #[test]
    fn a_missed_release_is_noticed() {
        let mut held = Modifiers::default();
        held.set(Modifier::Ctrl, true);
        held.set(Modifier::Shift, true);
        held.keep_only(0x01);
        assert!(!held.ctrl && held.shift && held.any());
        // It never invents a key that is down.
        held.keep_only(0xFFFF);
        assert!(!held.ctrl && !held.alt && !held.super_key);
        held.set(Modifier::Shift, false);
        assert!(!held.any());
    }

    #[test]
    fn pictures_keep_their_colours_and_the_pill_is_covered() {
        // Blue, green, red, unused.
        let data = [10, 20, 30, 0].repeat(8 * 4);
        let mut rgb = rgb_from_bgrx(&data, 8, 4).unwrap();
        assert_eq!(rgb[..3], [30, 20, 10]);
        assert!(rgb_from_bgrx(&data, 8, 5).is_none());
        assert!(rgb_from_bgrx(&[], 0, 0).is_none());

        cover_area(&mut rgb, 8, 4, (6, -1, 10, 3));
        let at = |x: usize, y: usize| rgb[(y * 8 + x) * 3];
        assert_eq!([at(5, 0), at(6, 0), at(7, 1), at(6, 2)], [30, 128, 128, 30]);
        let before = rgb.clone();
        cover_area(&mut rgb, 8, 4, (-50, -50, 10, 10));
        cover_area(&mut rgb, 8, 4, (100, 100, u32::MAX, u32::MAX));
        assert_eq!(rgb, before);
    }

    #[test]
    fn wheel_and_side_buttons_are_told_apart() {
        assert_eq!(button_kind(3), Some((EventKind::Down, "right")));
        assert_eq!(button_kind(5), Some((EventKind::Wheel, "down")));
        assert_eq!(button_kind(8), None);
        assert_eq!(button_kind(0), None);
    }

    #[test]
    fn encode_frame_jpeg_produces_valid_jpeg_with_red_ring_in_memory() {
        let w = 160u32;
        let h = 120u32;
        let rgb = vec![240u8; (w * h * 3) as usize];
        let jpeg = encode_frame_jpeg(&rgb, w, h, Some((80, 60))).expect("jpeg bytes");
        assert!(jpeg.starts_with(&[0xFF, 0xD8]));
        assert!(jpeg.ends_with(&[0xFF, 0xD9]));
    }
}
