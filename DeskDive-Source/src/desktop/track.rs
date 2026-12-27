//! Finds again what was under the mouse, a moment later. An answer of the model takes about a
//! second. What it holds the mouse on has moved on by then, so the mouse goes along by itself.
//!
//! The look of the place is taken before the button goes down. Whatever the program draws there
//! afterwards, such as a cover or a highlight, hides a part of it: a dot can only be so wrong.
use image::RgbaImage;

/// Every so many pixels is enough to know a thing again.
const STEP: i32 = 4;
/// Half of the place that is looked at, in pixels.
pub(crate) const HALF: (i32, i32) = (80, 40);
/// How far a thing can go between two looks.
pub(crate) const REACH: i32 = 120;
/// A dot that differs by more is hidden or something else. How much does not matter.
const MOST: u32 = 40;
/// Mean difference up to which it is the same thing: about half of it may be hidden.
const SAME: u32 = 20;
/// What a pixel of way weighs, where a quarter of difference weighs 1000.
const NEARER: u32 = 25;
/// A plain surface looks the same everywhere.
const PLAIN: u32 = 6;

/// The same for something small, which would be lost in its resting surroundings.
const CLOSE: (i32, i32) = (28, 20);

pub(crate) struct Look {
    dots: Vec<(i32, i32, i32)>,
    /// Up to this difference it is the same thing, in quarters.
    same: u32,
}

/// What is known about something that moves when the mouse takes hold of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Moves {
    /// Only a close look tells it from its surroundings.
    pub small: bool,
    /// Pixels per second.
    pub speed: (f64, f64),
}

/// For the next time the mouse takes hold of something.
static HINT: std::sync::Mutex<Option<Moves>> = std::sync::Mutex::new(None);

pub(crate) fn hint(moves: Option<Moves>) {
    *HINT.lock().unwrap_or_else(|broken| broken.into_inner()) = moves;
}

pub(crate) fn hinted() -> Option<Moves> {
    HINT.lock().unwrap_or_else(|broken| broken.into_inner()).take()
}

/// Where the thing at a place of the old picture is in the new one, and whether that took a close
/// look. None: it rests, or it cannot be told.
pub(crate) fn went(old: &RgbaImage, new: &RgbaImage, at: (i32, i32), reach: (i32, i32), least: i32) -> Option<((i32, i32), bool)> {
    let way = |to: (i32, i32), from: (i32, i32)| (to.0 - from.0).abs().max((to.1 - from.1).abs());
    let whole = Look::at(old, at).and_then(|look| look.find_within(new, at, reach)).filter(|to| way(*to, at) >= least);
    let close = went_close(old, new, at, reach, least);
    match (whole, close) {
        // A pattern in the background repeats, and so do rows of equal things: the shorter way is
        // the likelier one.
        (Some(whole), Some(close)) if way(whole, close) > 4 && way(close, at) < way(whole, at) => Some((close, true)),
        (Some(whole), _) => Some((whole, false)),
        (None, close) => close.map(|to| (to, true)),
    }
}

fn went_close(old: &RgbaImage, new: &RgbaImage, at: (i32, i32), reach: (i32, i32), least: i32) -> Option<(i32, i32)> {
    let far = |to: &(i32, i32)| (to.0 - at.0).abs().max((to.1 - at.1).abs()) >= least;
    let look = Look::close(old, at)?;
    // Less than this is the noise of a film or a shadow.
    const NOISE: u32 = 12;
    let here = look.differs(new, at, 1)?;
    let to = look.find_within(new, at, (reach.0.min(200), reach.1.min(80))).filter(far)?;
    // It fits clearly better there than where it was.
    (here >= NOISE && look.differs(new, to, 1)? * 2 < here).then_some(to)
}

fn light(frame: &RgbaImage, x: i32, y: i32) -> Option<i32> {
    let (x, y) = (u32::try_from(x).ok()?, u32::try_from(y).ok()?);
    let [r, g, b, _] = frame.get_pixel_checked(x, y)?.0;
    Some((i32::from(r) * 3 + i32::from(g) * 6 + i32::from(b)) / 10)
}

