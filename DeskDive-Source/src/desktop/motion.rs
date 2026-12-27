//! What moved while the model waited or thought. One picture cannot show where something is going.
//! A model that uses `wait` is watching: for its next steps, small pictures of what moves are kept
//! and sent along with its next full picture. Whoever only clicks and types gets nothing extra.
//! The idea comes from MiniSkydive (Apache 2.0), see NOTICE.
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use image::RgbaImage;
use tokio::time::Instant;

use super::{CaptureRequest, DesktopBackend, Observation};

/// Between two looks.
const LOOK: Duration = Duration::from_millis(130);
/// Share of the screen that must change. A caret or a clock is less.
const LEAST: f32 = 0.004;
/// Steps after a wait for which the model still counts as watching, and the longest it can last.
const STEPS: u8 = 4;
const LONGEST: Duration = Duration::from_secs(20);
const KEPT: usize = 40;
const SENT: usize = 4;
const EDGE: u32 = 768;
/// A wait up to this long ends once something has moved. A longer one is for a download or a film.
pub(crate) const SHORT: Duration = Duration::from_millis(2500);
const CALM: Duration = Duration::from_millis(200);
const ENOUGH: Duration = Duration::from_millis(600);

#[derive(Default)]
struct Watch {
    steps: u8,
    until: Option<Instant>,
    running: bool,
    frames: VecDeque<(Instant, Arc<RgbaImage>)>,
    /// What is on the screen now, and what was when a voice began.
    current: Option<(Instant, Arc<RgbaImage>)>,
    cues: Vec<(Instant, Arc<RgbaImage>)>,
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);

fn watch() -> MutexGuard<'static, Option<Watch>> {
    WATCH.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// `DESKPILOT_MOTION=0` sends single pictures only, to compare the two.
fn on() -> bool {
    static ON: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var("DESKPILOT_MOTION").map_or(true, |value| value != "0"));
    *ON
}

pub fn forget() {
    *watch() = None;
}

/// The PC began to speak. "This one" means what is on the screen now.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn cue() {
    if let Some(watch) = watch().as_mut()
        && let Some((_, frame)) = watch.current.clone()
        && watch.cues.len() < 2
    {
        watch.cues.push((Instant::now(), frame));
    }
}

/// Any other step than a wait.
pub(crate) fn stepped() {
    if let Some(watch) = watch().as_mut() {
        watch.steps = watch.steps.saturating_sub(1);
    }
}

impl Watch {
    fn active(&self) -> bool {
        self.steps > 0 && self.until.is_some_and(|until| Instant::now() < until)
    }

    fn add(&mut self, at: Instant, frame: Arc<RgbaImage>) {
        if self.frames.len() == KEPT {
            // The newest matter most, but the beginning of a movement must not be lost at once.
            self.frames.remove(1);
        }
        self.frames.push_back((at, frame));
    }
}

/// The model waits, so it wants to see what happens. One task looks until it stops watching.
pub(crate) fn begin(desktop: Arc<dyn DesktopBackend>, request: CaptureRequest, token: tokio_util::sync::CancellationToken) {
    if !on() {
        return;
    }
    {
        let mut watch = watch();
        let watch = watch.get_or_insert_default();
        watch.steps = STEPS;
        watch.until = Some(Instant::now() + LONGEST);
        if std::mem::replace(&mut watch.running, true) {
            return;
        }
    }
    tokio::spawn(async move {
        let mut last: Option<Observation> = None;
        loop {
            let look = tokio::select! {
                _ = token.cancelled() => None,
                look = desktop.observe_passive(request.clone()) => look.ok(),
            };
            let Some(look) = look else { break };
            let changed = last.as_ref().is_some_and(|last| crate::control::moved(last, &look) >= LEAST);
            if changed || last.is_none() {
                let frame = look.frame.clone();
                let small = tokio::task::spawn_blocking(move || {
                    let (w, h) = frame.dimensions();
                    let scale = (f64::from(EDGE) / f64::from(w.max(h).max(1))).min(1.);
                    let size = |n: u32| ((f64::from(n) * scale).round() as u32).max(1);
                    image::imageops::thumbnail(frame.as_ref(), size(w), size(h))
                });
                let Ok(small) = small.await else { break };
                let mut watch = watch();
                let Some(watch) = watch.as_mut() else { return };
                let small = Arc::new(small);
                if changed {
                    watch.add(look.captured_at, small.clone());
                }
                watch.current = Some((look.captured_at, small));
                last = Some(look);
            }
            if !watch().as_ref().is_some_and(Watch::active) {
                break;
            }
            tokio::time::sleep(LOOK).await;
        }
        if let Some(watch) = watch().as_mut() {
            watch.running = false;
        }
    });
}

