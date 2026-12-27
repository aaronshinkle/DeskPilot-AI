//! In-memory display with the same actuation and observation rules as native displays.

use futures::stream;
use std::sync::Mutex;
use tokio::sync::broadcast;

use super::{driver::Held, *};

#[derive(Clone)]
pub struct FakeDesktop {
    core: Arc<DesktopCore>,
    state: Arc<Mutex<State>>,
    events: broadcast::Sender<InputEvent>,
}

struct State {
    monitors: Vec<MonitorInfo>,
    desktop: Rect,
    frame: RgbaImage,
    active_window: Option<WindowInfo>,
    windows: Option<Vec<FocusCandidate>>,
    pointer: (i32, i32),
    buttons: [bool; 2],
    recorded: Vec<Primitive>,
    controls: Vec<aim::Control>,
    hover: Option<String>,
    nudge: Option<(i32, i32)>,
    presses: Vec<(bool, i32)>,
    asked: Vec<String>,
}

impl Default for FakeDesktop {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeDesktop {
    pub fn new() -> Self {
        Self::with_monitors(vec![MonitorInfo {
            id: "primary".into(),
            bounds: Rect {
                x: 0,
                y: 0,
                width: 1280,
                height: 720,
            },
            scale_factor: 1.0,
            primary: true,
            work_area: None,
        }])
        .unwrap()
    }

    pub fn with_monitors(monitors: Vec<MonitorInfo>) -> Result<Self, DesktopError> {
        let desktop = CoordinateMapper::new(monitors.clone())?.bounds(None)?;
        Ok(Self {
            core: Arc::default(),
            state: Arc::new(Mutex::new(State {
                monitors,
                desktop,
                frame: RgbaImage::new(desktop.width, desktop.height),
                active_window: None,
                windows: None,
                pointer: (desktop.x, desktop.y),
                buttons: [false; 2],
                recorded: Vec::new(),
                controls: Vec::new(),
                hover: None,
                nudge: None,
                presses: Vec::new(),
                asked: Vec::new(),
            })),
            events: broadcast::channel(256).0,
        })
    }

    /// Grey stripes. A screen of one color counts as a broken picture, and no click is made on it.
    pub fn striped(self) -> Self {
        for (x, _, pixel) in self.state.lock().unwrap().frame.enumerate_pixels_mut() {
            let grey = if x / 40 % 2 == 0 { 60 } else { 180 };
            *pixel = image::Rgba([grey, grey, grey, 255]);
        }
        self
    }

    pub fn set_monitors(&self, monitors: Vec<MonitorInfo>) -> Result<(), DesktopError> {
        let desktop = CoordinateMapper::new(monitors.clone())?.bounds(None)?;
        let mut state = self.state.lock().unwrap();
        state.monitors = monitors;
        state.desktop = desktop;
        state.frame = RgbaImage::new(desktop.width, desktop.height);
        Ok(())
    }

    pub fn set_frame(&self, frame: RgbaImage) -> Result<(), DesktopError> {
        let mut state = self.state.lock().unwrap();
        if frame.dimensions() != (state.desktop.width, state.desktop.height) {
            return Err(DesktopError::InvalidInput(format!(
                "frame {:?}",
                frame.dimensions()
            )));
        }
        state.frame = frame;
        Ok(())
    }

    pub fn set_active_window(&self, window: Option<WindowInfo>) {
        self.state.lock().unwrap().active_window = window;
    }

    pub fn set_windows(&self, windows: Option<Vec<FocusCandidate>>) {
        self.state.lock().unwrap().windows = windows;
    }

    /// All actionable slots, including those whose pixels have been evicted.
    pub fn observation_metadata(&self) -> Vec<ObservationMeta> {
        self.core.metadata()
    }

    /// Only observations whose original raster remains resident.
    pub fn observations(&self) -> Vec<Observation> {
        self.core.observations()
    }

