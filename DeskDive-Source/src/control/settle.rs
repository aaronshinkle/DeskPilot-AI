//! Waits for the screen to react to an action before the model's picture is taken.
//! A page needs a moment to load. A picture taken at once still shows the old page, and the
//! model then spends a whole extra round looking again or repeats the click.
use super::{work::Work, *};

/// Between two looks. With 80 ms a change was seen up to a tenth of a second after it was there.
const POLL: Duration = Duration::from_millis(30);
/// Share of the screen that must differ to count as more than a hover effect or a small advert.
const LARGE: f32 = 0.12;
const GRID: (u32, u32) = (32, 20);
const SAMPLES: u32 = 8;
/// A page that has just turned empty is probably still loading.
const EMPTY: f32 = 0.75;
const LOADING: Duration = Duration::from_millis(1200);

/// A tick or a dot that appeared where it was clicked is the whole effect once it stays like this.
const TICKED: Duration = Duration::from_millis(120);

/// The model needs more than a second for its answer. It may begin with a picture that is almost
/// at rest: before a step is done, the screen is compared with that picture once more.
const NEARLY: Duration = Duration::from_millis(120);

/// The picture the model got early, and the session it belongs to. Only the step after it is checked, so nothing that never rests
/// can hold up a task.
static EARLY: std::sync::Mutex<Option<(String, Observation, Early)>> = std::sync::Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Early {
    /// Something had changed and was almost at rest.
    Resting,
    /// Something small had changed. That may have been all, or a page is still to come.
    Small,
    /// Nothing at all had changed yet. Whatever changes now is most likely what the click did.
    Quiet,
}

/// When a click has changed nothing for so long, the AI may begin with that. It answers later than
/// the full wait would have ended, and before its step the screen is compared once more.
/// Of 2,080 measured clicks that changed something, 12 showed the first of it after more than 200 ms
/// and 7 after more than 300 ms.
const QUIET: Duration = Duration::from_millis(330);
/// The same when only something small has changed and then rested, for as long as `NEARLY`. Inside a
/// group this holds before a click that finds its control by itself: of 3,218 clicks, everything that
/// changed at all began within 200 ms, except for five.
const SOON: Duration = Duration::from_millis(180);

fn early() -> std::sync::MutexGuard<'static, Option<(String, Observation, Early)>> {
    EARLY.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// `DESKPILOT_AHEAD=0` waits as before, to compare the two.
pub(super) fn ahead() -> bool {
    static ON: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var("DESKPILOT_AHEAD").map_or(true, |value| value != "0"));
    *ON
}

/// Whether the model planned on a picture that was taken early and is not true any more. A screen
/// that never rests is no reason to refuse: the next picture would be just as old. `seen` is the
/// picture that the model got.
pub(super) fn outdated(session: &str, seen: Option<&Observation>, now: &Observation, step: &Update) -> bool {
    let Some((_, first, how)) = early().take_if(|(owner, ..)| owner == session) else {
        return false;
    };
    let seen = seen.unwrap_or(&first);
    let share = moved(seen, now);
    let moves = share >= LARGE;
    stirs(session, now, moves, false);
    // The same click again would take back what came a moment later, however small that is: the
    // number at a shopping cart.
    if how == Early::Quiet && share > 0. && matches!(step, Update::Ready(Action::Click { .. })) {
        return true;
    }
    let restless = live(session) || crate::desktop::holding();
    moves && !(restless && (quick(step) || place(seen) == place(now)))
}

/// Whether the screen needs a look before this step, because the AI began before all waiting was
/// over. A click looks for its target by itself, so only a short wait counts there. Until
/// 2026-12-27 other steps were compared with the very picture that the AI had.
pub(super) fn due(session: &str, step: &Update) -> bool {
    let harmless = match step {
        // Nothing is pressed, and the next picture tells the rest.
        Update::Ready(Action::Scroll { .. } | Action::Move { .. } | Action::Wait(_)) => true,
        // These do not depend on what is on the screen.
        Update::SemanticAction { intent, .. } => ["open_url", "launch_app", "focus_window"].contains(&intent.as_str()),
        _ => false,
    };
    let click = matches!(step, Update::Ready(Action::Click { .. }));
    !harmless
        && !(live(session) && quick(step))
        && early().as_ref().is_some_and(|(owner, _, how)| owner == session && !(click && *how == Early::Resting))
}

