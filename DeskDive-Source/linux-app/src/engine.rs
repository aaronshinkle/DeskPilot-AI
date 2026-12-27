//! In-process Rust engine bridge: config, credentials, async health check, and task runs.
use crate::{
    codex,
    confirm::Cards,
    found::{self, Found},
    front,
    model::{HealthLevel, HealthStatus},
    session::{self, Job, Listener},
    voice::{
        LOCAL_SPEECH_NAME, LOCAL_SPEECH_TOML, LiveVoiceOp, ONLINE_SPEECH_NAME, ONLINE_SPEECH_TOML,
        SpeechChoice, whisper_url,
    },
    whisper,
    watchdog::StopTrigger,
};
use base64::Engine as _;
use deskdive::{
    audio::{self, AudioBackend},
    config::{
        AppConfig, CredentialsStore, EnvFileStore, ModelEdit, ProviderConfig, RoleRoute,
        SecretValue, default_config_dir, persist::save_model_edit,
    },
    control::{ControlConfig, ControlHandle, DesktopClaim},
    desktop::{self, DesktopBackend, aim, mark},
    embedded::{bind_runtime, describe as embedded_describe},
    models::{DescribePart, brain, motor},
    overlay::{Overlay, meter},
    pace,
    telemetry::JsonlLedger,
};
use deskpilot_app_core::{
    catalog,
    speed::{self, ModelList},
    teach::{AskPart, LessonStep, ask_parts, picture_budget, read_draft},
};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering}, mpsc},
    time::{Duration, Instant},
};
use tokio::sync::watch;

pub const DEFAULT_CONFIG_TOML: &str = include_str!("../../linux/default-config.toml");

