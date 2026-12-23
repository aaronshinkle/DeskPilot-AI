use std::io::{self, BufRead, IsTerminal, Write};

use deskdive::{
    control::{CommandOutcome, ControlError, ControlHandle, SessionEvent, SessionState},
    daemon::IpcRequest,
    host::{Host, IpcHost},
    i18n::{I18nCatalog, Locale, MsgKey::*},
    ui_copy::HINT_DOUBLE_ESC,
};
use tokio::sync::mpsc;

use super::Error;

// A pending Tokio stdin read can keep runtime shutdown waiting for Enter
// after Stop or double-Escape. The console reader owns no session resources.
fn console() -> io::Result<mpsc::Receiver<io::Result<String>>> {
    let (tx, rx) = mpsc::channel(8);
    std::thread::Builder::new()
        .name("deskdive-stdin".into())
        .spawn(move || {
            for line in io::stdin().lock().lines() {
                let failed = line.is_err();
                if tx.blocking_send(line).is_err() || failed {
                    break;
                }
            }
        })?;
    Ok(rx)
}

fn show(state: SessionState, cause: Option<deskdive::control::PauseCause>, locale: Locale) {
    let key = match state {
        SessionState::Ready => StatusReady,
        SessionState::Listening => StatusListening,
        SessionState::Running => StatusRunning,
        SessionState::Paused => cause.map_or(StatusPaused, |cause| cause.message_key()),
        SessionState::Editing => StatusEditing,
        SessionState::Reviewing => StatusReviewing,
        SessionState::Terminated => StatusStopped,
    };
    eprintln!("{}", I18nCatalog::new(locale).text(key));
}

fn should_continue(answer: &str) -> bool {
    let upper = answer.to_ascii_uppercase();
    !upper.contains("NEEDS_INPUT") && !upper.contains("TASK_COMPLETE")
        && answer.trim_end().lines().last() == Some("CONTINUE_TASK")
}
#[test]
fn explicit_progress_only() {
    assert!(should_continue("In progress\nCONTINUE_TASK\n"));
    for s in ["", "Finished", "NEEDS_INPUT\nCONTINUE_TASK", "TASK_COMPLETE\nCONTINUE_TASK"] {
        assert!(!should_continue(s));
    }
}

