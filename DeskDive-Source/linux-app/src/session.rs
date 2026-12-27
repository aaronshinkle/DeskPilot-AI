//! One run, from its first request to its real end: the double-check, pause and resume, a changed
//! task, and what the window is told meanwhile. The Windows window has the same loop in
//! engine-dll/src/lib.rs. Change both.
use crate::{engine::EngineEvent, hear::Cleaner, voice::LiveVoiceOp};
use deskdive::{
    control::{self, ControlHandle, SessionEvent, SessionState},
    desktop::{aim, mark, terminal},
    diary,
    ending::{self, Ending, Later, More, whole_tasks},
    models::{Ctx, Input, Output, Pcm, Speech, SpeechEvent, motor},
    overlay::meter,
    pace, reader, steps,
};
use futures::StreamExt;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{broadcast::error::RecvError, mpsc::UnboundedReceiver, watch};

/// How a run begins.
pub struct Job {
    /// Empty for a spoken session.
    pub text: String,
    /// "scroll down" and the like, which need no AI.
    pub quick: bool,
    pub voice: bool,
    pub muted: bool,
    /// `continuous_mode` of the settings file.
    pub continuous: Option<bool>,
}

/// What the AI said, and what of it the person has seen.
struct Talk<'a, E: Fn(EngineEvent)> {
    emit: &'a E,
    /// Everything shown since the last request.
    said: String,
    answer: String,
    /// The answer to our own check. Shown only when it says something new.
    held: Option<String>,
}

impl<E: Fn(EngineEvent)> Talk<'_, E> {
    fn show(&mut self, text: String) {
        self.said.push_str(&text);
        (self.emit)(EngineEvent::Answer(text));
    }
    fn hear(&mut self, delta: String) {
        self.answer.push_str(&delta);
        match &mut self.held {
            Some(text) => text.push_str(&delta),
            None => self.show(delta),
        }
    }
    /// What was kept back as a mere reply to our own check, when the check ends some other way.
    fn show_held(&mut self) {
        if let Some(text) = self.held.take()
            && !text.trim().is_empty()
            && !text.contains("TASK_COMPLETE")
        {
            self.show(format!("\n{text}"));
        }
    }
    fn fresh(&mut self) {
        self.said.clear();
        self.answer.clear();
        self.held = None;
    }
}

fn name(state: SessionState) -> String {
    let value = serde_json::to_value(state).unwrap_or_default();
    value.as_str().unwrap_or_default().to_owned()
}

