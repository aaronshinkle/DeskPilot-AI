//! Fixed native launchers only. Never pass model text to a command interpreter
//! or let a child inherit the MCP transport.
use std::process::Stdio;

use tokio::process::Command;
use url::Url;

use super::*;

pub(super) fn focused(observation: &Observation, target: &str) -> bool {
    let target = target.trim();
    if target.is_empty() {
        return false;
    }
    let needle = target.to_lowercase();
    observation.active_window.as_ref().is_some_and(|window| {
        window.id.eq_ignore_ascii_case(target)
            || window.title.trim().to_lowercase() == needle
            || window
                .app
                .as_deref()
                .is_some_and(|app| app.trim().to_lowercase() == needle)
    })
}

/// Validate a direct `focus_window` target (window title, app/class name, or
/// window ID). Subprocess fallback paths still enforce stricter CLI argument
/// checks inside [`launcher`].
pub(super) fn validate_focus_target(target: &str) -> Result<(), ControlError> {
    if target.trim().is_empty() || target.contains(|c: char| c.is_control() && c != '\t') {
        return Err(ControlError::InvalidRequest("Invalid native target".into()));
    }
    Ok(())
}

/// Verify that post-activation focus actually landed on the exact resolved
/// window ID, rejecting wrong windows even when their title matches or
/// contains the requested name.
pub(super) fn verify_focused_window_id(observation: &Observation, expected_id: &str) -> Verdict {
    match &observation.active_window {
        Some(window) if window.id.eq_ignore_ascii_case(expected_id) => Verdict::Confirmed {
            reason: "Window focused".into(),
        },
        Some(window) => Verdict::Contradicted {
            reason: format!(
                "Expected window {expected_id} to be focused, but active window is \"{}\" ({})",
                window.title, window.id
            ),
        },
        None => Verdict::Uncertain {
            reason: format!(
                "Expected window {expected_id} to be focused, but active window was unavailable"
            ),
        },
    }
}

/// ShellExecute can start a process or hand off to an existing one. A browser that is already open
/// adds another window, which is then the one in front, so any window of the launched process in
/// front counts. With only one window it is brought forward once. Never repeats the launch.
pub(super) async fn reconcile_foreground(
    work: &mut work::Work,
    target: &str,
    receipt: Receipt,
) -> Result<Evidence, ControlError> {
    work.last = None;
    let limit = work.ctx.deadline;
    work.ctx.deadline = limit.min(receipt.completed_at + Duration::from_secs(5));
    // Running out of time cancels whatever waited. Only this search may end by it: the picture
    // for the model still has to be taken.
    let token = work.ctx.cancellation_token.child_token();
    let token = std::mem::replace(&mut work.ctx.cancellation_token, token);
    let mut several = false;
    let result = find_foreground(work, target, receipt, limit, &mut several).await;
    work.ctx.deadline = limit;
    work.ctx.cancellation_token = token;
    match result {
        Err(_) if several && !work.ctx.cancellation_token.is_cancelled() => {
            Err(DesktopError::Backend("Ambiguous launch window".into()).into())
        }
        result => result,
    }
}

async fn find_foreground(
    work: &mut work::Work,
    target: &str,
    receipt: Receipt,
    limit: Instant,
    several: &mut bool,
) -> Result<Evidence, ControlError> {
    use crate::desktop::win32_plan;

    let poll = || async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        Ok::<_, DesktopError>(())
    };
    let mut activated = false;
    let mut settled = work.settle.is_none();
    loop {
        let windows = work
            .wait(work.desktop.list_windows())
            .await?
            .ok_or_else(|| DesktopError::Unavailable("Window enumeration unavailable".into()))?;
        let own = win32_plan::launch_windows(&windows, target)?;
        *several = own.len() > 1;
        if own.is_empty() {
            work.wait(poll()).await?;
            continue;
        }
        let frame = work.capture_raw(work.capture_request.clone(), None).await?;
        // Let the owner process takeover queued during capture or HUD restore
        // before we request activation or publish a foreground claim.
        work.wait(async {
            tokio::task::yield_now().await;
            Ok::<_, DesktopError>(())
        })
        .await?;
        let front = own
            .iter()
            .map(|window| verify_focused_window_id(&frame, &window.id))
            .find(|verdict| matches!(verdict, Verdict::Confirmed { .. }));
        if let Some(verdict) = front {
            if !settled {
                // The window is there but may still be empty. Let it draw first.
                settled = true;
                work.ctx.deadline = limit.min(Instant::now() + Duration::from_secs(5));
                work.settle(None, Instant::now(), None).await;
                continue;
            }
            let observation_id = frame.observation_id;
            work.last = Some(frame);
            return Ok(Evidence {
                observation_id,
                verdict,
                elapsed: receipt.started_at.elapsed(),
            });
        }
        if activated || own.len() > 1 {
            work.wait(poll()).await?;
        } else {
            let id = own[0].id.clone();
            if !work.wait(work.desktop.focus_window_by_id(&id)).await? {
                return Err(
                    DesktopError::Unavailable("Window activation unavailable".into()).into(),
                );
            }
            activated = true;
        }
    }
}