#[derive(Debug)]
pub enum EngineEvent {
    Health(HealthStatus),
    /// The engine's state by name, and why it paused.
    State { state: String, pause: Option<String> },
    /// One request is over: completed, needs_input or failed.
    Turn(String),
    /// The answer is there. Only the question whether everything is done is still open.
    Checking,
    Step(Value),
    /// Trouble with the connection to the AI, or its end.
    Network { waiting: bool, text: String },
    /// Something for the console, and its tag.
    Note(&'static str, String),
    /// Only for the log file.
    Diary(String),
    /// What was understood of spoken words.
    Heard(String),
    Click,
    Swing,
    Rejected(&'static str),
    /// A step waits for the person. None: the card is gone.
    Confirm(Option<String>),
    Answer(String),
    Error(String),
    Finished { result: String, summary: String },
    WatchdogStop(StopTrigger),
    ForceStopped(String),
    MicLevel(f32),
    /// Which AIs this computer can use already.
    Found(Found),
    /// The list of models is new.
    Models,
    /// A file that the person picked: a skill to read, or where to write one.
    Picked { save: Option<String>, file: PathBuf },
    TeachDraft { name: String, steps: String },
    TeachError(String),
}

/// Held by tests that write the settings file, so they do not disturb each other.
#[cfg(test)]
pub static CONFIG: Mutex<()> = Mutex::new(());

/// Tests never see the real settings or keys of the person running them.
#[cfg(test)]
fn config_dir() -> Option<PathBuf> {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let _ = default_config_dir;
    Some(DIR.get_or_init(|| tempfile::tempdir().unwrap()).path().join("deskdive"))
}
#[cfg(not(test))]
fn config_dir() -> Option<PathBuf> {
    default_config_dir()
}

pub fn config_folder() -> Option<PathBuf> {
    config_dir()
}

/// For the harmless settings in the debug report. See `journal::safe_settings`.
pub fn config_text() -> String {
    config_path().ok().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default()
}

pub fn config_path() -> Result<PathBuf, String> {
    Ok(config_dir()
        .ok_or_else(|| "Home directory unavailable".to_owned())?
        .join("deskdive.toml"))
}

pub fn env_store_path() -> Result<PathBuf, String> {
    Ok(config_dir()
        .ok_or_else(|| "Home directory unavailable".to_owned())?
        .join("env"))
}

/// Ensures ~/.config/deskdive/deskdive.toml exists with the standing settings intact.
pub fn ensure_config() -> Result<(PathBuf, AppConfig), String> {
    let path = config_path()?;
    if !path.exists() {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create config dir: {e}"))?;
        }
        fs::write(&path, DEFAULT_CONFIG_TOML).map_err(|e| format!("write default config: {e}"))?;
    }
    let cfg = AppConfig::from_file(&path).map_err(|e| format!("load config: {e}"))?;
    Ok((path, cfg))
}

/// Applies the selected service and model to deskdive.toml without touching standing control settings.
pub fn apply_provider_model(service_id: &str, model_slug: &str) -> Result<String, String> {
    let (path, current) = ensure_config()?;
    let svc = catalog::service(service_id)
        .ok_or_else(|| format!("Unknown service: {service_id}"))?;
    let model = &*catalog::direct_name(model_slug, svc);
    if model.is_empty() {
        return Err("Model name cannot be empty".into());
    }
    // Everything else a person wrote for this service, such as reasoning_effort, stays.
    let provider = ProviderConfig {
        kind: svc.kind.to_owned(),
        endpoint: Some(svc.endpoint.to_owned()),
        model: Some(model.to_owned()),
        api_key_env: (!svc.keyless()).then(|| svc.key_env.to_owned()),
        credential_name: (!svc.keyless()).then(|| svc.id.to_owned()),
        ..current.providers.get(svc.id).cloned().unwrap_or_default()
    };
    let edit = if current.providers.contains_key(svc.id) {
        ModelEdit::Edit {
            original: svc.id.to_owned(),
            name: svc.id.to_owned(),
            provider,
        }
    } else {
        ModelEdit::Add {
            name: svc.id.to_owned(),
            provider,
        }
    };
    save_model_edit(&path, edit).map_err(|e| format!("save provider: {e}"))?;
    let route = RoleRoute::WithModel {
        provider: svc.id.to_owned(),
        model: model.to_owned(),
    };
    save_model_edit(
        &path,
        ModelEdit::Bind {
            role: "brain".into(),
            route,
        },
    )
    .map_err(|e| format!("assign brain route: {e}"))?;
    Ok(format!("Saved {}/{} to {}", svc.id, model, path.display()))
}

/// Writes one number or yes/no under [control]. The rest of the file stays as it is, and the file
/// before the change is kept beside it.
pub fn set_control(key: &str, value: &str) -> Result<(), String> {
    let (path, _) = ensure_config()?;
    let old = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let new = with_control(&old, key, value)?;
    fs::write(path.with_extension("toml.before-change"), &old).map_err(|e| e.to_string())?;
    deskpilot_app_core::file::write(&path, new.as_bytes()).map_err(|e| e.to_string())
}

fn with_control(old: &str, key: &str, value: &str) -> Result<String, String> {
    let line = format!("{key} = {value}");
    let mut lines: Vec<String> = old.lines().map(str::to_owned).collect();
    let bare = |l: &str| l.split('#').next().unwrap_or_default().trim().to_owned();
    let is_key = |l: &str| l.trim_start().strip_prefix(key).is_some_and(|rest| rest.trim_start().starts_with('='));
    if let Some(head) = lines.iter().position(|l| bare(l) == "[control]") {
        let end = lines.iter().skip(head + 1).position(|l| bare(l).starts_with('[')).map_or(lines.len(), |n| head + 1 + n);
        match (head + 1..end).find(|n| is_key(&lines[*n])) {
            Some(at) => lines[at] = line,
            None => lines.insert(head + 1, line),
        }
    } else {
        lines.push(format!("\n[control]\n{line}"));
    }
    let new = lines.join("\n") + "\n";
    // Never leave a file behind that the engine cannot read.
    AppConfig::from_toml_str(&new).map_err(|e| format!("the settings file was left as it is: {e}"))?;
    Ok(new)
}

#[cfg(test)]
#[test]
fn the_timeout_is_written_without_touching_the_rest() {
    let old = "version = 1\n[control]\nshell_confirm = \"never\" # mine\n[ui]\nmotion_trail = true\n";
    let new = with_control(old, "model_timeout_secs", "90").unwrap();
    assert!(new.contains("[control]\nmodel_timeout_secs = 90\nshell_confirm = \"never\" # mine\n[ui]"));
    let again = with_control(&new, "model_timeout_secs", "45").unwrap();
    assert_eq!(again, new.replace("= 90", "= 45"));
    assert!(with_control("version = 1\n", "model_timeout_secs", "60").unwrap().contains("[control]\nmodel_timeout_secs = 60"));
}

/// Returns which services currently have a saved credential or env var (NEVER returns any secret).
/// Why saved keys cannot be used, if that is so. A key file copied from another computer usually
/// has the wrong permissions, and then every key would just look "Not set".
pub fn key_file_problem() -> Option<String> {
    let path = env_store_path().ok()?;
    EnvFileStore::new(&path).names().err().map(|_| {
        format!(
            "Your saved keys cannot be read. The file must belong to you and be private. In a terminal, run: chmod 600 {}",
            path.display()
        )
    })
}

pub fn refresh_key_status() -> HashMap<String, bool> {
    let mut map = HashMap::new();
    // One look at the file for all services.
    let names = env_store_path()
        .ok()
        .and_then(|path| EnvFileStore::new(path).names().ok())
        .unwrap_or_default();
    for svc in catalog::SERVICES.iter().filter(|s| !s.keyless()) {
        let env_present = std::env::var(svc.key_env)
            .ok()
            .is_some_and(|v| !v.trim().is_empty());
        let file_present = names.iter().any(|n| n == svc.id || n == svc.key_env);
        map.insert(svc.id.to_owned(), env_present || file_present);
    }
    map
}

pub fn save_service_key(service_id: &str, raw_key: &str) -> Result<(), String> {
    let trimmed = raw_key.trim();
    if trimmed.is_empty() {
        return Err("Enter an API key first.".into());
    }
    let path = env_store_path()?;
    let store = EnvFileStore::new(path);
    store
        .store(service_id, &SecretValue::new(trimmed))
        .map_err(|e| format!("Could not store credential: {e}"))
}

pub fn remove_service_key(service_id: &str) -> Result<(), String> {
    let svc = catalog::service(service_id)
        .ok_or_else(|| format!("Unknown service: {service_id}"))?;
    let path = env_store_path()?;
    let store = EnvFileStore::new(path);
    let _ = store.remove(svc.id);
    let _ = store.remove(svc.key_env);
    Ok(())
}

/// Runs an async health check (X11 display + API key presence + endpoint reachability with fixed /models probe).
pub fn spawn_health_check(
    service_id: String,
    tx: mpsc::Sender<EngineEvent>,
    ctx: egui::Context,
) {
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                let _ = tx.send(EngineEvent::Health(HealthStatus {
                    level: HealthLevel::Check,
                    label: "HEALTH: CHECK".into(),
                    detail: format!("Runtime init failed: {e}"),
                }));
                ctx.request_repaint();
                return;
            }
        };

        let status = rt.block_on(async {
            let mut problems: Vec<String> = Vec::new();
            let mut notes: Vec<String> = Vec::new();

            #[cfg(target_os = "linux")]
            {
                let disp = std::env::var("DISPLAY").unwrap_or_default();
                if disp.trim().is_empty() {
                    problems.push("DISPLAY not set".into());
                } else {
                    notes.push(format!("X11 {disp}"));
                }
                if std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t.eq_ignore_ascii_case("wayland")) {
                    problems.push(
                        "Wayland login: clicking and the Escape stop key do not work reliably. Log out and choose an X11 (Xorg) session"
                            .into(),
                    );
                }
            }

            let svc = catalog::service(&service_id).unwrap_or(&catalog::SERVICES[0]);
            let keys = refresh_key_status();
            let has_key = keys.get(svc.id).copied().unwrap_or(false);
            // There is no address to ask: Codex starts together with a task.
            let plan = svc.id == catalog::CHATGPT;
            if plan {
                match found::codex() {
                    Some(_) => notes.push("Codex found, no key needed".into()),
                    None => problems.push("Codex was not found on this computer".into()),
                }
            } else if svc.keyless() {
                notes.push(format!("{} needs no key", svc.id));
            } else if has_key {
                notes.push(format!("{} key saved", svc.id));
            } else {
                problems.push(format!("{} API key not set", svc.id));
            }

            // Probe provider endpoint (using /models when base URL returns 404, e.g. OpenRouter).
            let client = (!plan).then(|| {
                reqwest::Client::builder()
                    .timeout(Duration::from_secs(6))
                    .build()
            });
            match client {
                None => {}
                Some(Ok(c)) => {
                    let base = svc.endpoint.trim_end_matches('/');
                    let mut ok = false;
                    let code_str;
                    match c.get(base).send().await {
                        Ok(resp) if resp.status().as_u16() == 404 => {
                            let models_url = format!("{base}/models");
                            match c.get(&models_url).send().await {
                                Ok(r2) => {
                                    let s = r2.status().as_u16();
                                    ok = (200..500).contains(&s) && s != 404;
                                    code_str = format!("HTTP {s}");
                                }
                                Err(e) => code_str = e.to_string(),
                            }
                        }
                        Ok(resp) => {
                            let s = resp.status().as_u16();
                            ok = (200..500).contains(&s) && s != 404;
                            code_str = format!("HTTP {s}");
                        }
                        Err(e) => code_str = e.to_string(),
                    }
                    if ok {
                        notes.push(format!("{} reachable ({code_str})", svc.id));
                    } else {
                        problems.push(format!("{} unreachable ({code_str})", svc.id));
                    }
                }
                Some(Err(e)) => problems.push(format!("HTTP client error: {e}")),
            }

            if problems.is_empty() {
                HealthStatus {
                    level: HealthLevel::Ok,
                    label: "HEALTH: OK".into(),
                    detail: notes.join(" • "),
                }
            } else {
                let mut all = problems;
                all.extend(notes);
                HealthStatus {
                    level: HealthLevel::Check,
                    label: "HEALTH: CHECK".into(),
                    detail: all.join(" • "),
                }
            }
        });

        let _ = tx.send(EngineEvent::Health(status));
        ctx.request_repaint();
    });
}