    pub fn recorded(&self) -> Vec<Primitive> {
        self.state.lock().unwrap().recorded.clone()
    }

    pub fn set_controls(&self, controls: Vec<aim::Control>) {
        self.state.lock().unwrap().controls = controls;
    }

    /// What appears under the mouse although no list knows it.
    pub fn set_hover(&self, name: Option<&str>) {
        self.state.lock().unwrap().hover = name.map(str::to_owned);
    }

    /// Where someone pushes the mouse each time it is asked what is under it.
    pub fn set_nudge(&self, to: Option<(i32, i32)>) {
        self.state.lock().unwrap().nudge = to;
    }

    /// Whether a button went down or up, and how far from the left the mouse was then.
    pub fn presses(&self) -> Vec<(bool, i32)> {
        self.state.lock().unwrap().presses.clone()
    }

    /// What was pressed through Windows instead of with the mouse.
    pub fn asked(&self) -> Vec<String> {
        self.state.lock().unwrap().asked.clone()
    }

    pub fn held_buttons(&self) -> Vec<MouseButton> {
        self.core
            .held()
            .into_iter()
            .filter_map(|item| match item {
                Held::Button(button) => Some(button),
                _ => None,
            })
            .collect()
    }

    pub fn held_keys(&self) -> Vec<String> {
        self.core
            .held()
            .into_iter()
            .filter_map(|item| match item {
                Held::Key(key) => Some(key),
                _ => None,
            })
            .collect()
    }

    pub fn inject_physical(&self, kind: InputKind) {
        match kind {
            InputKind::Scroll { delta } => self.core.wheel(delta),
            InputKind::Motion { dx, dy } => {
                let mut state = self.state.lock().unwrap();
                state.pointer.0 += dx.round() as i32;
                state.pointer.1 += dy.round() as i32;
            }
            _ => {}
        }
        self.inject(InputSource::Physical, kind);
    }

    pub fn inject_synthetic(&self, kind: InputKind) {
        self.inject(InputSource::Synthetic, kind);
    }

    pub fn inject(&self, source: InputSource, kind: InputKind) {
        let _ = self.events.send(InputEvent {
            server_time_ms: None,
            source,
            kind,
            at: Instant::now(),
        });
    }
}

impl Driver for FakeDesktop {
    fn core(&self) -> &DesktopCore {
        &self.core
    }

    fn monitors(&self) -> Result<Vec<MonitorInfo>, DesktopError> {
        Ok(self.state.lock().unwrap().monitors.clone())
    }

    fn capture(&self, bounds: Rect) -> Result<RgbaImage, DesktopError> {
        let s = self.state.lock().unwrap();
        if bounds == s.desktop {
            return Ok(s.frame.clone());
        }
        let x = bounds.x.abs_diff(s.desktop.x);
        let y = bounds.y.abs_diff(s.desktop.y);
        let inside = bounds.x >= s.desktop.x
            && bounds.y >= s.desktop.y
            && x + bounds.width <= s.desktop.width
            && y + bounds.height <= s.desktop.height;
        if !inside {
            return Err(DesktopError::Backend("capture geometry".into()));
        }
        Ok(image::imageops::crop_imm(&s.frame, x, y, bounds.width, bounds.height).to_image())
    }

    fn active_window(&self) -> Result<Option<WindowInfo>, DesktopError> {
        Ok(self.state.lock().unwrap().active_window.clone())
    }

    fn pointer(&self) -> Result<Option<(i32, i32, bool, bool)>, DesktopError> {
        let s = self.state.lock().unwrap();
        Ok(Some((s.pointer.0, s.pointer.1, s.buttons[0], s.buttons[1])))
    }

    fn move_to(&self, x: i32, y: i32) -> Result<(), DesktopError> {
        let (old_x, old_y) = std::mem::replace(&mut self.state.lock().unwrap().pointer, (x, y));
        self.inject_synthetic(InputKind::Motion {
            dx: f64::from(x) - f64::from(old_x),
            dy: f64::from(y) - f64::from(old_y),
        });
        Ok(())
    }

