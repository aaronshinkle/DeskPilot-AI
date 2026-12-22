//! In-process Rust engine bridge: config, credentials, async health check, and task runs.
use crate::{model::{HealthLevel, HealthStatus}, watchdog::StopTrigger};
use deskdive::{
    config::{
        AppConfig, CredentialsStore, EnvFileStore, ModelEdit, ProviderConfig, RoleRoute,
        SecretValue, default_config_dir, persist::save_model_edit,
    },
    control::{ControlConfig, ControlHandle, DesktopClaim, SessionEvent, SessionState},
    desktop::{self, DesktopBackend},
    embedded::bind_runtime,
    overlay::{self, Overlay},
    telemetry::JsonlLedger,
};
use deskpilot_app_core::catalog;
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc},
    time::Duration,
};
use tokio::sync::watch;

pub const DEFAULT_CONFIG_TOML: &str = include_str!("../../linux/default-config.toml");

#[derive(Debug)]
pub enum EngineEvent {
    Health(HealthStatus),
    Status(String),
    Log(String),
    Answer(String),
    Error(String),
    Finished { result: String, summary: String },
    WatchdogStop(StopTrigger),
    ForceStopped(String),
}

pub fn config_path() -> Result<PathBuf, String> {
    Ok(default_config_dir()
        .ok_or_else(|| "Home directory unavailable".to_owned())?
        .join("deskdive.toml"))
}

pub fn env_store_path() -> Result<PathBuf, String> {
    Ok(default_config_dir()
        .ok_or_else(|| "Home directory unavailable".to_owned())?
        .join("env"))
}

