//! A ring in the model's next picture, where its last click landed.
//!
//! The model sees its own miss and can correct it. The ring is only in the picture that goes to
//! the model: never on the screen, in replays or in comparisons of two pictures.
//!
//! The idea and the look follow `drawRing` of aceparam/hover (MIT), written anew.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use image::{Rgb, RgbImage};
use tokio::time::Instant;

use super::Rect;

static ON: AtomicBool = AtomicBool::new(false);
/// The last click in desktop pixels, and when it was done.
static LAST: Mutex<Option<((i32, i32), Instant)>> = Mutex::new(None);

/// Off unless the program that runs the engine wants it. Forgets the last click either way.
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
    forget();
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub(crate) fn clicked(at: (i32, i32)) {
    if on() {
        *last() = Some((at, Instant::now()));
    }
}

/// After typing or scrolling, the place of an earlier click says nothing any more. The same goes
/// for a click that was refused, a pause, and a new request.
pub fn forget() {
    *last() = None;
}

/// Where the ring belongs in a picture of `bounds`, from 0 to 1. Every click is marked once, and
/// never in a picture that was taken before it.
pub(crate) fn take(taken: Instant, bounds: Rect) -> Option<(f64, f64)> {
    let mut last = last();
    let (at, when) = (*last)?;
    if taken < when {
        return None;
    }
    *last = None;
    place(at, bounds)
}

fn last() -> std::sync::MutexGuard<'static, Option<((i32, i32), Instant)>> {
    LAST.lock().unwrap_or_else(|p| p.into_inner())
}

fn place((x, y): (i32, i32), bounds: Rect) -> Option<(f64, f64)> {
    let part = |at: i32, from: i32, size: u32| {
        (f64::from(at) - f64::from(from) + 0.5) / f64::from(size.max(1))
    };
    let at = (
        part(x, bounds.x, bounds.width),
        part(y, bounds.y, bounds.height),
    );
    let inside = |v: f64| (0.0..1.0).contains(&v);
    (inside(at.0) && inside(at.1)).then_some(at)
}

/// Magenta with a white edge, so it shows on any background. The middle stays clear, so what was
/// clicked can still be seen.
pub(crate) fn ring(picture: &mut RgbImage, (x, y): (f64, f64)) {
    let (width, height) = picture.dimensions();
    let radius = (f64::from(width.max(height)) / 110.0).round().max(9.0);
    let center = (x * f64::from(width), y * f64::from(height));
    let outer = radius + 2.5;
    let span = |c: f64, size: u32| {
        let from = (c - outer).floor().max(0.0) as u32;
        let to = ((c + outer).ceil().max(0.0) as u32).min(size);
        from..to
    };
    for py in span(center.1, height) {
        for px in span(center.0, width) {
            let away =
                (f64::from(px) + 0.5 - center.0).hypot(f64::from(py) + 0.5 - center.1) - radius;
            if (-3.5..=2.5).contains(&away) {
                let line = (-1.5..=0.5).contains(&away);
                let green = if line { 0 } else { 255 };
                picture.put_pixel(px, py, Rgb([255, green, 255]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const SCREEN: Rect = Rect {
        x: -1920,
        y: 40,
        width: 1920,
        height: 1080,
    };

    /// One test, because the switch and the last click are global.
    #[test]
    fn a_click_is_marked_once_and_only_in_a_later_picture() {
        let before = Instant::now();
        let later = || Instant::now() + Duration::from_millis(1);
        set_on(false);
        clicked((-960, 580));
        assert_eq!(take(later(), SCREEN), None, "off");
        set_on(true);
        clicked((-960, 580));
        assert_eq!(take(before, SCREEN), None, "taken before the click");
        let (x, y) = take(later(), SCREEN).expect("the first picture after the click");
        assert!(
            (x - 0.5).abs() < 0.001 && (y - 0.5).abs() < 0.001,
            "{x} {y}"
        );
        assert_eq!(take(later(), SCREEN), None, "only once");
        clicked((-960, 580));
        forget();
        assert_eq!(take(later(), SCREEN), None, "typed or scrolled since");
        clicked((10, 580));
        assert_eq!(take(later(), SCREEN), None, "on another display");
        assert_eq!(take(later(), SCREEN), None, "and not kept for later");
        set_on(false);
    }

    #[test]
    fn the_ring_leaves_the_middle_clear_and_stays_inside() {
        let mut picture = RgbImage::from_pixel(1280, 720, Rgb([7, 7, 7]));
        ring(&mut picture, (0.5, 0.5));
        assert_eq!(picture.get_pixel(640, 360), &Rgb([7, 7, 7]));
        assert_eq!(picture.get_pixel(640 + 11, 360), &Rgb([255, 0, 255]));
        assert_eq!(picture.get_pixel(640 + 13, 360), &Rgb([255, 255, 255]));
        assert_eq!(picture.get_pixel(640 + 16, 360), &Rgb([7, 7, 7]));
        for corner in [(0.0, 0.0), (0.9999, 0.9999), (0.0, 0.9999)] {
            ring(&mut picture, corner);
        }
        ring(&mut RgbImage::new(1, 1), (0.5, 0.5));
    }
}
