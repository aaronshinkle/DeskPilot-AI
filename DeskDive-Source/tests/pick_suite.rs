//! Choosing from a drop-down list. Alone in its file: the last click is one per program.
#[path = "control_support.rs"]
#[allow(dead_code)]
mod support;

use std::{sync::Arc, time::Duration};

use deskdive::{
    control::*,
    desktop::{MouseButton, NormPoint, Primitive, Rect, aim::Control, listing},
    models::Target,
};
use support::*;
use tokio::time::timeout;


fn done(io: &Harness) -> Vec<String> {
    io.applied.lock().unwrap().iter().filter_map(|(_, one)| match one {
        Primitive::Key { chord } => Some(chord.join("+")),
        Primitive::Text(text) => Some(format!("\"{text}\"")),
        Primitive::Click { .. } => Some("click".into()),
        _ => None,
    }).collect()
}

/// On 2026-12-27 a group of ten steps ended with "30 minutes" typed into an open list. The next
/// click closed the list, and neither the length nor the place were entered.
#[tokio::test]
async fn an_entry_typed_into_an_open_list_is_chosen_at_once() {
    let io = Arc::new(Harness::default());
    let mut set = ControlConfig { execution_mode: ExecutionMode::Standard, action_block_enabled: true, enter_without_review: true, ..config() };
    // This screen never changes. The strict limits would pause after three clicks without a result.
    set.limits[..3].fill(20);
    let control = io.start_with_config(set).await;
    let click = |point| ActionBlockStep::Click { target: Target::Point(point), button: MouseButton::Left, count: 1 };
    let text = |text: &str| ActionBlockStep::TypeText { text: text.into() };
    let enter = || ActionBlockStep::PressKey { chord: vec!["Enter".into()] };
    let screen = Rect { x: 0, y: 0, width: 1000, height: 1000 };
    let control_at = |name: &str, x, y, text| Control { name: name.into(), bounds: Rect { x: x - 40, y: y - 10, width: 80, height: 20 }, text, opens: false, tick: false };
    let all = [control_at("Length", 400, 400, false), control_at("Place", 600, 600, true)];
    listing::set_on(true);
    listing::asked();
    listing::drops(listing::Drops { lists: vec![(all[0].bounds, "1 hour".into())], ..Default::default() });
    listing::read(&all, &[5, 6]);
    let place = |x, y| NormPoint::from_pixel(screen, x, y).unwrap();
    let (length, room) = (place(400, 400), place(600, 600));
    let told = listing::text(screen).await.unwrap();
    assert!(told.contains("Length") && told.contains("= \"1 hour\""), "{told}");
    for (steps, wanted) in [
        (vec![click(length), text("30 minutes")], vec!["click", "\"30 minutes\"", "Enter"]),
        (vec![click(room), text("Room 4"), enter()], vec!["click", "\"Room 4\"", "Enter"]),
        (vec![click(length), text("1 hour"), enter()], vec!["click", "\"1 hour\"", "Enter"]),
    ] {
        io.applied.lock().unwrap().clear();
        let steps_sent = steps.len();
        let result = control.submit(envelope(&control.status().await.unwrap()), Update::Block(ActionBlock::new(steps).unwrap())).await.unwrap();
        assert!(matches!(result, ResultMsg::Block(BlockOutcome::Completed { completed_steps }) if completed_steps == steps_sent), "{result:?}");
        timeout(Duration::from_secs(8), async {
            while done(&io).len() < wanted.len() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{:?} instead of {wanted:?}", done(&io)));
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert_eq!(done(&io), wanted);
    }
    // The list closed by itself, and the keyboard may be in a message now. Nothing is pressed there,
    // and the Enter that the model sends itself is not swallowed.
    io.list_closed.store(true, std::sync::atomic::Ordering::Relaxed);
    for (steps, wanted) in [
        (vec![click(length), text("30 minutes")], vec!["click", "\"30 minutes\""]),
        (vec![click(length), text("1 hour"), enter()], vec!["click", "\"1 hour\"", "Enter"]),
    ] {
        io.applied.lock().unwrap().clear();
        control.submit(envelope(&control.status().await.unwrap()), Update::Block(ActionBlock::new(steps).unwrap())).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(done(&io), wanted);
    }
    // With confirmations on, nothing is pressed that nobody was asked about.
    let io = Arc::new(Harness::default());
    let mut set = ControlConfig { execution_mode: ExecutionMode::Standard, action_block_enabled: true, ..config() };
    set.limits[..3].fill(20);
    let control = io.start_with_config(set).await;
    let steps = vec![click(length), text("30 minutes")];
    let result = control.submit(envelope(&control.status().await.unwrap()), Update::Block(ActionBlock::new(steps).unwrap())).await.unwrap();
    assert!(matches!(result, ResultMsg::Block(BlockOutcome::Completed { .. })), "{result:?}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(done(&io), ["click", "\"30 minutes\""]);
}
