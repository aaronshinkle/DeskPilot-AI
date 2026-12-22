//! Waits for the screen to react to an action before the model's picture is taken.
//! A page needs a moment to load. A picture taken at once still shows the old page, and the
//! model then spends a whole extra round looking again or repeats the click.
use super::{work::Work, *};

const POLL: Duration = Duration::from_millis(80);
/// Share of the screen that must differ to count as more than a hover effect or a small advert.
const LARGE: f32 = 0.12;
const GRID: (u32, u32) = (32, 20);
const SAMPLES: u32 = 8;
/// A page that has just turned empty is probably still loading.
const EMPTY: f32 = 0.75;
const LOADING: Duration = Duration::from_millis(1200);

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

impl Patience {
    const fn new(still: u64, small: u64, calm: u64, cap: u64) -> Self {
        Self {
            still: Duration::from_millis(still),
            small: Duration::from_millis(small),
            calm: Duration::from_millis(calm),
            cap: Duration::from_millis(cap),
        }
    }

    const CLICK: Self = Self::new(900, 400, 300, 1800);
    const ENTER: Self = Self::new(1200, 600, 300, 1800);
    const PAGE: Self = Self::new(2500, 2500, 500, 4000);
    const QUICK: Self = Self::new(400, 200, 200, 1200);
    const TYPED: Self = Self::new(150, 100, 200, 800);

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
            Update::Ready(Action::Text(text)) if text.ends_with('\n') => Self::ENTER,
            Update::Ready(Action::Text(_) | Action::Move { .. }) => Self::TYPED,
            Update::Ready(Action::Key { .. } | Action::Scroll { .. }) => Self::QUICK,
            _ => Self::CLICK,
        }
    }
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
fn moved(a: &Observation, b: &Observation) -> f32 {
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

impl Work {
    /// Returns once the screen has reacted and come to rest, or after a short limit. `before` is
    /// the screen before the action; without it any picture counts as a reaction. Problems and
    /// Stop end the wait early: the capture that follows reports them.
    pub(super) async fn settle(&self, before: Option<&Observation>, since: Instant) {
        let Some(patience) = self.settle else { return };
        let mut last: Option<Observation> = None;
        let mut large: Option<Instant> = None;
        let mut small = false;
        let was_empty = before.is_none_or(empty);
        loop {
            let look = self.desktop.observe_passive(self.capture_request.clone());
            let Ok(frame) = self.wait(look).await else { return };
            let now = Instant::now();
            let part = before.map_or(1., |before| moved(before, &frame));
            small |= part > 0.;
            let stirred = last.as_ref().is_some_and(|last| moved(last, &frame) >= LARGE);
            if stirred || (large.is_none() && part >= LARGE) {
                large = Some(now);
            }
            let loading = large.is_some() && !was_empty && empty(&frame);
            last = Some(frame);
            let end = match large {
                Some(at) => {
                    let calm = if loading { LOADING } else { patience.calm };
                    (at + calm).min(since + patience.cap)
                }
                None if small => since + patience.small,
                None => since + patience.still,
            };
            if now >= end {
                return;
            }
            let pause = async {
                tokio::time::sleep_until(end.min(now + POLL)).await;
                Ok::<_, ModelError>(())
            };
            if self.wait(pause).await.is_err() {
                return;
            }
        }
    }
}