/// The Speed setting worked out for the chosen model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunPace {
    /// The thinking level to ask for. Empty leaves the model's own.
    pub effort: String,
    pub route: &'static str,
    pub step_groups: bool,
    /// The model that takes over while the chosen one gets nowhere. Empty: none.
    pub stronger: String,
    /// The model that goes on with the task when the chosen one does not answer. Empty: none.
    pub backup: String,
    /// Names the person says that speech recognition gets wrong.
    pub names: Vec<String>,
    /// Where to remember how tasks were done. None while that is off.
    pub learned: Option<PathBuf>,
    /// The folder for pictures of this run. None while that is off.
    pub replay: Option<PathBuf>,
    pub extras: Extras,
}

/// The other choices in the window that go along with a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extras {
    /// "report", "stop" or "off".
    pub click_check: String,
    /// Clicks by name, found by Google's small model.
    pub quick: bool,
    /// A ring in the AI's next picture, where its last click landed.
    pub ring: bool,
    /// A numbered list of what can be clicked, beside the picture.
    pub list: bool,
    pub read_pages: bool,
}

impl Default for Extras {
    fn default() -> Self {
        Self { click_check: "report".into(), quick: false, ring: true, list: true, read_pages: true }
    }
}

impl Extras {
    fn apply(&self, app: &mut AppConfig) {
        motor::quick::set_on(self.quick);
        if self.quick {
            app.control.action_block_enabled = true;
        }
        aim::set_mode(match &*self.click_check {
            "report" => aim::Mode::Report,
            "stop" => aim::Mode::Stop,
            _ => aim::Mode::Off,
        });
        aim::forget_names();
        mark::set_on(self.ring);
        desktop::icons::forget();
        // "Don't check clicks" means that no names are read at all.
        desktop::listing::set_on(self.list && self.click_check != "off");
        deskdive::reader::allow(self.read_pages);
        brain::loose::set_model(match &app.routing.brain {
            RoleRoute::WithModel { model, .. } => model,
            RoleRoute::Named(name) => {
                let service = app.providers.get(name);
                service.and_then(|s| s.model.as_deref()).unwrap_or_default()
            }
        });
    }
}

/// Where the engine writes what each run did and cost. `deskpilot usage` reads the same folder.
pub fn telemetry_dir(config: &Path) -> PathBuf {
    config.join("telemetry")
}

impl RunPace {
    /// `list` is the stored model list. It may be missing.
    pub fn new(speed: &str, service: &str, model: &str, list: &Path) -> Self {
        let list = ModelList::read(&fs::read(list).unwrap_or_default());
        let levels = list.levels(&speed::list_name(service, model));
        Self {
            effort: speed::effort(speed, levels, service),
            route: speed::route(speed),
            step_groups: speed::step_groups(speed),
            stronger: String::new(),
            backup: String::new(),
            names: Vec::new(),
            learned: None,
            replay: None,
            extras: Extras::default(),
        }
    }