impl Look {
    /// None: there is nothing here that could be told from its surroundings.
    pub(crate) fn at(frame: &RgbaImage, at: (i32, i32)) -> Option<Self> {
        Self::of(frame, at, HALF, STEP).map(|dots| Self { dots, same: SAME * 4 })
    }

    /// A thing on a plain ground: the ground alone must not pass for it.
    pub(crate) fn close(frame: &RgbaImage, at: (i32, i32)) -> Option<Self> {
        let dots = Self::of(frame, at, CLOSE, 2)?;
        let mut lights: Vec<i32> = dots.iter().map(|dot| dot.2).collect();
        lights.sort_unstable();
        let ground = lights[lights.len() / 2];
        let stands_out = dots.iter().map(|dot| dot.2.abs_diff(ground).min(MOST)).sum::<u32>() * 4 / dots.len() as u32;
        Some(Self { dots, same: (stands_out * 3 / 5).min(SAME * 4) })
    }

    fn of(frame: &RgbaImage, (x, y): (i32, i32), half: (i32, i32), step: i32) -> Option<Vec<(i32, i32, i32)>> {
        let mut dots = Vec::new();
        for dy in (-half.1..=half.1).step_by(step as usize) {
            for dx in (-half.0..=half.0).step_by(step as usize) {
                if let Some(light) = light(frame, x + dx, y + dy) {
                    dots.push((dx, dy, light));
                }
            }
        }
        let count = u32::try_from(dots.len()).ok().filter(|count| *count >= 200)?;
        let mean = dots.iter().map(|dot| dot.2).sum::<i32>() / count as i32;
        let spread = dots.iter().map(|dot| dot.2.abs_diff(mean)).sum::<u32>() / count;
        (spread >= PLAIN).then_some(dots)
    }

    fn differs(&self, frame: &RgbaImage, (x, y): (i32, i32), every: usize) -> Option<u32> {
        let (mut all, mut sum) = (0, 0);
        for (dx, dy, was) in self.dots.iter().step_by(every) {
            sum += light(frame, x + dx, y + dy).map_or(MOST, |now| now.abs_diff(*was).min(MOST));
            all += 1;
        }
        (all > 0).then(|| sum * 4 / all)
    }

    /// Where it is now, looked for around `near`. None when it is hidden, gone or not clear.
    pub(crate) fn find(&self, frame: &RgbaImage, near: (i32, i32)) -> Option<(i32, i32)> {
        self.find_within(frame, near, (REACH, REACH))
    }

