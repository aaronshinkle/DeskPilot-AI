//! Sets a slider to an exact value. A model that has to do this itself drags back and forth, or
//! counts key presses against a value that the page reports late. Here it clicks the slider and
//! types the value, as into a text field, and the arrow keys are pressed until the slider says so.
use std::{sync::Mutex, time::{Duration, Instant}};

use crate::{
    control::ControlError,
    desktop::{Observation, Primitive, Receipt, Rect, aim::{self, Control}, listing},
    models::ModelError,
};

/// The last click: on this slider, or on a place without a name that may be on one.
static LAST: Mutex<Option<(Option<String>, (i32, i32))>> = Mutex::new(None);

/// Another control has the keyboard, so the arrow keys would do something else.
const ELSEWHERE: &str = "Not typed: this slider did not take the keyboard, so nothing was changed. Drag its handle to the wanted place, or look for a field beside it.";
/// So many keys at once, then it is asked whether they still go to this slider.
const BURST: usize = 20;
/// A page tells a new value some time after it shows it.
const LATE: Duration = Duration::from_millis(250);
const PATIENCE: Duration = Duration::from_millis(1000);
const MOST_KEYS: f64 = 400.0;

#[derive(Clone, Debug, PartialEq)]
struct Slide {
    now: f64,
    least: f64,
    most: f64,
}

/// What it is called without any number in it: "Volume 35%" is "Volume 36%" after one key.
fn plain(label: &str) -> String {
    label.chars().filter(|c| c.is_alphabetic()).collect()
}

/// "slider at 35 (0 to 100): Volume" and what it is called.
fn parse(name: &str) -> Option<(Slide, &str)> {
    let (now, rest) = name.strip_prefix(listing::SLIDER)?.split_once(" (")?;
    let (least, rest) = rest.split_once(" to ")?;
    let (most, label) = rest.split_once(')')?;
    Some((Slide { now: now.parse().ok()?, least: least.parse().ok()?, most: most.parse().ok()? }, label.trim_start_matches(": ")))
}

fn last() -> std::sync::MutexGuard<'static, Option<(Option<String>, (i32, i32))>> {
    LAST.lock().unwrap_or_else(|p| p.into_inner())
}

/// After a click. Anything that has another name is no slider.
pub(super) fn clicked(name: Option<&str>, at: (i32, i32), single: bool) {
    *last() = match name {
        _ if !single => None,
        Some(name) => parse(name).map(|(_, label)| (Some(label.to_owned()), at)),
        None => Some((None, at)),
    };
}

pub(super) fn forget() {
    *last() = None;
}

pub(super) fn is(name: Option<&str>) -> bool {
    name.is_some_and(|name| name.starts_with(listing::SLIDER))
}

/// What to add when the user did not name this slider.
pub(super) fn unasked(name: Option<&str>) -> String {
    name.and_then(parse).and_then(|(_, label)| crate::desktop::kin::unasked(label)).unwrap_or_default()
}

/// Why a value that was planned together with the click must wait: the user did not name the slider.
/// `group`: it was. Otherwise the model has read about that before it typed the value.
pub(super) fn unread(group: bool) -> Option<String> {
    let label = last().as_ref()?.0.clone()?;
    if !group {
        crate::desktop::kin::meant(&label);
        return None;
    }
    crate::desktop::kin::unread(&label)
}

/// The last click was on this very slider, and nothing was typed or pressed since.
pub(super) fn again(name: Option<&str>) -> bool {
    let label = name.and_then(parse).map(|(_, label)| label.to_owned());
    label.is_some_and(|label| last().as_ref().is_some_and(|(before, _)| before.as_deref().map(plain) == Some(plain(&label))))
}

/// The value that is meant, if the last click may have been on a slider.
pub(super) fn wanted(text: &str) -> Option<f64> {
    last().as_ref()?;
    let text = text.trim().trim_end_matches('%').trim_end();
    (text.len() <= 9).then(|| text.replace(',', ".").parse().ok()).flatten().filter(|n: &f64| n.is_finite())
}

