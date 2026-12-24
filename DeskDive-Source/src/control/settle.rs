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

/// A tick or a dot that appeared where it was clicked is the whole effect once it stays like this.
const TICKED: Duration = Duration::from_millis(120);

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
    /// A program or a folder that was double-clicked.
    pub(super) const OPENS: Self = Self::PAGE;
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
fn describe(waited: Duration, first: Option<Duration>, most: f32, looks: u32, why: &str) -> String {
    let first = first.map_or("Nothing changed".into(), |at| {
        format!("First change after {} ms", at.as_millis())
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
        let patience = self.settle?;
        let (mut first, mut most, mut looks) = (None, 0f32, 0);
        let mut last: Option<Observation> = None;
        let mut large: Option<Instant> = None;
        let mut small = false;
        let mut ticked: Option<Instant> = None;
        let was_empty = before.is_none_or(empty);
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
            let stirred = last.as_ref().is_some_and(|last| moved(last, &frame) >= LARGE);
            if stirred || (large.is_none() && part >= LARGE) {
                large = Some(now);
            }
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
            last = Some(frame);
            let (end, why) = match large {
                Some(at) => {
                    let calm = if loading { LOADING } else { patience.calm };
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
                None if small => (since + patience.small, "only something small changed"),
                None => (since + patience.still, "nothing happened"),
            };
            if now >= end {
                let waited = now.saturating_duration_since(since);
                crate::diary::note(describe(waited, first, most, looks, why));
                let turned = large.is_some_and(|at| now >= at + patience.calm);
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

    #[test]
    fn a_wait_is_described_without_what_was_on_the_screen() {
        let ms = Duration::from_millis;
        assert_eq!(
            describe(ms(412), Some(ms(83)), 0.004, 5, "only something small changed"),
            "Waited 412 ms for the screen, because only something small changed. First change after 83 ms, at most 0.4% of it, 5 looks."
        );
    }
}
