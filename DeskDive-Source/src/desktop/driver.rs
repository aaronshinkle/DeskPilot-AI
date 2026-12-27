//! Native drivers speak physical pixels. This module owns observation identity,
//! serialization of primitives, and the lifetime of synthetic inputs.

use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicI32, AtomicU64, Ordering},
    },
    time::Duration,
};

use super::*;
use crate::control::{ActionPacing, FOLLOW, LET_GO};

/// A button that is held is let go when no step follows for this long.
const FORGOTTEN: Duration = Duration::from_secs(15);

/// Programs look at the mouse every so often, a simulation every 50 ms. A drag that is over sooner
/// may be seen only where it began.
const DRAGS: Duration = Duration::from_millis(140);
const ARRIVED: Duration = Duration::from_millis(60);

/// Between two looks at what is followed, and how long it may be out of sight.
const FOLLOWS: Duration = Duration::from_millis(45);
const HIDDEN: Duration = Duration::from_millis(2500);
/// What has not moved for this long has stopped.
const RESTS: Duration = Duration::from_millis(150);
/// The mouse arrives this much later than the picture was judged.
const AHEAD: Duration = Duration::from_millis(30);
/// Its speed is what it did in this time.
const LATELY: Duration = Duration::from_millis(1000);

/// What the held mouse stays on.
struct Followed {
    look: Arc<super::track::Look>,
    seen: VecDeque<(Instant, (i32, i32))>,
    /// When it was last seen, or when the model put the mouse somewhere.
    since: Instant,
    /// The speed of something small, in pixels per second. It is easily hidden by what comes down on
    /// it or mixed up with its like, so its speed is trusted more than a look.
    steady: Option<(f64, f64)>,
}

impl Followed {
    /// Where something small will be: on from where it was last seen for sure, at its speed. A look
    /// only counts close to where it has to be. None: that was too long ago.
    fn steady(&mut self, found: Option<(i32, i32)>, at: Instant, then: Instant) -> Option<(i32, i32)> {
        /// Pixels between a look and where it has to be.
        const NEAR: i32 = 12;
        /// Two answers of the model and a held key.
        const TRUSTED: Duration = Duration::from_secs(6);
        let (x, y) = self.steady?;
        let (last, place) = *self.seen.back()?;
        let on = |from: Instant, place: (i32, i32), then: Instant| {
            let time = then.saturating_duration_since(from).as_secs_f64();
            (place.0 + (x * time).round() as i32, place.1 + (y * time).round() as i32)
        };
        let must = on(last, place, at);
        if let Some(found) = found.filter(|found| (found.0 - must.0).abs().max((found.1 - must.1).abs()) <= NEAR) {
            self.seen = [(at, ((found.0 + must.0) / 2, (found.1 + must.1) / 2))].into();
        } else if at.saturating_duration_since(last) >= TRUSTED {
            return None;
        }
        let (last, place) = *self.seen.back()?;
        Some(on(last, place, then))
    }

    fn saw(&mut self, at: Instant, place: (i32, i32)) {
        self.since = at;
        self.seen.push_back((at, place));
        while self.seen.front().is_some_and(|(then, _)| at.duration_since(*then) > LATELY) {
            self.seen.pop_front();
        }
    }

    /// Where it will be then. None while its speed is not known.
    fn at(&self, then: Instant, rests: Duration) -> Option<(i32, i32)> {
        let ((first, from), (last, to)) = (*self.seen.front()?, *self.seen.back()?);
        let time = last.duration_since(first).as_secs_f64();
        if time < 0.12 {
            return None;
        }
        // It has stopped. Something slow is at the same dot in two looks as well, so two are not enough.
        let before = self.seen.iter().rev().find(|(at, _)| last.duration_since(*at) >= rests);
        if before.is_some_and(|(_, before)| *before == to) {
            return Some(to);
        }
        let on = then.saturating_duration_since(last).as_secs_f64() / time;
        let go = |from: i32, to: i32| to + (f64::from(to - from) * on).round() as i32;
        Some((go(from.0, to.0), go(from.1, to.1)))
    }
}

/// What is around a point now, and where that picture begins.
fn around(driver: &impl Driver, (x, y): (i32, i32), more: i32) -> Option<(RgbaImage, (i32, i32))> {
    let monitors = driver.monitors().ok()?;
    let screen = monitors.iter().find(|monitor| monitor.bounds.contains(x, y))?.bounds;
    let (w, h) = (super::track::HALF.0 + more, super::track::HALF.1 + more);
    let (left, top) = ((x - w).max(screen.x), (y - h).max(screen.y));
    let (right, bottom) = ((x + w).min(screen.x + screen.width as i32), (y + h).min(screen.y + screen.height as i32));
    let size = |n: i32| u32::try_from(n).ok().filter(|n| *n > 0);
    let bounds = Rect { x: left, y: top, width: size(right - left)?, height: size(bottom - top)? };
    Some((driver.capture(bounds).ok()?, (left, top)))
}

/// Remembers what is at a point, before anything is pressed or drawn there.
async fn remember(driver: &impl Driver, point: (i32, i32)) {
    let moves = super::track::hinted();
    let look = if driver.core().follows.load(Ordering::Relaxed) {
        let driver = driver.clone();
        tokio::task::spawn_blocking(move || {
            let (picture, from) = around(&driver, point, 0)?;
            let at = (point.0 - from.0, point.1 - from.1);
            if moves.is_some_and(|moves| moves.small) {
                super::track::Look::close(&picture, at)
            } else {
                super::track::Look::at(&picture, at)
            }
        })
        .await
        .ok()
        .flatten()
    } else {
        None
    };
    let since = Instant::now();
    *driver.core().followed.lock().unwrap() =
        look.map(|look| {
            let mut seen = VecDeque::from([(since, point)]);
            // It may be covered before its speed can be seen.
            const PAST: Duration = Duration::from_millis(400);
            if let Some(super::track::Moves { speed, .. }) = moves
                && let Some(past) = since.checked_sub(PAST)
            {
                let back = |to: i32, speed: f64| to - (speed * PAST.as_secs_f64()).round() as i32;
                seen.push_front((past, (back(point.0, speed.0), back(point.1, speed.1))));
            }
            let steady = moves.filter(|moves| moves.small).map(|moves| moves.speed);
            Followed { look: Arc::new(look), seen, since, steady }
        });
}

/// Looks once where the thing is and takes the mouse there. False: it is no longer followed.
async fn stay(driver: &impl Driver, interrupted: &CancellationToken, token: &CancellationToken) -> bool {
    let Some((x, y, ..)) = driver.pointer().ok().flatten() else { return false };
    let looking = driver.clone();
    let found = tokio::task::spawn_blocking(move || {
        let (picture, from) = around(&looking, (x, y), super::track::REACH)?;
        let at = Instant::now();
        let look = looking.core().followed.lock().unwrap().as_ref()?.look.clone();
        Some((look.find(&picture, (x - from.0, y - from.1)).map(|(x, y)| (x + from.0, y + from.1)), at))
    })
    .await;
    let Ok(Some((found, at))) = found else { return false };
    if interrupted.is_cancelled() || token.is_cancelled() || driver.core().taken().is_none() {
        return false;
    }
    let to = {
        let mut followed = driver.core().followed.lock().unwrap();
        let Some(thing) = followed.as_mut() else { return false };
        if thing.steady.is_some() {
            let Some(to) = thing.steady(found, at, Instant::now() + AHEAD) else { return false };
            to
        } else {
        if let Some(found) = found {
            thing.saw(at, found);
        } else if thing.since.elapsed() >= HIDDEN {
            return false;
        }
        // A little ahead of it, as it goes on while the mouse moves. Out of sight, for example under
        // what came down on it, it is taken to go on as before.
        // The screen may only have been late just before.
        let rests = if found.is_some() { RESTS } else { RESTS * 3 };
        match thing.at(Instant::now() + AHEAD, rests).or(found) {
            Some(to) => to,
            None => return true,
        }
        }
    };
    let on_screen = driver.monitors().is_ok_and(|all| all.iter().any(|one| one.bounds.contains(to.0, to.1)));
    on_screen && (to == (x, y) || driver.move_to(to.0, to.1).is_ok())
}