/// Returns how it ended and what the AI said last.
pub async fn drive<E: Fn(EngineEvent)>(
    ctl: &ControlHandle,
    job: Job,
    mut stop: watch::Receiver<bool>,
    mut ops: UnboundedReceiver<LiveVoiceOp>,
    emit: &E,
) -> Result<(String, String), String> {
    terminal::heard(&job.text);
    let voice = job.voice;
    let whole = job.continuous != Some(false);
    whole_tasks(whole);
    let mut muted = job.muted;
    if voice && muted {
        let _ = ctl.set_muted(true).await;
    }
    let mut events = ctl.events().await.map_err(|e| format!("event stream: {e}"))?;
    let mut talk = Talk { emit, said: String::new(), answer: String::new(), held: None };
    let mut ending = Ending::of(&job.text);
    let mut typed = !job.text.trim().is_empty();
    let mut quick = typed && job.quick;
    let mut running = false;
    // The person chose Text Only: the microphone is off and the session ends after this task.
    let mut text_only = false;
    // A check that waits for what may still come, such as the next level of a game.
    let mut later = Later::default();
    let mut outcome = "stopped";
    let mut tick = tokio::time::interval(Duration::from_millis(80));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    if typed && !*stop.borrow() {
        ctl.command(pace::task(&job.text, whole)).await.map_err(|e| format!("submit task: {e}"))?;
    }

    loop {
        tokio::select! {
            biased;
            _ = stop.changed() => {
                outcome = "stopped";
                break;
            }
            event = events.recv() => {
                let event = match event {
                    Ok(event) => event,
                    // Too many messages at once: some were dropped. Catch up from the current
                    // state instead of ending the run.
                    Err(RecvError::Lagged(_)) => match ctl.status().await {
                        Ok(status) => SessionEvent::State(status.state),
                        Err(_) => return Err("The engine ended unexpectedly.".into()),
                    },
                    Err(RecvError::Closed) => return Err("The engine ended unexpectedly.".into()),
                };
                match event {
                    SessionEvent::State(state) => {
                        let pause = if state == SessionState::Paused {
                            let status = ctl.status().await.ok();
                            status.and_then(|s| s.pause_cause).map(|cause| format!("{cause:?}"))
                        } else {
                            None
                        };
                        // The person spoke before the check was made. The task before is over as it
                        // is, and nothing of it may count for the new one.
                        if state == SessionState::Running && later.cancel() {
                            talk.show_held();
                            emit(EngineEvent::Turn("completed".into()));
                            talk.answer.clear();
                            typed = false;
                            ending = Ending::default();
                            mark::forget();
                        }
                        emit(EngineEvent::State { state: name(state), pause });
                        match state {
                            SessionState::Paused | SessionState::Editing => later.pause(typed && !voice),
                            SessionState::Ready | SessionState::Listening => {}
                            _ => {
                                later.cancel();
                            }
                        }
                        match state {
                            // A retry after an error starts clean.
                            SessionState::Running => {
                                running = true;
                                outcome = "stopped";
                            }
                            SessionState::Paused | SessionState::Editing => {
                                running = false;
                                // In Voice Mode the next words may be a new task.
                                typed &= !voice;
                                // The check is off. What the AI said meanwhile must not surface
                                // in the next answer.
                                talk.show_held();
                                // The next picture may be of another task.
                                mark::forget();
                                if voice {
                                    talk.answer.clear();
                                    ending = Ending::default();
                                }
                            }
                            SessionState::Terminated => break,
                            // Told to stop: the task is over, whatever is left of it, and nobody
                            // asks the AI about that.
                            SessionState::Ready | SessionState::Listening if running && ending::halted() => {
                                later.cancel();
                                while let Some(step) = steps::take() {
                                    emit(EngineEvent::Step(step));
                                }
                                talk.held = None;
                                talk.show("\nStopped, as you said. I am still listening.".into());
                                emit(EngineEvent::Turn("completed".into()));
                                running = false;
                                typed = false;
                                talk.answer.clear();
                                ending = Ending::default();
                                mark::forget();
                            }
                            SessionState::Ready | SessionState::Listening if later.resume() => {
                                running = true;
                                talk.held = Some(String::new());
                            }
                            SessionState::Ready | SessionState::Listening if running && !later.waiting() => {
                                // Steps come on their own channel and may still be waiting there.
                                while let Some(step) = steps::take() {
                                    ending.step();
                                    emit(EngineEvent::Step(step));
                                }
                                let acted = ending.acted();
                                ending.lively = control::lively();
                                let more = if (typed || voice) && whole && !quick && outcome != "failed" {
                                    ending.next(&talk.answer, !typed)
                                } else {
                                    None
                                };
                                // "Close the pop-up" is one thing. Asked whether all of it is done,
                                // the AI finds more to close.
                                let more = more.filter(|more| {
                                    typed || *more != More::Check || !control::heard::small()
                                });
                                if let Some(text) = talk.held.take()
                                    && (acted || !text.contains("TASK_COMPLETE"))
                                {
                                    talk.show(format!("\n{text}"));
                                }
                                // When it cannot be asked, for example because the person just
                                // began to speak, the task is over.
                                let waits = more == Some(More::Check) && ending.lively;
                                if waits {
                                    later.wait();
                                }
                                if let Some(more) = more
                                    && (waits || ctl.command(more.text().into()).await.is_ok())
                                {
                                    emit(EngineEvent::Diary(match more {
                                        More::Check => "The AI stopped. Asking it once whether everything is done.",
                                        More::Act => "The AI wrote its action as text, so nothing was done. Asking for it again.",
                                        More::GoOn => "The AI wants another turn. The task goes on.",
                                    }.into()));
                                    // The person has the answer already, so the window can say
                                    // what is still going on.
                                    if more == More::Check && talk.answer.contains("TASK_COMPLETE") {
                                        emit(EngineEvent::Checking);
                                    }
                                    talk.answer.clear();
                                    talk.held = Some(String::new());
                                } else {
                                    let result = if outcome == "failed" {
                                        "failed"
                                    } else if talk.answer.contains("NEEDS_INPUT") {
                                        "needs_input"
                                    } else {
                                        "completed"
                                    };
                                    if quick && result == "completed" && talk.answer.is_empty() {
                                        talk.show("Done.".into());
                                    }
                                    emit(EngineEvent::Turn(result.into()));
                                    // The next words may answer it.
                                    control::heard::answered(&talk.answer);
                                    if !voice || text_only {
                                        outcome = result;
                                        break;
                                    }
                                    running = false;
                                    typed = false;
                                    talk.answer.clear();
                                    ending = Ending::default();
                                    mark::forget();
                                }
                            }
                            _ => {}
                        }
                    }
                    SessionEvent::Text(delta) => talk.hear(delta),
                    SessionEvent::Learned { fresh } => emit(EngineEvent::Note(
                        "MEMORY",
                        if fresh {
                            "Remembered how this was done, for the next time."
                        } else {
                            "Done before. Using what worked then."
                        }.into(),
                    )),
                    SessionEvent::Error(text) => {
                        talk.show_held();
                        emit(EngineEvent::Error(text.chars().take(600).collect()));
                        outcome = "failed";
                        later.hurry();
                    }
                }
            }
            Some(op) = ops.recv() => {
                let editing = || async {
                    ctl.status().await.is_ok_and(|s| s.state == SessionState::Editing)
                };
                let done = match op.clone() {
                    LiveVoiceOp::Command(text) => {
                        if editing().await && ctl.resume().await.is_err() {
                            emit(EngineEvent::Rejected("the new instruction"));
                            continue;
                        }
                        terminal::heard(&text);
                        mark::forget();
                        let sent = ctl.command(pace::task(&text, whole)).await;
                        // When it was not taken, the task before goes on, with its own answer and
                        // its own check.
                        if sent.is_ok() {
                            later.cancel();
                            talk.fresh();
                            ending = Ending::of(&text);
                            // "Resume" for a spoken task: nobody asked that one for the closing words.
                            typed = !(voice && pace::carries_on(&text));
                            quick = false;
                        }
                        sent
                    }
                    LiveVoiceOp::Pause => ctl.pause().await,
                    LiveVoiceOp::Resume => ctl.resume().await,
                    LiveVoiceOp::Edit => ctl.begin_edit().await,
                    LiveVoiceOp::CancelEdit if editing().await => ctl.pause().await,
                    LiveVoiceOp::SetMuted(off) if voice => ctl.set_muted(off).await,
                    LiveVoiceOp::TextOnly if voice => {
                        text_only = true;
                        ctl.set_muted(true).await
                    }
                    LiveVoiceOp::VoiceAgain if voice => {
                        text_only = false;
                        ctl.set_muted(false).await
                    }
                    _ => continue,
                };
                if done.is_err() {
                    emit(EngineEvent::Rejected(op.label()));
                    continue;
                }
                match op {
                    LiveVoiceOp::SetMuted(off) => muted = off,
                    LiveVoiceOp::TextOnly => muted = true,
                    LiveVoiceOp::VoiceAgain => muted = false,
                    _ => continue,
                }
                if muted {
                    emit(EngineEvent::MicLevel(0.0));
                }
                // Nothing is being worked on, so there is no task to wait for. Paused and Editing
                // keep theirs.
                if text_only
                    && !running
                    && ctl.status().await.is_ok_and(|s| {
                        matches!(s.state, SessionState::Ready | SessionState::Listening)
                    })
                {
                    outcome = "ended";
                    break;
                }
            }
            _ = meter::next_click() => emit(EngineEvent::Click),
            _ = meter::next_swing() => emit(EngineEvent::Swing),
            text = aim::next_report() => emit(EngineEvent::Note("CLICK", text)),
            text = diary::next() => emit(EngineEvent::Diary(text)),
            text = diary::next_network() => emit(EngineEvent::Network {
                waiting: !text.starts_with(diary::BACK),
                text,
            }),
            step = steps::next() => {
                ending.step();
                if let Some(text) = talk.held.take() {
                    talk.show(format!("\n{text}"));
                }
                emit(EngineEvent::Step(step));
            }
            _ = later.due(), if later.waiting() => {
                later.cancel();
                let ask = format!("{}{}", More::Check.text(), ending::NEXT_LEVEL);
                // Stop must not wait for this.
                let sent = tokio::select! {
                    biased;
                    _ = stop.changed() => break,
                    sent = ctl.command(ask) => sent,
                };
                if sent.is_err() {
                    talk.show_held();
                    emit(EngineEvent::Diary("The last check could not be made, so the task ends with what the AI said.".into()));
                    let result = if outcome == "failed" { "failed" } else { "completed" };
                    emit(EngineEvent::Turn(result.into()));
                    if !voice || text_only {
                        outcome = result;
                        break;
                    }
                    running = false;
                    typed = false;
                    talk.answer.clear();
                    ending = Ending::default();
                    mark::forget();
                }
            }
            text = motor::quick::next_report() => emit(EngineEvent::Note("QUICK", text)),
            text = reader::next_report() => emit(EngineEvent::Note("READ", text)),
            _ = tick.tick(), if voice => {
                // The newest of seven bars, 0 to 15.
                let level = if muted { 0.0 } else { meter::bars()[6] as f32 / 15.0 };
                emit(EngineEvent::MicLevel(level));
            }
        }
    }
    Ok((outcome.to_owned(), talk.said))
}

