//! Follows a page that moved after the model's picture was taken. Many pages open a section, rest
//! for a moment and then slide it into view. The picture shows the rest, the model aims at it, and
//! by the time of the click something else is at that place.
use std::sync::atomic::{AtomicBool, Ordering};

use image::RgbaImage;

use super::{settle::moved, work::Work, *};
use crate::desktop::{aim, listing::{self, Place}};

/// Half the size of what must be found again: about a button with its text.
const PIECE: (i32, i32) = (60, 16);
/// Half the size of the surroundings, which tell one "EXPAND" from another.
const AROUND: (i32, i32) = (230, 75);
/// A hover colour or a caret is smaller than this share of the screen, a page that slides is not.
pub(super) const SLID: f32 = 0.12;
/// Fewer points than this could be anything.
const FEW: usize = 24;
const RESTING: f32 = 0.02;
const REST: Duration = Duration::from_millis(1000);
const POLL: Duration = Duration::from_millis(60);

/// The last click was not made because its target was gone. A film or an advert that never rests
/// must not keep the model from clicking for good.
static WITHHELD: AtomicBool = AtomicBool::new(false);

pub(super) fn forget() {
    WITHHELD.store(false, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Track {
    Same,
    /// It is this many pixels further down.
    Moved(i32),
    Gone,
}

enum Aim {
    AsPlanned,
    Moved(NormPoint),
    Gone,
}

struct Piece<'a> {
    seen: &'a RgbaImage,
    now: &'a RgbaImage,
    at: (i32, i32),
}

struct Parts {
    back: Vec<(i32, i32)>,
    marks: Vec<(i32, i32)>,
    around: Vec<(i32, i32)>,
}

fn alike(a: &image::Rgba<u8>, b: &image::Rgba<u8>) -> bool {
    (0..3).all(|c| a[c].abs_diff(b[c]) <= 40)
}

impl Piece<'_> {
    fn pixel(image: &RgbaImage, (x, y): (i32, i32)) -> Option<&image::Rgba<u8>> {
        image.get_pixel_checked(u32::try_from(x).ok()?, u32::try_from(y).ok()?)
    }

    fn spots(&self, half: (i32, i32), step: usize) -> impl Iterator<Item = (i32, i32)> + use<> {
        let (x, y) = self.at;
        (y - half.1..=y + half.1)
            .step_by(step)
            .flat_map(move |y| (x - half.0..=x + half.0).step_by(step).map(move |x| (x, y)))
    }

    /// Share of these places that look the same `down` pixels further down.
    fn share(&self, spots: &[(i32, i32)], down: i32) -> f32 {
        if spots.is_empty() {
            return 0.;
        }
        let same = spots.iter().filter(|(x, y)| {
            Self::pixel(self.seen, (*x, *y))
                .zip(Self::pixel(self.now, (*x, y + down)))
                .is_some_and(|(a, b)| alike(a, b))
        });
        same.count() as f32 / spots.len() as f32
    }

    /// Splits the target into its background and what stands out from it. An even area has nothing
    /// that could be recognized elsewhere.
    fn parts(&self) -> Option<Parts> {
        let spots: Vec<_> = self
            .spots(PIECE, 2)
            .filter(|spot| Self::pixel(self.seen, *spot).is_some())
            .collect();
        let mut colours = std::collections::HashMap::<[u8; 3], usize>::new();
        for spot in &spots {
            let p = Self::pixel(self.seen, *spot)?;
            *colours.entry([p[0] / 16, p[1] / 16, p[2] / 16]).or_default() += 1;
        }
        let ground = colours.into_iter().max_by_key(|(colour, n)| (*n, *colour))?.0;
        let ground = image::Rgba([ground[0] * 16 + 8, ground[1] * 16 + 8, ground[2] * 16 + 8, 255]);
        let (back, marks): (Vec<_>, Vec<_>) = spots
            .into_iter()
            .partition(|spot| Self::pixel(self.seen, *spot).is_some_and(|p| alike(p, &ground)));
        // An even background looks the same everywhere, so only what stands out tells tiles apart.
        let around: Vec<_> = self
            .spots(AROUND, 4)
            .filter(|spot| Self::pixel(self.seen, *spot).is_some_and(|p| !alike(p, &ground)))
            .collect();
        (marks.len() >= FEW && around.len() >= FEW).then_some(Parts { back, marks, around })
    }

    fn track(&self) -> Track {
        const FOUND: f32 = 0.8;
        const KNOWN: f32 = 0.75;
        const CLEARER: f32 = 0.06;
        /// Neighbouring lines of the same place are not another place.
        const SAME_PLACE: i32 = 12;
        let Some(Parts { back, marks, around }) = self.parts() else {
            return Track::Same;
        };
        let score = |down| {
            let marks = self.share(&marks, down);
            if marks < FOUND {
                return marks;
            }
            marks.min(if back.is_empty() { 1. } else { self.share(&back, down) })
        };
        // Another tile's equal button may have come to rest at exactly this place.
        let here = score(0) >= FOUND;
        let lost = if here { Track::Same } else { Track::Gone };
        let height = self.now.height() as i32;
        let mut found: Vec<(f32, i32)> = (-self.at.1..height - self.at.1)
            .filter_map(|down| {
                let piece = score(down);
                (piece >= FOUND).then(|| (self.share(&around, down) + piece / 100., down))
            })
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let Some(&(best, down)) = found.first() else {
            return lost;
        };
        let rival = found
            .iter()
            .find(|(_, other)| (other - down).abs() > SAME_PLACE)
            .map_or(0., |(share, _)| *share);
        if best >= KNOWN && best >= rival + CLEARER {
            if down == 0 { Track::Same } else { Track::Moved(down) }
        } else {
            lost
        }
    }
}