/// The slider that was clicked, as it is now.
fn find(controls: &[Control], label: Option<&str>, at: (i32, i32)) -> Option<Slide> {
    // Its handle moves along the line that was clicked. Another slider may stand right above or
    // below it, with its handle at the same place: the nearer one is meant.
    let far = |control: &Control| {
        let (x, y) = aim::center(&control.bounds);
        let (x, y) = ((x - at.0).abs(), (y - at.1).abs());
        (x.min(y), x + y)
    };
    let reach = if label.is_some() { 40 } else { 12 };
    controls
        .iter()
        .filter_map(|control| parse(&control.name).map(|(slide, name)| (far(control), slide, name)))
        .filter(|(far, _, name)| far.0 <= reach && label.is_none_or(|label| plain(label) == plain(name)))
        .min_by_key(|(far, ..)| *far)
        .map(|(_, slide, _)| slide)
}

/// The click was on this slider, or on its handle.
fn on(place: &Rect, at: (i32, i32)) -> bool {
    const NEAR: i32 = 12;
    let (right, bottom) = (place.x + place.width as i32, place.y + place.height as i32);
    (place.x - NEAR..=right + NEAR).contains(&at.0) && (place.y - NEAR..=bottom + NEAR).contains(&at.1)
}

/// Which way and how often: `per` is what one press of Right adds, once that is known.
fn next(now: f64, wanted: f64, per: Option<f64>) -> (bool, usize) {
    match per {
        Some(per) => (((wanted - now) / per) > 0.0, ((wanted - now) / per).abs().round().clamp(1.0, MOST_KEYS) as usize),
        None => (wanted > now, 1),
    }
}

/// No step of this slider comes nearer.
fn there(now: f64, wanted: f64, per: Option<f64>) -> bool {
    let missing = (wanted - now).abs();
    missing < 1e-6 || per.is_some_and(|per| missing <= per.abs() / 2.0)
}

/// The slider that has the keyboard: which one it is, its least and its most.
type Held = (u64, f64, f64);

impl super::work::Work {
    /// What the arrow keys go to, if it is still this slider.
    async fn held(&self, (id, least, most): Held) -> Option<Slide> {
        let (_, [now, low, high], other) = self.desktop.slider_in_use().await?;
        ((other, low, high) == (id, least, most)).then_some(Slide { now, least, most })
    }

