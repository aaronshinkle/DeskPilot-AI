//! Steps that are repeated on purpose.
#[path = "control_support.rs"]
#[allow(dead_code)]
mod support;

use std::{sync::Arc, time::Duration};

use deskdive::{
    control::*,
    desktop::{Observation, Rect, WindowInfo},
    models::{BrainEvent, BrainInput},
};
use image::{Rgba, RgbaImage};
use support::*;
use tokio::time::{Instant, timeout};

/// What watches for movement belongs to the whole program, so one test at a time.
static ALONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn soon(what: &str, done: impl Fn() -> bool) {
    timeout(Duration::from_secs(8), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what}"));
}

fn screen() -> Observation {
    let bounds = Rect { x: -20, y: 10, width: 1000, height: 800 };
    Observation {
        observation_id: 0,
        captured_at: Instant::now(),
        bounds,
        frame: Arc::new(RgbaImage::from_pixel(1000, 800, Rgba([30, 60, 90, 255]))),
        monitors: vec![],
        active_window: Some(WindowInfo {
            editable: None,
            id: "1".into(),
            title: "Program Manager".into(),
            app: Some("Explorer".into()),
            bounds: Some(bounds),
        }),
        pointer: None,
    }
}

async fn send(io: &Harness, control: &ControlHandle, update: Update) {
    let status = control.status().await.unwrap();
    let (_, brain) = io.brains.lock().unwrap().last().unwrap().clone();
    brain
        .unbounded_send(BrainEvent::Update { envelope: envelope(&status), update })
        .unwrap();
}

/// Twelve presses of the arrow key that each move a slider are fine. Eight that do nothing pause.
#[tokio::test]
async fn a_key_may_be_repeated_as_long_as_it_does_something() {
    let _alone = ALONE.lock().await;
    for (moves, chances) in [(true, 0), (false, 0), (false, 1)] {
        let io = Arc::new(Harness::default());
        *io.page.lock().unwrap() = Some(screen());
        let config = ControlConfig { settle: true, pause_on_repeat: true, limits: [0, 8, 0, 0], chances, ..config() };
        let control = io.start_with_config(config).await;
        control.command("set the volume".into()).await.unwrap();
        soon("asked the brain", || io.brain_inputs.lock().unwrap().len() >= 2).await;
        let results = || io.brain_inputs.lock().unwrap().iter().filter(|i| matches!(i, BrainInput::ToolResult { .. })).count();
        let mut pressed = 0;
        for n in 1..=12 {
            send(&io, &control, Update::Ready(Action::Key { chord: vec!["ArrowRight".into()] })).await;
            if !moves && n == 8 {
                if chances > 0 {
                    // The eighth is not done, and the task goes on.
                    soon("answered", || results() == n).await;
                }
                break;
            }
            soon("pressed", || io.applied.lock().unwrap().len() == n).await;
            if moves {
                let mut page = screen();
                let mut frame = (*page.frame).clone();
                for (x, y) in (0..24).flat_map(|x| (0..24).map(move |y| (x, y))) {
                    frame.put_pixel(300 + 30 * n as u32 + x, 400 + y, Rgba([255, 255, 255, 255]));
                }
                page.frame = Arc::new(frame);
                *io.page.lock().unwrap() = Some(page);
            }
            soon("answered", || results() == n).await;
            pressed = n;
        }
        assert_eq!(pressed, if moves { 12 } else { 7 });
        if chances > 0 {
            assert_ne!(control.status().await.unwrap().state, SessionState::Paused);
        } else if !moves {
            timeout(Duration::from_secs(8), async {
                while control.status().await.unwrap().state != SessionState::Paused {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .expect("paused");
        }
        assert_eq!(io.applied.lock().unwrap().len(), pressed);
        control.stop().await.unwrap();
    }
}

/// While the model waits, something keeps looking for movement. The picture that the model answers must
/// still be known when it has thought for a while.
#[tokio::test]
async fn looking_for_movement_does_not_push_out_the_picture_of_the_model() {
    let _alone = ALONE.lock().await;
    use std::sync::atomic::Ordering;
    let io = Arc::new(Harness::default());
    *io.page.lock().unwrap() = Some(screen());
    io.remembers.store(true, Ordering::Relaxed);
    let control = io.start_with_config(ControlConfig { settle: true, ..config() }).await;
    control.command("play the game".into()).await.unwrap();
    soon("asked the brain", || io.brain_inputs.lock().unwrap().len() >= 2).await;
    let results = || io.brain_inputs.lock().unwrap().iter().filter(|i| matches!(i, BrainInput::ToolResult { .. })).count();
    send(&io, &control, Update::Ready(Action::Wait(Duration::from_millis(200)))).await;
    soon("waited", || results() == 1).await;
    soon("looked often", || io.looks.load(Ordering::Relaxed) > 20).await;
    let key = || Update::Ready(Action::Key { chord: vec!["ArrowRight".into()] });
    send(&io, &control, key()).await;
    soon("pressed", || io.applied.lock().unwrap().len() == 1).await;
    soon("answered", || results() == 2).await;

    // A picture that is not known any more costs one step, not all that follow.
    io.forgets.store(true, Ordering::Relaxed);
    send(&io, &control, key()).await;
    soon("refused", || results() == 3).await;
    assert_eq!(io.applied.lock().unwrap().len(), 1);
    let pictures = || {
        let ids = io.brain_inputs.lock().unwrap().iter().filter_map(|i| match i {
            BrainInput::Observation { observation, .. } => Some(observation.observation_id),
            _ => None,
        }).collect::<Vec<_>>();
        (ids[ids.len() - 2], ids[ids.len() - 1])
    };
    soon("a new picture went out", || pictures().1 > pictures().0).await;
    send(&io, &control, key()).await;
    soon("pressed again", || io.applied.lock().unwrap().len() == 2).await;
    control.stop().await.unwrap();
}
