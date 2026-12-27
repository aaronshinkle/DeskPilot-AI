//! Icons that one click only selects. In a file of its own, because the last click is remembered
//! once for the whole program.
#[path = "control_support.rs"]
#[allow(dead_code)]
mod support;

use std::{sync::Arc, time::Duration};

use deskdive::{
    control::*,
    desktop::{MouseButton, NormPoint, Observation, Primitive, Rect, WindowInfo, aim::Control},
    models::{BrainEvent, BrainInput, Target},
};
use image::{Rgba, RgbaImage};
use support::*;
use tokio::time::{Instant, timeout};

const BUTTON: NormPoint = NormPoint { x: 0.45, y: 0.5 };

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

async fn start() -> (Arc<Harness>, ControlHandle) {
    let io = Arc::new(Harness::default());
    *io.page.lock().unwrap() = Some(screen());
    let config = ControlConfig { settle: true, ..config() };
    let control = io.start_with_config(config).await;
    control.command("open Chrome".into()).await.unwrap();
    soon("asked the brain", || io.brain_inputs.lock().unwrap().len() >= 2).await;
    (io, control)
}

async fn send(io: &Harness, control: &ControlHandle, update: Update) {
    let status = control.status().await.unwrap();
    let (_, brain) = io.brains.lock().unwrap().last().unwrap().clone();
    brain
        .unbounded_send(BrainEvent::Update { envelope: envelope(&status), update })
        .unwrap();
}

fn click() -> Action {
    Action::Click { target: Target::Point(BUTTON), button: MouseButton::Left, count: 1 }
}

async fn told(io: &Harness, what: &str) {
    soon(what, || {
        let inputs = io.brain_inputs.lock().unwrap();
        inputs.iter().any(|input| format!("{input:?}").contains(what))
    })
    .await;
}

/// One click only selects an icon. The model hears that, and a second click on it opens it.
#[tokio::test]
async fn a_second_click_on_the_same_icon_is_a_double_click() {
    let counts = |io: &Harness| -> Vec<u8> {
        io.applied.lock().unwrap().iter().filter_map(|(_, p)| match p {
            Primitive::Click { count, .. } => Some(*count),
            _ => None,
        }).collect()
    };
    let (x, y) = BUTTON.to_pixel(screen().bounds).unwrap();
    let place = |opens| Control {
        name: "Google Chrome".into(),
        bounds: Rect { x: x - 40, y: y - 40, width: 80, height: 80 },
        text: false,
        opens,
        tick: false,
    };
    let key = || Update::Ready(Action::Key { chord: vec!["F5".into()] });
    for (opens, between, wanted) in [(true, false, 2), (false, false, 1), (true, true, 1)] {
        deskdive::desktop::icons::forget();
        let (io, control) = start().await;
        *io.controls.lock().unwrap() = vec![place(opens)];
        send(&io, &control, Update::Ready(click())).await;
        soon("clicked", || counts(&io) == [1]).await;
        let results = |io: &Harness| io.brain_inputs.lock().unwrap().iter().filter(|i| matches!(i, BrainInput::ToolResult { .. })).count();
        soon("answered", || results(&io) == 1).await;
        if opens {
            told(&io, "click it with count 2").await;
        }
        if between {
            send(&io, &control, key()).await;
            soon("pressed", || results(&io) == 2).await;
        }
        send(&io, &control, Update::Ready(click())).await;
        soon("clicked again", || counts(&io).len() == 2).await;
        assert_eq!(counts(&io), [1, wanted], "opens {opens}, something between {between}");
        control.stop().await.unwrap();
    }
    deskdive::desktop::icons::forget();
}