    /// For this run only. The settings file stays as it is, and a thinking level in it wins.
    fn apply(&self, app: &mut AppConfig) {
        if self.step_groups {
            app.control.action_block_enabled = true;
        }
        pace::choose(&self.effort, self.route);
        pace::stronger(&self.stronger);
        pace::backup(&self.backup);
        pace::apply(app, &self.effort);
        self.extras.apply(app);
    }
}

/// "next tab" and the like need no AI, but only in their exact words. While our own window is still
/// in front it would get the keys, so then the AI finds the right one. Returns the text to send and
/// whether the engine carries it out by itself.
fn short_command(prompt: String, other_in_front: bool) -> (String, bool) {
    if !deskdive::control::instant_command(&prompt) {
        return (prompt, false);
    }
    let opens = prompt.trim_start().to_ascii_lowercase().starts_with("open ");
    if other_in_front || opens {
        return (prompt, true);
    }
    let text = format!("Do this in the program I was using, not in DeskPilot: {}", prompt.trim());
    (text, false)
}

/// True when the stored model list is missing, damaged or more than a week old.
pub const HOUR: Duration = Duration::from_secs(3600);
pub const WEEK: Duration = Duration::from_secs(7 * 24 * 3600);

fn list_is_old(list: &Path, most: Duration) -> bool {
    let changed = fs::metadata(list).and_then(|m| m.modified()).ok();
    changed.is_none_or(|at| at.elapsed().is_ok_and(|age| age > most))
        || ModelList::read(&fs::read(list).unwrap_or_default()).is_empty()
}

/// Fetches OpenRouter's public model list now and then. It tells which thinking levels each model
/// accepts, and which models are new. No key is sent. Without the list a safe level is used, so a
/// failure is not reported. `most`: how old the list may be.
pub fn spawn_model_list(list: PathBuf, most: Duration, tx: mpsc::Sender<EngineEvent>, ctx: egui::Context) {
    if cfg!(test) {
        return;
    }
    std::thread::spawn(move || {
        if !list_is_old(&list, most) {
            return;
        }
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        let answer = rt.block_on(async {
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()
                .ok()?;
            let reply = client.get("https://openrouter.ai/api/v1/models").send().await;
            reply.ok()?.error_for_status().ok()?.json().await.ok()
        });
        if let Some(bytes) = answer.as_ref().and_then(ModelList::shrink) {
            if deskpilot_app_core::file::write(&list, &bytes).is_ok() {
                let _ = tx.send(EngineEvent::Models);
                ctx.request_repaint();
            }
        }
    });
}

/// Looks for AIs on this computer, away from the window.
pub fn spawn_found(tx: mpsc::Sender<EngineEvent>, ctx: egui::Context) {
    if cfg!(test) {
        return;
    }
    std::thread::spawn(move || {
        let _ = tx.send(EngineEvent::Found(found::look()));
        ctx.request_repaint();
    });
}

/// Who reports the end of a run: the engine, or the emergency stop when the engine is too slow.
/// Exactly one of them does. After a forced stop the old engine is no longer heard, so it can
/// neither write a second history entry nor end a run that was started afterwards.
#[derive(Clone, Default)]
pub struct RunEnd(Arc<AtomicU8>);

impl RunEnd {
    const LIVE: u8 = 0;
    const FINISHED: u8 = 1;
    const ABANDONED: u8 = 2;

    fn claim(&self, state: u8) -> bool {
        self.0
            .compare_exchange(Self::LIVE, state, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    /// The engine is done. False if the run was already given up.
    pub fn finish(&self) -> bool {
        self.claim(Self::FINISHED)
    }
    /// The engine took too long. False if it is done after all.
    pub fn abandon(&self) -> bool {
        self.claim(Self::ABANDONED)
    }
    pub fn is_finished(&self) -> bool {
        self.0.load(Ordering::Acquire) == Self::FINISHED
    }
    pub fn is_abandoned(&self) -> bool {
        self.0.load(Ordering::Acquire) == Self::ABANDONED
    }
}

/// Handle to a live in-process engine run. Kept until the run has reported its end.
pub struct ActiveRun {
    cancel: watch::Sender<bool>,
    op_tx: tokio::sync::mpsc::UnboundedSender<LiveVoiceOp>,
    desktop: Arc<Mutex<Option<Arc<dyn DesktopBackend>>>>,
    end: RunEnd,
    /// Our main window, if it stepped aside for this run. 0 if not.
    back_to: Arc<AtomicU32>,
    cards: Option<Arc<Cards>>,
}

#[cfg(test)]
impl std::fmt::Debug for FakeRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FakeRun")
    }
}

/// Lets go of every key and button the AI may be holding down.
fn release_inputs(desktop: &Mutex<Option<Arc<dyn DesktopBackend>>>) {
    let desk = desktop.lock().ok().and_then(|g| g.clone());
    if let Some(d) = desk
        && let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
    {
        let _ = rt.block_on(d.release_all_inputs());
    }
}

#[cfg(test)]
pub struct FakeRun {
    pub cancel: watch::Receiver<bool>,
    pub ops: tokio::sync::mpsc::UnboundedReceiver<LiveVoiceOp>,
    pub end: RunEnd,
    pub back_to: Arc<AtomicU32>,
}

