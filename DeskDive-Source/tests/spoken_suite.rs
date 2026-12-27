//! Words said while a task runs, in a spoken session. Alone in its file: the voice mode is one per program.
#[path = "control_support.rs"]
#[allow(dead_code)]
mod support;

use std::{sync::Arc, time::Duration};

use deskdive::{
    control::{Action, SessionState, Update, start_control},
    models::{BrainEvent, BrainInput, ModelBundle, ModelCapabilities, decider::LocalDecider},
    overlay::meter::ModeLease,
};
use support::*;

async fn soon(what: &str, done: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what}"));
}

fn said(io: &Harness, text: &str) {
    let samples: Vec<i16> = std::iter::once(4).chain(text.bytes().map(i16::from)).collect();
    io.microphones.lock().unwrap()[0].unbounded_send(samples).unwrap();
}

fn told(io: &Harness, text: &str) -> bool {
    io.brain_inputs.lock().unwrap().iter().any(|input| matches!(input, BrainInput::Text(t) if t.contains(text)))
}

/// "Pause this" is done by Windows, and a click waits while the user takes something back.
async fn paused_and_held(io: &Arc<Harness>, control: &deskdive::control::ControlHandle) {
    let brains = || io.brains.lock().unwrap().last().unwrap().1.clone();
    io.playing.store(true, std::sync::atomic::Ordering::Relaxed);
    said(io, "Pause this.");
    soon("the video", || !io.playing.load(std::sync::atomic::Ordering::Relaxed)).await;
    assert!(!told(io, "Pause this"));
    tokio::time::sleep(Duration::from_millis(1300)).await;
    // It was paused here, so "play it again" is meant for it.
    said(io, "Play it again.");
    soon("the video again", || io.playing.load(std::sync::atomic::Ordering::Relaxed)).await;
    tokio::time::sleep(Duration::from_millis(1300)).await;
    said(io, "Pause it.");
    soon("the second pause", || !io.playing.load(std::sync::atomic::Ordering::Relaxed)).await;
    tokio::time::sleep(Duration::from_millis(1300)).await;
    // Nothing plays any more: now it is a question for the model.
    said(io, "Pause that video.");
    soon("the model", || told(io, "Pause that video")).await;
    let step = |text: &str| Update::Ready(Action::Text(text.into()));
    let status = control.status().await.unwrap();
    let done = io.applied.lock().unwrap().len();
    brains().unbounded_send(BrainEvent::Update { envelope: envelope(&status), update: step("first") }).unwrap();
    soon("a step", || io.applied.lock().unwrap().len() > done).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    // As when the first words are heard. Judging them takes a second on a real PC.
    deskdive::control::hold();
    let done = io.applied.lock().unwrap().len();
    let status = control.status().await.unwrap();
    brains().unbounded_send(BrainEvent::Update { envelope: envelope(&status), update: step("unwanted") }).unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(io.applied.lock().unwrap().len(), done, "the step did not wait");
    said(io, "Actually, don't hit continuous, Robin. Just");
    soon("the correction", || told(io, "don't hit continuous")).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(io.applied.lock().unwrap().len(), done, "it went on although the user took it back");
    // The next step does not wait any more.
    let status = control.status().await.unwrap();
    brains().unbounded_send(BrainEvent::Update { envelope: envelope(&status), update: step("wanted") }).unwrap();
    soon("the next step", || io.applied.lock().unwrap().len() > done).await;
}

#[tokio::test]
async fn a_correction_during_a_task_reaches_the_model_and_talk_does_not() {
    let _voice = ModeLease::acquire(true).unwrap();
    let io = Arc::new(Harness {
        capabilities: ModelCapabilities { speech_input: true, ..Default::default() },
        ..Default::default()
    });
    // The judge of the real program. The one of the other suites takes everything for a command.
    let models = ModelBundle {
        decider: Arc::new(LocalDecider::default()),
        speech: io.clone(),
        brain: io.clone(),
        motor: io.clone(),
        verify: io.clone(),
        capabilities: io.capabilities,
    };
    let control = start_control(config(), io.clone(), io.clone(), Some(io.clone()), models).await.unwrap();
    soon("microphone", || !io.microphones.lock().unwrap().is_empty()).await;
    said(&io, "Open the article");
    soon("the task", || told(&io, "Open the article")).await;
    for (talk, correction) in [
        ("It will already search for Salt Lake City.", "Browse to KSL Classifieds in Salt Lake City."),
        ("Did you see that?", "You've got Salt Lake City already in there, so X that out and just search for poodles."),
        ("Yes, both.", "X off the Salt Lake City from Clearall."),
    ] {
        // Until something was done, new words only complete the request. Afterwards they stand alone.
        let done = io.applied.lock().unwrap().len();
        let status = control.status().await.unwrap();
        assert_eq!(status.state, SessionState::Running);
        let (_, brain) = io.brains.lock().unwrap().last().unwrap().clone();
        let update = Update::Ready(Action::Text("a".into()));
        brain.unbounded_send(BrainEvent::Update { envelope: envelope(&status), update }).unwrap();
        soon("a step", || io.applied.lock().unwrap().len() > done).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        said(&io, talk);
        let note = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let note = deskdive::diary::next().await;
                if note.starts_with("Not acted on") {
                    return note;
                }
            }
        })
        .await
        .expect("the window hears about it");
        assert!(note.contains(talk), "{note}");
        assert!(!told(&io, talk));
        said(&io, correction);
        soon(correction, || told(&io, correction)).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    paused_and_held(&io, &control).await;
    control.stop().await.unwrap();
}
