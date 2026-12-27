//! A second click where the first one was enough. Alone in its file: the last click is one per program.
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

fn show(io: &Harness, down: i32) {
    *io.page.lock().unwrap() = Some(page(down));
}

fn clicks(io: &Harness) -> Vec<NormPoint> {
    let applied = io.applied.lock().unwrap();
    let points = applied.iter().filter_map(|(_, primitive)| match primitive {
        Primitive::Click { point, .. } => Some(*point),
        _ => None,
    });
    points.collect()
}

/// The button of the tile in the middle, on the picture that has not moved.
const BUTTON: NormPoint = NormPoint { x: 0.452, y: 0.507 };

async fn start() -> (Arc<Harness>, ControlHandle) {
    let io = Arc::new(Harness::default());
    show(&io, 0);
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

/// On 2026-12-25 a search box that already had the cursor was clicked twelve times in a row.
#[tokio::test]
async fn a_text_field_that_is_ready_is_not_clicked_again() {
    let (io, control) = start().await;
    let (x, y) = BUTTON.to_pixel(page(0).bounds).unwrap();
    *io.controls.lock().unwrap() = vec![Control {
        name: "Search".into(),
        bounds: Rect { x: x - 40, y: y - 10, width: 80, height: 20 },
        text: true,
        opens: false,
        tick: false,
    }];
    io.no_effect.store(true, std::sync::atomic::Ordering::Relaxed);
    aim::set_mode(aim::Mode::Report);
    send(&io, &control, Update::Ready(click())).await;
    told(&io, "type next").await;
    send(&io, &control, Update::Ready(click())).await;
    told(&io, "Not clicked again").await;
    assert_eq!(clicks(&io).len(), 1);
    // After typing, the same field may be clicked again.
    send(&io, &control, Update::Ready(Action::Text("poodles".into()))).await;
    told(&io, "command-3").await;
    send(&io, &control, Update::Ready(click())).await;
    told(&io, "command-4").await;
    assert_eq!(clicks(&io).len(), 2, "{:?}", io.brain_inputs.lock().unwrap().last());
    aim::set_mode(aim::Mode::Off);
    control.stop().await.unwrap();
}