impl ActiveRun {
    /// A run without an engine or a desktop.
    #[cfg(test)]
    pub fn fake() -> (Self, FakeRun) {
        let (cancel, cancel_rx) = watch::channel(false);
        let (op_tx, ops) = tokio::sync::mpsc::unbounded_channel();
        let end = RunEnd::default();
        let back_to = Arc::<AtomicU32>::default();
        let run = Self {
            cancel,
            op_tx,
            desktop: Arc::default(),
            end: end.clone(),
            back_to: back_to.clone(),
            cards: None,
        };
        (run, FakeRun { cancel: cancel_rx, ops, end, back_to })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start(
        prompt: String,
        notes: String,
        voice: bool,
        speech_choice: SpeechChoice,
        run_pace: RunPace,
        initially_muted: bool,
        tx: mpsc::Sender<EngineEvent>,
        ctx: egui::Context,
    ) -> Result<Self, String> {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let (op_tx, op_rx) = tokio::sync::mpsc::unbounded_channel::<LiveVoiceOp>();
        let desktop_slot: Arc<Mutex<Option<Arc<dyn DesktopBackend>>>> =
            Arc::new(Mutex::new(None));
        let desktop_worker = desktop_slot.clone();
        let end = RunEnd::default();
        let end_worker = end.clone();
        let back_to = Arc::new(AtomicU32::new(0));
        let back_to_worker = back_to.clone();
        let heard_from = end.clone();
        let tell: Arc<dyn Fn(EngineEvent) + Send + Sync> = Arc::new(move |ev| {
            if !heard_from.is_abandoned() {
                let _ = tx.send(ev);
                ctx.request_repaint();
            }
        });
        let cards = Arc::new(Cards::new(tell.clone()));
        let cards_worker = cards.clone();

        std::thread::Builder::new()
            .name("deskpilot-engine-run".into())
            .spawn(move || {
                deskdive::diary::keep_warnings();
                let emit = |ev: EngineEvent| tell(ev);
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        emit(EngineEvent::Error(format!("Failed to start Tokio runtime: {e}")));
                        if end_worker.finish() {
                            emit(EngineEvent::Finished {
                                result: "failed".into(),
                                summary: e.to_string(),
                            });
                        }
                        return;
                    }
                };

                let outcome: Result<(String, String), String> = rt.block_on(async {
                    let (cfg_path, _) = ensure_config()?;
                    let raw_toml = fs::read_to_string(&cfg_path)
                        .map_err(|e| format!("read config: {e}"))?;
                    let online = voice && speech_choice == SpeechChoice::Online;
                    let mut app = AppConfig::from_toml_str(&if online {
                        format!("{raw_toml}\n{ONLINE_SPEECH_TOML}")
                    } else if voice {
                        if let Some(note) = whisper::ensure(speech_choice)? {
                            emit(EngineEvent::Note("VOICE", note));
                        }
                        format!("{raw_toml}\n{LOCAL_SPEECH_TOML}")
                    } else {
                        raw_toml
                    })
                    .map_err(|e| format!("parse config: {e}"))?;

                    run_pace.apply(&mut app);

                    if !voice {
                        app.routing.speech = RoleRoute::Named("disabled".into());
                    } else if online {
                        app.routing.speech = RoleRoute::Named(ONLINE_SPEECH_NAME.into());
                    } else {
                        // Many settings files say "disabled" here: they are made for typed tasks.
                        if app.routing.speech.provider() == "disabled" {
                            app.routing.speech = RoleRoute::Named(LOCAL_SPEECH_NAME.into());
                        }
                        if let Some(local) = whisper_url()
                            && let Some(provider) =
                                app.providers.get_mut(app.routing.speech.provider())
                        {
                            provider.endpoint = Some(local);
                        }
                    }
                    if voice {
                        app.control.min_silence_ms = app.control.min_silence_ms.max(1400);
                        if online || speech_choice == SpeechChoice::Large {
                            app.control.early_asr_ms = app.control.min_silence_ms;
                        }
                    }

                    let cfg_dir = cfg_path
                        .parent()
                        .ok_or_else(|| "Missing config directory".to_owned())?;
                    // ChatGPT through the Codex program. It lives as long as this run.
                    let _codex = codex::wire(&mut app, cfg_dir, &found::codex().unwrap_or_default()).await?;
                    let store = EnvFileStore::new(cfg_dir.join("env"));
                    let run_dir = cfg_dir.join("run");
                    let _ = fs::create_dir_all(&run_dir);
                    let _claim = DesktopClaim::try_acquire(&run_dir)
                        .map_err(|e| format!("Another DeskPilot run is active: {e}"))?;
                    // Switches on what the engine does only for a spoken session: noise does not
                    // cancel a task, and the microphone level is measured.
                    let _mode = meter::ModeLease::acquire(voice)
                        .ok_or("The previous run is still closing. Try again in a moment.")?;
                    let ledger = Arc::new(
                        JsonlLedger::new(telemetry_dir(cfg_dir))
                            .map_err(|e| format!("ledger init: {e}"))?,
                    );
                    let costs = deskdive::telemetry::usage::auxiliary_usage_sink(ledger.clone());
                    let (mut models, runtime, _decide) = bind_runtime(&app, &store, ledger)
                        .map_err(|e| format!("model setup: {e}"))?;
                    if voice {
                        let tell = tell.clone();
                        let note = tell.clone();
                        models.speech = Arc::new(Listener {
                            inner: models.speech,
                            names: run_pace.names.clone(),
                            heard: Arc::new(move |text| tell(EngineEvent::Heard(text))),
                            note: Arc::new(move |text| note(EngineEvent::Note("VOICE", text))),
                        });
                    }

                    if *cancel_rx.borrow() {
                        return Ok(("stopped".to_owned(), "Stopped before start.".to_owned()));
                    }

                    desktop::motion::forget();
                    // Before the desktop is opened: it notes which terminals are there.
                    desktop::terminal::guard(true);
                    let desk: Arc<dyn DesktopBackend> = desktop::platform_desktop()
                        .map_err(|e| format!("desktop unavailable: {e}"))?;
                    *desktop_worker.lock().unwrap() = Some(desk.clone());

                    // The key goes from the key store to the one place that sends it, like the
                    // keys of the models.
                    if run_pace.extras.quick {
                        let saved = store.lookup("gemini").ok().flatten();
                        let key = saved
                            .or_else(|| std::env::var("GEMINI_API_KEY").ok().map(SecretValue::new));
                        if let Some(key) = key {
                            models.motor = Arc::new(
                                motor::quick::Picker::new(models.motor, desk.clone(), key, Some(costs))
                                    .map_err(|e| e.to_string())?,
                            );
                        } else {
                            motor::quick::set_on(false);
                            emit(EngineEvent::Note(
                                "QUICK",
                                "No Google Gemini key is saved, so quick clicks are off for this task.".into(),
                            ));
                        }
                    }

                    let mic: Option<Arc<dyn AudioBackend>> = if !voice {
                        None
                    } else {
                        Some(audio::platform_audio().map_err(|e| {
                            format!("Microphone unavailable ({e}). Switch to Text Only or check audio settings.")
                        })?)
                    };

                    // The engine's own pill stays hidden, so there is strictly ONE pill: ours. It
                    // also shows the card that asks before a step such as Delete.
                    let view: Arc<dyn Overlay> = cards_worker.clone();
                    let settings = ControlConfig {
                        review_timeout: Duration::from_secs(60),
                        settle: true,
                        chances: 5,
                        learned: run_pace.learned.clone(),
                        notes: pace::notes(&notes, app.control.action_block_enabled),
                        ..ControlConfig::from(&app)
                    };
                    let ctl = ControlHandle::start_with_runtime(
                        settings,
                        desk.clone(),
                        view,
                        mic,
                        models,
                        runtime,
                    )
                    .await
                    .map_err(|e| format!("engine startup: {e}"))?;

                    let front = front::step_aside();
                    back_to_worker.store(front.back_to.unwrap_or(0), Ordering::Release);
                    let (text, quick) = if prompt.trim().is_empty() {
                        (String::new(), false)
                    } else {
                        short_command(prompt, front.other)
                    };
                    let job = Job {
                        text,
                        quick,
                        voice,
                        muted: initially_muted,
                        continuous: app.control.continuous_mode,
                    };
                    let camera = run_pace
                        .replay
                        .clone()
                        .map(|folder| tokio::spawn(crate::replay::record(desk.clone(), folder)));
                    let result = session::drive(&ctl, job, cancel_rx, op_rx, &emit).await;
                    if let Some(camera) = camera {
                        camera.abort();
                    }
                    let _ = ctl.stop().await;
                    let _ = desk.release_all_inputs().await;
                    *desktop_worker.lock().unwrap() = None;
                    result
                });

                for text in deskdive::diary::rest() {
                    emit(EngineEvent::Diary(text));
                }
                if !end_worker.finish() {
                    return;
                }
                match outcome {
                    Ok((result, summary)) => emit(EngineEvent::Finished { result, summary }),
                    Err(e) => {
                        release_inputs(&desktop_worker);
                        *desktop_worker.lock().unwrap() = None;
                        emit(EngineEvent::Error(e.clone()));
                        emit(EngineEvent::Finished {
                            result: "failed".into(),
                            summary: e,
                        });
                    }
                }
            })
            .map_err(|e| format!("spawn engine thread: {e}"))?;

