//! The last look before the mouse button goes down, or lets go of what it holds. The page may have
//! changed since the step was judged, also through the hover itself. A button that buys, pays,
//! sends or deletes is then not pressed: the model is told, and its next try asks the user.
use std::{future::Future, sync::Mutex, time::Duration};

use tokio::time::Instant;

use super::{DesktopError, aim::Control, driver::Driver, sight::{Sight, Thing}};

/// How long a refusal is remembered, so that the next try gets its card also when the list of
/// controls does not know that button.
const REMEMBERED: Duration = Duration::from_secs(60);
/// For a program to notice that the mouse is somewhere else before the button is let go.
const NOTICED: Duration = Duration::from_millis(40);

tokio::task_local! {
    /// The user approved this step. Inside is what was there when the question was put together,
    /// one for each end of a drag. Anything final that has another name or place, or had no name
    /// then, needs its own question.
    static APPROVED: Vec<Thing>;
    /// The model chose this control once more after a click on it did nothing.
    static AGAIN: ();
}

static CAUGHT: Mutex<Option<(Instant, Control)>> = Mutex::new(None);
/// What the newest question is about.
struct Question {
    /// The number of its picture.
    picture: u64,
    things: Vec<Thing>,
    /// The page as the user saw it with the question.
    page: Option<Sight>,
}

static ASKED: Mutex<Option<Question>> = Mutex::new(None);

fn question() -> std::sync::MutexGuard<'static, Option<Question>> {
    ASKED.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn caught() -> std::sync::MutexGuard<'static, Option<(Instant, Control)>> {
    CAUGHT.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Before the card is shown: what the step presses, holds or drops something on, and the page.
pub(crate) fn asked(picture: u64, things: Vec<Thing>, page: Option<Sight>) {
    *question() = Some(Question { picture, things, page });
}

/// What the approval for this picture covers.
pub(crate) fn approved(picture: u64) -> Vec<Thing> {
    question().as_ref().filter(|asked| asked.picture == picture).map(|asked| asked.things.clone()).unwrap_or_default()
}

/// The page that belonged to the question about this picture.
pub(crate) fn page(picture: u64) -> Option<Sight> {
    question().as_ref().filter(|asked| asked.picture == picture)?.page.clone()
}

/// After the user said yes: the same things as they are now. A page may have built them anew. False:
/// something that needs the user is not there any more.
pub(crate) fn renew(picture: u64, now: &[Thing]) -> bool {
    let mut question = question();
    let Some(asked) = question.as_mut().filter(|asked| asked.picture == picture) else { return true };
    asked.things.iter_mut().all(|thing| match now.iter().find(|now| thing.stays(now)) {
        Some(now) => {
            thing.id = now.id;
            true
        }
        None => !thing.is_final,
    })
}

/// Carries a step out. `approved`: the user has seen a card for it, about these things.
pub(crate) async fn step<T>(approved: Option<Vec<Thing>>, step: impl Future<Output = T>) -> T {
    match approved {
        Some(things) => APPROVED.scope(things, step).await,
        None => step.await,
    }
}

/// Carries out a click on a control that did not react to the mouse.
pub(crate) async fn again<T>(once_more: bool, step: impl Future<Output = T>) -> T {
    if once_more { AGAIN.scope((), step).await } else { step.await }
}

pub(super) fn is_again() -> bool {
    AGAIN.try_with(|()| ()).is_ok()
}

pub(crate) fn forget() {
    *caught() = None;
}

/// What was refused at this point a moment ago.
pub(crate) fn refused_thing(point: (i32, i32)) -> Option<Thing> {
    caught()
        .as_ref()
        .filter(|(at, control)| at.elapsed() < REMEMBERED && super::aim::contains(&control.bounds, point))
        .map(|(_, control)| Thing::of(control, 0))
}

/// Whether something was refused at this point a moment ago.
pub(crate) fn refused(point: (i32, i32)) -> bool {
    refused_thing(point).is_some()
}

