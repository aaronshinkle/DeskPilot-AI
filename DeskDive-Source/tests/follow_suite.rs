//! A page that slides after the model's picture, from the model's click to the mouse.
#[path = "control_support.rs"]
#[allow(dead_code)]
mod support;

use std::{sync::Arc, time::Duration};

use deskdive::{
    control::*,
    desktop::{MouseButton, NormPoint, Observation, Primitive, Rect, WindowInfo, aim::{self, Control}, listing},
    models::{BrainEvent, Target},
};
use image::{Rgba, RgbaImage};
use support::*;
use tokio::time::{Instant, timeout};

const SIZE: (u32, u32) = (1000, 800);

/// What is known about the screen, such as that a film plays, is there once per program.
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

#[tokio::test]
async fn a_click_goes_where_the_button_slid_to() {
    let _alone = ALONE.lock().await;
    let (io, control) = start().await;
    show(&io, -250);
    send(&io, &control, Update::Ready(click())).await;
    soon("clicked", || clicks(&io).len() == 1).await;
    let there = clicks(&io)[0];
    assert!((there.x - 0.452).abs() < 0.002 && (there.y - 0.1945).abs() < 0.004, "{there:?}");
    control.stop().await.unwrap();
}

/// The model's answer takes a second. What moves by itself is somewhere else by then.
#[tokio::test]
async fn what_moves_is_held_where_it_is_now_and_a_drag_goes_ahead_of_it() {
    let _alone = ALONE.lock().await;
    let hold = |count| Action::Click { target: Target::Point(BUTTON), button: MouseButton::Left, count };
    for (sent, slid, wanted) in [(HOLD, -60, FOLLOW), (FOLLOW, -60, FOLLOW), (HOLD, 0, HOLD)] {
        let (io, control) = start().await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        show(&io, slid);
        send(&io, &control, Update::Ready(hold(sent))).await;
        soon("pressed", || clicks(&io).len() == 1).await;
        let there = clicks(&io)[0];
        let place = BUTTON.y + f64::from(slid) / 800.0;
        assert!((there.x - BUTTON.x).abs() < 0.003 && (there.y - place).abs() < 0.004, "{there:?}");
        let count = io.applied.lock().unwrap().iter().find_map(|(_, p)| match p {
            Primitive::Click { count, .. } => Some(*count),
            _ => None,
        });
        assert_eq!(count, Some(wanted));
        control.stop().await.unwrap();
    }
    for slid in [0, -60] {
        let (io, control) = start().await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        show(&io, slid);
        let from = Target::Point(NormPoint { x: 0.8, y: 0.9 });
        send(&io, &control, Update::Ready(Action::Drag { from, to: Target::Point(BUTTON) })).await;
        let drops = || io.applied.lock().unwrap().iter().find_map(|(_, p)| match p {
            Primitive::Drag { to, .. } => Some(*to),
            _ => None,
        });
        soon("dragged", || drops().is_some()).await;
        let (to, now) = (drops().unwrap(), BUTTON.y + f64::from(slid) / 800.0);
        // A page that was scrolled rests by now. It is a normal drag.
        if slid == 0 {
            assert_eq!(to, BUTTON);
        } else {
            assert!((to.y - now).abs() < 0.004, "{to:?}");
        }
        control.stop().await.unwrap();
    }
}