        Ok(Self {
            cancel: cancel_tx,
            op_tx,
            desktop: desktop_slot,
            end,
            back_to,
            cards: Some(cards),
        })
    }

    /// The person clicked on the pill or our window during a run. The program the AI works in gets
    /// the keyboard back, before anything is typed.
    fn give_way(&self) -> impl FnOnce() + Send + 'static {
        let back_to = self.back_to.clone();
        move || {
            if let Some(window) = front::step_aside().back_to {
                back_to.store(window, Ordering::Release);
            }
        }
    }

    /// Sends an instruction once the other program is in front again.
    pub fn send_behind(&self, op: LiveVoiceOp) {
        let (give_way, op_tx) = (self.give_way(), self.op_tx.clone());
        std::thread::spawn(move || {
            give_way();
            let _ = op_tx.send(op);
        });
    }

    /// Confirm or Cancel on the card. The step itself happens in the other program.
    pub fn decide(&self, yes: bool, tx: mpsc::Sender<EngineEvent>, ctx: egui::Context) {
        let Some(cards) = self.cards.clone() else {
            return;
        };
        let give_way = self.give_way();
        std::thread::spawn(move || {
            give_way();
            if !cards.decide(yes) && yes {
                let _ = tx.send(EngineEvent::Note(
                    "CONFIRM",
                    "That click could not be recognized as your own mouse button, so nothing was confirmed.".into(),
                ));
                ctx.request_repaint();
            }
        });
    }

    /// Our main window, if it stepped aside when this run started.
    pub fn back_to(&self) -> Option<u32> {
        Some(self.back_to.load(Ordering::Acquire)).filter(|&w| w != 0)
    }

    pub fn send_voice_op(&self, op: LiveVoiceOp) {
        let _ = self.op_tx.send(op);
    }

    pub fn stop(&self) {
        let _ = self.cancel.send(true);
        let desk = self.desktop.lock().ok().and_then(|g| g.clone());
        if let Some(d) = desk {
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    let _ = rt.block_on(d.release_all_inputs());
                }
            });
        }
    }

    /// Stops immediately, releases all inputs, and enforces a 250 ms fallback if the engine
    /// has not yet signaled completion.
    pub fn stop_with_fallback(
        &self,
        source_label: String,
        tx: mpsc::Sender<EngineEvent>,
        ctx: egui::Context,
    ) {
        self.stop();
        let end = self.end.clone();
        let desktop = self.desktop.clone();
        std::thread::Builder::new()
            .name("deskpilot-stop-fallback".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_millis(250));
                // Also keeps a second press of Stop from reporting the end twice.
                if end.abandon() {
                    release_inputs(&desktop);
                    let _ = tx.send(EngineEvent::ForceStopped(source_label));
                    ctx.request_repaint();
                }
            })
            .ok();
    }

    /// For closing the window: the program must not end while the AI still holds down a key or
    /// mouse button. Waits until the engine is done, at most `limit`, then lets go itself.
    pub fn stop_and_wait(&self, limit: Duration) -> bool {
        self.stop();
        let until = Instant::now() + limit;
        while !self.end.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        if self.end.abandon() {
            let desktop = self.desktop.clone();
            let (done, wait) = mpsc::channel();
            std::thread::spawn(move || {
                release_inputs(&desktop);
                let _ = done.send(());
            });
            let _ = wait.recv_timeout(Duration::from_millis(500));
        }
        self.end.is_finished()
    }
}

