//! Sets a slider to an exact value. A model that has to do this itself drags back and forth, or
//! counts key presses against a value that the page reports late. Here it clicks the slider and
//! types the value, as into a text field, and the arrow keys are pressed until the slider says so.
use std::{sync::Mutex, time::{Duration, Instant}};

use crate::{
    control::ControlError,
    desktop::{Observation, Primitive, Receipt, aim::{self, Control}, listing},
    models::ModelError,
};

/// The last click: on this slider, or on a place without a name that may be on one.
static LAST: Mutex<Option<(Option<String>, (i32, i32))>> = Mutex::new(None);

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

/// The last click was on this very slider, and nothing was typed or pressed since.
pub(super) fn again(name: Option<&str>) -> bool {
    let label = name.and_then(parse).map(|(_, label)| label.to_owned());
    label.is_some() && last().as_ref().is_some_and(|(before, _)| *before == label)
}

/// The value that is meant, if the last click may have been on a slider.
pub(super) fn wanted(text: &str) -> Option<f64> {
    last().as_ref()?;
    let text = text.trim().trim_end_matches('%').trim_end();
    (text.len() <= 9).then(|| text.replace(',', ".").parse().ok()).flatten().filter(|n: &f64| n.is_finite())
}

/// The slider that was clicked, as it is now.
fn find(controls: &[Control], label: Option<&str>, at: (i32, i32)) -> Option<Slide> {
    // Its handle moves along the line that was clicked.
    let far = |control: &Control| {
        let (x, y) = aim::center(&control.bounds);
        (x - at.0).abs().min((y - at.1).abs())
    };
    let reach = if label.is_some() { 40 } else { 12 };
    controls
        .iter()
        .filter_map(|control| parse(&control.name).map(|(slide, name)| (far(control), slide, name)))
        .filter(|(far, _, name)| *far <= reach && label.is_none_or(|label| label == *name))
        .min_by_key(|(far, ..)| *far)
        .map(|(_, slide, _)| slide)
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

impl super::work::Work {
    async fn slider(&self, before: Option<f64>) -> Result<Option<Slide>, ControlError> {
        let Some((label, at)) = last().clone() else { return Ok(None) };
        let start = Instant::now();
        let look = async {
            let mut same = None;
            loop {
                self.desktop.look_at_controls();
                listing::fresh().await;
                let found = find(&self.desktop.controls(), label.as_deref(), at);
                let settled = found.is_some() && found == same;
                let enough = match before {
                    Some(before) => found.as_ref().is_some_and(|slide| slide.now != before),
                    None => start.elapsed() >= LATE,
                };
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
        let Some(Slide { mut now, least, most }) = self.slider(None).await? else { return Ok(None) };
        if !(least..=most).contains(&wanted) {
            return Ok(Some(Err(format!("Not typed. This slider goes from {least} to {most}, so it cannot be set to {wanted}."))));
        }
        let (mut per, mut done, mut deaf, mut fresh) = (None::<f64>, None, 0, false);
        for _ in 0..12 {
            if let Some(receipt) = done.take_if(|_| there(now, wanted, per)) {
                crate::diary::note(format!("The slider was set to {now} with the arrow keys."));
                return Ok(Some(Ok(receipt)));
            }
            // It may be right already. One step away and back proves that the keys reach it.
            let (right, times) = if now == wanted { (now < most, 1) } else { next(now, wanted, per) };
            for _ in 0..times {
                let chord = vec![if right { "Right" } else { "Left" }.to_owned()];
                done = Some(self.apply(frame, Primitive::Key { chord }).await?);
            }
            let Some(slide) = self.slider(Some(now)).await? else { break };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Rect;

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
        assert_eq!(next(35.0, 70.0, None), (true, 1));
        assert_eq!(next(36.0, 70.0, Some(1.0)), (true, 34));
        assert_eq!(next(80.0, 70.0, Some(5.0)), (false, 2));
        // Some languages have it the other way round.
        assert_eq!(next(80.0, 70.0, Some(-1.0)), (true, 10));
        assert!(there(70.0, 70.0, None) && !there(71.0, 70.0, Some(1.0)) && there(65.0, 63.0, Some(5.0)));
    }
}