/// Whether the button may be pressed or let go at `point` in this step.
pub(super) async fn check(driver: &impl Driver, point: (i32, i32)) -> Result<(), DesktopError> {
    let agreed = APPROVED.try_with(|things| things.iter().find(|thing| super::aim::contains(&thing.place, point)).cloned());
    if let Some(agreed) = agreed.ok().flatten() {
        // Windows may be busy for a moment. A list that was read earlier is no answer here.
        let mut there = driver.thing(point).await;
        if there.is_none() {
            there = driver.thing(point).await;
        }
        let same = there.as_ref().is_some_and(|there| agreed.is(there));
        if same || !agreed.is_final && !there.as_ref().is_some_and(|there| there.is_final) {
            return Ok(());
        }
        crate::diary::note("This is not the button that you confirmed any more. Not pressed.");
        let Thing { name, place, .. } = there.unwrap_or(agreed);
        return Err(withheld(Control { name, bounds: place, text: false, opens: false, tick: false }));
    }
    match driver.under(point).await {
        Some(control) if control.is_final() => {
            crate::diary::note("A button that needs your confirmation was under the mouse at the last moment. Not pressed.");
            Err(withheld(control))
        }
        _ => Ok(()),
    }
}

fn withheld(control: Control) -> DesktopError {
    let name = control.name.chars().take(60).collect();
    *caught() = Some((Instant::now(), control));
    DesktopError::Withheld(name)
}

/// Right before Delete or Backspace alone goes down. The keyboard may have left the text box since
/// that was allowed, and with Shift or Ctrl, which the user may be holding, the key does more.
pub(super) async fn rubbing(driver: &impl Driver, chord: &[String]) -> Result<(), DesktopError> {
    /// For the user to let go.
    const LET_GO: Duration = Duration::from_millis(1500);
    let [key] = chord else { return Ok(()) };
    if !["backspace", "delete", "del"].iter().any(|one| key.eq_ignore_ascii_case(one)) {
        return Ok(());
    }
    let start = Instant::now();
    while driver.modifier_held() {
        if start.elapsed() >= LET_GO {
            crate::diary::note("Shift, Ctrl, Alt or the Windows key is held down on the keyboard. The key was not pressed.");
            return Err(DesktopError::KeyWithheld(format!("Not done: the user is holding Shift, Ctrl, Alt or the Windows key, and {key} would do something else with it. Nothing was pressed. Try it again.")));
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    if APPROVED.try_with(|_| ()).is_err() && !driver.still_in_text_box().await {
        crate::diary::note("The keyboard left the text box at the last moment. The key was not pressed.");
        return Err(DesktopError::KeyWithheld(format!("Not done: the keyboard is no longer in the text field, and {key} could delete something else there. Nothing was pressed. Click into the field again if you want to take text away.")));
    }
    Ok(())
}

/// Before a button is let go that no step asked to let go here: what it holds must not fall on
/// Delete. It goes back to where it was taken.
pub(super) async fn retreat(driver: &impl Driver) {
    let Some((x, y)) = where_held(driver) else { return };
    if driver.under((x, y)).await.is_some_and(|control| control.is_final()) {
        back(driver).await;
    }
}

pub(super) async fn back(driver: &impl Driver) {
    if let Some((x, y)) = driver.core().taken()
        && driver.move_to(x, y).is_ok()
    {
        crate::diary::note("What the mouse held was brought back to where it was taken.");
        tokio::time::sleep(NOTICED).await;
    }
}

/// The same for Stop and for errors, which cannot wait for an answer from Windows.
pub(super) fn retreat_now(driver: &impl Driver) {
    if let Some(at) = where_held(driver)
        && super::aim::on_top(at, &driver.controls()).is_some_and(|control| control.is_final())
        && let Some((x, y)) = driver.core().taken()
    {
        let _ = driver.move_to(x, y);
    }
}

fn where_held(driver: &impl Driver) -> Option<(i32, i32)> {
    driver.core().taken()?;
    let (x, y, ..) = driver.pointer().ok()??;
    Some((x, y))
}