/// Steps of a game. What is typed, and keys that send or erase, go to whatever has the focus, so
/// these need a true picture also on a screen that keeps moving.
fn quick(step: &Update) -> bool {
    match step {
        Update::Ready(Action::Key { chord }) => !chord.iter().any(|key| {
            ["enter", "return", "kp_enter", "delete", "del", "backspace"].contains(&key.to_lowercase().as_str())
        }),
        Update::Ready(Action::Text(_)) | Update::SemanticAction { .. } => false,
        _ => true,
    }
}

/// Whether the screen kept moving by itself while the model thought, for its last few steps. A page
/// that loads does that once. A game or a film does it every time.
#[derive(Default)]
struct Live {
    session: String,
    /// The window and its title. A title may count something.
    place: String,
    steps: std::collections::VecDeque<Stir>,
    /// When it last was live here. A game rests between two levels and goes on.
    was: Option<Instant>,
}

#[derive(Clone, Copy)]
struct Stir {
    at: Instant,
    moves: bool,
    /// Seen while waiting after the step before. The look at the next step says it better.
    waiting: bool,
}

fn place(now: &Observation) -> String {
    let window = now.active_window.as_ref();
    window.map(|w| format!("{} {}", w.id, w.title.replace(|c: char| c.is_ascii_digit(), ""))).unwrap_or_default()
}

impl Live {
    const STEPS: usize = 6;
    const OFTEN: usize = 3;
    /// What moved longer ago says nothing about now.
    const FRESH: Duration = Duration::from_secs(45);
    /// So long, one move is enough for a place that was live before.
    const KNOWN: Duration = Duration::from_secs(120);

    fn note(&mut self, session: &str, place: &str, moves: bool, waiting: bool) {
        if self.session != session || self.place != place {
            *self = Self { session: session.into(), place: place.into(), ..Self::default() };
        }
        // One step counts once.
        if !waiting && self.steps.back().is_some_and(|last| last.waiting) {
            self.steps.pop_back();
        }
        if self.steps.len() == Self::STEPS {
            self.steps.pop_front();
        }
        self.steps.push_back(Stir { at: Instant::now(), moves, waiting });
        if self.is() {
            self.was = Some(Instant::now());
        }
    }

    fn is(&self) -> bool {
        let often = if self.was.is_some_and(|at| at.elapsed() < Self::KNOWN) { 1 } else { Self::OFTEN };
        self.steps.iter().filter(|stir| stir.moves && stir.at.elapsed() < Self::FRESH).count() >= often
    }
}

static LIVE: std::sync::Mutex<Option<Live>> = std::sync::Mutex::new(None);

fn living() -> std::sync::MutexGuard<'static, Option<Live>> {
    LIVE.lock().unwrap_or_else(|broken| broken.into_inner())
}

pub(super) fn stirs(session: &str, now: &Observation, moves: bool, waiting: bool) {
    let mut living = living();
    let state = living.get_or_insert_default();
    let was = state.session == session && state.is();
    state.note(session, &place(now), moves, waiting);
    if !was && state.is() {
        crate::diary::note("The screen keeps moving by itself. Steps are not held back for that now.");
    }
}

pub(super) fn live(session: &str) -> bool {
    living().as_ref().is_some_and(|state| state.session == session && state.is())
}

/// The same for whichever session was the last one.
pub(super) fn any_live() -> bool {
    living().as_ref().is_some_and(Live::is)
}

pub(super) fn forget() {
    *living() = None;
}

/// A film goes on in one place, a page that loads fills one place after the other.
#[derive(Default)]
struct Film {
    pairs: std::collections::VecDeque<Vec<bool>>,
}

impl Film {
    const PAIRS: usize = 6;