    pub(crate) fn find_within(&self, frame: &RgbaImage, near: (i32, i32), reach: (i32, i32)) -> Option<(i32, i32)> {
        // There may be more things that look like it: the nearer one, unless another fits clearly better.
        let value = |at: (i32, i32), every: usize| {
            let far = (at.0 - near.0).unsigned_abs() + (at.1 - near.1).unsigned_abs();
            self.differs(frame, at, every).map(|differs| differs * 1000 + far * NEARER)
        };
        let mut rough = Vec::new();
        for dy in (-reach.1..=reach.1).step_by(8) {
            for dx in (-reach.0..=reach.0).step_by(8) {
                let at = (near.0 + dx, near.1 + dy);
                if let Some(value) = value(at, 5) {
                    rough.push((value, at));
                }
            }
        }
        // Writing looks alike at several places while it is only looked at roughly.
        rough.sort_unstable();
        let fine = rough.iter().take(6).flat_map(|(_, (x, y))| {
            (-8..=8).step_by(2).flat_map(move |dy| (-8..=8).step_by(2).map(move |dx| (x + dx, y + dy)))
        });
        let (_, at) = fine.filter_map(|at| Some((value(at, 1)?, at))).min()?;
        let differs = self.differs(frame, at, 1)?;
        (differs <= self.same).then_some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// A striped card with a word on a patterned ground, and perhaps a cover over its middle.
    fn scene(card: (i32, i32), cover: Option<(i32, i32)>) -> RgbaImage {
        RgbaImage::from_fn(900, 500, |x, y| {
            let (x, y) = (x as i32, y as i32);
            let (dx, dy) = (x - card.0, y - card.1);
            let v = if cover.is_some_and(|(cx, cy)| (x - cx).abs() < 45 && (y - cy).abs() < 22) {
                if (x / 6 + y / 6) % 2 == 0 { 90 } else { 120 }
            } else if dx.abs() < 110 && dy.abs() < 45 {
                if dy.abs() < 12 && (dx + 200) * (dx + 211) / 97 % 5 < 2 { 30 } else if dx.abs() > 100 { 90 } else { 215 }
            } else {
                40 + ((x / 40 + y / 40) % 2) * 12
            };
            Rgba([v as u8, v as u8, v as u8, 255])
        })
    }

    #[test]
    fn a_thing_is_found_again_where_it_went() {
        let look = Look::at(&scene((300, 200), None), (300, 200)).unwrap();
        for (dx, dy) in [(0, 0), (30, 0), (-56, 10), (90, -34), (17, 5)] {
            let (x, y) = look.find(&scene((300 + dx, 200 + dy), None), (300, 200)).unwrap();
            assert!((x - 300 - dx).abs() <= 3 && (y - 200 - dy).abs() <= 3, "{dx} {dy}: {x} {y}");
        }
    }

    /// Two equal cubes on a belt, between things that rest.
    fn belt(cubes: &[i32], covered: bool) -> RgbaImage {
        RgbaImage::from_fn(900, 500, |x, y| {
            let (x, y) = (x as i32, y as i32);
            let cube = cubes.iter().any(|at| (x - at).abs() <= 13 && (y - 200).abs() <= 13);
            let v = if covered && (x - 350).abs() < 60 && (y - 200).abs() < 40 {
                120 + ((x / 9) % 2) * 60
            } else if cube {
                130
            } else if (y - 200).abs() < 26 {
                60
            } else {
                170 + ((x / 23 + y / 17) % 3) * 30
            };
            Rgba([v as u8, v as u8, v as u8, 255])
        })
    }

    #[test]
    fn something_small_is_seen_to_move_among_things_that_rest() {
        let old = belt(&[300, 440], false);
        for by in [8, 20, 60] {
            let new = belt(&[300 + by, 440 + by], false);
            let ((x, y), close) = went(&old, &new, (303, 198), (480, 120), 4).unwrap();
            assert!(close && (x - 303 - by).abs() <= 3 && (y - 198).abs() <= 3, "{by}: {x} {y}");
        }
        assert_eq!(went(&old, &old, (303, 198), (480, 120), 4), None);
        // Bigger things are still told by all that is around the place.
        let went = went(&scene((300, 200), None), &scene((390, 200), None), (300, 200), (480, 120), 4);
        assert!(matches!(went, Some(((x, _), false)) if (x - 390i32).abs() <= 3), "{went:?}");
        // Under a cover it is hidden, not "still there".
        let look = Look::close(&old, (300, 200)).unwrap();
        assert_eq!(look.find(&belt(&[350, 640], true), (340, 200)), None);
    }

    #[test]
    fn a_cover_that_moves_with_the_mouse_does_not_hold_it_back() {
        let look = Look::at(&scene((300, 200), None), (300, 200)).unwrap();
        let mut mouse = (300, 200);
        for i in 1..12 {
            let card = (300 + i * 24, 200 + i * 3);
            mouse = look.find(&scene(card, Some(mouse)), mouse).unwrap();
            assert!((mouse.0 - card.0).abs() <= 4 && (mouse.1 - card.1).abs() <= 4, "{card:?} {mouse:?}");
        }
    }

    #[test]
    fn what_is_gone_or_plain_is_not_followed() {
        let look = Look::at(&scene((300, 200), None), (300, 200)).unwrap();
        assert_eq!(look.find(&scene((800, 420), None), (300, 200)), None);
        assert!(Look::at(&RgbaImage::from_pixel(400, 300, Rgba([200, 200, 200, 255])), (200, 150)).is_none());
        assert!(Look::at(&scene((300, 200), None), (-500, -500)).is_none());
    }
}