pub(super) async fn launch(intent: &str, target: &str) -> Result<(), ControlError> {
    #[cfg(target_os = "windows")]
    if intent == "launch_app" {
        return crate::desktop::win32::launch_app(target)
            .await
            .map_err(|err| match err {
                DesktopError::InvalidInput(msg) => ControlError::InvalidRequest(msg),
                other => ControlError::from(other),
            });
    }
    #[cfg(target_os = "linux")]
    let found = installed(intent, target).await?;
    #[cfg(target_os = "linux")]
    let target = found.as_str();
    let command = launcher(intent, target)?;
    #[cfg(target_os = "linux")]
    if crate::desktop::aim::wanted()
        && let Some(naming) = naming(intent, target).await
        && finish(naming, intent).await.is_ok()
    {
        return Ok(());
    }
    finish(command, intent).await
}

/// Starts Chrome and its relatives so that they name what is on their pages. A browser that is
/// open already just gets the address or a new window, as always.
#[cfg(target_os = "linux")]
async fn naming(intent: &str, target: &str) -> Option<Command> {
    use crate::desktop::programs;
    let (id, address) = match intent {
        "launch_app" => (target.to_owned(), None),
        "open_url" => {
            let asked = Command::new("xdg-settings")
                .args(["get", "default-web-browser"])
                .stdin(Stdio::null())
                .kill_on_drop(true)
                .output();
            let answer = tokio::time::timeout(Duration::from_secs(2), asked).await.ok()?.ok()?;
            let id = String::from_utf8_lossy(&answer.stdout).trim().trim_end_matches(".desktop").to_owned();
            (id, Some(target.to_owned()))
        }
        _ => return None,
    };
    let line = tokio::task::spawn_blocking(move || {
        programs::installed().iter().find(|program| program.id == id)?.naming()
    })
    .await
    .ok()??;
    // The browser must outlive this program, as with `gtk-launch`.
    let mut command = Command::new("setsid");
    command.arg("--fork").args(line).args(address);
    Some(command)
}

async fn finish(mut command: Command, intent: &str) -> Result<(), ControlError> {
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status()
        .await
        .map_err(|err| DesktopError::Unavailable(err.to_string()))?;
    if !status.success() {
        return Err(DesktopError::Backend(format!("{intent} failed: {status}")).into());
    }
    Ok(())
}

/// `gtk-launch` wants the name of a program's file. People and models say "Firefox".
#[cfg(target_os = "linux")]
async fn installed(intent: &str, target: &str) -> Result<String, ControlError> {
    let target = target.to_owned();
    // Refused later on, with the reason.
    if intent != "launch_app" || target.trim().is_empty() || target.contains(['/', '\\']) {
        return Ok(target);
    }
    tokio::task::spawn_blocking(move || {
        use crate::desktop::programs;
        let all = programs::installed();
        // Without a list the name goes on as it is.
        if all.is_empty() {
            return Ok(target);
        }
        programs::find(&target, &all).map(|found| found.id.clone()).map_err(ControlError::InvalidRequest)
    })
    .await
    .map_err(|err| DesktopError::Backend(err.to_string()))?
}

