//! Dedicated X11 emergency-stop watchdog watching physical Escape and Ctrl+Alt+Shift+Escape.
//!
//! It also notices the two keys that start something: Shift+Space, which stops a running task too,
//! and Ctrl+Alt+Space for a spoken task. Which other keys are pressed is never kept anywhere.
//!
//! Uses its own independent X11 connection and subscribes ONLY to XI2 raw keyboard events.
//! Mouse movement, clicks, and scrolls are never subscribed to and never stop a run.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread::JoinHandle,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum StopTrigger {
    None = 0,
    Escape = 1,
    Chord = 2,
    Button = 3,
    /// Shift+Space: stops a running task, otherwise starts one.
    Toggle = 4,
    /// Ctrl+Alt+Space: listen.
    Speak = 5,
}

impl StopTrigger {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Escape,
            2 => Self::Chord,
            3 => Self::Button,
            4 => Self::Toggle,
            5 => Self::Speak,
            _ => Self::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Escape => "Escape key",
            Self::Chord => "emergency hotkey (Ctrl+Alt+Shift+Escape)",
            Self::Button => "Stop button",
            Self::Toggle => "Shift+Space",
            Self::Speak => "Ctrl+Alt+Space",
        }
    }

    /// Ends a task whatever the settings say.
    fn always_stops(self) -> bool {
        matches!(self, Self::Escape | Self::Chord)
    }
}

/// Key classification for pure, unit-testable watchdog logic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchKey {
    Escape,
    Ctrl,
    Alt,
    Shift,
    /// The key with the Windows sign.
    Super,
    Space,
    Other,
}

/// Pure modifier + Escape state machine. Never reacts to mouse input or synthetic XTEST keys.
#[derive(Debug, Default)]
pub struct WatchdogLogic {
    ctrl: bool,
    alt: bool,
    shift: bool,
    logo: bool,
    /// Nothing was pressed since Shift went down. People who type capitals often still hold Shift
    /// at the space after a word.
    clean: bool,
}

impl WatchdogLogic {
    pub fn on_key(
        &mut self,
        key: WatchKey,
        pressed: bool,
        is_repeat: bool,
        is_synthetic: bool,
    ) -> Option<StopTrigger> {
        if is_synthetic {
            return None;
        }
        let clean = self.clean;
        if pressed && key != WatchKey::Shift {
            self.clean = false;
        }
        match key {
            WatchKey::Ctrl => {
                self.ctrl = pressed;
                None
            }
            WatchKey::Alt => {
                self.alt = pressed;
                None
            }
            WatchKey::Super => {
                self.logo = pressed;
                None
            }
            WatchKey::Shift => {
                self.clean = pressed && (clean || !self.shift);
                self.shift = pressed;
                None
            }
            WatchKey::Space => match (self.ctrl, self.alt, self.shift, self.logo) {
                _ if !pressed || is_repeat => None,
                (false, false, true, false) if clean => Some(StopTrigger::Toggle),
                (true, true, false, false) => Some(StopTrigger::Speak),
                _ => None,
            },
            WatchKey::Escape => {
                if !pressed || is_repeat {
                    return None;
                }
                if self.ctrl && self.alt && self.shift {
                    Some(StopTrigger::Chord)
                } else {
                    Some(StopTrigger::Escape)
                }
            }
            WatchKey::Other => None,
        }
    }

}

