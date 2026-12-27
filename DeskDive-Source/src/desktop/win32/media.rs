//! Pauses what is playing, in a browser or a player, as the media keys do. A key only switches
//! between the two, so it could start something that was already paused. This one looks first.

use std::{sync::Mutex, time::Duration};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

use crate::desktop::{DesktopError, Media};

/// What was paused here, by the name of its program. Only this is started again: a page that was
/// paused long ago in another window is not what the user means by "play".
static PAUSED: Mutex<Vec<String>> = Mutex::new(Vec::new());
const LIMIT: Duration = Duration::from_millis(1200);

fn program(session: &Session) -> String {
    session.SourceAppUserModelId().map(|name| name.to_string()).unwrap_or_default()
}

fn work(media: Media, only_ask: bool) -> windows::core::Result<bool> {
    let mut paused = PAUSED.lock().unwrap_or_else(|broken| broken.into_inner());
    let wanted = match media {
        Media::Pause => Status::Playing,
        Media::Play => Status::Paused,
        _ => return super::volume::set(media, only_ask),
    };
    let mut done = false;
    let mut names = Vec::new();
    for session in Manager::RequestAsync()?.join()?.GetSessions()? {
        if session.GetPlaybackInfo()?.PlaybackStatus()? != wanted {
            continue;
        }
        let name = program(&session);
        if media == Media::Play && !paused.contains(&name) {
            continue;
        }
        done |= only_ask
            || match media {
                Media::Pause => session.TryPauseAsync()?.join()?,
                _ => session.TryPlayAsync()?.join()?,
            };
        names.push(name);
    }
    if !only_ask && done {
        *paused = if media == Media::Pause { names } else { Vec::new() };
    }
    Ok(done)
}

pub(super) async fn control(media: Media, only_ask: bool) -> Result<bool, DesktopError> {
    let task = tokio::task::spawn_blocking(move || work(media, only_ask));
    match tokio::time::timeout(LIMIT, task).await {
        Ok(Ok(Ok(done))) => Ok(done),
        Ok(Ok(Err(error))) => Err(DesktopError::Backend(format!("Media control: {error}"))),
        Ok(Err(error)) => Err(DesktopError::Backend(error.to_string())),
        Err(_) => Err(DesktopError::Backend("Media control did not answer".into())),
    }
}

/// Pauses what really plays on this PC and goes on with it.
#[tokio::test]
#[ignore = "needs something that plays"]
async fn what_plays_is_paused_and_goes_on() {
    assert!(control(Media::Pause, true).await.unwrap(), "nothing plays");
    assert!(control(Media::Pause, false).await.unwrap());
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(!control(Media::Pause, true).await.unwrap(), "it still plays");
    assert!(control(Media::Play, false).await.unwrap(), "it does not go on");
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(control(Media::Pause, false).await.unwrap(), "it did not go on");
}
