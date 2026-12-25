//! DeskPilot Voice Mode: room noise and chatter never cancel the running task.
//! A separate binary, because the voice HUD mode is read once per process.
#[path = "control_support.rs"]
#[allow(dead_code)]
mod support;

use std::{sync::Arc, time::Duration};

use deskdive::{
    control::*,
    models::{LocalDecider, ModelBundle, SpeechEvent::*},
};
use support::*;
use tokio::time::timeout;

async fn until_state(control: &ControlHandle, state: SessionState) -> ControlStatus {
    timeout(Duration::from_secs(2), async {
        loop {
            let status = control.status().await.unwrap();
            if status.state == state {
                break status;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("state transition timed out")
}
async fn until_inputs(io: &Harness, count: usize) {
    timeout(Duration::from_secs(2), async {
        while io.brain_inputs.lock().unwrap().len() < count {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("brain input timed out");
}

/// The newest request that starts like this, as the model gets it.
async fn until_text(io: &Harness, start: &str) -> String {
    timeout(Duration::from_secs(2), async {
        loop {
            let found = io.brain_inputs.lock().unwrap().iter().rev().find_map(|input| match input {
                deskdive::models::BrainInput::Text(text) if text.starts_with(start) => {
                    Some(text.clone())
                }
                _ => None,
            });
            if let Some(text) = found {
                break text;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the request reaches the model")
}

#[test]
fn only_clear_instructions_change_a_running_voice_task() {
    // SAFETY: set before the runtime, and so before any other thread, starts.
    unsafe { std::env::set_var("DESKPILOT_HUD", "voice") };
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let recorder = Recorder::listening(false);
            let io = recorder.io.clone();
            let control = start_control(
                config(),
                io.clone(),
                recorder.clone(),
                Some(io.clone()),
                ModelBundle {
                    decider: Arc::new(LocalDecider::default()),
                    speech: recorder.clone(),
                    brain: io.clone(),
                    motor: io.clone(),
                    verify: io.clone(),
                    capabilities: io.capabilities,
                },
            )
            .await
            .unwrap();
            let say = |text: &str| {
                recorder.recognition.push(Ok(SpeechStarted));
                recorder.recognition.push(Ok(Final(text.into())));
                recorder.recognition.push(Ok(SpeechEnded));
            };
            // Talk in the room starts nothing while idle, and neither does its answer.
            say("you want another apple or not");
            say("okay and mine");
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert!(io.brain_inputs.lock().unwrap().is_empty());
            assert_eq!(control.status().await.unwrap().state, SessionState::Listening);
            // A clear request does.
            recorder.recognition.push(Ok(SpeechStarted));
            recorder
                .recognition
                .push(Ok(Final("tell me what is on my screen".into())));
            until_inputs(&io, 1).await;
            until_state(&control, SessionState::Running).await;
            // More words right away belong to the same request: nothing is lost.
            say("in the browser");
            timeout(Duration::from_secs(2), async {
                while !io.brain_inputs.lock().unwrap().iter().any(|input| {
                    matches!(input, deskdive::models::BrainInput::Text(text)
                        if text.starts_with("tell me what is on my screen in the browser\n"))
                }) {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("following words join the request");
            let started = until_state(&control, SessionState::Running).await;
            tokio::time::sleep(Duration::from_millis(4100)).await;
            // Noise, then chatter: the same task keeps running.
            say("");
            say("that is much better");
            tokio::time::sleep(Duration::from_millis(300)).await;
            let status = control.status().await.unwrap();
            assert_eq!(status.state, SessionState::Running);
            assert_eq!(status.generation_id, started.generation_id);
            // A clear instruction replaces it, and "stop" ends it.
            recorder.recognition.push(Ok(SpeechStarted));
            recorder.recognition.push(Ok(Final("open notepad".into())));
            timeout(Duration::from_secs(2), async {
                while control.status().await.unwrap().generation_id == started.generation_id {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("a clear instruction replaces the task");
            until_state(&control, SessionState::Running).await;
            // An independent spoken command must not carry the earlier unfinished job.
            let told = until_text(&io, "open notepad\n").await;
            assert!(!told.contains("what is on my screen") && !told.contains("This is not finished."), "{told}");
            assert!(told.contains("Heard by speech"));

            // Replay after the controller returns to listening. Only the last command goes back.
            control.pause().await.unwrap();
            recorder.recognition.reopen();
            control.resume().await.unwrap();
            until_state(&control, SessionState::Listening).await;
            io.brain_inputs.lock().unwrap().clear();
            say("Repeat.");
            let repeated = until_text(&io, "open notepad\n").await;
            assert!(!repeated.contains("what is on my screen") && !repeated.contains("Repeat."));
            until_state(&control, SessionState::Running).await;
            // Pause and Resume, as the window does it: the task is named again.
            control.pause().await.unwrap();
            recorder.recognition.reopen();
            control.resume().await.unwrap();
            until_state(&control, SessionState::Listening).await;
            let go_on = "Continue the same task from where you paused. Stop if complete or blocked.";
            control.command(go_on.into()).await.unwrap();
            let told = until_text(&io, go_on).await;
            assert!(told.contains("1. open notepad\n   This is not finished."), "{told}");
            until_state(&control, SessionState::Running).await;
            // "Stop what you are doing" ends the task and goes on listening, also with something else to do.
            say("Stop what you're doing now.");
            until_state(&control, SessionState::Listening).await;
            assert!(deskdive::ending::halted() && !deskdive::ending::halted());
            say("open the calculator");
            let told = until_text(&io, "open the calculator\n").await;
            assert!(!told.contains("open notepad"), "{told}");
            until_state(&control, SessionState::Running).await;
            tokio::time::sleep(Duration::from_millis(4100)).await;
            say("Stop what you're doing now and navigate to example.com.");
            let told = until_text(&io, "navigate to example.com\n").await;
            assert!(!told.contains("calculator"), "{told}");
            until_state(&control, SessionState::Running).await;
            assert!(!deskdive::ending::halted());
            // Muting keeps the task. After unmuting, "stop" is heard while it still works.
            control.set_muted(true).await.unwrap();
            assert_eq!(control.status().await.unwrap().state, SessionState::Running);
            recorder.recognition.reopen();
            control.set_muted(false).await.unwrap();
            assert_eq!(control.status().await.unwrap().state, SessionState::Running);
            recorder.recognition.push(Ok(SpeechStarted));
            recorder.recognition.push(Ok(Final("Stop.".into())));
            until_state(&control, SessionState::Terminated).await;
        });
}