/// Ensures ~/.config/deskdive/deskdive.toml exists with Aaron's standing settings intact.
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
    let model = model_slug.trim();
    if model.is_empty() {
        return Err("Model name cannot be empty".into());
    }
    let provider = ProviderConfig {
        kind: svc.kind.to_owned(),
        endpoint: Some(svc.endpoint.to_owned()),
        model: Some(model.to_owned()),
        api_key_env: Some(svc.key_env.to_owned()),
        credential_name: Some(svc.id.to_owned()),
        ..Default::default()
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

/// Returns which services currently have a saved credential or env var (NEVER returns any secret).
pub fn refresh_key_status() -> HashMap<String, bool> {
    let mut map = HashMap::new();
    let store = env_store_path().ok().map(EnvFileStore::new);
    for svc in catalog::SERVICES {
        let env_present = std::env::var(svc.key_env)
            .ok()
            .is_some_and(|v| !v.trim().is_empty());
        let file_present = store.as_ref().is_some_and(|s| {
            s.lookup(svc.id).ok().flatten().is_some()
                || s.lookup(svc.key_env).ok().flatten().is_some()
        });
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
            }

            let svc = catalog::service(&service_id).unwrap_or(&catalog::SERVICES[0]);
            let keys = refresh_key_status();
            let has_key = keys.get(svc.id).copied().unwrap_or(false);
            if has_key {
                notes.push(format!("{} key saved", svc.id));
            } else {
                problems.push(format!("{} API key not set", svc.id));
            }

            // Probe provider endpoint (using /models when base URL returns 404, e.g. OpenRouter).
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(6))
                .build();
            match client {
                Ok(c) => {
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
                Err(e) => problems.push(format!("HTTP client error: {e}")),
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

/// Handle to a live in-process engine run.
pub struct ActiveRun {
    cancel: watch::Sender<bool>,
    desktop: Arc<Mutex<Option<Arc<dyn DesktopBackend>>>>,
    finished: Arc<AtomicBool>,
}

impl ActiveRun {
    pub fn start(
        prompt: String,
        notes: String,
        tx: mpsc::Sender<EngineEvent>,
        ctx: egui::Context,
    ) -> Result<Self, String> {
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        let desktop_slot: Arc<Mutex<Option<Arc<dyn DesktopBackend>>>> =
            Arc::new(Mutex::new(None));
        let desktop_worker = desktop_slot.clone();
        let finished = Arc::new(AtomicBool::new(false));
        let finished_worker = finished.clone();

        std::thread::Builder::new()
            .name("deskpilot-engine-run".into())
            .spawn(move || {
                let emit = |ev: EngineEvent| {
                    let _ = tx.send(ev);
                    ctx.request_repaint();
                };

                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        emit(EngineEvent::Error(format!("Failed to start Tokio runtime: {e}")));
                        emit(EngineEvent::Finished {
                            result: "failed".into(),
                            summary: e.to_string(),
                        });
                        return;
                    }
                };

                let desktop_inner = desktop_worker.clone();
                let outcome: Result<(String, String), String> = rt.block_on(async move {
                    let (cfg_path, mut app) = ensure_config()?;
                    // Stage 3 runs text-only tasks in-process; voice comes in Stage 5.
                    app.routing.speech = RoleRoute::Named("disabled".into());
                    let cfg_dir = cfg_path
                        .parent()
                        .ok_or_else(|| "Missing config directory".to_owned())?;
                    let store = EnvFileStore::new(cfg_dir.join("env"));
                    let run_dir = cfg_dir.join("run");
                    let _ = fs::create_dir_all(&run_dir);
                    let _claim = DesktopClaim::try_acquire(&run_dir)
                        .map_err(|e| format!("Another DeskPilot run is active: {e}"))?;
                    let ledger = Arc::new(
                        JsonlLedger::new(cfg_dir.join("ledger"))
                            .map_err(|e| format!("ledger init: {e}"))?,
                    );
                    let (models, runtime, _decide) = bind_runtime(&app, &store, ledger)
                        .map_err(|e| format!("model setup: {e}"))?;

                    if *cancel_rx.borrow() {
                        return Ok(("stopped".to_owned(), "Stopped before start.".to_owned()));
                    }

                    let desk: Arc<dyn DesktopBackend> = desktop::platform_desktop()
                        .map_err(|e| format!("desktop unavailable: {e}"))?;
                    *desktop_inner.lock().unwrap() = Some(desk.clone());

                    // Keep the engine's built-in overlay pill hidden so there is strictly ONE pill
                    // (our floating X11 pill in linux-app, excluded via ExternalPillRegistration).
                    let view: Arc<dyn Overlay> = Arc::new(overlay::NoopOverlay::new());
                    let settings = ControlConfig {
                        review_timeout: Duration::from_secs(60),
                        notes,
                        ..ControlConfig::from(&app)
                    };
                    let ctl = ControlHandle::start_with_runtime(
                        settings,
                        desk.clone(),
                        view,
                        None,
                        models,
                        runtime,
                    )
                    .await
                    .map_err(|e| format!("engine startup: {e}"))?;

                    let mut events = ctl
                        .events()
                        .await
                        .map_err(|e| format!("event stream: {e}"))?;

                    let task = if app.control.continuous_mode != Some(false) {
                        format!(
                            "{prompt}\nTo go to a website, use open_url with its full https address instead of typing it. For this task keep using tools until done. End a finished answer with TASK_COMPLETE. If blocked or you need the user, say NEEDS_INPUT and explain why. Only for an unfinished progress update needing another turn, end with a separate line CONTINUE_TASK."
                        )
                    } else {
                        prompt
                    };
                    ctl.command(task)
                        .await
                        .map_err(|e| format!("submit task: {e}"))?;

                    let mut answer = String::new();
                    let mut running = false;
                    let mut outcome = "stopped";
                    let mut continuations = 0u8;

                    loop {
                        tokio::select! {
                            biased;
                            _ = cancel_rx.changed() => {
                                outcome = "stopped";
                                break;
                            }
                            ev = events.recv() => {
                                match ev {
                                    Ok(SessionEvent::State(state)) => {
                                        emit(EngineEvent::Status(format!("State: {state:?}")));
                                        match state {
                                            SessionState::Running => {
                                                running = true;
                                                outcome = "stopped";
                                            }
                                            SessionState::Terminated => break,
                                            SessionState::Ready | SessionState::Listening if running => {
                                                if app.control.continuous_mode != Some(false)
                                                    && continuations < 3
                                                    && answer.trim_end().lines().last() == Some("CONTINUE_TASK")
                                                    && !answer.contains("NEEDS_INPUT")
                                                    && !answer.contains("TASK_COMPLETE")
                                                {
                                                    continuations += 1;
                                                    answer.clear();
                                                    let _ = ctl
                                                        .command("Continue the same unfinished task from the current screen. Stop if complete or blocked.".into())
                                                        .await;
                                                } else {
                                                    outcome = if outcome == "failed" {
                                                        "failed"
                                                    } else if answer.contains("NEEDS_INPUT") {
                                                        "needs_input"
                                                    } else {
                                                        "completed"
                                                    };
                                                    break;
                                                }
                                            }
                                            _ => {}
                                        }
                                    }
                                    Ok(SessionEvent::Text(delta)) => {
                                        answer.push_str(&delta);
                                        emit(EngineEvent::Answer(delta));
                                    }
                                    Ok(SessionEvent::Error(err)) => {
                                        outcome = "failed";
                                        emit(EngineEvent::Error(err));
                                    }
                                    Err(_) => break,
                                }
                            }
                        }
                    }

                    let _ = ctl.stop().await;
                    let _ = desk.release_all_inputs().await;
                    *desktop_inner.lock().unwrap() = None;
                    Ok((outcome.to_owned(), answer))
                });

                finished_worker.store(true, Ordering::Release);
                match outcome {
                    Ok((result, summary)) => emit(EngineEvent::Finished { result, summary }),
                    Err(e) => {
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
            desktop: desktop_slot,
            finished,
        })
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
        let finished = self.finished.clone();
        let desktop = self.desktop.clone();
        std::thread::Builder::new()
            .name("deskpilot-stop-fallback".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_millis(250));
                if !finished.load(Ordering::Acquire) {
                    let desk = desktop.lock().ok().and_then(|g| g.clone());
                    if let Some(d) = desk {
                        if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                        {
                            let _ = rt.block_on(d.release_all_inputs());
                        }
                    }
                    let _ = tx.send(EngineEvent::ForceStopped(source_label));
                    ctx.request_repaint();
                }
            })
            .ok();
    }
}