fn launcher(intent: &str, target: &str) -> Result<Command, ControlError> {
    if target.trim().is_empty()
        || target.trim().starts_with('-')
        || target.contains(char::is_control)
    {
        return Err(ControlError::InvalidRequest("Invalid native target".into()));
    }
    if intent == "open_url"
        && !Url::parse(target)
            .is_ok_and(|url| matches!(url.scheme(), "https" | "http") && url.has_host())
    {
        return Err(ControlError::InvalidRequest(
            "Expected an HTTP or HTTPS URL".into(),
        ));
    }
    #[cfg(not(target_os = "windows"))]
    if intent == "launch_app" && target.contains(['/', '\\']) {
        return Err(ControlError::InvalidRequest(
            "Expected an application name".into(),
        ));
    }
    #[cfg(target_os = "windows")]
    if intent == "launch_app" {
        crate::desktop::win32_plan::app_target(target)
            .map_err(|e| ControlError::InvalidRequest(e.to_string()))?;
        return Err(ControlError::InvalidRequest(
            "Windows launch_app routes directly through desktop::win32::launch_app".into(),
        ));
    }
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    let mut command;
    #[cfg(target_os = "linux")]
    {
        command = match intent {
            "open_url" => Command::new("xdg-open"),
            "launch_app" => Command::new("gtk-launch"),
            "focus_window" => {
                let mut focus = Command::new("wmctrl");
                focus.arg("-a");
                focus
            }
            _ => return Err(ControlError::InvalidRequest("Unknown intent".into())),
        };
        command.arg(target);
    }
    #[cfg(target_os = "macos")]
    {
        command = Command::new("open");
        if intent != "open_url" {
            command.arg("-a");
        }
        command.arg(target);
    }
    #[cfg(target_os = "windows")]
    {
        if intent == "focus_window" {
            command = Command::new("powershell.exe");
            command.env_remove("PSModulePath");
            command.env("DESKDIVE_FOCUS", target).args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "if (!(New-Object -ComObject WScript.Shell).AppActivate($env:DESKDIVE_FOCUS)) { exit 1 }",
            ]);
        } else {
            command = Command::new("powershell.exe");
            command.env_remove("PSModulePath");
            command.env("DESKDIVE_URL", target).args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "try { Start-Process -FilePath $env:DESKDIVE_URL -ErrorAction Stop; exit 0 } catch { exit 1 }",
            ]);
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    return Err(DesktopError::Unavailable(format!("Unsupported intent: {intent}")).into());
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::WindowInfo;
    use image::RgbaImage;
    use tokio::time::Instant;

    fn observation_with_window(window: Option<WindowInfo>) -> Observation {
        Observation {
            observation_id: 1,
            captured_at: Instant::now(),
            bounds: Rect {
                x: 0,
                y: 0,
                width: 64,
                height: 48,
            },
            frame: Arc::new(RgbaImage::new(64, 48)),
            monitors: Vec::new(),
            active_window: window,
            pointer: None,
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_commands_keep_targets_in_one_argument() {
        for (intent, target, program, args) in [
            (
                "open_url",
                "https://example.org/?a=1&b=2",
                "xdg-open",
                vec!["https://example.org/?a=1&b=2"],
            ),
            (
                "launch_app",
                "org.example.Editor",
                "gtk-launch",
                vec!["org.example.Editor"],
            ),
            (
                "focus_window",
                "Draft & Notes",
                "wmctrl",
                vec!["-a", "Draft & Notes"],
            ),
        ] {
            let command = launcher(intent, target).unwrap();
            assert_eq!(command.as_std().get_program(), program);
            assert_eq!(command.as_std().get_args().collect::<Vec<_>>(), args);
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_focus_and_url_use_expected_native_commands() {
        let focus = launcher("focus_window", "Notepad").unwrap();
        assert_eq!(focus.as_std().get_program(), "powershell.exe");
        let url = launcher("open_url", "https://example.org").unwrap();
        let url_cmd = url.as_std();
        assert_eq!(url_cmd.get_program(), "powershell.exe");
        let url_envs: Vec<_> = url_cmd.get_envs().collect();
        assert!(url_envs.contains(&(
            std::ffi::OsStr::new("DESKDIVE_URL"),
            Some(std::ffi::OsStr::new("https://example.org"))
        )));
        assert!(url_envs.contains(&(std::ffi::OsStr::new("PSModulePath"), None)));
        assert!(crate::desktop::win32_plan::app_target(r#""C:\Tools\My App.exe""#).is_ok());
    }

    #[cfg(target_os = "windows")]
    fn windows_open_url_invocation(command: &Command) -> (String, std::ffi::OsString) {
        let std_cmd = command.as_std();
        assert_eq!(std_cmd.get_program(), "powershell.exe");
        let args: Vec<_> = std_cmd.get_args().collect();
        let pos = args
            .iter()
            .position(|arg| *arg == "-Command")
            .expect("missing -Command argument");
        let script = args[pos + 1]
            .to_str()
            .expect("non-UTF-8 PowerShell script")
            .to_owned();
        let envs: Vec<_> = std_cmd.get_envs().collect();
        assert!(envs.contains(&(std::ffi::OsStr::new("PSModulePath"), None)));
        let url = envs
            .iter()
            .find_map(|(k, v)| (*k == std::ffi::OsStr::new("DESKDIVE_URL")).then_some(*v))
            .flatten()
            .expect("missing DESKDIVE_URL environment variable")
            .to_os_string();
        (script, url)
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_open_url_dispatches_and_preserves_query_separators() {
        let target = "https://example.org/search?a=1&b=2";
        let command = launcher("open_url", target).unwrap();
        let (script, env_url) = windows_open_url_invocation(&command);
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("captured-url.txt");
        let wrapped = format!(
            "function Start-Process {{ \
                [CmdletBinding()] \
                param([Parameter(Mandatory=$true)][string]$FilePath) \
                if ($PSBoundParameters['ErrorAction'] -ne 'Stop') {{ throw 'expected -ErrorAction Stop' }} \
                Set-Content -LiteralPath $env:DESKDIVE_CAPTURE -Value $FilePath -NoNewline \
            }}; \
            {script}"
        );
        let status = std::process::Command::new(command.as_std().get_program())
            .env_remove("PSModulePath")
            .env("DESKDIVE_URL", &env_url)
            .env("DESKDIVE_CAPTURE", &capture)
            .args(["-NoProfile", "-NonInteractive", "-Command", &wrapped])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "expected zero exit code, got {status}");
        assert_eq!(std::fs::read_to_string(&capture).unwrap(), target);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_open_url_propagates_nonzero_exit_on_failure() {
        let target = "https://example.org/fail?a=1&b=2";
        let command = launcher("open_url", target).unwrap();
        let (script, env_url) = windows_open_url_invocation(&command);
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("invoked.txt");
        let wrapped = format!(
            "function Start-Process {{ \
                [CmdletBinding()] \
                param([Parameter(Mandatory=$true)][string]$FilePath) \
                if ($PSBoundParameters['ErrorAction'] -ne 'Stop') {{ throw 'expected -ErrorAction Stop' }} \
                Set-Content -LiteralPath $env:DESKDIVE_CAPTURE -Value $FilePath -NoNewline; \
                throw 'simulated Start-Process failure' \
            }}; \
            {script}"
        );
        let status = std::process::Command::new(command.as_std().get_program())
            .env_remove("PSModulePath")
            .env("DESKDIVE_URL", &env_url)
            .env("DESKDIVE_CAPTURE", &marker)
            .args(["-NoProfile", "-NonInteractive", "-Command", &wrapped])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(
            !status.success(),
            "expected nonzero exit code when Start-Process fails, got {status}"
        );
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), target);
    }

    #[test]
    fn invalid_targets_are_rejected_before_creating_a_native_command() {
        for (intent, target) in [
            ("open_url", "file:///tmp/document"),
            ("open_url", "text without a scheme"),
            ("launch_app", "/tmp/program"),
            ("launch_app", "-h"),
            ("launch_app", " -h"),
            ("focus_window", "  "),
            ("focus_window", "foo\nbar"),
        ] {
            assert!(matches!(
                launcher(intent, target),
                Err(ControlError::InvalidRequest(_))
            ));
        }
    }

    #[test]
    fn verify_focused_window_id_rejects_wrong_instance_even_with_matching_title() {
        let exact = observation_with_window(Some(WindowInfo {
            id: "0x200".into(),
            title: "Editor".into(),
            app: Some("editor.exe".into()),
            editable: None,
            bounds: None,
        }));
        assert!(matches!(
            verify_focused_window_id(&exact, "0x200"),
            Verdict::Confirmed { .. }
        ));

        let same_title_other_id = observation_with_window(Some(WindowInfo {
            id: "0x100".into(),
            title: "Editor".into(),
            app: Some("editor.exe".into()),
            editable: None,
            bounds: None,
        }));
        assert!(matches!(
            verify_focused_window_id(&same_title_other_id, "0x200"),
            Verdict::Contradicted { .. }
        ));

        let substring_title_other_id = observation_with_window(Some(WindowInfo {
            id: "0x101".into(),
            title: "Editor tips".into(),
            app: Some("chrome.exe".into()),
            editable: None,
            bounds: None,
        }));
        assert!(matches!(
            verify_focused_window_id(&substring_title_other_id, "0x200"),
            Verdict::Contradicted { .. }
        ));

        let missing = observation_with_window(None);
        assert!(matches!(
            verify_focused_window_id(&missing, "0x200"),
            Verdict::Uncertain { .. }
        ));
    }

    #[test]
    fn validate_focus_target_allows_tabbed_titles_while_launcher_stays_strict() {
        assert!(validate_focus_target("Ubuntu   24.04\t[Running]").is_ok());
        assert!(validate_focus_target("- Notes").is_ok());
        for bad in ["  ", "foo\nbar", "foo\rbar", "foo\0bar"] {
            assert!(matches!(
                validate_focus_target(bad),
                Err(ControlError::InvalidRequest(_))
            ));
        }
        assert!(matches!(
            launcher("focus_window", "Ubuntu   24.04\t[Running]"),
            Err(ControlError::InvalidRequest(_))
        ));
    }
}