impl Work {
    async fn look(&self) -> Result<Observation, ControlError> {
        self.wait(self.desktop.observe_passive(self.capture_request.clone())).await
    }

    /// Where the chosen control is at this moment, in desktop pixels.
    async fn current(&self, id: Option<u64>, name: Option<&str>, planned: (i32, i32)) -> Result<Place, ControlError> {
        let Some(id) = id else {
            return Ok(Place::Unknown);
        };
        self.desktop.look_at_controls();
        self.whereabouts(id, name, planned).await
    }

    /// The same by the reading that was asked for last.
    async fn whereabouts(&self, id: u64, name: Option<&str>, planned: (i32, i32)) -> Result<Place, ControlError> {
        self.wait(async { Ok::<_, ModelError>(listing::whereabouts(id, name, planned).await) }).await
    }

    /// Puts `target` where the click has to go now. The result is why it must not be made. Before
    /// the mouse sets out a look at the picture is enough. Only once it has `arrived` Windows is
    /// asked as well, as that takes time and counts for the click itself.
    pub(super) async fn follow_target(
        &mut self,
        before: &mut Observation,
        target: &mut Target,
        id: &mut Option<u64>,
        arrived: bool,
    ) -> Result<Option<ResultMsg>, ControlError> {
        let Target::Point(point) = *target else {
            return Ok(None);
        };
        match self.follow(before, point, id, arrived).await? {
            Aim::AsPlanned => Ok(None),
            Aim::Moved(there) => {
                if let Some(name) = aim::named(point) {
                    aim::name(there, &name);
                }
                *target = Target::Point(there);
                Ok(None)
            }
            Aim::Gone => {
                crate::desktop::mark::forget();
                Ok(Some(ResultMsg::Failed(
                    "Clicked nothing: the page moved after your picture, and what you aimed at is no longer in sight. Look at the new picture and choose again.".into(),
                )))
            }
        }
    }