/// DeskPilot is speaking, so the microphone hears DeskPilot.
pub static HUSH: AtomicBool = AtomicBool::new(false);

/// Speech recognition that tells the window what was heard, and drops noise and our own voice.
pub struct Listener {
    pub inner: Arc<dyn Speech>,
    pub heard: Arc<dyn Fn(String) + Send + Sync>,
    /// For the log: why something that was picked up led to nothing.
    pub note: Arc<dyn Fn(String) + Send + Sync>,
    /// Names from the person's own list. What sounds much like one of them becomes it.
    pub names: Vec<String>,
}

impl Speech for Listener {
    fn open(&self, ctx: Ctx, pcm: Input<Pcm>) -> Output<SpeechEvent> {
        let heard = self.heard.clone();
        let note = self.note.clone();
        let tell = self.note.clone();
        let names = self.names.clone();
        let mut cleaner = Cleaner::default();
        let (mut frames, mut told) = (0u32, false);
        let pcm = pcm
            .map(move |frame| {
                let frame = cleaner.clean(&frame);
                frames += 1;
                if !told && frames > 200 {
                    told = true;
                    tell(format!("Listening. Loudness of the microphone: {:.0}.", cleaner.raw()));
                }
                frame
            })
            .boxed();
        self.inner
            .open(ctx, pcm)
            .map(move |event| match event {
                Ok(SpeechEvent::Final(text)) => {
                    if HUSH.load(Ordering::Acquire) || noise(&text) {
                        note("A sound was picked up, but no words were understood in it.".into());
                        return Ok(SpeechEvent::Final(String::new()));
                    }
                    let right = crate::names::fix(&text, &names);
                    if right != text {
                        note(format!("Sounded like \"{}\". A name from your list was put in.", text.trim()));
                    }
                    let text = right;
                    terminal::heard(&text);
                    heard(text.trim().to_owned());
                    Ok(SpeechEvent::Final(text))
                }
                other => other,
            })
            .boxed()
    }
}