/// Calls DeskDive's shared `models::describe` (one vision call, no tools, up to 3 min, cancelable)
/// to turn recorded Teach steps into an unsaved skill draft for Memory & Skills.
pub fn spawn_describe_lesson(
    steps: Vec<LessonStep>,
    model_slug: String,
    tx: mpsc::Sender<EngineEvent>,
    ctx: egui::Context,
) -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_worker = cancel.clone();
    let cancel_after = cancel.clone();

    std::thread::Builder::new()
        .name("deskpilot-teach-describe".into())
        .spawn(move || {
            let emit = |ev: EngineEvent| {
                let _ = tx.send(ev);
                ctx.request_repaint();
            };

            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    emit(EngineEvent::TeachError(format!("Runtime init failed: {e}")));
                    return;
                }
            };

            let result: Result<(String, String), String> = rt.block_on(async move {
                let (cfg_path, mut app) = ensure_config()?;
                let cfg_dir = cfg_path
                    .parent()
                    .ok_or_else(|| "Missing config directory".to_owned())?;
                let _codex = codex::wire(&mut app, cfg_dir, &found::codex().unwrap_or_default()).await?;
                let store = EnvFileStore::new(cfg_dir.join("env"));
                let ledger = Arc::new(
                    JsonlLedger::new(telemetry_dir(cfg_dir))
                        .map_err(|e| format!("ledger init: {e}"))?,
                );
                let budget = picture_budget(&model_slug);
                let parts: Vec<DescribePart> = ask_parts(&steps, budget)
                    .into_iter()
                    .map(|p| match p {
                        AskPart::Text(t) => DescribePart::Text(t),
                        AskPart::Jpeg(bytes) => DescribePart::Jpeg(
                            base64::engine::general_purpose::STANDARD.encode(bytes),
                        ),
                    })
                    .collect();

                let fut = embedded_describe(&app, &store, ledger, parts);
                tokio::pin!(fut);
                let deadline = tokio::time::sleep(Duration::from_secs(180));
                tokio::pin!(deadline);

                loop {
                    tokio::select! {
                        biased;
                        res = &mut fut => {
                            let (answer, _cost) = res.map_err(|e| format!("AI write-up failed: {e}"))?;
                            return Ok(read_draft(&answer));
                        }
                        _ = &mut deadline => {
                            return Err("AI write-up timed out after 3 minutes.".into());
                        }
                        _ = tokio::time::sleep(Duration::from_millis(100)) => {
                            if cancel_worker.load(Ordering::Acquire) {
                                return Err("Teach write-up cancelled.".into());
                            }
                        }
                    }
                }
            });

            if cancel_after.load(Ordering::Acquire) {
                return;
            }
            match result {
                Ok((name, body)) => emit(EngineEvent::TeachDraft { name, steps: body }),
                Err(e) => emit(EngineEvent::TeachError(e)),
            }
        })
        .ok();

    cancel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_side_reports_the_end_of_a_run() {
        let end = RunEnd::default();
        assert!(end.finish());
        assert!(!end.abandon() && !end.finish());
        assert!(end.is_finished() && !end.is_abandoned());

        let end = RunEnd::default();
        assert!(end.abandon());
        assert!(!end.abandon() && !end.finish());
        assert!(end.is_abandoned());

        // Both at the same moment, many times.
        for _ in 0..200 {
            let end = RunEnd::default();
            let other = end.clone();
            let engine = std::thread::spawn(move || other.finish());
            let forced = end.abandon();
            assert_ne!(engine.join().unwrap(), forced);
        }
    }

    #[test]
    fn a_forced_stop_is_reported_once_even_when_stop_is_pressed_twice() {
        let (tx, rx) = mpsc::channel();
        let ctx = egui::Context::default();
        let (run, fake) = ActiveRun::fake();
        run.stop_with_fallback("Escape key".into(), tx.clone(), ctx.clone());
        run.stop_with_fallback("Stop button".into(), tx.clone(), ctx.clone());
        assert!(*fake.cancel.borrow(), "the engine is asked to stop at once");
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5)),
            Ok(EngineEvent::ForceStopped(_))
        ));
        std::thread::sleep(Duration::from_millis(400));
        assert!(rx.try_recv().is_err());
        assert!(!fake.end.finish(), "the old engine is not heard any more");

        // An engine that is quick enough needs no force.
        let (run, fake) = ActiveRun::fake();
        run.stop_with_fallback("Escape key".into(), tx, ctx);
        assert!(fake.end.finish());
        std::thread::sleep(Duration::from_millis(400));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn closing_waits_for_the_engine_but_not_forever() {
        let (run, fake) = ActiveRun::fake();
        let engine = std::thread::spawn(move || {
            while !*fake.cancel.borrow() {
                std::thread::sleep(Duration::from_millis(1));
            }
            std::thread::sleep(Duration::from_millis(60));
            fake.end.finish()
        });
        assert!(run.stop_and_wait(Duration::from_secs(5)));
        assert!(engine.join().unwrap());

        let (run, _stuck) = ActiveRun::fake();
        let start = Instant::now();
        assert!(!run.stop_and_wait(Duration::from_millis(100)));
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_short_command_never_goes_to_our_own_window() {
        let go = |text: &str, other| short_command(text.into(), other);
        for text in ["next tab", "press ctrl+t", "scroll down", "zoom in"] {
            assert_eq!(go(text, true), (text.to_owned(), true));
            let (sent, quick) = go(text, false);
            assert!(!quick && sent.contains(text) && !deskdive::control::instant_command(&sent));
        }
        // Opening a page works from anywhere.
        assert!(go("open https://example.com", false).1);
        assert_eq!(go("book a table", true), ("book a table".to_owned(), false));
    }

    #[test]
    fn the_speed_setting_reaches_the_run_but_not_the_settings_file() {
        let _config = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("model-prices.json");
        let pace = |speed: &str| RunPace::new(speed, "openrouter", "google/gemini-3.8-flash", &list);
        // Not fetched yet: a level every model with a choice accepts.
        assert_eq!(pace("fastest").effort, "low");
        assert!(list_is_old(&list, WEEK));
        fs::write(
            &list,
            br#"[{"id":"google/gemini-3.8-flash","p":1,"c":1,"e":"minimal,low,high"}]"#,
        )
        .unwrap();
        assert!(!list_is_old(&list, WEEK));
        assert!(list_is_old(&list, Duration::ZERO));
        assert_eq!(pace("fastest").effort, "minimal");
        assert_eq!(pace("balanced").effort, "low");
        assert_eq!(pace("careful"), RunPace::default());
        assert_eq!((pace("turbo").route, pace("fastest").route), ("throughput", ""));

        let (path, _) = ensure_config().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let load = |extra: &str| {
            let name = "credential_name = \"openrouter\"";
            AppConfig::from_toml_str(&text.replacen(name, &format!("{name}\n{extra}"), 1)).unwrap()
        };
        let level = |app: &AppConfig| app.providers["openrouter"].reasoning_effort.clone();
        let mut app = load("");
        let before = level(&app);
        pace("fastest").apply(&mut app);
        assert!(app.control.action_block_enabled);
        if before.is_none() {
            assert_eq!(level(&app).as_deref(), Some("minimal"));
        }
        let mut app = load("");
        pace("careful").apply(&mut app);
        assert_eq!((level(&app), app.control.action_block_enabled), (before, false));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);

        fs::write(&list, "{ damaged").unwrap();
        assert!(list_is_old(&list, WEEK));
        assert_eq!(pace("fastest").effort, "low");
    }

    #[test]
    fn choosing_a_model_keeps_other_settings_in_the_file() {
        let _config = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
        let (path, _) = ensure_config().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        for line in [
            "takeover_on_input = \"hotkey_only\"",
            "shell_confirm = \"never\"",
            "uia_enabled = false",
            "motion_trail = true",
        ] {
            assert!(text.contains(line), "{line}");
        }
        let text = text.replacen(
            "credential_name = \"openrouter\"",
            "credential_name = \"openrouter\"\nreasoning_effort = \"high\"",
            1,
        );
        fs::write(&path, text).unwrap();
        apply_provider_model("openrouter", "openai/gpt-6.1-terra").unwrap();
        apply_provider_model("openrouter", "google/gemini-3.8-flash").unwrap();

        let (_, after) = ensure_config().unwrap();
        let provider = &after.providers["openrouter"];
        assert_eq!(provider.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(provider.model.as_deref(), Some("google/gemini-3.8-flash"));
        let text = fs::read_to_string(&path).unwrap();
        for line in ["hotkey_only", "shell_confirm = \"never\"", "uia_enabled = false"] {
            assert!(text.contains(line), "{line}");
        }
        assert!(apply_provider_model("openrouter", "  ").is_err());
        assert!(apply_provider_model("no-such-service", "x").is_err());
    }

    #[test]
    fn an_api_key_is_saved_privately_and_never_reported() {
        let _config = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
        let made_up = concat!("sk-or-v1-", "made-up-for-this-test-0001");
        assert!(save_service_key("mistral", "   ").is_err());
        save_service_key("mistral", made_up).unwrap();
        assert_eq!(refresh_key_status().get("mistral"), Some(&true));
        assert!(!format!("{:?}", refresh_key_status()).contains("made-up"));
        let (path, _) = ensure_config().unwrap();
        assert!(!fs::read_to_string(path).unwrap().contains("made-up"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(env_store_path().unwrap()).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "{mode:o}");
        }
        assert!(key_file_problem().is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = env_store_path().unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(key_file_problem().unwrap().contains("chmod 600"));
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        // A key with a line break could smuggle in another entry. The message must not repeat it.
        let error = save_service_key("mistral", "made-up\nOTHER=1").unwrap_err();
        assert!(!error.contains("made-up"), "{error}");
        remove_service_key("mistral").unwrap();
        if std::env::var("MISTRAL_API_KEY").is_err() {
            assert_eq!(refresh_key_status().get("mistral"), Some(&false));
        }
    }
}