    fn sees(&mut self, a: &Observation, b: &Observation) -> bool {
        if a.frame.dimensions() != b.frame.dimensions() {
            self.pairs.clear();
            return false;
        }
        self.pairs.push_back(blocks().map(|(row, col)| differ(a, b, row, col)).collect());
        if self.pairs.len() > Self::PAIRS {
            self.pairs.pop_front();
        }
        self.plays()
    }

    fn plays(&self) -> bool {
        const LEAST: usize = 6;
        const WHOLE: f32 = 0.9;
        let count = |pair: &Vec<bool>| pair.iter().filter(|moves| **moves).count();
        let all = (GRID.0 * GRID.1) as usize;
        if self.pairs.len() < Self::PAIRS || self.pairs.iter().any(|pair| count(pair) < LEAST) {
            return false;
        }
        // The first half shows where it plays. Nothing new may move outside of that.
        let (first, second) = self.pairs.iter().enumerate().fold((vec![false; all], vec![false; all]), |mut halves, (i, pair)| {
            let half = if i < Self::PAIRS / 2 { &mut halves.0 } else { &mut halves.1 };
            half.iter_mut().zip(pair).for_each(|(a, b)| *a |= b);
            halves
        });
        let known = count(&first);
        let new = first.iter().zip(&second).filter(|(a, b)| !**a && **b).count();
        (known as f32) < WHOLE * all as f32 && new * 5 <= known
    }
}

fn differ(a: &Observation, b: &Observation, row: u32, col: u32) -> bool {
    points(a.frame.dimensions(), row, col)
        .filter(|&(x, y)| {
            let (p, q) = (a.frame.get_pixel(x, y), b.frame.get_pixel(x, y));
            (0..3).any(|c| p[c].abs_diff(q[c]) > 24)
        })
        .nth(1)
        .is_some()
}

/// How long to wait, all measured from the end of the action except `calm`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Patience {
    /// Nothing on the screen has changed yet.
    still: Duration,
    /// Only something small changed, such as a tick box or a hover colour.
    small: Duration,
    /// A large change must have stopped for this long.
    calm: Duration,
    /// Films and animations never stop.
    cap: Duration,
}

/// For a page to begin to show after Enter.
const COMING: Duration = Duration::from_millis(1500);

impl Patience {
    const fn new(still: u64, small: u64, calm: u64, cap: u64) -> Self {
        Self {
            still: Duration::from_millis(still),
            small: Duration::from_millis(small),
            calm: Duration::from_millis(calm),
            cap: Duration::from_millis(cap),
        }
    }

    pub(super) const CLICK: Self = Self::new(900, 400, 300, 1800);
    const ENTER: Self = Self::new(1200, 600, 300, 1800);
    const PAGE: Self = Self::new(2500, 2500, 500, 4000);
    /// A program or a folder that was double-clicked.
    pub(super) const OPENS: Self = Self::PAGE;
    /// Into a text field: it lights up at once or not at all.
    pub(super) const FIELD: Self = Self::new(300, 160, 200, 1200);
    /// A drop-down list or a tick box shows what it does at once.
    pub(super) const SWITCH: Self = Self::new(500, 240, 300, 1800);
    const QUICK: Self = Self::new(400, 200, 200, 1200);
    const TYPED: Self = Self::new(150, 100, 200, 800);
    /// With the button held, what is followed goes on moving: the next picture must come soon.
    const HELD: Self = Self::new(80, 60, 60, 250);
    /// The screen never rests, so waiting for that only makes the picture late.
    const LIVE: Self = Self::new(250, 160, 120, 500);

