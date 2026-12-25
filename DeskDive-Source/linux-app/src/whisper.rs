//! Speech recognition on this computer: starts Parakeet (parakeet.cpp) or whisper.cpp's server when Voice Mode needs it and
//! ends it with DeskPilot. The programs, the models and the reading voices are in one folder that
//! comes with the package. Nothing here talks to anything but 127.0.0.1.
use crate::voice::{SpeechChoice, WHISPER_URL, answers, whisper_url};
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

/// The folder with speech programs: beside the program, or in the person's own data.
pub fn folder() -> PathBuf {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("speech")))
        .filter(|dir| dir.is_dir());
    beside.unwrap_or_else(|| data().join("speech"))
}

/// The person's own data of DeskPilot.
pub fn data() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share");
    data.unwrap_or_else(home).join("deskpilot-ai")
}

fn model(choice: SpeechChoice) -> &'static str {
    match choice {
        SpeechChoice::Parakeet => "parakeet/tdt-0.6b-v2-q8_0.gguf",
        SpeechChoice::Large => "ggml-small.en-q5_1.bin",
        _ => "ggml-base-q5_1.bin",
    }
}

fn program(choice: SpeechChoice) -> &'static str {
    if choice == SpeechChoice::Parakeet { "parakeet/parakeet-server" } else { "whisper-server" }
}

/// Names that the recognizer should know. Without them "Google Chrome" became "World Crown" and
/// "your control". No terminal in here: a word that was only guessed must not open one to a task.
const NAMES: &str = "Google Chrome, Firefox, YouTube, Calculator, Files, Settings, Spotify, LibreOffice, Downloads, Gmail, Amazon, Wikipedia.";

/// Whether the files for this choice are there.
pub fn installed(choice: SpeechChoice) -> bool {
    let dir = folder();
    dir.join(program(choice)).is_file() && dir.join(model(choice)).is_file()
}

struct Server {
    pid: i32,
    /// What was asked for, and what runs. Not the same when Parakeet could not start.
    choice: SpeechChoice,
    runs: SpeechChoice,
    /// Closed once the server has ended.
    ended: mpsc::Receiver<()>,
}

impl Server {
    fn runs(&self) -> bool {
        matches!(self.ended.try_recv(), Err(mpsc::TryRecvError::Empty))
    }
    fn end(self) {
        if self.runs() {
            signal(self.pid);
            let _ = self.ended.recv_timeout(Duration::from_secs(3));
        }
    }
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

#[cfg(target_os = "linux")]
fn signal(pid: i32) {
    // Its thread has not collected it yet, so the number still belongs to it.
    unsafe { libc::kill(pid, libc::SIGKILL) };
}
#[cfg(not(target_os = "linux"))]
fn signal(_: i32) {}

/// The thread that starts the server also waits for it, so the kernel ends the server when
/// DeskPilot is gone, even after a crash.
fn launch(choice: SpeechChoice, port: u16) -> Result<Server, String> {
    let dir = folder();
    let (started, start) = mpsc::channel();
    let (end, ended) = mpsc::channel::<()>();
    std::thread::Builder::new()
        .name("deskpilot-whisper".into())
        .spawn(move || {
            let _end = end;
            let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 8));
            let mut command = Command::new(dir.join(program(choice)));
            command.args(["--host", "127.0.0.1", "--port", &port.to_string()]);
            if choice != SpeechChoice::Parakeet {
                command
                    .args(["--language", "en", "--inference-path", "/v1/audio/transcriptions"])
                    // A measure left over from noise before must not drop a sentence.
                    .args(["--no-speech-thold", "1.0"]);
            }
            command
                .args(["--threads", &threads.to_string(), "--model"])
                .arg(dir.join(model(choice)))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(target_os = "linux")]
            unsafe {
                use std::os::unix::process::CommandExt;
                command.pre_exec(|| {
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                    Ok(())
                });
            }
            match command.spawn() {
                Ok(mut child) => {
                    let _ = started.send(Ok(child.id() as i32));
                    let _ = child.wait();
                }
                Err(e) => {
                    let _ = started.send(Err(e.to_string()));
                }
            }
        })
        .map_err(|e| e.to_string())?;
    let pid = start.recv().map_err(|e| e.to_string())??;
    Ok(Server { pid, choice, runs: choice, ended })
}