/// Background X11 stop-key watchdog handle.
pub struct EmergencyWatchdog {
    armed: Arc<AtomicBool>,
    triggered: Arc<AtomicU8>,
    shutdown: Arc<AtomicBool>,
    shift: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl EmergencyWatchdog {
    /// Starts the dedicated watchdog thread. `on_trigger` is called immediately on the watchdog
    /// thread whenever physical Escape or Ctrl+Alt+Shift+Escape is pressed.
    pub fn start<F>(on_trigger: F) -> Self
    where
        F: Fn(StopTrigger) + Send + Sync + 'static,
    {
        let armed = Arc::new(AtomicBool::new(false));
        let triggered = Arc::new(AtomicU8::new(StopTrigger::None as u8));
        let shutdown = Arc::new(AtomicBool::new(false));
        let shift = Arc::new(AtomicBool::new(false));

        #[cfg(target_os = "linux")]
        let handle = {
            let armed_t = armed.clone();
            let triggered_t = triggered.clone();
            let shutdown_t = shutdown.clone();
            let shift_t = shift.clone();
            let cb = Arc::new(on_trigger);
            std::thread::Builder::new()
                .name("deskpilot-x11-watchdog".into())
                .spawn(move || {
                    linux_x11::run_loop(armed_t, triggered_t, shutdown_t, shift_t, cb);
                })
                .ok()
        };

        #[cfg(not(target_os = "linux"))]
        let handle: Option<JoinHandle<()>> = {
            let _ = on_trigger;
            armed.store(true, Ordering::Release);
            None
        };

        Self {
            armed,
            triggered,
            shutdown,
            shift,
            handle,
        }
    }

    /// The person still holds Shift. A short command would do something else then.
    pub fn shift_down(&self) -> bool {
        self.shift.load(Ordering::Acquire)
    }

    pub fn is_armed(&self) -> bool {
        self.armed.load(Ordering::Acquire)
    }

    /// The connection to the screen was lost or never worked, so no stop key is noticed.
    pub fn is_dead(&self) -> bool {
        self.handle.as_ref().is_some_and(JoinHandle::is_finished)
    }

    pub fn trigger(&self) -> StopTrigger {
        StopTrigger::from_u8(self.triggered.load(Ordering::Acquire))
    }

    pub fn clear_trigger(&self) {
        self.triggered
            .store(StopTrigger::None as u8, Ordering::Release);
    }

    pub fn stop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for EmergencyWatchdog {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(target_os = "linux")]
mod linux_x11 {
    use super::*;
    use deskdive::desktop::InputSource;
    use deskdive::desktop::x11::XInputSources;
    use std::time::Duration;
    use x11rb::{
        connection::Connection,
        protocol::{
            Event,
            xinput::{self, ConnectionExt as _, Device, EventMask, XIEventMask as Mask},
            xproto::ConnectionExt as _,
        },
        rust_connection::RustConnection,
    };

    const XK_ESCAPE: u32 = 0xff1b;
    const XK_SHIFT_L: u32 = 0xffe1;
    const XK_SHIFT_R: u32 = 0xffe2;
    const XK_CONTROL_L: u32 = 0xffe3;
    const XK_CONTROL_R: u32 = 0xffe4;
    const XK_ALT_L: u32 = 0xffe9;
    const XK_ALT_R: u32 = 0xffea;
    const XK_SUPER_L: u32 = 0xffeb;
    const XK_SUPER_R: u32 = 0xffec;
    const XK_SPACE: u32 = 0x20;

    struct KeyCodes {
        escape: Vec<u32>,
        ctrl: Vec<u32>,
        alt: Vec<u32>,
        shift: Vec<u32>,
        logo: Vec<u32>,
        space: Vec<u32>,
    }

    impl KeyCodes {
        fn load(conn: &RustConnection) -> Result<Self, String> {
            let setup = conn.setup();
            let min = setup.min_keycode;
            let count = setup.max_keycode.saturating_sub(min).saturating_add(1);
            let map = conn
                .get_keyboard_mapping(min, count)
                .map_err(|e| e.to_string())?
                .reply()
                .map_err(|e| e.to_string())?;
            let per = usize::from(map.keysyms_per_keycode);
            let mut out = Self {
                escape: Vec::new(),
                ctrl: Vec::new(),
                alt: Vec::new(),
                shift: Vec::new(),
                logo: Vec::new(),
                space: Vec::new(),
            };
            if per == 0 {
                return Ok(out);
            }
            for (idx, chunk) in map.keysyms.chunks_exact(per).enumerate() {
                let kc = u32::from(min) + idx as u32;
                for &sym in chunk {
                    match sym {
                        XK_ESCAPE if !out.escape.contains(&kc) => out.escape.push(kc),
                        XK_CONTROL_L | XK_CONTROL_R if !out.ctrl.contains(&kc) => out.ctrl.push(kc),
                        XK_ALT_L | XK_ALT_R if !out.alt.contains(&kc) => out.alt.push(kc),
                        XK_SHIFT_L | XK_SHIFT_R if !out.shift.contains(&kc) => out.shift.push(kc),
                        XK_SUPER_L | XK_SUPER_R if !out.logo.contains(&kc) => out.logo.push(kc),
                        XK_SPACE if !out.space.contains(&kc) => out.space.push(kc),
                        _ => {}
                    }
                }
            }
            Ok(out)
        }

        fn classify(&self, detail: u32) -> WatchKey {
            if self.escape.contains(&detail) {
                WatchKey::Escape
            } else if self.ctrl.contains(&detail) {
                WatchKey::Ctrl
            } else if self.alt.contains(&detail) {
                WatchKey::Alt
            } else if self.shift.contains(&detail) {
                WatchKey::Shift
            } else if self.logo.contains(&detail) {
                WatchKey::Super
            } else if self.space.contains(&detail) {
                WatchKey::Space
            } else {
                WatchKey::Other
            }
        }
    }

    pub fn run_loop(
        armed: Arc<AtomicBool>,
        triggered: Arc<AtomicU8>,
        shutdown: Arc<AtomicBool>,
        shift: Arc<AtomicBool>,
        cb: Arc<dyn Fn(StopTrigger) + Send + Sync>,
    ) {
        let Ok((conn, screen)) = x11rb::connect(None) else {
            return;
        };
        let root = conn.setup().roots[screen].root;
        let Some(ver) = conn
            .xinput_xi_query_version(2, 1)
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return;
        };
        if (ver.major_version, ver.minor_version) < (2, 1) {
            return;
        }
        let Some(devs) = conn
            .xinput_xi_query_device(Device::ALL)
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return;
        };
        let mut sources = XInputSources::from_devices(&devs.infos);
        let Ok(mut keys) = KeyCodes::load(&conn) else {
            return;
        };

        // Subscribe ONLY to raw keyboard press/release and hierarchy changes.
        // Never subscribe to mouse motion, buttons, or scroll.
        if conn
            .xinput_xi_select_events(
                root,
                &[
                    EventMask {
                        deviceid: Device::ALL_MASTER.into(),
                        mask: vec![Mask::RAW_KEY_PRESS | Mask::RAW_KEY_RELEASE],
                    },
                    EventMask {
                        deviceid: Device::ALL.into(),
                        mask: vec![Mask::HIERARCHY],
                    },
                ],
            )
            .ok()
            .and_then(|c| c.check().ok())
            .is_none()
        {
            return;
        }

        armed.store(true, Ordering::Release);
        let mut logic = WatchdogLogic::default();

        while !shutdown.load(Ordering::Acquire) {
            let mut got_event = false;
            loop {
                match conn.poll_for_event() {
                    Ok(Some(ev)) => {
                        got_event = true;
                        match ev {
                            Event::XinputHierarchy(_) => {
                                if let Some(d) = conn
                                    .xinput_xi_query_device(Device::ALL)
                                    .ok()
                                    .and_then(|c| c.reply().ok())
                                {
                                    sources = XInputSources::from_devices(&d.infos);
                                }
                            }
                            Event::MappingNotify(_) => {
                                if let Ok(k) = KeyCodes::load(&conn) {
                                    keys = k;
                                }
                            }
                            Event::XinputRawKeyPress(e) => {
                                let is_synthetic =
                                    sources.classify(e.sourceid) == InputSource::Synthetic;
                                let is_repeat =
                                    e.flags.contains(xinput::KeyEventFlags::KEY_REPEAT);
                                let wk = keys.classify(e.detail);
                                let hit = logic.on_key(wk, true, is_repeat, is_synthetic);
                                shift.store(logic.shift, Ordering::Release);
                                if let Some(t) = hit {
                                    if t.always_stops() {
                                        triggered.store(t as u8, Ordering::Release);
                                    }
                                    cb(t);
                                }
                            }
                            Event::XinputRawKeyRelease(e) => {
                                let is_synthetic =
                                    sources.classify(e.sourceid) == InputSource::Synthetic;
                                let wk = keys.classify(e.detail);
                                logic.on_key(wk, false, false, is_synthetic);
                                shift.store(logic.shift, Ordering::Release);
                            }
                            _ => {}
                        }
                    }
                    Ok(None) => break,
                    Err(_) => {
                        armed.store(false, Ordering::Release);
                        return;
                    }
                }
            }
            if !got_event {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        armed.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_escape_triggers_escape_stop() {
        let mut w = WatchdogLogic::default();
        assert_eq!(
            w.on_key(WatchKey::Escape, true, false, false),
            Some(StopTrigger::Escape)
        );
    }

    #[test]
    fn physical_ctrl_alt_shift_escape_triggers_chord_stop() {
        let mut w = WatchdogLogic::default();
        assert_eq!(w.on_key(WatchKey::Ctrl, true, false, false), None);
        assert_eq!(w.on_key(WatchKey::Alt, true, false, false), None);
        assert_eq!(w.on_key(WatchKey::Shift, true, false, false), None);
        assert_eq!(
            w.on_key(WatchKey::Escape, true, false, false),
            Some(StopTrigger::Chord)
        );
        // Releasing Shift drops back to plain Escape.
        assert_eq!(w.on_key(WatchKey::Shift, false, false, false), None);
        assert_eq!(
            w.on_key(WatchKey::Escape, true, false, false),
            Some(StopTrigger::Escape)
        );
    }

    /// What the AI presses never stops its own run and never counts as a held key.
    #[test]
    fn keys_pressed_by_the_ai_change_nothing() {
        let mut w = WatchdogLogic::default();
        for key in [WatchKey::Ctrl, WatchKey::Alt, WatchKey::Shift, WatchKey::Escape] {
            assert_eq!(w.on_key(key, true, false, true), None);
        }
        assert_eq!(
            w.on_key(WatchKey::Escape, true, false, false),
            Some(StopTrigger::Escape)
        );
        // The person holds all three; the AI letting go of its own Ctrl does not break the chord.
        for key in [WatchKey::Ctrl, WatchKey::Alt, WatchKey::Shift] {
            w.on_key(key, true, false, false);
        }
        w.on_key(WatchKey::Ctrl, false, false, true);
        assert_eq!(
            w.on_key(WatchKey::Escape, true, false, false),
            Some(StopTrigger::Chord)
        );
    }

    #[test]
    fn shift_and_then_space_counts_only_with_nothing_in_between() {
        let mut w = WatchdogLogic::default();
        let mut press = |keys: &[(WatchKey, bool)]| {
            keys.iter().filter_map(|&(k, down)| w.on_key(k, down, false, false)).last()
        };
        use WatchKey::{Alt, Ctrl, Other, Shift, Space, Super};
        let chord = [(Shift, true), (Space, true), (Space, false), (Shift, false)];
        assert_eq!(press(&chord), Some(StopTrigger::Toggle));
        // The last capital of a word, and then the space.
        assert_eq!(press(&[(Shift, true), (Other, true), (Other, false), (Space, true), (Shift, false)]), None);
        assert_eq!(press(&[(Space, true), (Space, false)]), None);
        assert_eq!(press(&[(Super, true), (Shift, true), (Space, true), (Shift, false), (Super, false)]), None);
        assert_eq!(press(&[(Shift, true), (Ctrl, true), (Space, true), (Ctrl, false), (Shift, false)]), None);
        assert_eq!(press(&[(Ctrl, true), (Alt, true), (Space, true), (Alt, false), (Ctrl, false)]), Some(StopTrigger::Speak));
        assert_eq!(press(&chord), Some(StopTrigger::Toggle), "and it works again");
        // Held down it counts once, and what the AI types never counts.
        assert_eq!(w.on_key(Shift, true, false, false), None);
        assert_eq!(w.on_key(Space, true, true, false), None);
        assert_eq!(w.on_key(Space, true, false, true), None);
    }

    #[test]
    fn synthetic_and_repeat_escape_are_ignored() {
        let mut w = WatchdogLogic::default();
        assert_eq!(w.on_key(WatchKey::Escape, true, false, true), None);
        assert_eq!(w.on_key(WatchKey::Escape, true, true, false), None);
        assert_eq!(w.on_key(WatchKey::Escape, false, false, false), None);
        assert_eq!(w.on_key(WatchKey::Other, true, false, false), None);
    }
}