    fn button(&self, button: MouseButton, pressed: bool) -> Result<(), DesktopError> {
        {
            let mut state = self.state.lock().unwrap();
            let x = state.pointer.0;
            state.presses.push((pressed, x));
        }
        match button {
            MouseButton::Left => self.state.lock().unwrap().buttons[0] = pressed,
            MouseButton::Right => self.state.lock().unwrap().buttons[1] = pressed,
            MouseButton::Middle => {}
        }
        self.inject_synthetic(InputKind::Button {
            button,
            pressed,
            on_overlay: false,
        });
        Ok(())
    }

    fn wheel(&self, delta: i32) -> Result<(), DesktopError> {
        self.inject_synthetic(InputKind::Scroll { delta });
        Ok(())
    }

    fn key(&self, key: &str, pressed: bool) -> Result<(), DesktopError> {
        self.inject_synthetic(InputKind::Key {
            key: key.into(),
            pressed,
        });
        Ok(())
    }

    async fn type_text(&self, text: &str) -> Result<(), DesktopError> {
        driver::type_chars(text, |ch| {
            let key = ch.to_string();
            self.key(&key, true)?;
            self.key(&key, false)
        })
        .await
    }

    fn input_events(&self) -> BoxStream<'static, Result<InputEvent, DesktopError>> {
        Box::pin(stream::unfold(
            self.events.subscribe(),
            |mut rx| async move {
                match rx.recv().await {
                    Ok(event) => Some((Ok(event), rx)),
                    Err(broadcast::error::RecvError::Closed) => None,
                    Err(e) => Some((Err(DesktopError::Backend(e.to_string())), rx)),
                }
            },
        ))
    }

    fn caps(&self) -> Capabilities {
        Capabilities {
            capture: true,
            capture_exclusion: true,
            input_injection: true,
            physical_input_monitoring: true,
            keyboard_confirmation: false,
            intervention: Some(crate::desktop::InterventionCapability {
                source: crate::desktop::InterventionSource::Fake,
                relinquishment_bound: std::time::Duration::from_millis(50),
            }),
        }
    }

    fn controls(&self) -> Vec<aim::Control> {
        self.state.lock().unwrap().controls.clone()
    }

    async fn press(&self, _point: (i32, i32), control: aim::Control) -> bool {
        self.state.lock().unwrap().asked.push(control.name);
        true
    }

    async fn under(&self, point: (i32, i32)) -> Option<aim::Control> {
        let hover = {
            let mut state = self.state.lock().unwrap();
            if let Some(to) = state.nudge {
                state.pointer = to;
            }
            state.hover.clone()
        };
        let mut control = aim::on_top(point, &Driver::controls(self)).cloned()?;
        if let Some(name) = hover {
            control.name = name;
        }
        Some(control)
    }

    fn record(&self, primitive: Primitive) {
        self.state.lock().unwrap().recorded.push(primitive);
    }

    async fn list_windows(&self) -> Result<Option<Vec<FocusCandidate>>, DesktopError> {
        Ok(self.state.lock().unwrap().windows.clone())
    }

    async fn focus_window_by_id(&self, id: &str) -> Result<bool, DesktopError> {
        let mut state = self.state.lock().unwrap();
        let Some(windows) = &state.windows else {
            return Ok(false);
        };
        let Some(chosen) = windows.iter().find(|w| w.id.eq_ignore_ascii_case(id)) else {
            return Err(DesktopError::Backend(format!(
                "focus_window failed: unknown window {id}"
            )));
        };
        let bounds = state.desktop;
        state.active_window = Some(WindowInfo {
            id: chosen.id.clone(),
            title: chosen.title.clone(),
            app: chosen.class.clone().or_else(|| chosen.app.clone()),
            editable: None,
            bounds: Some(bounds),
        });
        Ok(true)
    }
}
