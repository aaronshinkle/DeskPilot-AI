//! Quick clicks from the request to the click. In a file of its own, because their switch is global.
#[path = "control_support.rs"]
#[allow(dead_code)]
mod support;

use std::{sync::Arc, time::Duration};

use deskdive::{
    config::SecretValue,
    control::*,
    desktop::{NormPoint, Primitive, Rect, aim::{self, Control}},
    models::{BrainEvent, BrainInput, ModelBundle, NoopDecider, Target, motor::quick},
};
use support::*;
use tokio::time::timeout;

async fn soon(what: &str, done: impl Fn() -> bool) {
    timeout(Duration::from_secs(4), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what}"));
}

/// The real finder with invented controls. The key is made up and never used: every name is exact.
async fn start() -> (Arc<Harness>, ControlHandle) {
    quick::set_on(true);
    let io = Arc::new(Harness::default());
    let picker =
        quick::Picker::new(io.clone(), io.clone(), SecretValue::new("made-up"), None).unwrap();
    let control = start_control(
        ControlConfig {
            action_block_enabled: true,
            ..config()
        },
        io.clone(),
        io.clone(),
        None,
        ModelBundle {
            decider: Arc::new(NoopDecider),
            speech: io.clone(),
            brain: io.clone(),
            motor: Arc::new(picker),
            verify: io.clone(),
            capabilities: io.capabilities,
        },
    )
    .await
    .unwrap();
    let bounds = control.observe(Default::default()).await.unwrap().bounds;
    let at = |name: &str, x: i32| Control {
        text: false,
        opens: false,
        tick: false,
        name: name.into(),
        bounds: Rect {
            x: bounds.x + x,
            y: bounds.y + 10,
            width: 20,
            height: 10,
        },
    };
    *io.controls.lock().unwrap() = vec![at("Next", 10), at("Save", 40)];
    (io, control)
}

fn clicks(io: &Harness) -> Vec<NormPoint> {
    let applied = io.applied.lock().unwrap();
    let points = applied.iter().filter_map(|(_, primitive)| match primitive {
        Primitive::Click { point, .. } => Some(*point),
        _ => None,
    });
    points.collect()
}

#[tokio::test]
async fn a_plain_click_needs_no_brain_and_an_unknown_one_goes_to_it() {
    let (io, control) = start().await;
    control.command("click Next".into()).await.unwrap();
    soon("clicked", || clicks(&io).len() == 1).await;
    assert!(
        io.brain_inputs.lock().unwrap().is_empty(),
        "the brain was asked"
    );
    assert!(quick::next_report().await.contains("found by its name"));

    io.controls.lock().unwrap().clear();
    let asked = std::time::Instant::now();
    control.command("click Publish".into()).await.unwrap();
    soon("asked the brain", || {
        io.brain_inputs.lock().unwrap().iter().any(
            |input| matches!(input, BrainInput::Text(text) if text.starts_with("click Publish")),
        )
    })
    .await;
    // A window that names nothing is given one short second chance, not the whole time.
    let took = asked.elapsed();
    assert!((250..700).contains(&took.as_millis()), "{took:?}");
    assert_eq!(clicks(&io).len(), 1, "nothing else was clicked");
}

#[tokio::test]
async fn one_answer_can_name_several_clicks() {
    let (io, control) = start().await;
    control.command("finish the form".into()).await.unwrap();
    soon("asked the brain", || {
        io.brain_inputs.lock().unwrap().len() >= 2
    })
    .await;
    let click = |name: &str| ActionBlockStep::Click {
        target: Target::Query(name.into()),
        button: deskdive::desktop::MouseButton::Left,
        count: 1,
    };
    let block = ActionBlock::new(vec![click("Next"), click("the Save button")]).unwrap();
    let status = control.status().await.unwrap();
    let (_, brain) = io.brains.lock().unwrap()[0].clone();
    brain
        .unbounded_send(BrainEvent::Update {
            envelope: envelope(&status),
            update: Update::Block(block),
        })
        .unwrap();
    soon("two clicks", || clicks(&io).len() == 2).await;
    let points = clicks(&io);
    assert!(points[0].x < points[1].x, "{points:?}");
    control.stop().await.unwrap();
}

/// A click on an empty spot of the window, as models with a weak eye make it.
async fn click_beside(io: &Harness, control: &ControlHandle, point: NormPoint, name: &str) {
    let asked = io.brain_inputs.lock().unwrap().len();
    control.command("save it".into()).await.unwrap();
    soon("asked the brain", || {
        io.brain_inputs.lock().unwrap().len() >= asked + 2
    })
    .await;
    aim::name(point, name);
    let status = control.status().await.unwrap();
    let (_, brain) = io.brains.lock().unwrap().last().unwrap().clone();
    brain
        .unbounded_send(BrainEvent::Update {
            envelope: envelope(&status),
            update: Update::Ready(Action::Click {
                target: Target::Point(point),
                button: deskdive::desktop::MouseButton::Left,
                count: 1,
            }),
        })
        .unwrap();
}

#[tokio::test]
async fn a_click_beside_a_named_control_is_moved_to_it() {
    let (io, control) = start().await;
    let beside = NormPoint { x: 0.14, y: 0.1 };
    click_beside(&io, &control, beside, "Save").await;
    soon("clicked", || clicks(&io).len() == 1).await;
    let there = clicks(&io)[0];
    assert!(there.x < 0.1 && there.y < 0.04, "{there:?}");
    control.stop().await.unwrap();

    // Over an open menu the list of the window says nothing: the click stays where it was.
    let (io, control) = start().await;
    io.menu_open.store(true, std::sync::atomic::Ordering::Relaxed);
    let beside = NormPoint { x: 0.15, y: 0.1 };
    click_beside(&io, &control, beside, "Save").await;
    soon("clicked", || clicks(&io).len() == 1).await;
    assert_eq!(clicks(&io)[0], beside);
    control.stop().await.unwrap();
}

#[tokio::test]
async fn a_click_without_effect_says_what_is_close_by() {
    let (io, control) = start().await;
    io.no_effect.store(true, std::sync::atomic::Ordering::Relaxed);
    click_beside(&io, &control, NormPoint { x: 0.16, y: 0.1 }, "").await;
    soon("told the brain", || {
        let inputs = io.brain_inputs.lock().unwrap();
        inputs.iter().any(|input| {
            let text = format!("{input:?}");
            text.contains("not on any known control") && text.contains("Save")
        })
    })
    .await;
    control.stop().await.unwrap();
}
