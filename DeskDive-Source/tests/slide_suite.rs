//! Setting a slider to an exact value. Alone in its file: the last click is one per program.
#[path = "control_support.rs"]
#[allow(dead_code)]
mod support;

use std::{sync::Arc, time::Duration};

use deskdive::{
    control::*,
    desktop::{MouseButton, NormPoint, Observation, Primitive, Rect, WindowInfo, aim::{self, Control}},
    models::{BrainEvent, Target},
};
use image::{Rgba, RgbaImage};
use support::*;
use tokio::time::{Instant, timeout};

const SIZE: (u32, u32) = (1000, 800);

async fn soon(what: &str, done: impl Fn() -> bool) {
    timeout(Duration::from_secs(8), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what}"));
}

/// Tiles with different titles and the same button, `down` pixels further down.
fn page(down: i32) -> Observation {
    let mut frame = RgbaImage::from_pixel(SIZE.0, SIZE.1, Rgba([245, 245, 245, 255]));
    let mut mark = |x: i32, y: i32, w: i32, h: i32, colour: [u8; 4]| {
        for (x, y) in (x..x + w).flat_map(|x| (y..y + h).map(move |y| (x, y))) {
            if (0..SIZE.0 as i32).contains(&x) && (0..SIZE.1 as i32).contains(&y) {
                frame.put_pixel(x as u32, y as u32, Rgba(colour));
            }
        }
    };
    for (top, title) in [(100, 0b1011_0010), (350, 0b0110_1101), (600, 0b1101_1001)] {
        let top = top + down;
        mark(0, top - 90, 1000, 60, [60 + title as u8 / 2, 90, 50, 255]);
        for bit in (0..8).filter(|bit| title >> bit & 1 == 1) {
            mark(290 + bit * 24, top, 16, 22, [40, 70, 30, 255]);
        }
        for letter in 0..6 {
            mark(410 + letter * 14, top + 50, 5, 14, [230, 130, 40, 255]);
            mark(410 + letter * 14, top + 50, 10, 4, [230, 130, 40, 255]);
        }
    }
    let bounds = Rect { x: -20, y: 10, width: SIZE.0, height: SIZE.1 };
    Observation {
        observation_id: 0,
        captured_at: Instant::now(),
        bounds,
        frame: Arc::new(frame),
        monitors: vec![],
        active_window: Some(WindowInfo {
            editable: None,
            id: "1".into(),
            title: "Course".into(),
            app: Some("Browser".into()),
            bounds: Some(bounds),
        }),
        pointer: None,
    }
}

/// The button of the tile in the middle, on the picture that has not moved.
const BUTTON: NormPoint = NormPoint { x: 0.452, y: 0.507 };

async fn start() -> (Arc<Harness>, ControlHandle) {
    let io = Arc::new(Harness::default());
    *io.page.lock().unwrap() = Some(page(0));
    let mut config = ControlConfig { settle: true, action_block_enabled: true, ..config() };
    // The strict limits of the other suites would pause after three clicks without a result.
    config.limits[..3].fill(9);
    let control = io.start_with_config(config).await;
    control.command("open the middle one".into()).await.unwrap();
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


const LINE: (i32, i32) = (275, 415);

fn handle(value: i32) -> Control {
    let (x, y) = LINE;
    Control {
        name: format!("slider at {value} (0 to 100): Volume"),
        bounds: Rect { x: x + value * 3, y: y - 8, width: 16, height: 16 },
        text: false,
        opens: false,
        tick: false,
    }
}

/// Moves the slider for every arrow key, but tells its new value only later, as browsers do.
fn lives(io: Arc<Harness>, mut value: i32, step: i32) {
    *io.controls.lock().unwrap() = vec![handle(value)];
    tokio::spawn(async move {
        let mut seen = 0;
        let mut told = value;
        loop {
            let keys: Vec<String> = io.applied.lock().unwrap().iter().filter_map(|(_, one)| match one {
                Primitive::Key { chord } => Some(chord.join("+")),
                _ => None,
            }).collect();
            for key in &keys[seen..] {
                value = (value + if key == "Right" { step } else { -step }).clamp(0, 100);
            }
            seen = keys.len();
            tokio::time::sleep(Duration::from_millis(120)).await;
            if told != value {
                told = value;
                *io.controls.lock().unwrap() = vec![handle(value)];
            }
        }
    });
}

fn typed(io: &Harness) -> usize {
    io.applied.lock().unwrap().iter().filter(|(_, one)| matches!(one, Primitive::Text(_))).count()
}

fn value(io: &Harness) -> String {
    io.controls.lock().unwrap()[0].name.clone()
}

/// On 2026-12-27 the brightness was to be 65. It was clicked and dragged forty times.
#[tokio::test]
async fn a_number_typed_after_a_click_on_a_slider_sets_it() {
    let (io, control) = start().await;
    io.no_effect.store(true, std::sync::atomic::Ordering::Relaxed);
    aim::set_mode(aim::Mode::Report);
    lives(io.clone(), 50, 1);
    aim::name(BUTTON, "slider at 50 (0 to 100): Volume");
    send(&io, &control, Update::Ready(click())).await;
    told(&io, "send type_text with the wanted value").await;
    // It looked as before, so it was clicked seven times more.
    aim::name(BUTTON, "slider at 50 (0 to 100): Volume");
    send(&io, &control, Update::Ready(click())).await;
    told(&io, "Send only type_text now").await;
    send(&io, &control, Update::Ready(Action::Text("65%".into()))).await;
    told(&io, "command-3").await;
    assert_eq!((value(&io).as_str(), typed(&io)), ("slider at 65 (0 to 100): Volume", 0));
    // Right already, and then what it cannot be.
    send(&io, &control, Update::Ready(Action::Text("65".into()))).await;
    told(&io, "command-4").await;
    assert_eq!((value(&io).as_str(), typed(&io)), ("slider at 65 (0 to 100): Volume", 0));
    send(&io, &control, Update::Ready(Action::Text("165".into()))).await;
    told(&io, "goes from 0 to 100").await;
    // A group: the slider is clicked again and the value typed. The page still tells an old value.
    *io.controls.lock().unwrap() = vec![handle(93)];
    aim::name(BUTTON, "slider at 93 (0 to 100): Volume");
    let steps = vec![ActionBlockStep::Click { target: Target::Point(BUTTON), button: MouseButton::Left, count: 1 }, ActionBlockStep::TypeText { text: "80".into() }];
    send(&io, &control, Update::Block(ActionBlock::new(steps).unwrap())).await;
    soon("set by a group", || value(&io) == "slider at 80 (0 to 100): Volume").await;
    told(&io, "command-6").await;
    // Words are typed as always, and a number after them too.
    for (text, command) in [("loud", "command-7"), ("20", "command-8")] {
        send(&io, &control, Update::Ready(Action::Text(text.into()))).await;
        told(&io, command).await;
    }
    assert_eq!((value(&io).as_str(), typed(&io)), ("slider at 80 (0 to 100): Volume", 2));
    aim::set_mode(aim::Mode::Off);
    control.stop().await.unwrap();
}