/// Makes sure that local recognition answers. Takes under a second, so call it off the window.
/// Returns what the person should know about it.
pub fn ensure(choice: SpeechChoice) -> Result<Option<String>, String> {
    // Parakeet knows these names, and has no way to be told more. It hears a quiet voice better when
    // the sound is raised.
    let tuned = |parakeet: bool| {
        deskdive::models::speech::expect_names((!parakeet).then_some(NAMES));
        deskdive::models::speech::raise_quiet(parakeet);
    };
    tuned(choice == SpeechChoice::Parakeet);
    if whisper_url().is_some() {
        return Ok(None);
    }
    let mut server = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(running) = server.as_ref().filter(|s| s.runs() && s.choice == choice) {
        tuned(running.runs == SpeechChoice::Parakeet);
        return Ok(None);
    }
    if let Some(old) = server.take() {
        old.end();
    }
    if answers(WHISPER_URL) {
        // One that the person started. It is used as it is.
        return Ok(None);
    }
    if !installed(choice) {
        return Err(missing(choice));
    }
    match start(choice) {
        Ok(new) => {
            *server = Some(new);
            Ok(None)
        }
        // For example a processor without the instructions it needs. Speaking still works.
        Err(why) if choice == SpeechChoice::Parakeet && installed(SpeechChoice::Small) => {
            tuned(false);
            // Kept under the name that was asked for, so that it is not tried again for every task.
            *server = Some(Server { choice, ..start(SpeechChoice::Small)? });
            Ok(Some(format!("Parakeet could not start on this computer, so Whisper Small is used. {why}")))
        }
        Err(why) => Err(why),
    }
}