    /// The slider that was clicked, as long as it has the keyboard, so that every arrow key goes to it
    /// and to no other. `held` says which one it is. `before`: wait until it has another value.
    async fn slider(&self, before: Option<f64>, held: &mut Option<Held>) -> Result<Option<Slide>, ControlError> {
        let Some((_, at)) = last().clone() else { return Ok(None) };
        let start = Instant::now();
        let look = async {
            let mut same = None;
            loop {
                let found = match *held {
                    Some(held) => self.held(held).await,
                    None => {
                        let slider = self.desktop.slider_in_use().await.filter(|(place, ..)| on(place, at));
                        *held = slider.map(|(_, [_, least, most], id)| (id, least, most));
                        slider.map(|(_, [now, least, most], _)| Slide { now, least, most })
                    }
                };
                let settled = found.is_some() && found == same;
                let enough = before.is_none_or(|before| found.as_ref().is_some_and(|slide| slide.now != before));
                if settled && enough || start.elapsed() >= PATIENCE || found.is_none() && start.elapsed() >= LATE {
                    return Ok::<_, ModelError>(found);
                }
                same = found;
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        };
        self.wait(look).await
    }

    /// None: there is no slider, so the text is typed as usual. Err: what to tell the model.
    pub(super) async fn slide(&mut self, frame: &Observation, wanted: f64) -> Result<Option<Result<Receipt, String>>, ControlError> {
        let mut held = None;
        let Some(Slide { mut now, least, most }) = self.slider(None, &mut held).await? else {
            let Some((Some(label), at)) = last().clone() else { return Ok(None) };
            self.wait(async {
                self.desktop.look_at_controls();
                listing::fresh().await;
                Ok::<_, ModelError>(())
            })
            .await?;
            if find(&self.desktop.controls(), Some(&label), at).is_none() {
                return Ok(None);
            }
            crate::diary::note("The slider that was clicked does not have the keyboard. No arrow keys.");
            return Ok(Some(Err(ELSEWHERE.into())));
        };
        let Some(slider) = held else { return Ok(None) };
        if !(least..=most).contains(&wanted) {
            return Ok(Some(Err(format!("Not typed. This slider goes from {least} to {most}, so it cannot be set to {wanted}."))));
        }
        let (mut per, mut done, mut deaf, mut fresh) = (None::<f64>, None, 0, false);
        if there(now, wanted, None) {
            // The click may have moved it just now, and the page has not said so yet.
            self.wait(async { Ok::<_, ModelError>(tokio::time::sleep(LATE).await) }).await?;
            now = self.held(slider).await.map_or(now, |slide| slide.now);
        }
        if there(now, wanted, None) {
            // Moving it away and back would apply it twice.
            crate::diary::note(format!("The slider is at {now} already."));
            let now = tokio::time::Instant::now();
            return Ok(Some(Ok(Receipt { observation_id: frame.observation_id, started_at: now, completed_at: now })));
        }
        for _ in 0..12 {
            if let Some(receipt) = done.take_if(|_| there(now, wanted, per)) {
                crate::diary::note(format!("The slider was set to {now} with the arrow keys."));
                return Ok(Some(Ok(receipt)));
            }
            // It may be right already. One step away and back proves that the keys reach it.
            let (right, times) = if now == wanted { (now < most, 1) } else { next(now, wanted, per) };
            for i in 0..times {
                // Windows may be busy once.
                if i > 0 && i % BURST == 0 && self.held(slider).await.is_none() && self.held(slider).await.is_none() {
                    return Ok(Some(Err(lost(wanted))));
                }
                let chord = vec![if right { "Right" } else { "Left" }.to_owned()];
                done = Some(self.apply(frame, Primitive::Key { chord }).await?);
            }
            let Some(slide) = self.slider(Some(now), &mut held).await? else { return Ok(Some(Err(lost(wanted)))) };
            if slide.now == now {
                deaf += 1;
                if deaf == 2 {
                    break;
                }
            } else {
                let each = (slide.now - now) / times as f64 * if right { 1.0 } else { -1.0 };
                let ended = slide.now == least || slide.now == most;
                per = match per {
                    // The value before the first key can be an old one: the click may have moved the
                    // slider, and the page has not said so yet.
                    None => (times == 1 && fresh).then_some(each),
                    // Another step than expected: measured again.
                    Some(per) => (ended || (each - per).abs() < per.abs() / 10.0).then_some(per),
                };
                fresh = true;
            }
            now = slide.now;
        }
        crate::diary::note(format!("The slider could not be set to {wanted}. It is at {now}."));
        Ok(Some(Err(format!("The slider is at {now}, not at {wanted}: the arrow keys did not bring it there. Click its track near the wanted place instead, or look for a field beside it."))))
    }
}

fn lost(wanted: f64) -> String {
    crate::diary::note("The slider lost the keyboard. No more arrow keys.");
    format!("Stopped: something else has the keyboard now, so the slider may not be at {wanted}. Look at its value and click it again if needed.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slider_is_found_again_and_the_keys_are_counted() {
        let slider = |name: &str, x, y| Control { name: name.into(), bounds: Rect { x, y, width: 20, height: 20 }, text: false, opens: false, tick: false };
        let all = [slider("slider at 35 (0 to 100): Volume", 400, 200), slider("slider at -2.5 (-10 to 10)", 700, 300), slider("Volume", 100, 200)];
        let volume = Slide { now: 35.0, least: 0.0, most: 100.0 };
        // Its handle has moved since the click.
        assert_eq!(find(&all, Some("Volume"), (610, 212)), Some(volume.clone()));
        assert_eq!(find(&all, None, (610, 212)), Some(volume));
        assert_eq!(find(&all, Some("Brightness"), (610, 212)), None);
        assert_eq!(find(&all, None, (610, 250)), None);
        assert_eq!(find(&all, Some(""), (500, 310)).unwrap().now, -2.5);
        // On 2026-12-27 a slider was called by the number beside it, and lost after every key.
        let two = [slider("slider at 0 (0 to 100): Contrast 0", 400, 260), slider("slider at 36 (0 to 100): Volume 36%", 404, 200)];
        assert_eq!(find(&two, Some("Volume 35%"), (410, 210)).unwrap().now, 36.0);
        assert_eq!(find(&two, None, (410, 210)).unwrap().now, 36.0);
        assert!(on(&two[1].bounds, (410, 210)) && !on(&two[0].bounds, (410, 210)));
        assert_eq!(next(35.0, 70.0, None), (true, 1));
        assert_eq!(next(36.0, 70.0, Some(1.0)), (true, 34));
        assert_eq!(next(80.0, 70.0, Some(5.0)), (false, 2));
        // Some languages have it the other way round.
        assert_eq!(next(80.0, 70.0, Some(-1.0)), (true, 10));
        assert!(there(70.0, 70.0, None) && !there(71.0, 70.0, Some(1.0)) && there(65.0, 63.0, Some(5.0)));
    }
}