pub async fn run(
    control: &ControlHandle,
    prompt: Option<String>,
    locale: Locale,
    continuous: bool,
) -> Result<(), Error> {
    let mut events = control.events().await?;
    let interactive = io::stdin().is_terminal();
    let mut lines = console()?;
    let initial = control.status().await?;
    let mut eof = false;
    let mut writing = false;
    let mut answer = String::new();
    let mut followups = 0;
    let mut typed_task = prompt.is_some() && continuous;
    let mut failed = false;
    let mut pending = false;
    eprintln!("Type a command, /resume or quit. {HINT_DOUBLE_ESC}.");
    show(initial.state, initial.pause_cause, locale);
    if initial.state == SessionState::Terminated {
        return Ok(());
    }
    if let Some(text) = prompt {
        let text = if typed_task {
            format!("{text}\nFor this task keep using tools until done. End a finished answer with TASK_COMPLETE. If blocked or you need the user, say NEEDS_INPUT and explain why. Only for an unfinished progress update needing another turn, end with a separate line CONTINUE_TASK.")
        } else { text };
        control.command(text).await?;
        pending = matches!(
            control.status().await?.state,
            SessionState::Running | SessionState::Reviewing
        );
    }
    // Drain a command already accepted from stdin or --prompt. Continuous
    // voice input alone must never keep a closed terminal session running.
    while !eof || pending {
        tokio::select! {
            biased;
            event = events.recv() => match event? {
                SessionEvent::State(state) => {
                    if writing {
                        println!();
                        writing = false;
                    }
                    if matches!(state, SessionState::Ready | SessionState::Listening) && typed_task {
                        if pending && !failed && should_continue(&answer) && followups < 3 {
                            followups += 1;
                            answer.clear();
                            control.command("Continue the same unfinished task from the current screen. Stop if complete or blocked.".to_owned()).await?;
                            continue;
                        }
                        typed_task = false;
                    }
                    if matches!(state, SessionState::Paused | SessionState::Terminated) {
                        typed_task = false;
                    }
                    if state == SessionState::Paused {
                        let status = control.status().await?;
                        if status.state == state {
                            show(state, status.pause_cause, locale);
                        }
                    } else {
                        show(state, None, locale);
                    }
                    if state == SessionState::Terminated {
                        break;
                    }
                    if !matches!(state, SessionState::Running | SessionState::Reviewing) {
                        pending = false;
                    }
                }
                SessionEvent::Text(delta) => {
                    if typed_task && answer.len() < 65536 { answer.push_str(&delta); }
                    let mut stdout = io::stdout().lock();
                    stdout.write_all(delta.as_bytes())?;
                    stdout.flush()?;
                    writing = true;
                }
                // Only a window that shows the remembered tasks turns this on.
                SessionEvent::Learned { .. } => {}
                SessionEvent::Error(reason) if !interactive => {
                    if let Ok(status) = control.status().await
                        && status.state == SessionState::Paused && status.pause_cause.is_some() {
                        show(status.state, status.pause_cause, locale);
                    }
                    return Err(reason.into());
                }
                SessionEvent::Error(reason) => {
                    eprintln!("{reason}");
                    failed = true;
                }
            },
            line = lines.recv(), if !eof => {
                let Some(line) = line else {
                    eof = true;
                    continue;
                };
                let line = line?;
                let text = line.trim();
                if text.is_empty() {
                    continue;
                }
                if text.eq_ignore_ascii_case("quit") || matches!(text, "/quit" | "/stop") {
                    // The operator has already seen any recoverable error.
                    if interactive {
                        failed = false;
                    }
                    break;
                }
                let reconnect = text == "/reconnect";
                let resume = text == "/resume";
                let result = if reconnect {
                    control.reconnect_monitor().await
                } else if resume {
                    control.resume().await
                } else {
                    control.command(line).await
                };
                match result {
                    Ok(()) => {
                        if reconnect {
                            eprintln!("Physical input monitor reconnected. Press or move on desktop, then run /resume.");
                        } else {
                            if !resume {
                                pending = matches!(control.status().await?.state, SessionState::Running | SessionState::Reviewing);
                            }
                            failed = false;
                        }
                    }
                    Err(ControlError::Blocked(_)) if interactive => {
                        failed = true;
                        eprintln!("Use /reconnect if the monitor disconnected, /resume after a pause, or finish the current review.");
                    }
                    Err(ControlError::Model(deskdive::models::ModelError::Unavailable(reason))) if interactive => {
                        failed = true;
                        eprintln!("{reason}");
                    }
                    Err(ControlError::Desktop(e)) if interactive => {
                        failed = true;
                        eprintln!("{e}. Use /reconnect after restoring physical input.");
                    }
                    Err(error) => return Err(error.into()),
                }
            }
        }
    }
    if writing {
        println!();
    }
    if failed {
        return Err("The command did not finish.".into());
    }
    Ok(())
}

async fn show_attached(host: &IpcHost) -> Result<(), Error> {
    let status = host.daemon_status().await?;
    show(
        status.session.state,
        status.session.pause_cause,
        status.settings.locale,
    );
    Ok(())
}

/// IPC v2 returns a terminal acknowledgement per prompt. Closing the console
/// detaches without stopping the resident session.
pub async fn attached(host: &IpcHost, prompt: Option<String>) -> Result<(), Error> {
    let mut lines = console()?;
    let mut first = prompt;
    show_attached(host).await?;
    loop {
        let line = match first.take() {
            Some(prompt) => prompt,
            None => match lines.recv().await {
                Some(line) => line?,
                None => return Ok(()),
            },
        };
        match line.trim() {
            "" => continue,
            "/quit" => return Ok(()),
            text if text.eq_ignore_ascii_case("quit") => return Ok(()),
            "/stop" => return Ok(host.stop().await?),
            "/pause" => host.pause().await?,
            "/resume" => host.resume().await?,
            "/reconnect" => return Err("Reconnect the monitor at the resident desktop".into()),
            _ => {
                let outcome = host.command(IpcRequest::Prompt { text: line }).await;
                let status = show_attached(host).await;
                match outcome? {
                    Some(CommandOutcome::Failed) => return Err("Command failed".into()),
                    Some(CommandOutcome::Cancelled | CommandOutcome::Stopped) => {
                        return Err("Command cancelled".into());
                    }
                    Some(CommandOutcome::Planned) => eprintln!("Planned"),
                    Some(CommandOutcome::AppliedUnverified) => {
                        eprintln!("Applied without verification")
                    }
                    Some(CommandOutcome::Completed) | None => {}
                }
                status?;
                continue;
            }
        }
        show_attached(host).await?;
    }
}