fn start(choice: SpeechChoice) -> Result<Server, String> {
    let port = url::Url::parse(WHISPER_URL).ok().and_then(|u| u.port()).unwrap_or(18767);
    let new = launch(choice, port).map_err(|e| format!("Local speech could not start: {e}"))?;
    let limit = Instant::now() + Duration::from_secs(20);
    while !answers(WHISPER_URL) {
        if !new.runs() {
            return Err("Local speech stopped right after its start. Run get-speech.sh from the DeskPilot folder to repair it.".into());
        }
        if Instant::now() > limit {
            new.end();
            return Err("Local speech did not start in time.".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(new)
}

pub fn missing(choice: SpeechChoice) -> String {
    format!(
        "{} is not installed on this computer. Run get-speech.sh from the DeskPilot folder to get it, or choose Online (OpenRouter Voxtral).",
        choice.label()
    )
}

/// DeskPilot closes.
pub fn stop() {
    if let Some(server) = SERVER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        server.end();
    }
}

/// A natural voice from the speech folder, as a program that plays while it speaks. `voice.txt` in
/// `voices` names the one to use, and for a model with several speakers its number.
pub fn speaker(text: &str) -> Option<Command> {
    let dir = folder();
    let choice = std::fs::read_to_string(dir.join("voices/voice.txt")).ok()?;
    let mut words = choice.split_whitespace();
    let name = words.next().filter(|n| !n.contains(['/', '.']))?;
    let number = words.next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
    let voice = dir.join("voices").join(name);
    let model = std::fs::read_dir(&voice)
        .ok()?
        .filter_map(|e| Some(e.ok()?.path()))
        .find(|p| p.extension().is_some_and(|x| x == "onnx"))?;
    let program = dir.join("bin/sherpa-onnx-offline-tts-play-alsa");
    if !program.is_file() {
        return None;
    }
    let many = voice.join("voices.bin");
    let kind = if many.is_file() { "kokoro" } else { "vits" };
    let option = |name: &str, value: &std::path::Path| {
        let mut all = std::ffi::OsString::from(format!("--{kind}-{name}="));
        all.push(value);
        all
    };
    let mut command = Command::new(program);
    command
        .arg(option("model", &model))
        .arg(option("tokens", &voice.join("tokens.txt")))
        .arg(option("data-dir", &voice.join("espeak-ng-data")))
        .arg("--num-threads=4")
        .arg(format!("--sid={number}"));
    if many.is_file() {
        command.arg(option("voices", &many));
    }
    // A text that starts with a dash is not an option. The program also writes a sound file.
    command.arg("--output-filename=/dev/null").arg(format!(" {}", text.trim()));
    Some(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{session::Listener, voice::LOCAL_SPEECH_TOML};
    use deskdive::{
        config::AppConfig,
        models::{Ctx, ProfileConfig, SpeechEvent, speech},
    };
    use futures::StreamExt;
    use std::sync::Arc;

    /// From a pretended microphone to words: an `arecord` of your own, first in PATH, that plays a
    /// recording. It refuses the real one. DESKPILOT_TRY_SPEECH is "parakeet", "small" or "large".
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs a microphone and get-speech.sh"]
    async fn spoken_words_arrive_as_text() {
        let choice = SpeechChoice::from_id(&std::env::var("DESKPILOT_TRY_SPEECH").unwrap());
        let path = std::env::var_os("PATH").unwrap();
        let recorder = std::env::split_paths(&path).map(|dir| dir.join("arecord")).find(|file| file.is_file());
        assert!(recorder.is_some_and(|file| !file.starts_with("/usr") && !file.starts_with("/bin")), "never the real microphone");
        let start = Instant::now();
        tokio::task::spawn_blocking(move || ensure(choice)).await.unwrap().unwrap();
        println!("server ready after {:.1} s", start.elapsed().as_secs_f32());
        let mut app = AppConfig::from_toml_str(&format!("version = 1\n{LOCAL_SPEECH_TOML}")).unwrap();
        // As a spoken run sets them.
        app.control.min_silence_ms = 1400;
        if choice == SpeechChoice::Large {
            app.control.early_asr_ms = 1400;
        }
        let control = deskdive::control::ControlConfig::from(&app.control);
        let profile = ProfileConfig {
            adapter: "openai-transcribe".into(),
            model: Some("whisper-1".into()),
            endpoint: Some(WHISPER_URL.into()),
            api_key_env: None,
            thinking: None,
            reasoning_effort: None,
            cache: None,
            timeout_secs: None,
            vision_max_edge: None,
        };
        let listener = Listener {
            inner: speech::build(&profile, None).unwrap(),
            names: Vec::new(),
            heard: Arc::new(|text| println!("HEARD {text}")),
            note: Arc::new(|text| println!("NOTE {text}")),
        };
        let ctx = Ctx {
            budget: None,
            execution_mode: Default::default(),
            command_origin: None,
            memory: Default::default(),
            session_id: "mic".into(),
            generation_id: 1,
            deadline: tokio::time::Instant::now() + Duration::from_secs(60),
            cancellation_token: Default::default(),
        };
        let pcm = deskdive::audio::platform_audio().unwrap().capture_16k();
        let pcm = pcm.filter_map(|frame| async { frame.ok() }).boxed();
        let mut events = speech::open_controlled(&listener, ctx, pcm, &control);
        let start = Instant::now();
        while let Ok(Some(event)) = tokio::time::timeout(
            Duration::from_secs(25).saturating_sub(start.elapsed()),
            events.next(),
        )
        .await
        {
            let at = start.elapsed().as_secs_f32();
            match event {
                Ok(SpeechEvent::Final(text)) => println!("{at:.1} s: final {text:?}"),
                Ok(SpeechEvent::SpeechStarted) => println!("{at:.1} s: speech starts"),
                Ok(_) => {}
                Err(e) => println!("{at:.1} s: {e}"),
            }
        }
        stop();
        assert!(!answers(WHISPER_URL), "the server ends with DeskPilot");
    }
}