fn noise(text: &str) -> bool {
    let text = text.trim();
    let caption = (text.starts_with('[') && text.ends_with(']'))
        || (text.starts_with('(') && text.ends_with(')'));
    let words = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    caption
        || matches!(
            words.as_str(),
            "" | "you" | "thank you" | "thanks for watching" | "thank you for watching" | "bye"
                | "uh" | "um" | "hmm" | "mhm" | "mm hmm"
        )
}

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../tests/control_support.rs"]
mod support;

#[cfg(test)]
mod tests {
    use super::{support::*, *};
    use deskdive::models::BrainEvent;
    use std::sync::Mutex;
    use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

    /// These share the engine's report channels, so one at a time.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    struct Stage {
        harness: Arc<Harness>,
        ops: UnboundedSender<LiveVoiceOp>,
        stop: watch::Sender<bool>,
        seen: Arc<Mutex<Vec<EngineEvent>>>,
        run: tokio::task::JoinHandle<Result<(String, String), String>>,
        turns: usize,
    }

    impl Stage {
        async fn new(text: &str, voice: bool) -> Self {
            let harness = Arc::new(Harness::default());
            let ctl = harness.start().await;
            let (ops, ops_rx) = unbounded_channel();
            let (stop, stop_rx) = watch::channel(false);
            let seen = Arc::<Mutex<Vec<EngineEvent>>>::default();
            let list = seen.clone();
            let job = Job { text: text.into(), quick: false, voice, muted: false, continuous: Some(true) };
            let run = tokio::spawn(async move {
                let emit = |event| list.lock().unwrap().push(event);
                let result = drive(&ctl, job, stop_rx, ops_rx, &emit).await;
                let _ = ctl.stop().await;
                result
            });
            Self { harness, ops, stop, seen, run, turns: 0 }
        }
        /// The AI answers the next request with these words.
        async fn answer(&mut self, text: &str) {
            let turn = self.turns;
            self.until(|s| s.harness.brains.lock().unwrap().len() > turn).await;
            self.turns += 1;
            let tx = self.harness.brains.lock().unwrap()[turn].1.clone();
            let _ = tx.unbounded_send(BrainEvent::TextDelta(text.into()));
            let _ = tx.unbounded_send(BrainEvent::Finished);
        }
        async fn until(&self, ready: impl Fn(&Self) -> bool) {
            for _ in 0..500 {
                if ready(self) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("nothing came: {:?}", self.seen.lock().unwrap());
        }
        fn has(&self, wanted: impl Fn(&EngineEvent) -> bool) -> bool {
            self.seen.lock().unwrap().iter().any(wanted)
        }
        fn state(&self, wanted: &str) -> bool {
            self.has(|e| matches!(e, EngineEvent::State { state, .. } if state == wanted))
        }
        async fn end(self) -> (String, String) {
            let limit = Duration::from_secs(10);
            tokio::time::timeout(limit, self.run).await.expect("still running").unwrap().unwrap()
        }
    }

    #[tokio::test]
    async fn a_claim_to_be_done_is_checked_once_and_the_plain_yes_is_not_shown() {
        let _one = ONE.lock().await;
        let mut s = Stage::new("Put the report into the folder", false).await;
        s.until(|s| s.state("running")).await;
        for _ in 0..5 {
            steps::report(&"click", "Save", 1, &"verified", Duration::ZERO, Duration::ZERO);
        }
        s.answer("The report is in the folder.\nTASK_COMPLETE").await;
        s.answer("TASK_COMPLETE").await;
        s.until(|s| s.has(|e| matches!(e, EngineEvent::Turn(_)))).await;
        assert!(s.has(|e| matches!(e, EngineEvent::Checking)));
        assert_eq!(s.seen.lock().unwrap().iter().filter(|e| matches!(e, EngineEvent::Step(_))).count(), 5);
        let (result, said) = s.end().await;
        assert_eq!(result, "completed");
        assert_eq!(said.matches("TASK_COMPLETE").count(), 1, "{said}");
        assert!(said.contains("The report is in the folder."));
    }

    #[tokio::test]
    async fn a_question_for_the_person_ends_the_run_at_once() {
        let _one = ONE.lock().await;
        let mut s = Stage::new("Book the usual room", false).await;
        s.answer("Which day? NEEDS_INPUT").await;
        let (result, said) = s.end().await;
        assert_eq!((result.as_str(), said.as_str()), ("needs_input", "Which day? NEEDS_INPUT"));
    }

    #[tokio::test]
    async fn a_task_can_be_paused_resumed_and_changed() {
        let _one = ONE.lock().await;
        let mut s = Stage::new("Sort the pictures", false).await;
        s.until(|s| s.state("running")).await;
        s.ops.send(LiveVoiceOp::Pause).unwrap();
        s.until(|s| s.state("paused")).await;
        assert!(!s.run.is_finished(), "a pause is not the end");
        s.ops.send(LiveVoiceOp::Resume).unwrap();
        s.until(|s| s.state("ready")).await;
        s.turns = s.harness.brains.lock().unwrap().len();
        s.ops.send(LiveVoiceOp::Command("Sort the music instead".into())).unwrap();
        s.answer("Which folder? NEEDS_INPUT").await;
        assert_eq!(s.end().await.0, "needs_input");
    }

    #[tokio::test]
    async fn stop_ends_a_paused_task_too() {
        let _one = ONE.lock().await;
        let s = Stage::new("Sort the pictures", false).await;
        s.until(|s| s.state("running")).await;
        s.ops.send(LiveVoiceOp::Pause).unwrap();
        s.until(|s| s.state("paused")).await;
        s.stop.send(true).unwrap();
        assert_eq!(s.end().await.0, "stopped");
    }

    #[test]
    fn captions_and_stock_phrases_are_noise_but_requests_are_not() {
        for text in ["", " ... ", "[BLANK_AUDIO]", "(music)", "Thank you.", "Bye!"] {
            assert!(noise(text), "{text}");
        }
        for text in ["Go to you", "stop", "Thank you, now open the editor", "example.com"] {
            assert!(!noise(text), "{text}");
        }
    }
}