/// Keeps the mouse on it until the next step, or until the button is let go.
async fn stay_on(driver: impl Driver, step: u64, interrupted: CancellationToken, token: CancellationToken) {
    let mut looks = 0;
    loop {
        tokio::select! {
            () = interrupted.cancelled() => break,
            () = token.cancelled() => break,
            () = tokio::time::sleep(FOLLOWS) => {}
        }
        let core = driver.core();
        // The next step has the mouse to itself.
        let Ok(_serial) = core.actions.try_lock() else { break };
        if core.steps.load(Ordering::Relaxed) != step || core.taken().is_none() || !stay(&driver, &interrupted, &token).await {
            break;
        }
        looks += 1;
    }
    if looks > 0 {
        crate::diary::note(&format!("The mouse stayed on what it holds, for {looks} looks."));
    }
}

// Scope the observer to this action future, including its intermediate glide samples.
tokio::task_local! {
    // Trajectory rows already carry their own deadlines and interpolation.
    static SAMPLED: ();
    static MOTION: Box<dyn Fn((i32, i32)) + Send + Sync>;
}

impl dyn DesktopBackend {
    pub(crate) async fn with_sample_timing<T>(playback: impl Future<Output = T>) -> T {
        SAMPLED.scope((), playback).await
    }

    pub(crate) async fn with_motion_feedback<T>(
        send: impl Fn((i32, i32)) + Send + Sync + 'static,
        action: impl Future<Output = T>,
    ) -> T {
        MOTION.scope(Box::new(send), action).await
    }
}

const HISTORY_LEN: usize = 16;
/// Maximum RGBA allocation retained by one backend, excluding caller-owned frames.
pub const FRAME_HISTORY_BYTES: usize = 64 * 1024 * 1024;

struct Slot {
    meta: ObservationMeta,
    frame: Option<Arc<RgbaImage>>,
    active_window: Option<WindowInfo>,
    pointer: Option<PointerState>,
}

pub(super) trait Driver: Clone + Send + Sync + 'static {
    fn core(&self) -> &DesktopCore;
    fn monitors(&self) -> Result<Vec<MonitorInfo>, DesktopError>;
    fn capture(&self, bounds: Rect) -> Result<RgbaImage, DesktopError>;
    fn active_window(&self) -> Result<Option<WindowInfo>, DesktopError>;
    fn pointer(&self) -> Result<Option<(i32, i32, bool, bool)>, DesktopError>;
    fn move_to(&self, x: i32, y: i32) -> Result<(), DesktopError>;
    fn button(&self, button: MouseButton, pressed: bool) -> Result<(), DesktopError>;
    fn click_count(&self, _count: u8) {}
    fn wheel(&self, delta: i32) -> Result<(), DesktopError>;
    fn before_key_down(
        &self,
        _key: &str,
        _held: &[String],
        _token: &CancellationToken,
        _interrupted: &CancellationToken,
    ) -> impl Future<Output = Result<(), DesktopError>> + Send {
        async { Ok(()) }
    }
    fn key(&self, key: &str, pressed: bool) -> Result<(), DesktopError>;
    fn paste_chord(&self) -> Vec<String> {
        ctrl_v()
    }
    /// A layout-dependent key can leave modifiers down if rollback also fails.
    fn key_needs_release(&self, _key: &str) -> bool {
        false
    }
    fn type_text(&self, text: &str) -> impl Future<Output = Result<(), DesktopError>> + Send;
    fn input_events(&self) -> BoxStream<'static, Result<InputEvent, DesktopError>>;
    fn review_scroll_owner(&self, _event: &InputEvent) -> Option<u64> {
        None
    }
    fn text_entry_evidence(
        &self,
    ) -> impl Future<Output = Result<TextEntryEvidence, DesktopError>> + Send {
        async { Ok(TextEntryEvidence::Unavailable) }
    }
    fn caps(&self) -> Capabilities;
    fn look_at_controls(&self) {}
    fn controls_known(&self) -> bool {
        true
    }
    fn controls(&self) -> Vec<super::aim::Control> {
        Vec::new()
    }
    fn in_front_at(&self, _point: (i32, i32)) -> bool {
        true
    }
    /// Presses this control at that pixel through Windows, without the mouse button.
    /// False: it was certainly not pressed.
    fn press(&self, _point: (i32, i32), _control: super::aim::Control) -> impl Future<Output = bool> + Send {
        std::future::ready(false)
    }
    /// The slider that has the keyboard: where it is, what it is set to, its least and its most, and
    /// which one it is.
    fn slider_in_use(&self) -> impl Future<Output = Option<(Rect, [f64; 3], u64)>> + Send {
        std::future::ready(None)
    }
    /// Whether the keyboard is, for certain, in a text box that can be seen and has text in it.
    fn in_text_box(&self) -> impl Future<Output = bool> + Send {
        std::future::ready(false)
    }
    /// The same once more, right before a key that takes text away: is it still that box?
    fn still_in_text_box(&self) -> impl Future<Output = bool> + Send {
        std::future::ready(true)
    }
    /// Whether the user holds Shift, Ctrl, Alt or the Windows key.
    fn modifier_held(&self) -> bool {
        false
    }
    /// Whether an open drop-down list has the keyboard, with the entry that begins with what was
    /// typed. Only Windows is asked so far.
    fn list_open(&self, _typed: String) -> impl Future<Output = bool> + Send {
        std::future::ready(true)
    }
    /// What can be clicked at that pixel at this moment.
    fn under(&self, point: (i32, i32)) -> impl Future<Output = Option<super::aim::Control>> + Send {
        std::future::ready(super::aim::on_top(point, &self.controls()).cloned())
    }
    /// The same with its identity, and only from a fresh answer.
    fn thing(&self, point: (i32, i32)) -> impl Future<Output = Option<super::sight::Thing>> + Send {
        async move { self.under(point).await.map(|control| super::sight::Thing::of(&control, 0)) }
    }
    fn sight(&self, _points: Vec<(i32, i32)>) -> impl Future<Output = Option<super::sight::Sight>> + Send {
        std::future::ready(None)
    }
    fn capture_backend(&self) -> Option<&'static str> {
        None
    }
    fn list_windows(
        &self,
    ) -> impl Future<Output = Result<Option<Vec<FocusCandidate>>, DesktopError>> + Send {
        async { Ok(None) }
    }
    fn focus_window_by_id(
        &self,
        _id: &str,
    ) -> impl Future<Output = Result<bool, DesktopError>> + Send {
        async { Ok(false) }
    }
    fn media(&self, _media: super::Media, _only_ask: bool) -> impl Future<Output = Result<bool, DesktopError>> + Send {
        async { Ok(false) }
    }
    fn record(&self, _primitive: Primitive) {}
}