/// Ends when something moved after `since` and came to rest, or has moved for long enough to tell
/// where it goes.
pub(crate) async fn moved(since: Instant) {
    loop {
        let times: Vec<Instant> = watch()
            .as_ref()
            .map(|watch| watch.frames.iter().map(|(at, _)| *at).filter(|at| *at > since).collect())
            .unwrap_or_default();
        if let (Some(first), Some(last)) = (times.first(), times.last())
            && (last.elapsed() >= CALM || first.elapsed() >= ENOUGH)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

/// One small picture from before the full one.
pub(crate) struct Earlier {
    /// Before the full picture, in seconds.
    pub age: f32,
    /// It was on the screen when a voice began.
    pub cue: bool,
    pub frame: Arc<RgbaImage>,
}

/// What the model has not seen yet, oldest first.
pub(crate) fn take(full: Instant) -> Vec<Earlier> {
    let (frames, cues) = match watch().as_mut() {
        Some(watch) => (std::mem::take(&mut watch.frames), std::mem::take(&mut watch.cues)),
        None => return Vec::new(),
    };
    let watching = watch().as_ref().is_some_and(|watch| watch.steps > 0);
    let frames = if watching { frames } else { VecDeque::new() };
    let before: Vec<_> = frames
        .into_iter()
        .map(|(at, frame)| (full.saturating_duration_since(at), frame))
        .filter(|(age, _)| *age >= Duration::from_millis(60))
        .collect();
    // One that is sent as the picture of a voice needs no second copy.
    let before: Vec<_> = before.into_iter().filter(|(_, frame)| !cues.iter().any(|(_, cue)| Arc::ptr_eq(cue, frame))).collect();
    let count = before.len().min(SENT);
    let cues = cues.into_iter().map(|(at, frame)| (full.saturating_duration_since(at), true, frame));
    let mut all: Vec<Earlier> = (0..count)
        .map(|i| if count == 1 { 0 } else { i * (before.len() - 1) / (count - 1) })
        .map(|i| (before[i].0, false, before[i].1.clone()))
        .chain(cues)
        .map(|(age, cue, frame)| Earlier { age: age.as_secs_f32(), cue, frame })
        .collect();
    all.sort_by(|a, b| b.age.total_cmp(&a.age));
    all
}

pub(crate) fn told(all: &[Earlier]) -> String {
    let ages: Vec<String> = all
        .iter()
        .map(|one| format!("{:.1} s{}", one.age, if one.cue { " (on the screen when the voice began)" } else { "" }))
        .collect();
    format!(
        "Something moved before the full picture above. Small pictures of it follow, oldest first, taken {} before it. \
         They only show how it moved. Take every position from the full picture.",
        ages.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn only_a_model_that_watches_gets_what_moved() {
        let picture = || Arc::new(RgbaImage::new(4, 4));
        let start = Instant::now();
        forget();
        assert!(take(start).is_empty());
        let fill = |steps| {
            let mut kept = Watch { steps, until: Some(start + LONGEST), ..Watch::default() };
            for i in 0..60 {
                kept.add(start + LOOK * i, picture());
            }
            assert_eq!(kept.frames.len(), KEPT);
            *watch() = Some(kept);
        };
        fill(2);
        let end = start + LOOK * 60;
        let sent = take(end);
        assert_eq!(sent.len(), SENT);
        assert!(sent.windows(2).all(|pair| pair[0].age > pair[1].age), "oldest first");
        assert!(sent[0].age > 7. && sent[3].age < 0.2, "from the first to the last");
        assert!(take(end).is_empty(), "each one once");
        // After some steps without a wait it only works, it does not watch.
        fill(1);
        stepped();
        assert!(take(end).is_empty());
        // What a voice spoke about is kept, also when nothing moved since.
        fill(2);
        take(end);
        cue();
        assert!(take(end).is_empty(), "nothing was looked at yet");
        watch().as_mut().unwrap().current = Some((start, picture()));
        cue();
        let sent = take(Instant::now() + LOOK);
        assert!(matches!(sent.as_slice(), [Earlier { cue: true, .. }]) && told(&sent).contains("when the voice began"));

        // The pictures are from the past by now.
        tokio::time::advance(LOOK * 60).await;
        fill(0);
        tokio::time::timeout(CALM + LOOK, moved(start)).await.expect("it moved and rests");
        assert!(tokio::time::timeout(SHORT, moved(end)).await.is_err(), "nothing new");
        forget();
    }
}