    /// Where the click has to go now. `before` is the newest known picture and is replaced when the
    /// page moved.
    async fn follow(
        &mut self,
        before: &mut Observation,
        point: NormPoint,
        id: &mut Option<u64>,
        arrived: bool,
    ) -> Result<Aim, ControlError> {
        /// Rounding, not movement.
        const HERE: i32 = 3;
        if self.settle.is_none() {
            return Ok(Aim::AsPlanned);
        }
        let seen = self.planned_on.take().unwrap_or_else(|| before.clone());
        // Windows reads the names while the picture is taken.
        if arrived && id.is_some() {
            self.desktop.look_at_controls();
        }
        let mut now = self.look().await?;
        self.looks.push(now.clone());
        let frames = |o: &Observation| (o.frame.dimensions(), (o.bounds.width, o.bounds.height));
        if now.bounds != seen.bounds || frames(&now) != frames(&seen) || frames(&now).0 != frames(&now).1 {
            return Ok(Aim::AsPlanned);
        }
        let (x, y) = point.to_pixel(seen.bounds)?;
        // A step of a group may aim at what an earlier step was to bring up. Its place was a guess,
        // its name was not.
        if id.is_none()
            && listing::on()
            && seen.observation_id != before.observation_id
            && let Some(name) = aim::named(point)
        {
            self.desktop.look_at_controls();
            let found = self.wait(async { Ok::<_, ModelError>(listing::only(&name).await) }).await?;
            *id = found.map(|(id, _)| id);
        }
        if seen.observation_id != before.observation_id
            && let Some(name) = aim::named(point)
            && aim::only(&name, &self.desktop.controls()).is_some_and(|c| aim::contains(&c.bounds, (x, y)))
        {
            return Ok(Aim::AsPlanned);
        }
        let at = (x - seen.bounds.x, y - seen.bounds.y);
        let track = |seen: &Observation, now: &Observation| {
            Piece { seen: &seen.frame, now: &now.frame, at }.track()
        };
        let elsewhere = |place: Place| match place {
            Place::At(to) if (to.0 - x).abs() > HERE || (to.1 - y).abs() > HERE => Some(to),
            _ => None,
        };
        let id = *id;
        let name = aim::named(point);
        let name = name.as_deref();
        let slid = moved(&seen, &now) >= SLID;
        // Browsers tell Windows about a scroll a moment late, so the list can be older than its
        // picture. By now it is right.
        if !slid && arrived && let Some(id) = id && let Some(to) = elsewhere(self.whereabouts(id, name, (x, y)).await?) {
            WITHHELD.store(false, Ordering::Relaxed);
            crate::diary::note("The chosen control is not where the list said. The click goes to its place now.");
            return Ok(Aim::Moved(NormPoint::from_pixel(before.bounds, to.0, to.1)?));
        }
        if !slid || (id.is_none() && track(&seen, &now) == Track::Same) {
            WITHHELD.store(false, Ordering::Relaxed);
            return Ok(Aim::AsPlanned);
        }
        let started = Instant::now();
        while started.elapsed() < REST {
            self.wait(async {
                tokio::time::sleep(POLL).await;
                Ok::<_, ModelError>(())
            })
            .await?;
            let next = self.look().await?;
            let still = moved(&now, &next) < RESTING;
            now = next;
            if still {
                break;
            }
        }
        let fresh = self.capture(self.capture_request.clone()).await?;
        let mut track = track(&seen, &fresh);
        let place = self.current(id, name, (x, y)).await?;
        if let Some(to) = elsewhere(place) {
            WITHHELD.store(false, Ordering::Relaxed);
            *before = fresh;
            crate::diary::note("The page moved after the AI's picture. The click goes to where the chosen control is now.");
            return Ok(Aim::Moved(NormPoint::from_pixel(before.bounds, to.0, to.1)?));
        }
        // Windows still names it at this place, whatever the picture looks like there now.
        if place == Place::Taken {
            *before = fresh;
            crate::diary::note("The page changed after the AI's picture. What it chose is gone and something else is in its place. Not clicked.");
            return Ok(Aim::Gone);
        }
        if track == Track::Gone && matches!(place, Place::At(_)) {
            track = Track::Same;
        }
        if track == Track::Gone && WITHHELD.swap(true, Ordering::Relaxed) {
            WITHHELD.store(false, Ordering::Relaxed);
            *before = fresh;
            return Ok(Aim::AsPlanned);
        }
        *before = fresh;
        Ok(match track {
            Track::Same => Aim::AsPlanned,
            Track::Moved(down) => {
                WITHHELD.store(false, Ordering::Relaxed);
                crate::diary::note(format!(
                    "The page moved after the AI's picture. The click follows it by {down} pixels."
                ));
                Aim::Moved(NormPoint::from_pixel(before.bounds, x, y + down)?)
            }
            Track::Gone => {
                crate::diary::note("The page moved after the AI's picture and its target is gone. Not clicked.");
                Aim::Gone
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    const SIZE: (u32, u32) = (900, 800);

    /// A page with tiles that all end in the same button, moved down by `down`.
    fn page(down: i32, tiles: &[(i32, u8)]) -> RgbaImage {
        let mut page = RgbaImage::from_pixel(SIZE.0, SIZE.1, Rgba([240, 240, 240, 255]));
        let mut mark = |x: i32, y: i32, w: i32, h: i32, colour: [u8; 3]| {
            for (x, y) in (x..x + w).flat_map(|x| (y..y + h).map(move |y| (x, y))) {
                if (0..SIZE.0 as i32).contains(&x) && (0..SIZE.1 as i32).contains(&y) {
                    page.put_pixel(x as u32, y as u32, Rgba([colour[0], colour[1], colour[2], 255]));
                }
            }
        };
        for &(top, title) in tiles {
            let top = top + down;
            // The title differs from tile to tile, the button does not.
            for bit in 0..8 {
                if title >> bit & 1 == 1 {
                    mark(290 + bit * 24, top, 16, 22, [40, 70, 30]);
                }
            }
            for letter in 0..6 {
                mark(410 + letter * 14, top + 50, 5, 14, [230, 130, 40]);
                mark(410 + letter * 14, top + 50, 10, 4, [230, 130, 40]);
            }
        }
        page
    }

    fn track(seen: &RgbaImage, now: &RgbaImage, at: (i32, i32)) -> Track {
        Piece { seen, now, at }.track()
    }

    #[test]
    fn a_click_follows_its_own_button_among_equal_ones() {
        let tiles = [(100, 0b1011_0010), (350, 0b0110_1101), (600, 0b1101_1001)];
        let seen = page(0, &tiles);
        let at = (452, 407);
        assert_eq!(track(&seen, &seen, at), Track::Same);
        assert_eq!(track(&seen, &page(-250, &tiles), at), Track::Moved(-250));
        assert_eq!(track(&seen, &page(130, &tiles), at), Track::Moved(130));
        assert_eq!(track(&seen, &page(-480, &tiles), at), Track::Gone, "it left the screen");
        // An even area cannot be recognized, and nothing is known about it.
        assert_eq!(track(&seen, &page(-250, &tiles), (100, 300)), Track::Same);
    }

    #[test]
    fn two_places_that_look_alike_are_not_guessed() {
        let seen = page(0, &[(350, 0b0110_1101)]);
        let now = page(0, &[(100, 0b0110_1101), (600, 0b0110_1101)]);
        assert_eq!(track(&seen, &now, (452, 407)), Track::Gone);
    }

    #[test]
    fn a_new_colour_under_the_pointer_is_not_a_move() {
        // The button is only lit up. There is no other one, so it counts as gone, but `follow` never
        // asks while less than a slide changed.
        let seen = page(0, &[(350, 0b0110_1101)]);
        let mut now = seen.clone();
        for (x, y) in (400..510).flat_map(|x| (390..425).map(move |y| (x, y))) {
            now.put_pixel(x, y, Rgba([20, 20, 20, 255]));
        }
        assert_eq!(track(&seen, &now, (452, 407)), Track::Gone);
    }

    /// Two saved pictures and a point from a real run:
    /// `DESKPILOT_TRY_FOLLOW="seen.jpg|now.jpg|0.75|0.807"`.
    #[test]
    #[ignore = "needs pictures from a run"]
    fn follows_a_real_page() {
        for task in std::env::var("DESKPILOT_TRY_FOLLOW").unwrap().split(';') {
            let parts: Vec<_> = task.split('|').collect();
            let open = |path: &str| image::open(path).unwrap().to_rgba8();
            let (seen, now) = (open(parts[0]), open(parts[1]));
            let part = |i: usize, size: u32| (parts[i].parse::<f64>().unwrap() * f64::from(size)) as i32;
            let at = (part(2, seen.width()), part(3, seen.height()));
            let started = std::time::Instant::now();
            let track = track(&seen, &now, at);
            eprintln!("{at:?} -> {track:?} in {:?}", started.elapsed());
        }
    }
}