pub(super) async fn type_chars(
    text: &str,
    mut send: impl FnMut(char) -> Result<(), DesktopError>,
) -> Result<(), DesktopError> {
    for ch in text.chars() {
        send(ch)?;
        tokio::task::yield_now().await;
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct DesktopCore {
    history: Mutex<VecDeque<Slot>>,
    sequence: AtomicU64,
    actions: tokio::sync::Mutex<()>,
    interrupt: Mutex<CancellationToken>,
    held: Mutex<Vec<Held>>,
    scroll: AtomicI32,
    /// Counts the steps, to notice that none follows while the button is held.
    steps: AtomicU64,
    /// Where the mouse was when the button went down.
    taken: Mutex<Option<(i32, i32)>>,
    /// The mouse is to stay on what it holds, and what that looks like.
    follows: std::sync::atomic::AtomicBool,
    followed: Mutex<Option<Followed>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Held {
    Button(MouseButton),
    Key(String),
}

impl Held {
    fn send(&self, driver: &impl Driver, down: bool) -> Result<(), DesktopError> {
        match self {
            Self::Button(b) => driver.button(*b, down),
            Self::Key(k) => driver.key(k, down),
        }
    }
}

impl DesktopCore {
    pub(super) fn wheel(&self, delta: i32) {
        self.scroll.fetch_add(delta, Ordering::Relaxed);
    }

    pub(super) fn observations(&self) -> Vec<Observation> {
        self.history
            .lock()
            .unwrap()
            .iter()
            .filter_map(|slot| {
                Some(Observation {
                    observation_id: slot.meta.observation_id,
                    captured_at: slot.meta.captured_at,
                    bounds: slot.meta.bounds,
                    frame: slot.frame.clone()?,
                    monitors: slot.meta.monitors.clone(),
                    active_window: slot.active_window.clone(),
                    pointer: slot.pointer,
                })
            })
            .collect()
    }

    pub(super) fn metadata(&self) -> Vec<ObservationMeta> {
        self.history
            .lock()
            .unwrap()
            .iter()
            .map(|slot| slot.meta.clone())
            .collect()
    }

    pub(super) fn held(&self) -> Vec<Held> {
        self.held.lock().unwrap().clone()
    }

    /// Where the button that is held went down.
    pub(super) fn taken(&self) -> Option<(i32, i32)> {
        let held = self.held.lock().unwrap().iter().any(|input| matches!(input, Held::Button(_)));
        if held { *self.taken.lock().unwrap() } else { None }
    }

    fn release(&self, driver: &impl Driver) -> Result<(), DesktopError> {
        super::guard::retreat_now(driver);
        let mut held = self.held.lock().unwrap();
        let mut error = None;
        // Release in reverse press order. A failed release must not strand the
        // other inputs, and stays tracked for a subsequent release attempt.
        for i in (0..held.len()).rev() {
            match held[i].send(driver, false) {
                Ok(()) => {
                    held.remove(i);
                }
                Err(e) => error = Some(e),
            }
        }
        driver.click_count(0);
        if held.is_empty() {
            super::HOLDING.store(false, Ordering::Relaxed);
        }
        error.map_or(Ok(()), Err)
    }

    fn resolve(&self, id: u64, monitors: &[MonitorInfo]) -> Result<Rect, DesktopError> {
        let mut history = self.history.lock().unwrap();
        history.retain(|o| o.meta.monitors == monitors);
        history
            .iter()
            .find(|o| o.meta.observation_id == id)
            .map(|o| o.meta.bounds)
            .ok_or(DesktopError::StaleObservation(id))
    }
}

fn observe(driver: &impl Driver, request: CaptureRequest) -> Result<Observation, DesktopError> {
    observe_inner(driver, request, true)
}

fn observe_inner(
    driver: &impl Driver,
    request: CaptureRequest,
    numbered: bool,
) -> Result<Observation, DesktopError> {
    let monitors = driver.monitors()?;
    let bounds = CoordinateMapper::new(monitors.clone())?.bounds(request.monitor_id.as_deref())?;
    let (w, h) = request.max_size.unwrap_or((bounds.width, bounds.height));
    if w == 0 || h == 0 {
        return Err(DesktopError::InvalidInput(format!("max_size {w}x{h}")));
    }

    let frame = driver.capture(bounds)?;
    let captured_at = Instant::now();
    let active_window = driver.active_window()?;
    if frame.dimensions() != (bounds.width, bounds.height) || monitors != driver.monitors()? {
        return Err(DesktopError::Backend("capture geometry".into()));
    }
    let pointer = driver.pointer()?.and_then(|(x, y, left, right)| {
        Some(PointerState {
            point: NormPoint::from_pixel(bounds, x, y).ok()?,
            left,
            right,
            scroll: if numbered {
                driver.core().scroll.swap(0, Ordering::Relaxed)
            } else {
                driver.core().scroll.load(Ordering::Relaxed)
            },
        })
    });
    let frame = if frame.width() > w || frame.height() > h {
        let scale =
            (f64::from(w) / f64::from(frame.width())).min(f64::from(h) / f64::from(frame.height()));
        let scaled = |n| (f64::from(n) * scale).round().max(1.0) as u32;
        image::imageops::resize(
            &frame,
            scaled(frame.width()),
            scaled(frame.height()),
            image::imageops::FilterType::Triangle,
        )
    } else {
        frame
    };
    let obs = Observation {
        observation_id: 0,
        captured_at,
        bounds,
        frame: Arc::new(frame),
        monitors,
        active_window,
        pointer,
    };
    Ok(if numbered {
        publish(driver.core(), obs, request.monitor_id)
    } else {
        obs
    })
}

/// Gives a picture its number, by which later steps refer to it.
fn publish(core: &DesktopCore, mut obs: Observation, monitor_id: Option<String>) -> Observation {
    let mut history = core.history.lock().unwrap();
    obs.observation_id = core.sequence.fetch_add(1, Ordering::Relaxed) + 1;
    history.retain(|o| o.meta.monitors == obs.monitors);
    if history.len() == HISTORY_LEN {
        history.pop_front();
    }
    // Reserve the new allocation first. Count Vec capacity, including any
    // unused space in native buffers, and drop old Arcs before insertion.
    let bytes = obs.frame.as_raw().capacity();
    let cache = bytes <= FRAME_HISTORY_BYTES;
    let mut free = if cache {
        FRAME_HISTORY_BYTES - bytes
    } else {
        FRAME_HISTORY_BYTES
    };
    for slot in history.iter_mut().rev() {
        if let Some(frame) = &slot.frame {
            if let Some(left) = free.checked_sub(frame.as_raw().capacity()) {
                free = left;
            } else {
                slot.frame = None;
                free = 0;
            }
        }
    }
    history.push_back(Slot {
        meta: ObservationMeta {
            observation_id: obs.observation_id,
            captured_at: obs.captured_at,
            bounds: obs.bounds,
            frame_size: obs.frame.dimensions(),
            monitor_id,
            monitors: obs.monitors.clone(),
        },
        frame: cache.then(|| obs.frame.clone()),
        active_window: obs.active_window.clone(),
        pointer: obs.pointer,
    });
    obs
}

/// Drop runs on task abort too, including while a drag is asleep between samples.
struct Action<'a, D: Driver> {
    driver: &'a D,
    token: CancellationToken,
    interrupted: CancellationToken,
    armed: bool,
    pacing: ActionPacing,
}

impl<D: Driver> Drop for Action<'_, D> {
    fn drop(&mut self) {
        if self.armed {
            let _ = self.driver.core().release(self.driver);
        }
    }
}

impl<D: Driver> Action<'_, D> {
    fn check(&self) -> Result<(), DesktopError> {
        if self.token.is_cancelled() || self.interrupted.is_cancelled() {
            Err(DesktopError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn set(&self, input: Held, pressed: bool) -> Result<(), DesktopError> {
        let mut held = self.driver.core().held.lock().unwrap();
        self.check()?;
        if pressed {
            if held.contains(&input) {
                return Err(DesktopError::InvalidInput(format!("duplicate {input:?}")));
            }
            if matches!(input, Held::Button(_)) {
                let at = self.driver.pointer().ok().flatten().map(|(x, y, ..)| (x, y));
                *self.driver.core().taken.lock().unwrap() = at;
            }
            let result = input.send(self.driver, true);
            if result.is_ok()
                || matches!(&input, Held::Key(key) if self.driver.key_needs_release(key))
            {
                held.push(input);
            }
            result?;
        } else {
            input.send(self.driver, false)?;
            held.retain(|v| v != &input);
        }
        Ok(())
    }

    /// Lets go of the mouse before a step that needs it free.
    async fn free(&self) -> Result<(), DesktopError> {
        super::guard::retreat(self.driver).await;
        self.let_go()
    }

    /// Lets go here, or where it was taken if this is no place for it.
    async fn drop_at(&self, point: (i32, i32)) -> Result<(), DesktopError> {
        let checked = self.sure_at(point).await;
        if checked.is_err() {
            super::guard::back(self.driver).await;
        }
        self.let_go()?;
        checked
    }

    /// The mouse is at its place, and what is there may be used. The other way round, the mouse
    /// could come back to something that nobody has looked at, or stand one pixel over the edge of it.
    async fn sure_at(&self, point: (i32, i32)) -> Result<(), DesktopError> {
        const TRIES: usize = 3;
        let where_it_is = || self.driver.pointer().ok().flatten().map_or(point, |(x, y, ..)| (x, y));
        for _ in 0..TRIES {
            self.stay_at(point)?;
            let there = where_it_is();
            super::guard::check(self.driver, there).await?;
            if where_it_is() == there {
                return self.check();
            }
        }
        // The user keeps pushing it. That is no reason to stop.
        super::guard::check(self.driver, point).await?;
        self.check()?;
        self.motion(point)
    }

    /// The button goes down and up where the mouse really is. The user may have moved it since it
    /// arrived here, also while Windows was asked what is there.
    fn stay_at(&self, point: (i32, i32)) -> Result<(), DesktopError> {
        const NEAR: u32 = 2;
        let there = self.driver.pointer().ok().flatten();
        if there.is_some_and(|(x, y, ..)| x.abs_diff(point.0) > NEAR || y.abs_diff(point.1) > NEAR) {
            crate::diary::note("The mouse had been moved away. It was put back before the button was used.");
            self.motion(point)?;
        }
        Ok(())
    }

    fn let_go(&self) -> Result<(), DesktopError> {
        super::HOLDING.store(false, Ordering::Relaxed);
        for input in self.driver.core().held() {
            if matches!(input, Held::Button(_)) {
                self.set(input, false)?;
            }
        }
        Ok(())
    }

    fn resolve_current(&self, id: u64) -> Result<Rect, DesktopError> {
        self.driver.core().resolve(id, &self.driver.monitors()?)
    }

    fn motion(&self, point: (i32, i32)) -> Result<(), DesktopError> {
        self.check()?;
        self.driver.move_to(point.0, point.1)?;
        crate::models::motor::telemetry::record_first_motion();
        let _ = MOTION.try_with(|send| send(point));
        Ok(())
    }

    async fn wait_until(&self, deadline: Instant) -> Result<(), DesktopError> {
        tokio::select! {
            biased;
            _ = self.token.cancelled() => Err(DesktopError::Cancelled),
            _ = self.interrupted.cancelled() => Err(DesktopError::Cancelled),
            _ = tokio::time::sleep_until(deadline) => Ok(()),
        }
    }

    async fn glide_to(
        &self,
        id: u64,
        target: (i32, i32),
        monitors: &[MonitorInfo],
    ) -> Result<(), DesktopError> {
        let Some((x, y, ..)) = self.driver.pointer()? else {
            return self.motion(target);
        };
        if (x, y) == target {
            return Ok(());
        }
        let dx = f64::from(target.0) - f64::from(x);
        let dy = f64::from(target.1) - f64::from(y);
        if dx.hypot(dy) <= 3.0 {
            return self.motion(target);
        }
        self.travel(id, (x, y), target, monitors, Duration::ZERO).await
    }

    async fn travel(
        &self,
        id: u64,
        from: (i32, i32),
        to: (i32, i32),
        monitors: &[MonitorInfo],
        least: Duration,
    ) -> Result<(), DesktopError> {
        if from == to {
            return Ok(());
        }
        let dx = f64::from(to.0) - f64::from(from.0);
        let dy = f64::from(to.1) - f64::from(from.1);
        crate::overlay::meter::swung(dx.hypot(dy));
        let duration_ms = (90.0 + 0.20 * dx.hypot(dy)).clamp(90.0, 220.0).round() as u64;
        let duration_ms = match self.pacing {
            ActionPacing::Calm => duration_ms * 3 / 2,
            // Slow enough to follow with the eyes.
            ActionPacing::Standard => duration_ms * 2 / 3,
            ActionPacing::Fast => duration_ms / 3,
        }
        .max(least.as_millis() as u64);
        let steps = (duration_ms * 60).div_ceil(1000).max(1);
        let started = Instant::now();
        let mut last = from;
        for i in 1..=steps {
            // Anchor every sample to the start so a slow backend never accumulates delay.
            let nanos = u128::from(duration_ms) * 1_000_000 * u128::from(i) / u128::from(steps);
            let deadline = started + Duration::from_nanos(nanos as u64);
            if i < steps && Instant::now() > deadline {
                continue;
            }
            self.wait_until(deadline).await?;
            if i == steps {
                break;
            }

            let t = i as f64 / steps as f64;
            let eased = match self.pacing {
                ActionPacing::Calm => t * t * (3.0 - 2.0 * t),
                ActionPacing::Standard | ActionPacing::Fast => 1.0 - (1.0 - t).powi(2),
            };
            let point = (
                (f64::from(from.0) + dx * eased).round() as i32,
                (f64::from(from.1) + dy * eased).round() as i32,
            );
            if point == last || point == to {
                continue;
            }
            if !monitors.is_empty() && !monitors.iter().any(|m| m.bounds.contains(point.0, point.1))
            {
                continue;
            }
            self.motion(point)?;
            last = point;
        }
        // The display layout may have changed while this action was asleep.
        self.resolve_current(id)?;
        self.motion(to)
    }

    async fn run(&self, id: u64, p: &Primitive) -> Result<(), DesktopError> {
        self.check()?;
        let monitors = self.driver.monitors()?;
        let bounds = self.driver.core().resolve(id, &monitors)?;
        let target_pixel = |point: NormPoint| {
            let (x, y) = point.to_pixel(bounds)?;
            if !monitors.iter().any(|monitor| monitor.bounds.contains(x, y)) {
                return Err(DesktopError::InvalidInput(
                    "Target outside active displays".into(),
                ));
            }
            Ok((x, y))
        };
        let sampled = SAMPLED.try_with(|_| ()).is_ok();
        match p {
            Primitive::Move { point } => {
                let target = target_pixel(*point)?;
                if self.driver.core().taken().is_some() {
                    remember(self.driver, target).await;
                }
                if sampled {
                    self.motion(target)?;
                } else {
                    self.glide_to(id, target, &monitors).await?;
                }
            }
            Primitive::Press { button } => {
                if let Some((x, y, ..)) = self.driver.pointer().ok().flatten() {
                    self.sure_at((x, y)).await?;
                }
                self.set(Held::Button(*button), true)?
            }
            Primitive::Release { .. } => match self.driver.pointer()? {
                Some((x, y, ..)) if self.driver.core().taken().is_some() => self.drop_at((x, y)).await?,
                _ => self.let_go()?,
            },
            Primitive::Click {
                point,
                button,
                count,
            } => {
                if *count == 0 {
                    return Err(DesktopError::InvalidInput("count=0".into()));
                }
                let target = target_pixel(*point)?;
                if *count >= FOLLOW {
                    let input = Held::Button(*button);
                    self.glide_to(id, target, &monitors).await?;
                    self.resolve_current(id)?;
                    if *count == LET_GO {
                        if self.driver.core().taken().is_some() {
                            self.drop_at(target).await?;
                        }
                        self.let_go()?;
                    } else if !self.driver.core().held().contains(&input) {
                        self.free().await?;
                        self.driver.core().follows.store(*count == FOLLOW, Ordering::Relaxed);
                        remember(self.driver, target).await;
                        // Last, as learning the look of a thing takes a moment.
                        if let Err(refused) = self.sure_at(target).await {
                            *self.driver.core().followed.lock().unwrap() = None;
                            return Err(refused);
                        }
                        self.set(input, true)?;
                        super::HOLDING.store(true, Ordering::Relaxed);
                    }
                    return self.check();
                }
                self.free().await?;
                self.glide_to(id, target, &monitors).await?;
                tokio::task::yield_now().await;
                let (hover, hold) = match self.pacing {
                    ActionPacing::Calm => (300, 32),
                    ActionPacing::Standard => (10, 16),
                    ActionPacing::Fast => (4, 4),
                };
                if *button == MouseButton::Left
                    && *count == 1
                    && super::guard::is_again()
                    && let Some(control) = self.driver.under(target).await.filter(|control| !control.text)
                {
                    self.resolve_current(id)?;
                    super::guard::check(self.driver, target).await?;
                    self.check()?;
                    if self.driver.press(target, control).await {
                        crate::diary::note("The mouse click did nothing before, so the control was pressed through Windows.");
                        return self.check();
                    }
                }
                let mut next_press = Instant::now() + Duration::from_millis(hover);
                let along = crate::control::along(*count);
                if !along.is_empty() {
                    self.wait_until(next_press).await?;
                    self.resolve_current(id)?;
                }
                for key in along {
                    self.set(Held::Key((*key).into()), true)?;
                    self.wait_until(Instant::now() + Duration::from_millis(20)).await?;
                }
                for i in 1..=crate::control::clicks(*count) {
                    self.wait_until(next_press).await?;
                    self.resolve_current(id)?;
                    if self.pacing == ActionPacing::Calm
                        && !self.driver.pointer()?.is_some_and(|(x, y, ..)| {
                            f64::from(x.abs_diff(target.0)).hypot(f64::from(y.abs_diff(target.1)))
                                < 3.0
                        })
                    {
                        return Err(DesktopError::Cancelled);
                    }
                    if *button == MouseButton::Left {
                        self.sure_at(target).await?;
                    } else {
                        self.stay_at(target)?;
                    }
                    self.driver.click_count(i);
                    self.set(Held::Button(*button), true)?;
                    let pressed = Instant::now();
                    next_press = pressed + Duration::from_millis(50);
                    self.wait_until(pressed + Duration::from_millis(hold))
                        .await?;
                    self.set(Held::Button(*button), false)?;
                }
                for key in along.iter().rev() {
                    self.wait_until(Instant::now() + Duration::from_millis(20)).await?;
                    self.set(Held::Key((*key).into()), false)?;
                }
                self.driver.click_count(0);
            }
            Primitive::Drag { from, to, button } => {
                let from = target_pixel(*from)?;
                let to = target_pixel(*to)?;
                self.free().await?;
                self.glide_to(id, from, &monitors).await?;
                // A short drag on a button is a click on it.
                self.sure_at(from).await?;
                self.set(Held::Button(*button), true)?;
                self.travel(id, from, to, &monitors, DRAGS).await?;
                self.wait_until(Instant::now() + ARRIVED.max(crate::control::rests(to, bounds))).await?;
                self.drop_at(to).await?;
            }
            Primitive::Scroll { target, delta } => {
                let target = target_pixel(*target)?;
                if !sampled {
                    self.glide_to(id, target, &monitors).await?;
                }
                tokio::task::yield_now().await;
                self.check()?;
                self.resolve_current(id)?;
                for i in 0..delta.unsigned_abs() {
                    if i > 0 {
                        self.wait_until(Instant::now() + Duration::from_millis(12))
                            .await?;
                        self.resolve_current(id)?;
                    }
                    self.check()?;
                    self.driver.wheel(delta.signum())?;
                    self.driver.core().wheel(delta.signum());
                }
            }
            Primitive::Key { chord } => {
                let hold = chord.last().and_then(|last| crate::control::held_for(last));
                let chord = &chord[..chord.len() - usize::from(hold.is_some())];
                if chord.is_empty() || chord.iter().any(String::is_empty) {
                    return Err(DesktopError::InvalidInput("chord".into()));
                }
                super::guard::rubbing(self.driver, chord).await?;
                for (index, key) in chord.iter().enumerate() {
                    // Earlier keys can move focus. Probe outside the held-input lock.
                    self.driver
                        .before_key_down(key, &chord[..index], &self.token, &self.interrupted)
                        .await?;
                    self.set(Held::Key(key.clone()), true)?;
                    tokio::task::yield_now().await;
                }
                if let Some(ms) = hold {
                    // What the mouse holds is followed meanwhile: a key does not need the mouse.
                    let follow = async {
                        while self.driver.core().taken().is_some()
                            && self.driver.core().followed.lock().unwrap().is_some()
                            && stay(self.driver, &self.interrupted, &self.token).await
                        {
                            tokio::time::sleep(FOLLOWS).await;
                        }
                        std::future::pending::<()>().await;
                    };
                    tokio::select! {
                        biased;
                        done = self.wait_until(Instant::now() + Duration::from_millis(ms)) => done?,
                        () = follow => {}
                    }
                }
                for key in chord.iter().rev() {
                    self.set(Held::Key(key.clone()), false)?;
                }
            }
            Primitive::Text(text) => {
                tokio::select! {
                    biased;
                    _ = self.token.cancelled() => return Err(DesktopError::Cancelled),
                    _ = self.interrupted.cancelled() => return Err(DesktopError::Cancelled),
                    result = self.driver.type_text(text) => result?,
                }
            }
        }
        self.check()
    }
}

impl<D: Driver> DesktopBackend for D {
    fn observe(&self, request: CaptureRequest) -> BoxFuture<'_, Result<Observation, DesktopError>> {
        let driver = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || observe(&driver, request))
                .await
                .map_err(|e| DesktopError::Backend(e.to_string()))?
        })
    }

    fn observe_passive(
        &self,
        request: CaptureRequest,
    ) -> BoxFuture<'_, Result<Observation, DesktopError>> {
        let driver = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || observe_inner(&driver, request, false))
                .await
                .map_err(|e| DesktopError::Backend(e.to_string()))?
        })
    }

    fn apply(
        &self,
        observation_id: u64,
        primitive: Primitive,
        token: CancellationToken,
    ) -> BoxFuture<'_, Result<Receipt, DesktopError>> {
        self.apply_paced(observation_id, primitive, ActionPacing::Standard, token)
    }

    fn apply_paced(
        &self,
        observation_id: u64,
        primitive: Primitive,
        pacing: ActionPacing,
        token: CancellationToken,
    ) -> BoxFuture<'_, Result<Receipt, DesktopError>> {
        let core = self.core();
        let interrupted = core.interrupt.lock().unwrap().clone();
        Box::pin(async move {
            let _serial = core.actions.lock().await;
            let started_at = Instant::now();
            // The model moves the mouse itself: how the thing went before says nothing about there.
            if !matches!(primitive, Primitive::Key { .. } | Primitive::Text(_))
                && let Some(thing) = core.followed.lock().unwrap().as_mut()
            {
                thing.seen.clear();
                thing.since = started_at;
            }
            let mut action = Action {
                driver: self,
                token,
                interrupted,
                armed: true,
                pacing,
            };
            let result = action.run(observation_id, &primitive).await;
            action.armed = false;
            if let Err(e) = result {
                core.release(self)?;
                return Err(e);
            }
            let step = core.steps.fetch_add(1, Ordering::Relaxed) + 1;
            // Every step starts the time anew, also a key that is pressed meanwhile.
            if core.taken().is_some() {
                if core.followed.lock().unwrap().is_some() {
                    tokio::spawn(stay_on(self.clone(), step, action.interrupted.clone(), action.token.clone()));
                }
                let driver = self.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(FORGOTTEN).await;
                    let core = driver.core();
                    let _serial = core.actions.lock().await;
                    if core.steps.load(Ordering::Relaxed) == step && !core.held().is_empty() {
                        super::guard::retreat(&driver).await;
                        crate::diary::note("The mouse button was held and no step followed. It was let go.");
                        let _ = core.release(&driver);
                    }
                });
            }
            self.record(primitive);
            Ok(Receipt {
                observation_id,
                started_at,
                completed_at: Instant::now(),
            })
        })
    }

    fn events(&self) -> BoxStream<'static, Result<InputEvent, DesktopError>> {
        self.input_events()
    }

    fn review_scroll_owner(&self, event: &InputEvent) -> Option<u64> {
        Driver::review_scroll_owner(self, event)
    }

    fn text_entry_evidence(&self) -> BoxFuture<'_, Result<TextEntryEvidence, DesktopError>> {
        Box::pin(Driver::text_entry_evidence(self))
    }

    fn release_all_inputs(&self) -> BoxFuture<'_, Result<(), DesktopError>> {
        Box::pin(async move {
            std::mem::take(&mut *self.core().interrupt.lock().unwrap()).cancel();
            self.core().release(self)
        })
    }

    fn capabilities(&self) -> Capabilities {
        self.caps()
    }

    fn look_at_controls(&self) {
        Driver::look_at_controls(self);
    }

    fn controls_known(&self) -> bool {
        Driver::controls_known(self)
    }

    fn adopt(&self, picture: &Observation, request: &CaptureRequest) -> Option<Observation> {
        let mut picture = picture.clone();
        if let Some(pointer) = &mut picture.pointer {
            pointer.scroll = self.core().scroll.swap(0, Ordering::Relaxed);
        }
        Some(publish(self.core(), picture, request.monitor_id.clone()))
    }

    fn typing_focus(&self) -> BoxFuture<'_, Option<bool>> {
        let driver = self.clone();
        Box::pin(async move {
            let window = tokio::task::spawn_blocking(move || driver.active_window());
            let window = window.await.ok()?.ok()?;
            Some(window.and_then(|window| window.editable) == Some(true))
        })
    }

    fn controls(&self) -> Vec<super::aim::Control> {
        Driver::controls(self)
    }

    fn in_front_at(&self, point: (i32, i32)) -> bool {
        Driver::in_front_at(self, point)
    }

    fn under(&self, point: (i32, i32)) -> BoxFuture<'_, Option<super::aim::Control>> {
        Box::pin(Driver::under(self, point))
    }

    fn thing(&self, point: (i32, i32)) -> BoxFuture<'_, Option<super::sight::Thing>> {
        Box::pin(Driver::thing(self, point))
    }

    fn sight(&self, points: Vec<(i32, i32)>) -> BoxFuture<'_, Option<super::sight::Sight>> {
        Box::pin(Driver::sight(self, points))
    }

    fn list_open(&self, typed: String) -> BoxFuture<'_, bool> {
        Box::pin(Driver::list_open(self, typed))
    }

    fn in_text_box(&self) -> BoxFuture<'_, bool> {
        Box::pin(Driver::in_text_box(self))
    }

    fn slider_in_use(&self) -> BoxFuture<'_, Option<(Rect, [f64; 3], u64)>> {
        Box::pin(Driver::slider_in_use(self))
    }

    fn paste_chord(&self) -> Vec<String> {
        Driver::paste_chord(self)
    }

    fn capture_backend(&self) -> Option<&'static str> {
        Driver::capture_backend(self)
    }

    fn list_windows(&self) -> BoxFuture<'_, Result<Option<Vec<FocusCandidate>>, DesktopError>> {
        Box::pin(Driver::list_windows(self))
    }

    fn media(&self, media: super::Media, only_ask: bool) -> BoxFuture<'_, Result<bool, DesktopError>> {
        Box::pin(Driver::media(self, media, only_ask))
    }

    fn focus_window_by_id(&self, id: &str) -> BoxFuture<'_, Result<bool, DesktopError>> {
        let id = id.to_owned();
        Box::pin(async move { Driver::focus_window_by_id(self, &id).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn something_slow_is_still_known_to_move() {
        let began = Instant::now();
        let picture = image::RgbaImage::from_fn(200, 200, |x, y| image::Rgba([(x * 37 % 251) as u8, (y * 91 % 241) as u8, 9, 255]));
        let look = std::sync::Arc::new(super::super::track::Look::at(&picture, (100, 100)).unwrap());
        let mut thing = Followed { look: look.clone(), seen: VecDeque::new(), since: began, steady: None };
        let after = |ms| began + Duration::from_millis(ms);
        // 25 pixels per second, looked at every 20 ms: the same dot in most looks.
        for ms in (0..=800).step_by(20) {
            thing.saw(after(ms), (100 + (ms / 40) as i32, 50));
        }
        let (x, _) = thing.at(after(1800), RESTS).unwrap();
        assert!((x - 145).abs() <= 3, "{x}");
        for ms in (820..=1000).step_by(20) {
            thing.saw(after(ms), (120, 50));
        }
        assert_eq!(thing.at(after(1800), RESTS), Some((120, 50)));
        // Out of sight, a short halt does not count.
        assert!(thing.at(after(1800), RESTS * 3).unwrap().0 > 120);
        // Something small goes on at its speed. Its like further on does not draw the mouse away.
        let mut small = Followed { look, seen: [(began, (300, 50))].into(), since: began, steady: Some((20.0, 0.0)) };
        assert_eq!(small.steady(Some((324, 50)), after(1000), after(1000)), Some((322, 50)));
        assert_eq!(small.steady(Some((440, 50)), after(2000), after(2000)), Some((342, 50)));
        assert_eq!(small.steady(None, after(4000), after(4500)), Some((392, 50)));
        assert_eq!(small.steady(None, after(7100), after(7100)), None);
    }

    use crate::control::HOLD;

    fn at(x: f64, count: u8) -> Primitive {
        Primitive::Click { point: NormPoint { x, y: 0.5 }, button: MouseButton::Left, count }
    }

    #[tokio::test(start_paused = true)]
    async fn ctrl_and_shift_are_down_only_during_their_click() {
        use crate::control::{WITH_BOTH, WITH_CTRL, WITH_SHIFT};
        for (count, keys) in [(WITH_CTRL, 1), (WITH_SHIFT, 1), (WITH_BOTH, 2)] {
            let desktop = FakeDesktop::default();
            let id = DesktopBackend::observe(&desktop, CaptureRequest::default()).await.unwrap().observation_id;
            desktop.apply(id, at(0.3, count), CancellationToken::new()).await.unwrap();
            assert_eq!(desktop.presses().len(), 2, "one click");
            assert_eq!(crate::control::along(count).len(), keys);
            assert!(desktop.core().held.lock().unwrap().is_empty());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_button_is_held_between_steps_and_always_let_go() {
        let desktop = FakeDesktop::default();
        let id = DesktopBackend::observe(&desktop, CaptureRequest::default()).await.unwrap().observation_id;
        let run = |step: Primitive| desktop.apply(id, step, CancellationToken::new());
        let down = || desktop.held_buttons() == [MouseButton::Left];
        run(at(0.2, HOLD)).await.unwrap();
        run(Primitive::Move { point: NormPoint { x: 0.6, y: 0.5 } }).await.unwrap();
        run(at(0.7, HOLD)).await.unwrap();
        assert!(down());
        run(at(0.8, LET_GO)).await.unwrap();
        assert!(!down());
        // A normal click, Stop, and nothing at all for a while end it too.
        run(at(0.2, HOLD)).await.unwrap();
        run(at(0.5, 1)).await.unwrap();
        assert!(!down());
        run(at(0.2, HOLD)).await.unwrap();
        desktop.release_all_inputs().await.unwrap();
        assert!(!down());
        run(at(0.2, HOLD)).await.unwrap();
        run(Primitive::Key { chord: vec!["a".into()] }).await.unwrap();
        tokio::time::sleep(FORGOTTEN - Duration::from_secs(1)).await;
        assert!(down());
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(!down());
        let from = Instant::now();
        run(Primitive::Key { chord: vec!["s".into(), crate::control::hold_for(800)] }).await.unwrap();
        assert!(from.elapsed() >= Duration::from_millis(800) && desktop.held_keys().is_empty());
    }

    fn button_at(x: i32, name: &str) -> crate::desktop::aim::Control {
        crate::desktop::aim::Control {
            name: name.into(),
            bounds: Rect { x, y: 340, width: 100, height: 40 },
            text: false,
            opens: false,
            tick: false,
        }
    }

    /// The buttons went down and up at these places.
    fn presses(desktop: &FakeDesktop) -> Vec<(bool, i32)> {
        desktop.presses()
    }

    #[tokio::test(start_paused = true)]
    async fn what_needs_the_user_is_not_pressed_when_it_comes_at_the_last_moment() {
        let desktop = FakeDesktop::default();
        let id = DesktopBackend::observe(&desktop, CaptureRequest::default()).await.unwrap().observation_id;
        let run = |step: Primitive| desktop.apply(id, step, CancellationToken::new());
        // 640 of 1280 is inside.
        desktop.set_controls(vec![button_at(600, "Next")]);
        run(at(0.5, 1)).await.unwrap();
        assert_eq!(presses(&desktop).len(), 2);
        for count in [1, 2, HOLD] {
            // The hover brings it up. No list knew it before.
            desktop.set_hover(Some("Pay $20.00"));
            let refused = run(at(0.5, count)).await;
            assert!(matches!(&refused, Err(DesktopError::Withheld(name)) if name == "Pay $20.00"), "{count}: {refused:?}");
            assert_eq!(presses(&desktop).len(), 2, "{count}");
            assert!(crate::desktop::guard::refused((640, 360)) && !crate::desktop::guard::refused((100, 360)));
        }
        // The user said yes to this one, and to no other.
        let thing = |name: &str, x| crate::desktop::sight::Thing::of(&button_at(x, name), 0);
        let asked = |name: &str| crate::desktop::guard::step(Some(vec![thing(name, 600)]), run(at(0.5, 1)));
        assert!(asked("Delete").await.is_err());
        assert_eq!(presses(&desktop).len(), 2);
        // Nothing was known about it when the question came: that is no yes to paying.
        assert!(crate::desktop::guard::step(Some(vec![]), run(at(0.5, 1))).await.is_err());
        assert_eq!(presses(&desktop).len(), 2);
        asked("Pay $20.00").await.unwrap();
        assert_eq!(presses(&desktop).len(), 4);
        // A drag that begins and ends on it is a click.
        let place = |x| NormPoint { x, y: 0.5 };
        let short = |to| run(Primitive::Drag { from: place(0.5), to: place(to), button: MouseButton::Left });
        assert!(short(0.505).await.is_err() && short(0.9).await.is_err());
        assert_eq!(presses(&desktop).len(), 4);
        crate::desktop::guard::step(Some(vec![thing("Pay $20.00", 600)]), short(0.9)).await.unwrap();
        assert_eq!(presses(&desktop).len(), 6);
        // It was a button with the same name somewhere else, or this one is gone.
        assert!(crate::desktop::guard::step(Some(vec![thing("Pay $20.00", 200)]), run(at(0.5, 1))).await.is_err());
        desktop.set_controls(vec![]);
        assert!(asked("Pay $20.00").await.is_err());
        assert_eq!(presses(&desktop).len(), 6);
        // An answer counts for its own question only.
        use crate::desktop::guard;
        guard::asked(71, vec![thing("Buy", 600)], None);
        assert!(guard::approved(71) == [thing("Buy", 600)] && guard::approved(72).is_empty());
        // The page built it anew: then the new one counts, and the old one does not.
        let new = crate::desktop::sight::Thing { id: 9, ..thing("Buy", 603) };
        assert!(guard::renew(71, std::slice::from_ref(&new)) && guard::approved(71)[0].id == 9);
        assert!(!new.is(&crate::desktop::sight::Thing { id: 8, ..new.clone() }));
        // Another row stands there now, or nothing.
        assert!(!guard::renew(71, &[thing("Buy", 660)]) && !guard::renew(71, &[]));
        guard::forget();
    }

    #[tokio::test(start_paused = true)]
    async fn the_button_goes_down_and_up_where_it_should_also_when_the_user_moves_the_mouse() {
        let desktop = FakeDesktop::default();
        let id = DesktopBackend::observe(&desktop, CaptureRequest::default()).await.unwrap().observation_id;
        let run = |step: Primitive| desktop.apply(id, step, CancellationToken::new());
        desktop.set_controls(vec![button_at(600, "Next"), button_at(200, "Card")]);
        // While Windows is asked what is there, the user pushes the mouse aside.
        desktop.set_nudge(Some((900, 100)));
        run(at(0.5, 1)).await.unwrap();
        assert_eq!(presses(&desktop), [(true, 640), (false, 640)]);
        let bounds = desktop.monitors().unwrap()[0].bounds;
        let place = |x| NormPoint::from_pixel(bounds, x, 360).unwrap();
        run(Primitive::Drag { from: place(250), to: place(1000), button: MouseButton::Left }).await.unwrap();
        assert_eq!(presses(&desktop)[2..], [(true, 250), (false, 1000)]);
        run(at(0.5, HOLD)).await.unwrap();
        run(at(0.25, LET_GO)).await.unwrap();
        assert_eq!(presses(&desktop)[4..], [(true, 640), (false, 320)]);
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_is_dropped_on_delete_without_the_user() {
        for size in [(1920, 1080), (3840, 2160)] {
            let bounds = Rect { x: 0, y: 0, width: size.0, height: size.1 };
            let main = MonitorInfo { id: "main".into(), bounds, scale_factor: 1., primary: true, work_area: None };
            let desktop = FakeDesktop::with_monitors(vec![main]).unwrap();
            let id = DesktopBackend::observe(&desktop, CaptureRequest::default()).await.unwrap().observation_id;
            let run = |step: Primitive| desktop.apply(id, step, CancellationToken::new());
            let point = |x: i32| NormPoint::from_pixel(bounds, x, 360).unwrap();
            let click = |x: i32, count| Primitive::Click { point: point(x), button: MouseButton::Left, count };
            desktop.set_controls(vec![button_at(600, "Delete")]);
            let last = || *presses(&desktop).last().unwrap();
            // Five pixels outside it, then let go inside.
            run(click(200, HOLD)).await.unwrap();
            run(Primitive::Move { point: point(595) }).await.unwrap();
            assert!(matches!(run(click(603, LET_GO)).await, Err(DesktopError::Withheld(_))));
            assert_eq!(last(), (false, 200), "back where it was taken");
            // A drag in one step.
            let drag = |to| Primitive::Drag { from: point(200), to: point(to), button: MouseButton::Left };
            assert!(run(drag(650)).await.is_err());
            assert_eq!(last(), (false, 200));
            run(drag(500)).await.unwrap();
            assert_eq!(last(), (false, 500), "a harmless place");
            let yes = |x, name| Some(vec![crate::desktop::sight::Thing::of(&button_at(x, name), 0)]);
            // A yes for the thing at the start is none for the one at the end.
            assert!(crate::desktop::guard::step(yes(180, "Card"), run(drag(650))).await.is_err());
            assert_eq!(last(), (false, 200));
            crate::desktop::guard::step(yes(600, "Delete"), run(drag(650))).await.unwrap();
            assert_eq!(last(), (false, 650), "the user said yes");
            // Another click, no step at all, and Stop, while it is held over Delete.
            for end in 0..3 {
                run(click(200, HOLD)).await.unwrap();
                run(Primitive::Move { point: point(650) }).await.unwrap();
                match end {
                    0 => run(click(900, 1)).await.map(|_| ()).unwrap(),
                    1 => tokio::time::sleep(FORGOTTEN + Duration::from_secs(1)).await,
                    _ => desktop.release_all_inputs().await.unwrap(),
                }
                let up = presses(&desktop).into_iter().rev().find(|(down, x)| !down && *x != 900).unwrap();
                assert_eq!(up, (false, 200), "end {end}");
                assert!(desktop.held_buttons().is_empty());
            }
        }
        }

    #[tokio::test]
    async fn a_control_that_ignores_the_mouse_is_pressed_through_windows() {
        use crate::desktop::guard;
        let desktop = FakeDesktop::default();
        let bounds = desktop.monitors().unwrap()[0].bounds;
        let control = |name: &str, x, text| crate::desktop::aim::Control {
            opens: false,
            tick: false,
            text,
            name: name.into(),
            bounds: crate::desktop::Rect { x, y: 300, width: 100, height: 40 },
        };
        desktop.set_controls(vec![control("Next", 200, false), control("Delete", 400, false), control("Name", 600, true)]);
        let click = async |x, count, again| {
            let id = DesktopBackend::observe(&desktop, CaptureRequest::default()).await.unwrap().observation_id;
            let step = Primitive::Click { point: NormPoint::from_pixel(bounds, x, 320).unwrap(), button: MouseButton::Left, count };
            guard::again(again, desktop.apply(id, step, CancellationToken::new())).await
        };
        click(250, 1, false).await.unwrap();
        assert!(desktop.asked().is_empty() && desktop.presses().len() == 2, "the mouse comes first");
        click(250, 1, true).await.unwrap();
        assert_eq!(desktop.asked(), ["Next"]);
        assert_eq!(desktop.presses().len(), 2, "never both");
        // What needs the user needs the user here too.
        assert!(matches!(click(450, 1, true).await, Err(DesktopError::Withheld(_))));
        // A double click and a text field are for the mouse.
        click(250, 2, true).await.unwrap();
        click(650, 1, true).await.unwrap();
        assert_eq!(desktop.asked(), ["Next"]);
        guard::forget();
    }

    /// A striped card on a dark ground.
    fn card(desktop: &FakeDesktop, (cx, cy): (i32, i32)) {
        let bounds = desktop.monitors().unwrap()[0].bounds;
        let frame = RgbaImage::from_fn(bounds.width, bounds.height, |x, y| {
            let (dx, dy) = (x as i32 - cx, y as i32 - cy);
            let v = match (dx.abs() < 110 && dy.abs() < 45, dy.abs() < 12 && (dx + 200) * (dx + 211) / 97 % 5 < 2) {
                (true, true) => 30,
                (true, false) => 215,
                _ => 40 + ((x / 40 + y / 40) % 2) as u8 * 12,
            };
            image::Rgba([v, v, v, 255])
        });
        desktop.set_frame(frame).unwrap();
    }

    #[tokio::test]
    async fn the_mouse_stays_on_a_moving_thing_until_it_is_let_go() {
        let desktop = FakeDesktop::default();
        let bounds = desktop.monitors().unwrap()[0].bounds;
        let token = CancellationToken::new();
        let press = async |at: (i32, i32), count| {
            let id = DesktopBackend::observe(&desktop, CaptureRequest::default()).await.unwrap().observation_id;
            let point = NormPoint::from_pixel(bounds, at.0, at.1).unwrap();
            let step = Primitive::Click { point, button: MouseButton::Left, count };
            DesktopBackend::apply(&desktop, id, step, token.clone()).await.unwrap();
        };
        let mouse = || desktop.pointer().unwrap().map(|(x, y, down, _)| (x, y, down)).unwrap();
        for follows in [true, false] {
            card(&desktop, (300, 300));
            press((300, 300), if follows { FOLLOW } else { HOLD }).await;
            for i in 1..=8 {
                card(&desktop, (300 + i * 40, 300));
                tokio::time::sleep(Duration::from_millis(400)).await;
            }
            // It takes a few looks to know that this was the last jump.
            tokio::time::sleep(Duration::from_millis(300)).await;
            let (x, y, down) = mouse();
            assert!(down);
            if follows {
                assert!((x - 620).abs() <= 6 && (y - 300).abs() <= 6, "{x} {y}");
            } else {
                assert_eq!((x, y), (300, 300), "only when it is wanted");
            }
            press((x, y), crate::control::LET_GO).await;
            let there = mouse();
            card(&desktop, (500, 300));
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert_eq!(mouse(), there);
            assert!(!there.2);
        }
        // A key that is held meanwhile does not end it, and neither does something that comes down on it.
        card(&desktop, (300, 300));
        press((300, 300), FOLLOW).await;
        let began = Instant::now();
        let place = || 300 + (began.elapsed().as_secs_f64() * 90.0) as i32;
        let id = DesktopBackend::observe(&desktop, CaptureRequest::default()).await.unwrap().observation_id;
        let key = Primitive::Key { chord: vec!["s".into(), crate::control::hold_for(1600)] };
        let holding = DesktopBackend::apply(&desktop, id, key, token.clone());
        let going = async {
            // Drawing takes a while in a test build: what counts is what can be seen.
            let mut shown = 300;
            while began.elapsed() < Duration::from_millis(1000) {
                let next = place();
                card(&desktop, (next, 300));
                shown = next;
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
            assert!((shown - 12..=place() + 12).contains(&mouse().0), "{} {shown} {}", mouse().0, place());
            card(&desktop, (-900, -900));
        };
        let (done, ()) = tokio::join!(holding, going);
        done.unwrap();
        assert!((mouse().0 - place()).abs() <= 25 && mouse().2, "{} {}", mouse().0, place());
        // It is not taken to go on for ever.
        tokio::time::sleep(HIDDEN + Duration::from_millis(400)).await;
        let there = mouse();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(mouse(), there);
        press((there.0, there.1), crate::control::LET_GO).await;
        // Stop ends it as well.
        card(&desktop, (300, 300));
        press((300, 300), FOLLOW).await;
        token.cancel();
        DesktopBackend::release_all_inputs(&desktop).await.unwrap();
        let there = mouse();
        card(&desktop, (360, 300));
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(mouse() == there && !there.2);
    }

    /// A program that looks at the mouse every 50 ms, whenever that begins, must see where a drag ends.
    #[tokio::test(start_paused = true)]
    async fn a_program_that_looks_now_and_then_sees_the_end_of_a_drag() {
        let desktop = FakeDesktop::default();
        let id = DesktopBackend::observe(&desktop, CaptureRequest::default()).await.unwrap().observation_id;
        let point = |x: i32| NormPoint::from_pixel(desktop.monitors().unwrap()[0].bounds, x, 360).unwrap();
        // How often it saw the end with the button down.
        let drag = async |to: i32, pacing, offset: u64| {
            let step = Primitive::Drag { from: point(100), to: point(to), button: MouseButton::Left };
            let moving = DesktopBackend::apply_paced(&desktop, id, step, pacing, CancellationToken::new());
            let looking = async {
                let mut seen = 0;
                tokio::time::sleep(Duration::from_millis(offset)).await;
                loop {
                    if desktop.pointer().unwrap().is_some_and(|(x, _, down, _)| down && x == to) {
                        seen += 1;
                    }
                    SEEN.store(seen, Ordering::Relaxed);
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            };
            tokio::select! { done = moving => { done.unwrap(); } () = looking => {} }
            SEEN.load(Ordering::Relaxed)
        };
        static SEEN: AtomicU64 = AtomicU64::new(0);
        for pacing in [ActionPacing::Fast, ActionPacing::Standard, ActionPacing::Calm] {
            for to in [110, 200, 1100] {
                for offset in (0..50).step_by(7) {
                    assert!(drag(to, pacing, offset).await >= 1, "{pacing:?} to {to}, first look after {offset} ms");
                }
            }
        }
        // Something slow is followed for as long as the model says, and only by that drag.
        crate::control::rest_at(point(700), Some(Duration::from_millis(1500)));
        assert!(drag(700, ActionPacing::Standard, 0).await >= 29);
        assert!(drag(800, ActionPacing::Standard, 0).await <= 3);
        crate::control::rest_at(point(700), None);
    }

    #[derive(Clone, Default)]
    struct PartialPress {
        desktop: FakeDesktop,
        modifier_down: Arc<AtomicBool>,
        can_release: Arc<AtomicBool>,
    }

    impl Driver for PartialPress {
        fn core(&self) -> &DesktopCore {
            self.desktop.core()
        }
        fn monitors(&self) -> Result<Vec<MonitorInfo>, DesktopError> {
            self.desktop.monitors()
        }
        fn capture(&self, bounds: Rect) -> Result<RgbaImage, DesktopError> {
            self.desktop.capture(bounds)
        }
        fn active_window(&self) -> Result<Option<WindowInfo>, DesktopError> {
            Ok(None)
        }
        fn pointer(&self) -> Result<Option<(i32, i32, bool, bool)>, DesktopError> {
            Ok(None)
        }
        fn move_to(&self, _: i32, _: i32) -> Result<(), DesktopError> {
            unreachable!()
        }
        fn button(&self, _: MouseButton, _: bool) -> Result<(), DesktopError> {
            unreachable!()
        }
        fn wheel(&self, _: i32) -> Result<(), DesktopError> {
            unreachable!()
        }
        fn key(&self, key: &str, pressed: bool) -> Result<(), DesktopError> {
            assert_eq!(key, "!");
            if pressed {
                // Shift succeeded, then the symbol and the rollback both failed.
                self.modifier_down.store(true, Ordering::Relaxed);
            } else if self.can_release.load(Ordering::Relaxed) {
                assert!(
                    self.modifier_down.swap(false, Ordering::Relaxed),
                    "released twice"
                );
                return Ok(());
            }
            Err(DesktopError::Backend("partial chord".into()))
        }
        fn key_needs_release(&self, _: &str) -> bool {
            self.modifier_down.load(Ordering::Relaxed)
        }
        async fn type_text(&self, _: &str) -> Result<(), DesktopError> {
            unreachable!()
        }
        fn input_events(&self) -> BoxStream<'static, Result<InputEvent, DesktopError>> {
            unreachable!()
        }
        fn caps(&self) -> Capabilities {
            self.desktop.caps()
        }
    }

    #[tokio::test]
    async fn a_passive_picture_can_become_the_current_one() {
        let desktop = FakeDesktop::new();
        let request = CaptureRequest::default();
        let first = desktop.observe(request.clone()).await.unwrap();
        let seen = desktop.observe_passive(request.clone()).await.unwrap();
        assert_eq!(seen.observation_id, 0);
        let adopted = desktop.adopt(&seen, &request).unwrap();
        assert_eq!(adopted.observation_id, first.observation_id + 1);
        assert_eq!(adopted.captured_at, seen.captured_at);
        let step = Primitive::Move { point: NormPoint { x: 0.5, y: 0.5 } };
        let receipt = desktop.apply(adopted.observation_id, step, CancellationToken::new()).await;
        assert_eq!(receipt.unwrap().observation_id, adopted.observation_id);
        let next = desktop.observe(request).await.unwrap();
        assert_eq!(next.observation_id, adopted.observation_id + 1);
    }

    #[tokio::test]
    async fn release_all_retries_residual_strokes_after_a_failed_press_and_rollback() {
        let driver = PartialPress::default();
        let frame = driver.observe(CaptureRequest::default()).await.unwrap();
        let chord = Primitive::Key {
            chord: vec!["!".into()],
        };
        assert!(
            driver
                .apply(frame.observation_id, chord, CancellationToken::new())
                .await
                .is_err()
        );
        assert!(driver.modifier_down.load(Ordering::Relaxed));
        assert!(driver.release_all_inputs().await.is_err());
        driver.can_release.store(true, Ordering::Relaxed);
        driver.release_all_inputs().await.unwrap();
        assert!(!driver.modifier_down.load(Ordering::Relaxed));
        driver.release_all_inputs().await.unwrap();
    }
}