/// Let go there, the mouse would be behind it again at once.
#[tokio::test]
async fn a_drag_to_what_keeps_moving_holds_on_to_it() {
    let _alone = ALONE.lock().await;
    let (io, control) = start().await;
    let moving = io.clone();
    let began = Instant::now();
    let belt = tokio::spawn(async move {
        loop {
            show(&moving, -(began.elapsed().as_millis() as i32 / 25));
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
    });
    tokio::time::sleep(Duration::from_millis(600)).await;
    let from = NormPoint { x: 0.8, y: 0.9 };
    let picture = io.brain_inputs.lock().unwrap().len();
    assert!(picture >= 2);
    let to = Target::Point(BUTTON);
    send(&io, &control, Update::Ready(Action::Drag { from: Target::Point(from), to })).await;
    let steps = || -> Vec<Primitive> {
        let applied = io.applied.lock().unwrap();
        applied.iter().map(|(_, step)| step.clone()).filter(|step| !matches!(step, Primitive::Scroll { .. })).collect()
    };
    soon("holds on", || steps().iter().any(|step| matches!(step, Primitive::Move { point } if (point.x - BUTTON.x).abs() < 0.01))).await;
    let down = began.elapsed().as_millis() as f64 / 25.0;
    let steps = steps();
    assert!(matches!(steps[0], Primitive::Click { point, count: FOLLOW, .. } if point == from), "{steps:?}");
    let Some(Primitive::Move { point }) = steps.last() else { panic!("{steps:?}") };
    assert!((point.y - (BUTTON.y - down / 800.0)).abs() < 0.03, "{point:?} {down}");
    assert!(!steps.iter().any(|step| matches!(step, Primitive::Drag { .. })));
    belt.abort();
    control.stop().await.unwrap();
}

#[tokio::test]
async fn a_page_that_rests_is_clicked_as_planned() {
    let _alone = ALONE.lock().await;
    let (io, control) = start().await;
    send(&io, &control, Update::Ready(click())).await;
    soon("clicked", || clicks(&io).len() == 1).await;
    assert_eq!(clicks(&io)[0], BUTTON);
    control.stop().await.unwrap();
}

#[tokio::test]
async fn a_button_that_left_the_screen_is_not_clicked() {
    let _alone = ALONE.lock().await;
    let (io, control) = start().await;
    show(&io, -480);
    send(&io, &control, Update::Ready(click())).await;
    told(&io, "no longer in sight").await;
    assert!(clicks(&io).is_empty(), "{:?}", clicks(&io));
    control.stop().await.unwrap();
}

#[tokio::test]
async fn a_group_follows_the_picture_it_was_planned_from() {
    let _alone = ALONE.lock().await;
    let (io, control) = start().await;
    let step = || ActionBlockStep::Click {
        target: Target::Point(BUTTON),
        button: MouseButton::Left,
        count: 1,
    };
    send(&io, &control, Update::Block(ActionBlock::new(vec![step(), step()]).unwrap())).await;
    soon("first click", || clicks(&io).len() == 1).await;
    show(&io, -250);
    soon("second click", || clicks(&io).len() == 2).await;
    let (first, second) = (clicks(&io)[0], clicks(&io)[1]);
    assert_eq!(first, BUTTON);
    assert!((second.y - 0.1945).abs() < 0.004, "{second:?}");
    control.stop().await.unwrap();
}

/// A message box that pops up while a form is filled in must not get the rest of the text.
#[tokio::test]
async fn a_group_stops_when_another_window_comes_to_the_front() {
    let _alone = ALONE.lock().await;
    for (app, typed) in [("Mail", 1), ("SearchHost.exe", 2)] {
        let (io, control) = start().await;
        let text = |text: &str| ActionBlockStep::TypeText { text: text.into() };
        let wait = ActionBlockStep::Wait { ms: 400 };
        let texts = || io.applied.lock().unwrap().iter().filter(|(_, p)| matches!(p, Primitive::Text(_))).count();
        let mut second = page(-30);
        second.active_window.as_mut().unwrap().id = "2".into();
        second.active_window.as_mut().unwrap().app = Some(app.into());
        send(&io, &control, Update::Block(ActionBlock::new(vec![text("Robin"), wait, text("secret")]).unwrap())).await;
        soon("first text", || texts() >= 1).await;
        *io.page.lock().unwrap() = Some(second);
        if typed == 1 {
            told(&io, "Another window came to the front").await;
            tokio::time::sleep(Duration::from_millis(200)).await;
        } else {
            soon("second text", || texts() == 2).await;
        }
        assert_eq!(texts(), typed, "{app}");
        control.stop().await.unwrap();
    }
}

#[tokio::test]
async fn a_scroll_without_effect_means_the_page_has_ended() {
    let _alone = ALONE.lock().await;
    let (io, control) = start().await;
    io.no_effect.store(true, std::sync::atomic::Ordering::Relaxed);
    send(&io, &control, Update::Ready(Action::Scroll {
        target: Target::Point(BUTTON),
        delta: -3,
    }))
    .await;
    told(&io, "page most likely ends here").await;
    control.stop().await.unwrap();
}

#[tokio::test]
async fn a_page_that_slides_while_the_mouse_travels_is_followed_too() {
    let _alone = ALONE.lock().await;
    let (io, control) = start().await;
    *io.page_after_move.lock().unwrap() = Some(page(-250));
    send(&io, &control, Update::Ready(click())).await;
    soon("clicked", || clicks(&io).len() == 1).await;
    let there = clicks(&io)[0];
    assert!((there.y - 0.1945).abs() < 0.004, "{there:?}");
    control.stop().await.unwrap();
}

/// Browsers tell Windows late about a scroll. The model then chose the right control from a list
/// with old places.
#[tokio::test]
async fn a_control_chosen_from_the_list_is_clicked_where_it_is_now() {
    let _alone = ALONE.lock().await;
    let (io, control) = start().await;
    let button = |y: i32| Control {
        name: "EXPAND".into(),
        bounds: Rect { x: 600, y, width: 80, height: 20 },
        text: false,
        opens: false,
        tick: false,
    };
    listing::set_on(true);
    listing::asked();
    listing::read(&[button(100), button(300)], &[7, 9]);
    let screen = page(0).bounds;
    assert!(listing::text(screen).await.unwrap().contains("2 EXPAND"));
    listing::asked();
    listing::read(&[button(500), button(700)], &[9, 7]);
    let point = NormPoint::from_pixel(screen, 640, 310).unwrap();
    let action = Action::Click { target: Target::Point(point), button: MouseButton::Left, count: 1 };
    send(&io, &control, Update::Ready(action)).await;
    soon("clicked", || clicks(&io).len() == 1).await;
    assert_eq!(clicks(&io)[0].to_pixel(screen).unwrap(), (640, 510));

    control.stop().await.unwrap();
    let (io, control) = start().await;
    // A group guesses where a button will be that its first step brings up. The name finds it.
    let guess = NormPoint { x: 0.3, y: 0.83 };
    aim::name(guess, "Mark as done");
    let step = |point| ActionBlockStep::Click {
        target: Target::Point(point),
        button: MouseButton::Left,
        count: 1,
    };
    let block = ActionBlock::new(vec![step(BUTTON), step(guess)]).unwrap();
    send(&io, &control, Update::Block(block)).await;
    soon("first of the group", || clicks(&io).len() == 1).await;
    let done = Control { name: "Mark as done".into(), ..button(620) };
    listing::asked();
    listing::read(&[button(500), done], &[9, 11]);
    soon("second of the group", || clicks(&io).len() == 2).await;
    assert_eq!(clicks(&io)[1].to_pixel(screen).unwrap(), (640, 630));
    listing::set_on(false);
    control.stop().await.unwrap();
}

/// The middle of a long answer is clicked and its dot appears far to the left.
#[tokio::test]
async fn a_dot_far_from_the_click_counts_as_an_effect() {
    let _alone = ALONE.lock().await;
    for (dot, noticed) in [(true, true), (false, false)] {
        let (io, control) = start().await;
        io.no_effect.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut after = page(0);
        if dot {
            let frame = Arc::make_mut(&mut after.frame);
            let middle = (BUTTON.y * f64::from(SIZE.1)) as u32;
            for (x, y) in (180..190).flat_map(|x| (middle - 5..middle + 5).map(move |y| (x, y))) {
                frame.put_pixel(x, y, Rgba([40, 70, 30, 255]));
            }
        }
        *io.page_after_move.lock().unwrap() = Some(after);
        send(&io, &control, Update::Ready(click())).await;
        soon("clicked", || clicks(&io).len() == 1).await;
        told(&io, if noticed { "A mark changed in the line" } else { "No visible change" }).await;
        control.stop().await.unwrap();
    }
}

/// Next at the bottom of a form: the button stays where it is, and everything above it is new.
#[tokio::test]
async fn a_page_that_turned_counts_as_an_effect_and_a_film_does_not() {
    let _alone = ALONE.lock().await;
    let (io, control) = start().await;
    io.no_effect.store(true, std::sync::atomic::Ordering::Relaxed);
    *io.page_after_click.lock().unwrap() = Some(page(-250));
    send(&io, &control, Update::Ready(click())).await;
    soon("clicked", || clicks(&io).len() == 1).await;
    told(&io, "The page changed after the click").await;
    control.stop().await.unwrap();

    let (io, control) = start().await;
    io.no_effect.store(true, std::sync::atomic::Ordering::Relaxed);
    send(&io, &control, Update::Ready(click())).await;
    soon("clicked", || clicks(&io).len() == 1).await;
    let film = tokio::spawn({
        let io = io.clone();
        async move {
            // Not every second picture the same: looked at in step with it, such a film would seem to rest.
            for down in [-250, 0, -140, -330, -70, -200, -390].into_iter().cycle() {
                show(&io, down);
                tokio::time::sleep(Duration::from_millis(70)).await;
            }
        }
    });
    told(&io, "No visible change").await;
    film.abort();
    control.stop().await.unwrap();
}

/// A slow animation rests for longer than a page that has come to rest is looked at. It began
/// with some quick pictures, so it is known that more may come. The screen is looked at every 80 ms:
/// of only two pictures one could be missed, and a single change does look like a new page. Until 0.7.0.63 it was often taken
/// for a new page.
#[tokio::test]
async fn a_slow_animation_is_no_new_page() {
    let _alone = ALONE.lock().await;
    let (io, control) = start().await;
    io.no_effect.store(true, std::sync::atomic::Ordering::Relaxed);
    send(&io, &control, Update::Ready(click())).await;
    soon("clicked", || clicks(&io).len() == 1).await;
    let slides = tokio::spawn({
        let io = io.clone();
        async move {
            for down in [-140, -330, -70, -200, -390] {
                show(&io, down);
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
            for down in [-250, 0, -140, -330, -70, -200, -390].into_iter().cycle() {
                show(&io, down);
                tokio::time::sleep(Duration::from_millis(180)).await;
            }
        }
    });
    told(&io, "No visible change").await;
    slides.abort();
    control.stop().await.unwrap();
}

/// Resting on a wrong control can open its menu, so the check comes before the mouse sets out.
#[tokio::test]
async fn a_click_that_is_held_back_does_not_move_the_mouse_either() {
    let _alone = ALONE.lock().await;
    let (io, control) = start().await;
    let (x, y) = BUTTON.to_pixel(page(0).bounds).unwrap();
    let named = |name: &str, x: i32, y: i32| Control {
        name: name.into(),
        bounds: Rect { x: x - 40, y: y - 10, width: 80, height: 20 },
        text: false,
        opens: false,
        tick: false,
    };
    *io.controls.lock().unwrap() = vec![named("Delete", x, y), named("Archive", x, y + 200)];
    let point = NormPoint { x: BUTTON.x + 0.001, y: BUTTON.y };
    aim::name(point, "Archive");
    aim::set_mode(aim::Mode::Stop);
    let action = Action::Click { target: Target::Point(point), button: MouseButton::Left, count: 1 };
    send(&io, &control, Update::Ready(action)).await;
    told(&io, "Clicked nothing").await;
    aim::set_mode(aim::Mode::Off);
    assert!(io.applied.lock().unwrap().is_empty(), "the mouse stayed where it was");
    control.stop().await.unwrap();
}

/// Clicks by number or place went without a card until 0.7.0.45, whatever they pressed.
#[tokio::test]
async fn a_click_that_buys_or_deletes_waits_for_the_user() {
    let _alone = ALONE.lock().await;
    // What the model calls it, and what Windows calls it.
    for (said, real, asks) in [("Place order", "", true), ("", "Delete", true), ("Next", "Next", false)] {
        let (io, control) = start().await;
        // The names are one per program, and the tests beside this one click on BUTTON.
        let point = NormPoint { x: BUTTON.x + 0.002, y: BUTTON.y };
        let (x, y) = point.to_pixel(page(0).bounds).unwrap();
        *io.controls.lock().unwrap() = vec![Control {
            name: real.into(),
            bounds: Rect { x: x - 40, y: y - 10, width: 80, height: 20 },
            text: false,
            opens: false,
            tick: false,
        }];
        aim::name(point, said);
        let action = Action::Click { target: Target::Point(point), button: MouseButton::Left, count: 1 };
        send(&io, &control, Update::Ready(action)).await;
        if asks {
            timeout(Duration::from_secs(4), async {
                while control.status().await.unwrap().state != SessionState::Reviewing {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("no card for {said}{real}"));
            assert!(io.applied.lock().unwrap().is_empty(), "nothing before the answer");
        } else {
            soon("clicked", || clicks(&io).len() == 1).await;
        }
        aim::name(point, "");
        control.stop().await.unwrap();
    }
}

/// A tick is the whole effect of the click, so the rest of the wait is saved.
#[tokio::test]
async fn a_tick_ends_the_wait_early() {
    let _alone = ALONE.lock().await;
    let (io, control) = start().await;
    io.no_effect.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut after = page(0);
    let frame = Arc::make_mut(&mut after.frame);
    let middle = (BUTTON.y * f64::from(SIZE.1)) as u32;
    for (x, y) in (180..190).flat_map(|x| (middle - 5..middle + 5).map(move |y| (x, y))) {
        frame.put_pixel(x, y, Rgba([40, 70, 30, 255]));
    }
    *io.page_after_click.lock().unwrap() = Some(after);
    send(&io, &control, Update::Ready(click())).await;
    told(&io, "A mark changed in the line").await;
    assert!(deskdive::diary::rest().iter().any(|note| note.contains("a mark appeared where the click was")));
    control.stop().await.unwrap();
}
