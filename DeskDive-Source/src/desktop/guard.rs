//! The last look before the mouse button goes down, or lets go of what it holds. The page may have
//! changed since the step was judged, also through the hover itself. A button that buys, pays,
//! sends or deletes is then not pressed: the model is told, and its next try asks the user.
use std::{future::Future, sync::Mutex, time::Duration};

use tokio::time::Instant;

use super::{DesktopError, aim::Control, driver::Driver};

/// How long a refusal is remembered, so that the next try gets its card also when the list of
/// controls does not know that button.
const REMEMBERED: Duration = Duration::from_secs(60);
/// For a program to notice that the mouse is somewhere else before the button is let go.
const NOTICED: Duration = Duration::from_millis(40);

tokio::task_local! {
    /// The user approved this step. Inside is the name of what was there then, if Windows told it.
    static APPROVED: Option<String>;
    /// The model chose this control once more after a click on it did nothing.
    static AGAIN: ();
}

static CAUGHT: Mutex<Option<(Instant, Control)>> = Mutex::new(None);

fn caught() -> std::sync::MutexGuard<'static, Option<(Instant, Control)>> {
    CAUGHT.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Carries a step out. `approved`: the user has seen a card for it.
pub(crate) async fn step<T>(approved: Option<Option<String>>, step: impl Future<Output = T>) -> T {
    match approved {
        Some(name) => APPROVED.scope(name, step).await,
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

/// Whether something was refused at this point a moment ago.
pub(crate) fn refused(point: (i32, i32)) -> bool {
    caught()
        .as_ref()
        .is_some_and(|(at, control)| at.elapsed() < REMEMBERED && super::aim::contains(&control.bounds, point))
}

fn may(control: &Control) -> bool {
    !control.is_final()
        || APPROVED
            .try_with(|name| name.as_ref().is_none_or(|name| *name == control.name))
            .unwrap_or(false)
}

/// Whether the button may be pressed or let go at `point` in this step.
pub(super) async fn check(driver: &impl Driver, point: (i32, i32)) -> Result<(), DesktopError> {
    match driver.under(point).await {
        Some(control) if !may(&control) => {
            crate::diary::note("A button that needs your confirmation was under the mouse at the last moment. Not pressed.");
            let name = control.name.chars().take(60).collect();
            *caught() = Some((Instant::now(), control));
            Err(DesktopError::Withheld(name))
        }
        _ => Ok(()),
    }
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