    pub fn of(update: &Update) -> Self {
        match update {
            Update::SemanticAction { intent, .. } => match intent.to_ascii_lowercase().as_str() {
                "open_url" => Self::PAGE,
                "focus_window" | "clipboard_paste" => Self::QUICK,
                _ => Self::CLICK,
            },
            Update::Ready(Action::Key { chord })
                if chord
                    .iter()
                    .any(|key| key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return")) =>
            {
                Self::ENTER
            }
            Update::Ready(Action::Click { count: FOLLOW.., .. }) => Self::HELD,
            Update::Ready(Action::Key { .. } | Action::Drag { .. }) if any_live() => Self::LIVE,
            Update::Ready(Action::Move { .. }) if crate::desktop::holding() => Self::HELD,
            Update::Ready(Action::Text(text)) if text.ends_with('\n') => Self::ENTER,
            Update::Ready(Action::Text(_) | Action::Move { .. }) => Self::TYPED,
            Update::Ready(Action::Key { .. } | Action::Scroll { .. }) => Self::QUICK,
            _ => Self::CLICK,
        }
    }
}

/// Whether the click went into the browser in front, not to the taskbar or another window. Programs
/// that are made of web pages, and pages installed as programs, are the same to Windows and react the same.
fn in_a_page(before: Option<&Observation>, clicked: Option<(i32, i32)>) -> bool {
    let web = |window: &&crate::desktop::WindowInfo| {
        let class = window.app.as_deref().unwrap_or_default().to_ascii_lowercase();
        super::instant::is_browser(Some(window)) || class.starts_with("chrome_widgetwin_") || class == "mozillawindowclass"
    };
    let window = before.and_then(|before| before.active_window.as_ref());
    window.filter(web).and_then(|window| window.bounds).zip(clicked).is_some_and(|(bounds, (x, y))| bounds.contains(x, y))
}

/// Sample points spread over one block of the grid.
fn points((w, h): (u32, u32), row: u32, col: u32) -> impl Iterator<Item = (u32, u32)> {
    let place = |block: u32, sample: u32, blocks: u32, size: u32| {
        ((u64::from(block * SAMPLES + sample) * 2 + 1) * u64::from(size)
            / (u64::from(blocks * SAMPLES) * 2)) as u32
    };
    (0..SAMPLES * SAMPLES).map(move |i| {
        (
            place(col, i % SAMPLES, GRID.0, w),
            place(row, i / SAMPLES, GRID.1, h),
        )
    })
}

fn blocks() -> impl Iterator<Item = (u32, u32)> {
    (0..GRID.1).flat_map(|row| (0..GRID.0).map(move |col| (row, col)))
}

/// Whether most of the screen is one flat colour.
fn empty(o: &Observation) -> bool {
    let mut colours = std::collections::HashMap::<_, u32>::new();
    for (row, col) in blocks() {
        let mut seen = points(o.frame.dimensions(), row, col).map(|(x, y)| o.frame.get_pixel(x, y));
        let first = seen.next();
        if seen.all(|pixel| Some(pixel) == first) {
            *colours.entry(first).or_default() += 1;
        }
    }
    let most = colours.into_values().max().unwrap_or(0);
    most as f32 >= EMPTY * (GRID.0 * GRID.1) as f32
}

/// Share of the screen, from 0 to 1, that looks different. A text caret is too thin to count.
pub(super) fn moved(a: &Observation, b: &Observation) -> f32 {
    let title = |o: &Observation| o.active_window.as_ref().map(|w| (w.id.clone(), w.title.clone()));
    if a.bounds != b.bounds || a.frame.dimensions() != b.frame.dimensions() || title(a) != title(b) {
        return 1.;
    }
    let differs = |&(x, y): &(u32, u32)| {
        let (p, q) = (a.frame.get_pixel(x, y), b.frame.get_pixel(x, y));
        (0..3).any(|c| p[c].abs_diff(q[c]) > 24)
    };
    let changed = blocks()
        .filter(|&(row, col)| points(a.frame.dimensions(), row, col).filter(differs).nth(1).is_some())
        .count();
    changed as f32 / (GRID.0 * GRID.1) as f32
}

/// Whether anything changed further than a hover effect reaches from `at`, in desktop pixels.
fn changed_away_from(a: &Observation, b: &Observation, at: (i32, i32)) -> bool {
    const NEAR: i32 = 120;
    let (w, h) = a.frame.dimensions();
    if a.bounds != b.bounds || (w, h) != b.frame.dimensions() || w == 0 || h == 0 {
        return false;
    }
    let desktop = |x: u32, y: u32| {
        (
            a.bounds.x + (u64::from(x) * u64::from(a.bounds.width) / u64::from(w)) as i32,
            a.bounds.y + (u64::from(y) * u64::from(a.bounds.height) / u64::from(h)) as i32,
        )
    };
    blocks().any(|(row, col)| {
        points((w, h), row, col)
            .filter(|&(x, y)| {
                let (dx, dy) = desktop(x, y);
                ((dx - at.0).abs() > NEAR || (dy - at.1).abs() > NEAR) && {
                    let (p, q) = (a.frame.get_pixel(x, y), b.frame.get_pixel(x, y));
                    (0..3).any(|c| p[c].abs_diff(q[c]) > 24)
                }
            })
            .nth(1)
            .is_some()
    })
}

/// The screen was at rest until the click and changed right after it, somewhere else: the click
/// did it. `looks` are the pictures from before the click, the last one just before the button went
/// down. The older ones may still show the page as it was before a wait, so one still pair is enough.
pub(super) fn caused(looks: &[Observation], after: &Observation, at: (i32, i32)) -> bool {
    /// Less than this does not show whether something moves by itself.
    const WATCHED: Duration = Duration::from_millis(150);
    let Some((pressed_on, earlier)) = looks.split_last() else {
        return false;
    };
    let still = |look: &Observation| {
        pressed_on.captured_at.saturating_duration_since(look.captured_at) >= WATCHED
            && !changed_away_from(look, pressed_on, at)
    };
    earlier.iter().any(still) && changed_away_from(pressed_on, after, at)
}

/// Whether text appeared in `field`. The caret alone is only a few pixels wide, and the edge of a
/// field lights up as soon as it is clicked.
pub(super) fn written(before: &Observation, after: &Observation, field: Rect) -> bool {
    const EDGE: i32 = 4;
    const WIDER_THAN_A_CARET: usize = 5;
    if before.bounds != after.bounds
        || before.frame.dimensions() != after.frame.dimensions()
        || before.frame.dimensions() != (before.bounds.width, before.bounds.height)
    {
        return false;
    }
    let (b, f) = (before.bounds, field);
    let span = |from: i32, size: u32, start: i32, limit: u32| {
        let low = (from + EDGE - start).clamp(0, limit as i32);
        let high = (from + size as i32 - EDGE - start).clamp(low, limit as i32);
        low as u32..high as u32
    };
    let rows = span(f.y, f.height, b.y, b.height);
    span(f.x, f.width, b.x, b.width)
        .filter(|&x| {
            rows.clone().any(|y| {
                let (p, q) = (before.frame.get_pixel(x, y), after.frame.get_pixel(x, y));
                (0..3).any(|c| p[c].abs_diff(q[c]) > 24)
            })
        })
        .nth(WIDER_THAN_A_CARET - 1)
        .is_some()
}

/// One line for the debug log, so that the limits above can be judged by real tasks.
fn describe(waited: Duration, first: Option<Duration>, latest: Option<Duration>, most: f32, looks: u32, why: &str) -> String {
    let first = first.map_or("Nothing changed".into(), |at| {
        let latest = latest.filter(|latest| *latest > at).map_or(String::new(), |latest| format!(", the last one after {} ms", latest.as_millis()));
        format!("First change after {} ms{latest}", at.as_millis())
    });
    format!(
        "Waited {} ms for the screen, because {why}. {first}, at most {:.1}% of it, {looks} looks.",
        waited.as_millis(),
        most * 100.
    )
}

impl Work {
    /// Returns once the screen has reacted and come to rest, or after a short limit. `before` is
    /// the screen before the action; without it any picture counts as a reaction. Problems and
    /// Stop end the wait early: the capture that follows reports them. Otherwise the last picture
    /// is returned, which is not numbered yet, and whether a large change came and ended. A film
    /// never ends.
    pub(super) async fn settle(
        &self,
        before: Option<&Observation>,
        since: Instant,
        clicked: Option<(i32, i32)>,
    ) -> Option<(Observation, bool)> {
        let mut patience = self.settle?;
        let (mut first, mut most, mut looks) = (None, 0f32, 0);
        // When anything was different from the look before, for the log only.
        let mut latest = None;
        let mut last: Option<Observation> = None;
        let mut large: Option<Instant> = None;
        // How often much changed in quick succession. A slow animation does that, and after a click
        // it must not count as the new page just because it rests for a moment. A page that loads
        // may be empty for a while and then full.
        let mut bursts = 0;
        let mut small = false;
        let mut ticked: Option<Instant> = None;
        let was_empty = before.is_none_or(empty);
        let mut film = Film::default();
        early().take_if(|(owner, ..)| *owner == self.ctx.session_id);
        // Opening a page or a program takes its time, and typing is quick already.
        let ahead = self.ahead && matches!(patience, Patience::CLICK | Patience::ENTER | Patience::QUICK | Patience::FIELD | Patience::SWITCH);
        // Only in a web page. A program that starts may show nothing for longer than the AI needs, and
        // a second click would start it twice.
        let page = patience == Patience::CLICK && in_a_page(before, clicked);
        let quiet = ahead && page;
        // Enter in a browser mostly opens a page. Until it comes only the address bar changes.
        if patience == Patience::ENTER
            && before.is_some_and(|before| super::instant::is_browser(before.active_window.as_ref()))
        {
            patience.small = COMING;
        }
        loop {
            let look = self.desktop.observe_passive(self.capture_request.clone());
            let frame = self.wait(look).await.ok()?;
            let now = Instant::now();
            let part = before.map_or(1., |before| moved(before, &frame));
            small |= part > 0.;
            looks += 1;
            most = most.max(part);
            if part > 0. {
                first.get_or_insert(now.saturating_duration_since(since));
            }
            let shift = last.as_ref().map_or(0., |last| moved(last, &frame));
            if shift > 0. {
                latest = Some(now.saturating_duration_since(since));
            }
            let stirred = shift >= LARGE;
            if stirred || (large.is_none() && part >= LARGE) {
                // On a busy PC the looks come far apart, so an animation stays one once it was seen.
                bursts = if bursts > 1 || large.is_some_and(|at| now <= at + patience.calm) { bursts + 1 } else { 1 };
                large = Some(now);
            }
            let calm = if ahead && !(clicked.is_some() && bursts > 1) { patience.calm.min(NEARLY) } else { patience.calm };
            if let (Some(before), Some(at)) = (before, clicked) {
                let mark = |from: &Observation| crate::frame::mark_in_line(from, &frame, at);
                let stays = last.as_ref().is_some_and(|last| moved(last, &frame) == 0. && !mark(last));
                if !mark(before) {
                    ticked = None;
                } else if ticked.is_none() || !stays {
                    ticked = Some(now);
                }
            }
            let loading = large.is_some() && !was_empty && empty(&frame);
            let plays = self.ahead && last.as_ref().is_some_and(|last| film.sees(last, &frame)) && !loading;
            last = Some(frame);
            let (end, why) = match large {
                Some(at) => {
                    let calm = if loading { LOADING } else { calm };
                    let cap = since + patience.cap;
                    if at + calm < cap {
                        (at + calm, "it came to rest")
                    } else {
                        (cap, "it kept changing until the limit")
                    }
                }
                None if ticked.is_some_and(|at| at + TICKED < since + patience.small) => {
                    (ticked.unwrap_or(now) + TICKED, "a mark appeared where the click was")
                }
                None if small && page && (quiet || self.sure) => {
                    let rested = since + SOON.max(latest.unwrap_or_default().max(first.unwrap_or_default()) + NEARLY);
                    (rested.min(since + patience.small), "only something small changed")
                }
                None if small => (since + patience.small, "only something small changed"),
                None if quiet => (since + patience.still.min(QUIET), "nothing happened"),
                None => (since + patience.still, "nothing happened"),
            };
            let (end, why) = if plays { (now, "only a film goes on") } else { (end, why) };
            if now >= end {
                if plays || why == "it kept changing until the limit" {
                    if let Some(last) = &last {
                        stirs(&self.ctx.session_id, last, true, true);
                    }
                }
                let waited = now.saturating_duration_since(since);
                crate::diary::note(describe(waited, first, latest, most, looks, why));
                let turned = !plays && large.is_some_and(|at| now >= at + calm);
                if ahead && !plays && waited < patience.cap {
                    let how = match (quiet && large.is_none(), small) {
                        (false, _) => Early::Resting,
                        (true, true) => Early::Small,
                        (true, false) => Early::Quiet,
                    };
                    *early() = last.clone().map(|last| (self.ctx.session_id.clone(), last, how));
                }
                return last.map(|last| (last, turned));
            }
            let pause = async {
                tokio::time::sleep_until(end.min(now + POLL)).await;
                Ok::<_, ModelError>(())
            };
            self.wait(pause).await.ok()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_in_a_field_is_told_from_a_caret_and_a_lit_edge() {
        let bounds = Rect { x: -100, y: 0, width: 300, height: 100 };
        let field = Rect { x: 0, y: 20, width: 120, height: 30 };
        let picture = |marks: &[(u32, u32, u32, u32)]| {
            let mut frame = image::RgbaImage::from_pixel(300, 100, image::Rgba([255; 4]));
            for &(x, y, w, h) in marks {
                for (x, y) in (x..x + w).flat_map(|x| (y..y + h).map(move |y| (x, y))) {
                    frame.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
                }
            }
            Observation {
                observation_id: 1,
                captured_at: Instant::now(),
                bounds,
                frame: std::sync::Arc::new(frame),
                monitors: vec![],
                active_window: None,
                pointer: None,
            }
        };
        let empty = picture(&[]);
        let shows = |marks: &[_]| written(&empty, &picture(marks), field);
        assert!(shows(&[(110, 28, 12, 10)]), "text");
        assert!(!shows(&[]), "nothing");
        assert!(!shows(&[(110, 24, 2, 20)]), "caret");
        assert!(!shows(&[(100, 20, 120, 2), (100, 48, 120, 2), (100, 20, 2, 30)]), "edge");
        assert!(!shows(&[(10, 28, 40, 10)]), "text somewhere else");
        // A field that reaches past the picture is no reason to fail.
        let wide = Rect { width: 900, ..field };
        assert!(written(&empty, &picture(&[(250, 28, 12, 10)]), wide));
    }

    #[test]
    fn a_change_belongs_to_the_click_only_when_the_screen_was_still() {
        let start = Instant::now();
        let screen = |ms: u64, marks: &[(u32, u32)]| {
            let mut frame = image::RgbaImage::from_pixel(1280, 800, image::Rgba([255; 4]));
            for &(x, y) in marks {
                for (x, y) in (x..x + 90).flat_map(|x| (y..y + 20).map(move |y| (x, y))) {
                    frame.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
                }
            }
            Observation {
                observation_id: 1,
                captured_at: start + Duration::from_millis(ms),
                bounds: Rect { x: -1280, y: 40, width: 1280, height: 800 },
                frame: std::sync::Arc::new(frame),
                monitors: vec![],
                active_window: None,
                pointer: None,
            }
        };
        let at = (-1280 + 300, 40 + 200);
        let (button, text) = ((270, 190), (300, 600));
        let caused = |before: &Observation, pressed: &Observation, after: &_| {
            super::caused(&[before.clone(), pressed.clone()], after, at)
        };
        let still = screen(0, &[]);
        assert!(caused(&still, &screen(2000, &[]), &screen(2800, &[text])), "a text elsewhere");
        assert!(caused(&still, &screen(2000, &[button]), &screen(2800, &[button, text])), "after a hover effect");
        assert!(!caused(&still, &screen(2000, &[]), &screen(2800, &[])), "nothing");
        assert!(!caused(&still, &screen(2000, &[]), &screen(2800, &[button])), "only a hover effect");
        assert!(!caused(&still, &screen(2000, &[(900, 100)]), &screen(2800, &[text])), "it moves by itself");
        assert!(!caused(&still, &screen(100, &[]), &screen(900, &[text])), "not watched for long enough");
        let loaded = [still, screen(2000, &[(900, 100)]), screen(2300, &[(900, 100)])];
        assert!(super::caused(&loaded, &screen(3000, &[text]), at), "it had loaded before");
        assert!(!super::caused(&loaded[..1], &screen(3000, &[text]), at) && !super::caused(&[], &loaded[0], at));
    }

    #[tokio::test(start_paused = true)]
    async fn a_screen_is_live_only_when_it_moves_again_and_again() {
        let mut live = Live::default();
        for (moves, is) in [(true, false), (false, false), (true, false), (true, true), (false, true), (false, true), (false, true)] {
            live.note("a", "game", moves, false);
            assert_eq!(live.is(), is);
        }
        let plays = |live: &mut Live| (0..3).for_each(|_| live.note("a", "game", true, false));
        plays(&mut live);
        assert!(live.is());
        live.note("b", "game", true, false);
        assert!(!live.is(), "another task begins anew");
        plays(&mut live);
        live.note("a", "checkout", false, false);
        assert!(!live.is(), "another page begins anew");
        plays(&mut live);
        tokio::time::advance(Live::FRESH).await;
        assert!(!live.is(), "that was long ago");
        live.note("a", "game", true, false);
        assert!(live.is(), "the next level of the same game");
        live.note("a", "checkout", true, false);
        assert!(!live.is(), "another page is not known");
        plays(&mut live);
        tokio::time::advance(Live::KNOWN).await;
        live.note("a", "checkout", true, false);
        assert!(!live.is(), "known for a while only");
        // Two steps, each seen twice.
        let mut live = Live::default();
        for waiting in [false, true, false, true] {
            live.note("a", "game", true, waiting);
        }
        assert!(live.is(), "three looks at different steps");
        let mut live = Live::default();
        for waiting in [true, false, true, false] {
            live.note("a", "game", true, waiting);
        }
        assert!(!live.is(), "two steps are two");
    }

    #[test]
    fn typing_and_enter_need_a_true_picture_on_every_screen() {
        let key = |key: &str| Update::Ready(Action::Key { chord: vec![key.into()] });
        assert!(quick(&key("w")) && quick(&key("Space")) && quick(&key("Left")));
        assert!(!quick(&key("Enter")) && !quick(&key("Delete")) && !quick(&Update::Ready(Action::Text("a".into()))));
    }

    #[test]
    fn a_film_is_told_from_a_page_that_loads() {
        let all = (GRID.0 * GRID.1) as usize;
        let area = |from: usize, to: usize| (0..all).map(|i| (from..to).contains(&i)).collect::<Vec<_>>();
        let plays = |pairs: Vec<Vec<bool>>| Film { pairs: pairs.into() }.plays();
        assert!(plays(vec![area(100, 300); 6]), "a film");
        assert!(plays((0..6).map(|i| area(100 + i % 3 * 20, 300 - i % 2 * 30)).collect()), "a film with calm parts");
        assert!(!plays((0..6).map(|i| area(i * 60, i * 60 + 60)).collect()), "a page that fills");
        assert!(!plays(vec![area(0, all); 6]), "everything fades");
        assert!(!plays(vec![area(100, 300); 5]), "too short to tell");
        assert!(!plays(vec![area(100, 103); 6]), "a caret");
        let mut stops = vec![area(100, 300); 5];
        stops.push(area(0, 0));
        assert!(!plays(stops), "it has come to rest");
    }

    #[test]
    fn a_wait_is_described_without_what_was_on_the_screen() {
        let ms = Duration::from_millis;
        assert_eq!(
            describe(ms(412), Some(ms(83)), Some(ms(83)), 0.004, 5, "only something small changed"),
            "Waited 412 ms for the screen, because only something small changed. First change after 83 ms, at most 0.4% of it, 5 looks."
        );
    }
}
