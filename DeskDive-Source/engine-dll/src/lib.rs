//! The host copies UTF-8 JSON from an owned queue. No callbacks into managed code.
// Doctor, usage, keys, recording and the terminal view: the command-line program, compiled in.
#[allow(dead_code)]
#[path = "../../src/main.rs"]
mod commands;

mod codex;
mod speech;
mod teach;

use deskdive::{
    audio::{self, AudioBackend},
    config::{AppConfig, EnvFileStore, RoleRoute, SecretValue},
    control::{ControlConfig, ControlHandle, DesktopClaim, SessionEvent, SessionState},
    desktop::{self, DesktopBackend, aim, mark},
    ending::{Ending, More},
    overlay::{self, Overlay, meter},
    models::{brain, motor},
    pace,
    telemetry::JsonlLedger,
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    ffi::{CStr, c_char},
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::sync::{broadcast::error::RecvError, mpsc, watch};
type Result<T> = std::result::Result<T, String>;
static NEXT: AtomicU64 = AtomicU64::new(1);
static SLOT: Mutex<Option<Arc<Run>>> = Mutex::new(None);
struct Run {
    id: u64,
    voice: bool,
    done: AtomicBool,
    inbox: mpsc::Sender<(i32, String)>,
    cancel: watch::Sender<bool>,
    events: Mutex<VecDeque<Vec<u8>>>,
    desktop: Mutex<Option<Arc<dyn DesktopBackend>>>,
    #[cfg(feature = "fixture")]
    fake: Arc<desktop::FakeDesktop>,
}
impl Run {
    fn emit(&self, v: Value) {
        let mut q = self.events.lock().unwrap_or_else(|p| p.into_inner());
        if q.len() >= 2048 {
            q.pop_front();
        }
        q.push_back(v.to_string().into_bytes());
    }
    fn finish(&self, result: &str) {
        self.desktop
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        self.emit(json!({"event":"finished","result":result,"run":self.id}));
        self.done.store(true, Ordering::Release);
    }
}
/// Lets go of every key and mouse button the run may still hold.
fn release(run: &Run) -> bool {
    let desk = run
        .desktop
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let Some(desk) = desk else { return true };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .is_ok_and(|rt| rt.block_on(desk.release_all_inputs()).is_ok())
}
fn lookup(id: u64) -> Option<Arc<Run>> {
    SLOT.lock().ok()?.as_ref().filter(|r| r.id == id).cloned()
}
fn protect<T: Default>(f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_default()
}
// Input strings must be NUL-terminated, valid for the call only.
unsafe fn string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .ok()
        .map(str::to_owned)
}
// Runs this process's own command line. Only for a separate copy of the program, never beside a run.
#[unsafe(no_mangle)]
pub extern "C" fn dp_command() -> i32 {
    catch_unwind(commands::run_command).map_or(1, i32::from)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dp_start(
    path: *const c_char,
    prompt: *const c_char,
    notes: *const c_char,
    voice: i32,
) -> u64 {
    protect(|| {
        let (Some(path), Some(text), Some(notes)) =
            (unsafe { string(path) }, unsafe { string(prompt) }, unsafe {
                string(notes)
            })
        else {
            return 0;
        };
        let mut slot = SLOT.lock().unwrap();
        if slot
            .as_ref()
            .is_some_and(|r| !r.done.load(Ordering::Acquire))
        {
            return 0;
        }
        let (inbox, rx) = mpsc::channel(32);
        let (cancel, stop) = watch::channel(false);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let run = Arc::new(Run {
            id,
            voice: voice != 0,
            done: false.into(),
            inbox,
            cancel,
            events: Mutex::default(),
            desktop: Mutex::default(),
            #[cfg(feature = "fixture")]
            fake: Arc::new(desktop::FakeDesktop::new().striped()),
        });
        let r = run.clone();
        if std::thread::Builder::new().name("DeskPilot session".into()).spawn(move||{
 deskdive::diary::keep_warnings();
 let result=catch_unwind(AssertUnwindSafe(||{
 let _mode=meter::ModeLease::acquire(r.voice).ok_or("busy")?;
 #[cfg(feature="test-typing")]
 r.emit(json!({"event":"log","text":"TEST BUILD: short texts are typed without asking. Never for a release."}));
 let rt=tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().map_err(|_|"runtime")?;
 rt.block_on(session(&r,path.into(),text,notes,rx,stop))
 }));
 deskdive::control::forget_clicks();
 for text in deskdive::diary::rest(){r.emit(json!({"event":"log","text":text}));}
 match result {
 Ok(Ok(outcome))=>r.finish(outcome),
 // An error skips the normal ending, so let go of the inputs here.
 other=>{release(&r);r.emit(json!({"event":"error","reason":other.ok().and_then(|v|v.err()).unwrap_or_else(||"engine panic".into())}));r.finish("failed")}
 }
 }).is_err(){return 0}
        *slot = Some(run);
        id
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dp_send(id: u64, op: i32, text: *const c_char) -> i32 {
    protect(|| {
        let Some(r) = lookup(id) else { return 0 };
        if r.done.load(Ordering::Acquire) || !(1..=11).contains(&op) {
            return 0;
        }
        if op >= 10 {
            speech::HUSH.store(op == 10, Ordering::Release);
            return 1;
        }
        let s = if op == 1 {
            let Some(s) = (unsafe { string(text) }) else {
                return 0;
            };
            s
        } else {
            String::new()
        };
        r.inbox.try_send((op, s)).is_ok() as i32
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn dp_stop(id: u64) -> i32 {
    // Called by a dedicated cancellation thread, never by the UI or watchdog.
    // Invalidate queued actions first. Release the driver's tracked inputs even
    // if the run loop is blocked and cannot receive the cancellation message.
    protect(|| {
        let Some(r) = lookup(id) else { return 0 };
        let _ = r.cancel.send(true);
        release(&r) as i32
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn dp_done(id: u64) -> i32 {
    protect(|| lookup(id).is_none_or(|r| r.done.load(Ordering::Acquire)) as i32)
}
// Positive = bytes copied, negative = required capacity. Zero means no events.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dp_poll(id: u64, buf: *mut u8, capacity: i32) -> i32 {
    protect(|| {
        let Some(r) = lookup(id) else { return 0 };
        let mut q = r.events.lock().unwrap();
        let Some(v) = q.front() else { return 0 };
        let n = v.len() as i32;
        if buf.is_null() || capacity < n {
            return -n;
        }
        unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), buf, v.len()) }
        q.pop_front();
        n
    })
}
async fn session(
    r: &Run,
    path: PathBuf,
    text: String,
    notes: String,
    mut inbox: mpsc::Receiver<(i32, String)>,
    mut stop: watch::Receiver<bool>,
) -> Result<&'static str> {
    let source = std::fs::read_to_string(&path).map_err(|_| "config unavailable")?;
    let choice = std::env::var("DESKPILOT_SPEECH").unwrap_or_default();
    let online = r.voice && choice == "online";
    let mut app = AppConfig::from_toml_str(&if online {
        format!("{source}\n{}", speech::ONLINE)
    } else {
        source
    })
    .map_err(|_| "invalid config")?;
    if online {
        app.routing.speech = speech::ONLINE_NAME.into();
    }
    if !r.voice {
        app.routing.speech = "disabled".into();
    }
    // The window asks for this with its fastest Speed settings. The settings file stays as it is.
    if std::env::var("DESKPILOT_STEPS").is_ok_and(|on| on == "1") {
        app.control.action_block_enabled = true;
    }
    let quick_clicks = std::env::var("DESKPILOT_QUICK").is_ok_and(|on| on == "1");
    motor::quick::set_on(quick_clicks);
    // "Open Paint" and "open Downloads" need no model. The practice engine opens nothing.
    deskdive::control::opening::set_on(!cfg!(feature = "fixture"));
    deskdive::control::heard::forget();
    if quick_clicks {
        app.control.action_block_enabled = true;
    }
    aim::set_mode(match std::env::var("DESKPILOT_CLICKCHECK").as_deref() {
        Ok("report") => aim::Mode::Report,
        Ok("stop") => aim::Mode::Stop,
        _ => aim::Mode::Off,
    });
    // A ring in the model's next picture, where its last click landed.
    aim::forget_names();
    mark::set_on(std::env::var("DESKPILOT_RING").is_ok_and(|on| on == "1"));
    desktop::icons::forget();
    desktop::listing::set_on(std::env::var("DESKPILOT_LIST").is_ok_and(|on| on == "1"));
    deskdive::reader::allow(std::env::var("DESKPILOT_READER").is_ok_and(|on| on == "1"));
    pace::apply(
        &mut app,
        &std::env::var("DESKPILOT_EFFORT").unwrap_or_default(),
    );
    brain::loose::set_model(match &app.routing.brain {
        RoleRoute::WithModel { model, .. } => model,
        RoleRoute::Named(name) => {
            let service = app.providers.get(name);
            service.and_then(|s| s.model.as_deref()).unwrap_or_default()
        }
    });
    // People pause inside a sentence, above all before a name. 600 ms cut
    // "go to ... drudgereport.com" into separate requests.
    app.control.min_silence_ms = app.control.min_silence_ms.max(1400);
    if online || choice == "large" {
        // An early try at every short pause costs money online and time locally.
        app.control.early_asr_ms = app.control.min_silence_ms;
    }
    let root = path.parent().ok_or("config directory")?;
    let _claim = DesktopClaim::try_acquire(&root.join("run")).map_err(|_| "desktop in use")?;
    // ChatGPT through the Codex program. It lives as long as this session.
    let _codex = codex::wire(&mut app, root, &codex::told()).await?;
    let ledger = Arc::new(JsonlLedger::new(root.join("telemetry")).map_err(|_| "telemetry")?);
    let store = EnvFileStore::new(root.join("env"));
    let costs = deskdive::telemetry::usage::auxiliary_usage_sink(ledger.clone());
    let (mut models, runtime, _) = deskdive::embedded::bind_runtime(&app, &store, ledger)
        .map_err(|e| format!("model settings: {e}"))?;
    // The key goes from the key store to the one place that sends it, like the keys of the models.
    let google = if quick_clicks {
        let saved = store.lookup("gemini").ok().flatten();
        saved.or_else(|| std::env::var("GEMINI_API_KEY").ok().map(SecretValue::new))
    } else {
        None
    };
    if quick_clicks && google.is_none() {
        motor::quick::set_on(false);
        r.emit(json!({"event":"quick","text":"No Google Gemini key is saved, so quick clicks are off for this task."}));
    }
    let hears = !cfg!(feature = "fixture") && std::env::var("DESKPILOT_PCSOUND").is_ok_and(|on| on == "1");
    audio::played::set_on(hears);
    desktop::motion::forget();
    if online {
        speech::HUSH.store(false, Ordering::Release);
        models.speech = Arc::new(speech::Online {
            inner: models.speech,
            run: r.id,
        });
    }
    let ui = &app.ui;
    let hud = overlay::HudOptions {
        share_annotations: ui.share_annotations,
        scale: ui.hud_scale,
        anchor: ui.hud_anchor,
        style: ui.hud_style,
        skin: ui.skin.clone(),
        monitor_id: app.control.monitor_id.clone(),
        locale: ui
            .locale
            .as_deref()
            .and_then(deskdive::i18n::Locale::from_tag)
            .unwrap_or_else(deskdive::i18n::Locale::detect_system),
        ..Default::default()
    };
    #[cfg(feature = "fixture")]
    let desk: Arc<dyn DesktopBackend> = r.fake.clone();
    #[cfg(not(feature = "fixture"))]
    let desk: Arc<dyn DesktopBackend> =
        desktop::platform_desktop().map_err(|_| "desktop unavailable")?;
    let view: Arc<dyn Overlay> = if cfg!(feature = "fixture") && !cfg!(feature = "fixture-hud") {
        Arc::new(overlay::NoopOverlay::new())
    } else {
        overlay::platform_overlay_with_options(hud).map_err(|_| "overlay unavailable")?
    };
    let mic: Option<Arc<dyn AudioBackend>> = if !r.voice {
        None
    } else if cfg!(feature = "fixture") {
        Some(Arc::new(audio::MockAudio::new()))
    } else {
        Some(audio::platform_audio().map_err(|_| "audio unavailable")?)
    };
    if *stop.borrow() {
        return Ok("stopped");
    }
    if let Some(key) = google {
        models.motor = Arc::new(
            motor::quick::Picker::new(models.motor, desk.clone(), key, Some(costs))
                .map_err(|e| e.to_string())?,
        );
    }
    *r.desktop.lock().unwrap() = Some(desk.clone());
    // Ten seconds is too short to read a card that shows a long text.
    let settings = ControlConfig {
        review_timeout: Duration::from_secs(60),
        settle: true,
        chances: 5,
        // The window sets this to its own file while "remember how tasks were done" is on.
        learned: std::env::var_os("DESKPILOT_LEARNED")
            .filter(|file| !file.is_empty())
            .map(Into::into),
        notes: pace::notes(&notes, app.control.action_block_enabled),
        ..ControlConfig::from(&app)
    };
    // Always understood on this PC: what a film or a call says is not sent anywhere as sound.
    #[cfg(windows)]
    if hears && let Some(run) = lookup(r.id) {
        let ear = deskdive::models::speech::build(&speech::played(), None).map_err(|e| format!("PC sound: {e}"))?;
        tokio::spawn(audio::played::listen(
            ear,
            settings.clone(),
            || speech::HUSH.load(Ordering::Acquire),
            move |text| run.emit(json!({"event":"log","text":format!("The PC played: \"{text}\"")})),
        ));
    }
    let ctl = ControlHandle::start_with_runtime(settings, desk.clone(), view, mic, models, runtime)
        .await
        .map_err(|_| "control startup")?;
    let mut events = ctl.events().await.map_err(|_| "events")?;
    let initial = ctl.status().await.map_err(|_| "initial state")?;
    r.emit(json!({"event":"state","state":initial.state,"voice":r.voice,"muted":false}));
    #[cfg(feature = "fixture")]
    if text == "__fixture_hang__" {
        // Only the in-memory fake driver is available in this build. Simulate
        // a mouse-down and a key chord stalled between its down and up edges.
        use desktop::{MouseButton, Primitive};
        let id = r
            .fake
            .observe(Default::default())
            .await
            .map_err(|_| "observe")?
            .observation_id;
        r.fake
            .apply(
                id,
                Primitive::Press {
                    button: MouseButton::Left,
                },
                Default::default(),
            )
            .await
            .map_err(|_| "press")?;
        let mut chord = r.fake.apply(
            id,
            Primitive::Key {
                chord: vec!["Ctrl".into(), "a".into()],
            },
            Default::default(),
        );
        std::future::poll_fn(|cx| {
            assert!(chord.as_mut().poll(cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        r.emit(
            json!({"event":"stuck","held":r.fake.held_buttons().len()+r.fake.held_keys().len()}),
        );
        loop {
            std::thread::park();
        }
    }
    deskdive::ending::halted();
    let whole = app.control.continuous_mode != Some(false);
    deskdive::ending::whole_tasks(whole);
    let mut clock = tokio::time::interval(Duration::from_millis(80));
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut muted = false;
    // The user chose Text Only: the microphone is off and the session closes after the current task.
    let mut text_only = false;
    let mut answer = String::new();
    let mut ending = Ending::of(&text);
    // The answer to our own check. Shown only when it says something new.
    let mut held: Option<String> = None;
    let mut typed = !text.is_empty();
    let mut running = false;
    let mut outcome = "stopped";
    let mut quick = false;
    // A check that waits for what may still come, such as the next level.
    let mut later = deskdive::ending::Later::default();
    if typed && !*stop.borrow() {
        // "scroll down", "next tab" and the like need no model, but only in their exact words.
        quick = deskdive::control::instant_command(&text);
        let task = pace::task(&text, app.control.continuous_mode != Some(false));
        ctl.command(task).await.map_err(|e| e.to_string())?;
    }
    loop {
        tokio::select! {biased;
        _=stop.changed()=>break,
        event=events.recv()=>match match event{
        Ok(event)=>event,
        // Too many messages at once: some were dropped. Catch up from the current state instead of ending the run.
        Err(RecvError::Lagged(_))=>SessionEvent::State(ctl.status().await.map_err(|_|"status")?.state),
        Err(RecvError::Closed)=>return Err("event channel".into()),
        }{
        SessionEvent::State(state)=>{
        let pause=if state==SessionState::Paused{ctl.status().await.ok().and_then(|s|s.pause_cause).map(|s|format!("{s:?}"))}else{None};
        // The user spoke before the check was made. The task before is over as it is, and nothing of it
        // may count for the new one.
        if state==SessionState::Running && later.cancel(){
        show_held(r,&mut held);
        r.emit(json!({"event":"turn","result":"completed"}));
        answer.clear();typed=false;ending=Ending::default();mark::forget();
        }
        r.emit(json!({"event":"state","state":state,"pause":pause}));
        if matches!(state,SessionState::Paused|SessionState::Editing){later.pause(typed && !r.voice);}
        else if !matches!(state,SessionState::Ready|SessionState::Listening){later.cancel();}
        match state{
        // A retry after an error starts clean.
        SessionState::Running=>{running=true;outcome="stopped";}
        // A typed task stays one after a pause. In Voice Mode the next words may be a new task.
        SessionState::Paused|SessionState::Editing=>{
        running=false;typed&= !r.voice;
        // The check is off. What the AI said meanwhile must not surface in the next answer.
        show_held(r,&mut held);
        // The next picture may be of another task: its last click is not this one's.
        mark::forget();
        if r.voice{answer.clear();ending=Ending::default();}
        },
        SessionState::Terminated=>break,
        // Told to stop: the task is over, whatever is left of it, and nobody asks the AI about that.
        SessionState::Ready|SessionState::Listening if running && deskdive::ending::halted()=>{
        later.cancel();
        while let Some(step)=deskdive::steps::take(){r.emit(json!({"event":"step","step":step}));}
        held=None;
        r.emit(json!({"event":"answer","text":"\nStopped, as you said. I am still listening."}));
        r.emit(json!({"event":"turn","result":"completed"}));
        running=false;answer.clear();typed=false;ending=Ending::default();mark::forget();
        }
        SessionState::Ready|SessionState::Listening if later.resume()=>{running=true;held=Some(String::new());}
        SessionState::Ready|SessionState::Listening if running && !later.waiting()=>{
        // Steps come on their own channel and may still be waiting there.
        while let Some(step)=deskdive::steps::take(){ending.step();r.emit(json!({"event":"step","step":step}));}
        let acted=ending.acted();
        ending.lively=deskdive::control::lively();
        let more=if (typed||r.voice) && whole && !quick && outcome!="failed"{ending.next(&answer,!typed)}else{None};
        // "Close the pop-up" is one thing. Asked whether all of it is done, the AI finds more to close.
        let more=more.filter(|more|typed || *more!=More::Check || !deskdive::control::heard::small());
        if let Some(text)=&held && !acted && text.contains("TASK_COMPLETE"){r.emit(json!({"event":"log","text":format!("The answer to the check: {}",text.chars().take(400).collect::<String>())}));}
        if let Some(text)=held.take() && (acted || !text.contains("TASK_COMPLETE")){r.emit(json!({"event":"answer","text":format!("\n{text}")}));}
        // When it cannot be asked, for example because the user just began to speak, the task is over.
        let waits=more==Some(More::Check) && ending.lively;
        if waits{later.wait();}
        if let Some(more)=more && (waits || ctl.command(more.text().into()).await.is_ok()){
        r.emit(json!({"event":"log","text":match more{More::Check=>"The AI stopped. Asking it once whether everything is done.",More::Act=>"The AI wrote its action as text, so nothing was done. Asking for it again.",More::GoOn=>"The AI wants another turn. The task goes on."}}));
        // The person has the answer already, so the window can say what is still going on.
        if more==More::Check && answer.contains("TASK_COMPLETE"){r.emit(json!({"event":"checking"}));}
        answer.clear();held=Some(String::new());
        }else{
        let result=if outcome=="failed"{"failed"}else if answer.contains("NEEDS_INPUT"){"needs_input"}else{"completed"};
        if quick && result=="completed" && answer.is_empty(){r.emit(json!({"event":"answer","text":"Done."}));}
        r.emit(json!({"event":"turn","result":result}));
        // The next words may answer it.
        deskdive::control::heard::answered(&answer);
        if !r.voice || text_only{outcome=result;break}
        running=false;answer.clear();typed=false;ending=Ending::default();mark::forget();
        }
        }
        _=>{}
        }
        }
        SessionEvent::Text(delta)=>{answer.push_str(&delta);match &mut held{Some(text)=>text.push_str(&delta),None=>r.emit(json!({"event":"answer","text":delta}))}}
        SessionEvent::Learned{fresh}=>r.emit(json!({"event":"learned","fresh":fresh})),
        SessionEvent::Error(text)=>{show_held(r,&mut held);r.emit(json!({"event":"error","reason":text.chars().take(600).collect::<String>()}));outcome="failed";later.hurry();}
        },
        Some((op,s))=inbox.recv()=>{
        let result=match op{
        1=>{
            if ctl.status().await.is_ok_and(|state|state.state==SessionState::Editing) && ctl.resume().await.is_err(){
                r.emit(json!({"event":"rejected","op":op}));continue
            }
            mark::forget();
            let sent=ctl.command(pace::task(&s,app.control.continuous_mode!=Some(false))).await;
            // When it was not taken, the task before goes on, with its own answer and its own check.
            if sent.is_ok(){
                // "Resume" for a spoken task: nobody asked that one for the closing words.
                later.cancel();answer.clear();ending=Ending::of(&s);held=None;typed= !(r.voice&&pace::carries_on(&s));quick=false;
            }
            sent
        },
        2=>ctl.pause().await,3=>ctl.resume().await,
        4|5 if r.voice=>ctl.set_muted(op==4).await,
        6=>ctl.begin_edit().await,
        8|9 if r.voice=>{text_only=op==8;ctl.set_muted(text_only).await}
        7 if ctl.status().await.is_ok_and(|s|s.state==SessionState::Editing)=>ctl.pause().await,
        _=>{r.emit(json!({"event":"rejected","op":op}));continue}
        };
        if result.is_err(){r.emit(json!({"event":"rejected","op":op}));}
        else if matches!(op,4|5|8|9){muted=op==4||op==8;r.emit(json!({"event":"mute","muted":muted}));
        // Nothing is being worked on, so there is no task to wait for. Paused and Editing keep theirs.
        if text_only && !running && ctl.status().await.is_ok_and(|s|matches!(s.state,SessionState::Ready|SessionState::Listening)){outcome="ended";break}
        }
        },
        _=meter::next_click()=>r.emit(json!({"event":"click"})),
        _=meter::next_swing()=>r.emit(json!({"event":"swing"})),
        text=aim::next_report()=>r.emit(json!({"event":"aim","text":text})),
        text=deskdive::diary::next()=>r.emit(json!({"event":"log","text":text})),
        text=deskdive::diary::next_network()=>r.emit(json!({"event":"network","waiting":!text.starts_with(deskdive::diary::BACK),"text":text})),
        step=deskdive::steps::next()=>{
        ending.step();
        if let Some(text)=held.take(){r.emit(json!({"event":"answer","text":format!("\n{text}")}));}
        r.emit(json!({"event":"step","step":step}));
        },
        _=later.due(),if later.waiting()=>{
        later.cancel();
        let ask=format!("{}{}",More::Check.text(),deskdive::ending::NEXT_LEVEL);
        // Stop must not wait for this.
        let sent=tokio::select!{biased;_=stop.changed()=>break,sent=ctl.command(ask)=>sent};
        if sent.is_err(){
        show_held(r,&mut held);
        r.emit(json!({"event":"log","text":"The last check could not be made, so the task ends with what the AI said."}));
        let result=if outcome=="failed"{"failed"}else{"completed"};
        r.emit(json!({"event":"turn","result":result}));
        if !r.voice || text_only{outcome=result;break}
        running=false;answer.clear();typed=false;ending=Ending::default();mark::forget();
        }
        },
        text=motor::quick::next_report()=>r.emit(json!({"event":"quick","text":text})),
        text=deskdive::reader::next_report()=>r.emit(json!({"event":"read","text":text})),
        _=clock.tick(),if r.voice=>r.emit(json!({"event":"level","value":if muted{0}else{meter::bars()[6]}}))
        }
    }
    let _ = ctl.stop().await;
    desk.release_all_inputs()
        .await
        .map_err(|_| "release failed")?;
    Ok(outcome)
}
/// What was kept back as a mere reply to our own check, when the check ends some other way.
fn show_held(r: &Run, held: &mut Option<String>) {
    if let Some(text) = held.take()
        && !text.trim().is_empty()
        && !text.contains("TASK_COMPLETE")
    {
        r.emit(json!({"event":"answer","text":format!("\n{text}")}));
    }
}
#[cfg(feature = "fixture")]
#[unsafe(no_mangle)]
pub extern "C" fn dp_fixture_held(id: u64) -> i32 {
    protect(|| {
        lookup(id).map_or(-1, |r| {
            (r.fake.held_buttons().len() + r.fake.held_keys().len()) as i32
        })
    })
}
