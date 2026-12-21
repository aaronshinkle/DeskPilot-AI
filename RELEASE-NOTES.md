# DeskPilot AI v0.6.7 release notes

21 December 2026.
GUI v0.6.7 | Bundled engine deskpilot.exe 0.6.2 | Native Rust core deskpilot_core.dll v0.5.0 (unchanged).

This release includes everything added since v0.6.2: v0.6.3, v0.6.4, v0.6.5, v0.6.6 and v0.6.7.

### v0.6.7

- **Text Only stops listening right away.** Before, an open voice session kept listening after you switched. Now the microphone goes off and the session closes. If a task is still working, it finishes first.

### v0.6.6

- **Voice Mode finishes what you ask.** Before, any sound cancelled the running task. Now background noise and chatter are ignored while it works. Say "stop" to end it, "cancel" to pause it, or start with a clear instruction such as "open", "click" or "type" to change it.
- **The microphone icon always means "listen now".** One click starts listening, also from Text Only. The icon that muted DeskPilot before a run is gone, and a run never starts muted.
- **Muted looks muted.** During a run the pill shows a microphone; muted adds a circle with a slash.
- **See what it heard.** The console shows each phrase as Heard: "...", and says when it ignored background noise.
- **Run Task in Voice Mode listens** instead of repeating the last task still in the task box. New text in the box still runs.
- **No more overlapping pills when a voice run starts.**

### v0.6.5

- **Answers are read aloud after typed tasks too**, not only Voice Mode. It reads the whole answer without formatting marks and stops after about 30 seconds. Untick **Speak replies** to turn it off. Starting another task or pressing Emergency Stop silences it.
- **The two pills no longer cover each other.** DeskPilot's pill hides whenever an engine pill is on screen, including one from Terminal UI.
- **Edit Presets works again.** It failed with "Argument types do not match".
- **Run History keeps the whole answer** instead of only its last line, and no longer loses an answer that ends on the same line as TASK_COMPLETE.
- **Clear message when a model gives no answer.** Some models finish without writing anything; DeskPilot now says so.

### v0.6.4

- **The pill is readable in Light mode.** It now has a white background with dark icons and text. Before, its icons and status text were dark grey on a dark background and nearly invisible. The hover highlight, border and MUTED badge also have Light mode colours.
- Dark mode looks the same, apart from a slightly paler MUTED label.

## Previous: v0.6.3

21 December 2026.
GUI v0.6.3 | Bundled engine deskpilot.exe v0.6.1 (unchanged) | Native Rust core deskpilot_core.dll v0.5.0 (unchanged).

### Bug fixes
- **Windows PowerShell 5.1 startup crash:** v0.6.2 closed immediately on launch under Windows PowerShell 5.1 (used by the desktop shortcut) with "Argument types do not match" in Update-LastRunQuickSummary (@($script:RunHistory) on a List[object]). It now uses $script:RunHistory.ToArray(). The rest of the file was audited for the same pattern; no other occurrences.
- **Voice hotkey warning at startup:** The voice hotkey registers on SourceInitialized, before the pill (and $script:PillSpeak) exists, so strict mode logged "Voice hotkey setup failed: The variable '$script:PillSpeak' cannot be retrieved because it has not been set." $script:PillSpeak is now initialized to $null up front, and the existing null check skips the tooltip until the pill is created.

- **Recordings folder:** The Recordings Folder button and Latest Recording card looked in .config\deskpilot\recordings, but the engine saves MP4s in .config\deskdive\recordings. They now use the recordings folder next to the active deskdive.toml, so existing recordings show up.
- **REC: UNKNOWN at idle:** When the recorder's background service is not running, record status answers "unavailable". That now shows REC: IDLE instead of REC: UNKNOWN.
- **Startup banner:** The console startup line now says v0.6.3 instead of v0.6.2.

## Previous release: v0.6.2

21 December 2026.
GUI v0.6.2 | Bundled engine deskpilot.exe v0.6.1 (unchanged) | Native Rust core deskpilot_core.dll v0.5.0 (unchanged).

### Bug fixes
- **Voice Mode + manual screen recording:** Starting a Voice Mode run while manual screen recording is active now cleanly stops recording first instead of cancelling the voice run with "task changed".
- **Unified, non-trapping mute state:** Launching a Voice Mode run with the engine HUD hands mute control to the engine pill (`DESKPILOT_START_MUTED=1`) and clears `SpeechHost.Muted` so unmuting on the engine pill is never blocked; mute resets cleanly when a HUD run ends, and the idle pill now displays an amber `MUTED` badge whenever muted.
- **Dynamic Speak tooltip:** The pill's Speak button tooltip now reflects whichever voice hotkey actually registered (`Ctrl+Alt+Space` or fallback `Ctrl+Alt+V`).
- **Window-close process sweep:** Closing the Control Center now sweeps any orphaned `deskpilot.exe`, `deskdive.exe`, or `whisper-server*.exe` processes running from the DeskPilot AI install directory (unless you choose to leave manual recording running).
- **Preserve pill text on refused run:** Typing a task in the pill no longer clears the input box unless the run actually starts.
- **Safe microphone meter shutdown (`whisper/MicMeter.cs`):** `MicMeter.Stop()` now resets `waveIn` first and only frees native audio buffers after the capture thread exits cleanly.

### Improvements
- **Paused-run & Needs-you attention alert:** Plays a system exclamation chime and flashes the taskbar button (`FlashWindowEx`) whenever a run pauses (run limit / pause) or stops with `Needs you` (`NEEDS_INPUT`). Never auto-resumes.
- **One-click model chips + last-run summary:** Added quick-switch chips in the AI Provider & Model card for **Kimi K3.1 Pro**, **DeepSeek Flash**, and **Gemini 3.8 Flash** (routed through the existing backup + atomic-write `Invoke-ApplyModel` path), plus a compact last-run summary showing model, outcome, and cost.
- **Auto-reopen pill task box after Text Only runs:** Automatically reopens the idle pill's task box when a Text Only run finishes without stealing focus.
- **Surface hidden UI errors:** Pill tick, run-card, and end-of-run card failures now log to the Control Center console (deduplicated) instead of being swallowed in `Write-Verbose`, and the UI pump logs a counted summary every 25 errors past the first 5.

To install: download `DeskPilotAI-win-x64.zip` from the release, extract it, run `Check.cmd`, then `Install.cmd`. No admin rights are needed. Existing settings and keys are kept.
