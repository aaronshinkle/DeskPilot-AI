# DeskPilot AI 0.7.0 merge

## Stage 1 - engine DLL
- Local base feature/unified-pill 8e171b8 preserves the four 0.6.2 files. Work on feature/one-program. Live GUI 0.6.7 untouched. Five backups in DeskPilotAI-backups/pre-070-20261221-155441.
- Sibling repositories DeskDive-Source and DeskPilotAI-App. Run powershell -NoProfile -ExecutionPolicy Bypass -File .\Build.ps1 -Fixture from the app repository. Omit -Fixture to build the real desktop DLL in bin. Never distribute the test folder.
- 20 consecutive sessions inside Smoke.exe, alternating text and simulated audio. Real Rust controller, fake desktop/audio, no-op display and loopback model. Checked edit/cancel/resume, stop, mute/unmute, Unicode, final events and mode reset. 9 threads after warm-up, 35 to 41 MB working set. Physical mic, cards and trail still require interactive validation.
- One serialized run lease per DLL. CLI unchanged. Linux-only session.rs REQUESTED does not compile on Windows. dp_start takes UTF-8 path/prompt and mode, dp_send uses Engine.Op, dp_poll returns byte count or negative capacity, dp_stop and dp_done take the run ID. Never unload during a run. In production use the existing config path. Tests use generated fixture profiles only.
- Run cargo test --locked --no-fail-fast once at a time. Full suite in progress at checkpoint. Next stage is the independent stop and restart guard. No UI port or release yet.

## Stage 2 - Emergency Stop checkpoint
- Stage 1 commits: engine 46df4bd and app a23d20a. The stage 2 commits in each local feature/one-program repository include this file. Use git log -2. No push or release.
- Build.ps1 builds the real desktop DLL and managed host library (development configuration). Build.ps1 -Fixture builds a separate fake-desktop DLL and runs Smoke.exe plus EmergencyTests.exe. The production DLL exports dp_start, dp_send, dp_poll, dp_stop, dp_done only. No stall hook in production. The real engine is in-process. The speech server remains a separate helper for stage 4.
- Emergency.cs uses independent Windows message, cancellation and deadline threads. No GUI event loop needed. Only physical Escape / Ctrl+Alt+Shift+Escape and a left press inside the published Stop HWND and rectangle trigger it. Ignore injected events and the engine's 0x44445645 marker. Stop notifies the controller and releases tracked input via the desktop driver independently. On timeout, start the same executable with --force-stopped <old pid>, then terminate only the old process. Call Emergency.Recover(args) before the single-instance check and show Emergency.RecoveryMessage after startup. Keep Emergency alive per run, and dispose off the UI thread.
- Windows validation: cargo test --locked --no-fail-fast 1313 passed, 0 failed, 8 ignored. Repeated 20 text/voice simulated sessions in one x64 .NET Framework process, Unicode response, edit, cancel, resume, mute and mode reset. Final pass threads stabilized at 10, 39 MB at end. Stalled Rust test held both Ctrl and left mouse on the fake desktop. All three message paths released both in 15 ms on the final pass. Deadlines 264/264/250 ms, child exit code 70, fresh copies verified recovery text. Normal stops 14/15/15 ms. Marked clicks, unrelated clicks and injected Escape ignored. Real hooks installed, stimuli simulated on the input thread, no physical keys pressed. No UI or microphone test claimed.
- Stage 3 is pending owner review. Use one persistent WPF window and one draggable WPF pill. Wire PublishButton with physical pixels after moves/DPI changes and clear it when hidden. Exclude the pill from capture. Avoid dispatching a second Stop from injected WPF clicks. Test real physical Escape/chord, direct Stop, editing focus, sticky position, screen capture and trusted cards. The current DLL returns a generic error for model failures, refine with safe categories. Test actual production HUD and permissions separately. Native low-level input code is Windows-specific. Linux would need its own stop and desktop integration plus a cross-platform window layer.
- All five files of the installed 0.6.7 app were compared against verified backups after testing and match. No real model requests, user credential files, GUI state or settings are required by these tests.

## Stage 3 - Windows text preview (0.7.0 development)
- Build in DeskPilotAI-App with pwsh -File .\BuildPreview.ps1 (real bin\DeskPilotAI.exe and sibling Rust DLL). Use -Fixture for test\DeskPilotAI.exe with fake desktop, local responses and actual Windows overlay. Rebuild the fixture preview after Build.ps1 -Fixture as they share test output. Do not ship test files. Both repositories use feature/one-program. No changes to installed 0.6.7.
- One fixed draggable WPF pill. Main text input, output, Stop, Pause/Resume and edit. Editing waits for controller state. Cancel returns to paused. Resume sends continuation on Ready. The engine reactivates editing before revised commands. Marked mouse input requests a brief pass-through style only on our own process's external pill. No changes to permission cards. Manifest requests per-monitor V2.
- Windows simulated UI tests passed: 51, 57 and 53 samples at 30ms timer intervals with one visible pill, fixed HWND/rectangle, display affinity 17, no pill activation, temporary pass-through flag and restoration, two runs, Unicode, pause, edit, cancel, resume, completion, Stop. 20 simulated sessions passed. Fixed a sharing violation polling recovery reports. Stuck controls released fake input in 15ms and hit deadlines at 263/251/262 ms. No live account or personal desktop automation. Five installed files match backups.
- Pending hands-on checks: real provider and screen, foreground typing, injected click landing underneath, physical emergency keys, trusted cards, display scaling and multiple monitors. Simulation checks flags, not captured pixels. Stage 4 voice next after preview feedback, stage 5 remaining features, stage 6 install and publish only when ready. Windows only.

## Stage 4 checkpoint - voice preview, NOT a release
Read C:\Users\aaron\DeskPilotAI-App\CLAUDE-HANDOFF.md before continuing. App now uses v0.6.7 Control Center styles and markup, with unported sections hidden. Build via pwsh -File .\BuildPreview.ps1 in DeskPilotAI-App. New executable bin\VoicePreview\DeskPilotAI.exe, not the older bin\DeskPilotAI.exe.
- Isolated Rust suite cargo test --locked --no-fail-fast: exit 0, 1313 passed, 0 failed, 8 ignored. Windows preview test passed (72 samples across four simulated sessions). Generated speech to local Whisper and blank muted response passed. No live provider, human mic or physical hotkey test.
- Follow up first on Text Only while actively running voice tasks. Currently works while listening or muted/Ready. Finish stage 4 before stage 5. Installed 0.6.7 unchanged. No release, push or install.

## Stage 4 - finished
- App 42c254f, engine b7736c4. Text Only works at any point: the microphone goes off at once, a working or paused task still finishes, then the voice session closes. Changing back to Voice before that keeps the session. Unmuting during a task hears "stop" again. Saved shortcuts are used. Pill has the v0.6.7 look (mic = listen, circle with slash = muted).
- cargo test --locked --no-fail-fast: 1313 passed, 0 failed, 8 ignored. Fixture preview 29 phases passed. AudioTests (generated speech to local Whisper) passed. No human microphone test yet.

## Stage 5 - everything else moved, waiting for the owner to try it
- STAGE5.md in DeskPilotAI-App lists all 163 old functions as moved or retired, with reasons and the few intended differences.
- New files: Shell.cs, Settings.cs, History.cs, Catalog.cs, Tools.cs, Helpers.cs (C# taken unchanged from the script), RunRecorder.cs, Windows\*.xaml, MoreTests.cs.
- Engine: the command-line program is compiled into the DLL (src/main.rs run_command, export dp_command). DeskPilotAI.exe <command> runs it in a hidden short-lived copy. No deskpilot.exe is needed. Engine errors now carry their real text (max 600 characters).
- Tests: RunTests.sh runs the window tests in a throwaway profile; DP_THEME=light does the light theme. Passed 3 times in each theme. Build.ps1 -Fixture (20 mixed sessions, stuck-engine stops at 249-250 ms) passed and now uses test\smoke, so it no longer replaces the preview's test DLL. Engine suite after the main.rs change: 1313 passed, 0 failed, 8 ignored.
- NOT tested: saving, replacing or removing API keys (the fixture uses a fixed list of names and never touches a key store); replay capture, screen recording, theme restart, Terminal UI and first-run setup in the real build; a real model; a human microphone; physical stop keys; AI clicks under the pill; 100/150% scaling; a second display.
- A preview outside the installed folder keeps its own gui-state.json and replays, but Apply Model, Quick Config and API Keys change the same settings the installed v0.6.7 uses (with a backup of the settings file first).
- Newest preview: bin\VoicePreview\DeskPilotAI.exe. Close any other v0.7.0 preview first; they share one instance lock.
- Next: owner tries the preview. Then stage 6: release build of the DLL (--release), engine version number, no-admin installer with backups, README and HANDOFF, full tests, new private Dropbox folder. Installed v0.6.7 is unchanged. Nothing was pushed or published.

## Owner's first try of the stage 5 preview - confirm did nothing
- Report: spoken "go to RealClearPolitics.com" typed the address, asked to confirm Enter, the owner confirmed, nothing happened. Log: Paused (Review(TargetChanged)).
- Cause: after a confirm the engine compared the whole window pixel by pixel and refused Enter because the page or address bar had repainted. v0.6.7 had the same check but resumed by itself; v0.7.0 had lost that.
- Engine (gate.rs recheck): a confirmed plain Enter now goes ahead when the same known window with the same title is in front, on the same displays. Clicks, drags, Delete, Ctrl+Enter, other keys, and Enter in an unknown window keep the strict check. Two existing Enter tests now cover the unknown-window case; one new test covers the known window.
- App (Program.cs Event): a TargetChanged pause resumes and tells the AI to look again. Nothing is approved by this; a new step that needs confirming gets its own card.
- Note: the engine reads shell_confirm but never uses it, so "never" does not switch off the card for Enter. Whether to switch that off is the owner's decision.
- BuildPreview.ps1 -Folder <name> builds beside an open preview. bin\previous-1708 holds the files from before this fix.
- Tests: engine 1314 passed, 0 failed, 8 ignored; window tests passed in both themes. The real website run still needs the owner.

## Confirm card for plain Enter turned off (owner said "Turn it off", 2026-12-21)
- shell_confirm = "never" now also lets plain Enter (Enter, Return, keypad Enter, no other keys) run without a card. Any other value, or no value, still asks. Step-by-step confirm mode still asks for everything.
- Still ask: Ctrl+Enter, Delete, Alt+F4, typed shell commands, Send/Buy style buttons. New test: confirmations_off_skips_the_card_only_for_plain_enter.
- Effect to remember: Enter can send a message or submit a form, and that now happens without asking.
- Tests: engine 1315 passed, 0 failed, 8 ignored; window tests passed in both themes. bin\previous-1717 holds the files from before this change.

## Numbered test builds (owner's rule, 2026-12-21)
- Every build the owner tests gets its own number: raise the fourth number in DeskPilotAI-App\VERSION.txt and add a line to BUILDS.md. BuildPreview.ps1 refuses a number that already exists and keeps each build in bin\builds\<number>.
- The number shows beside the name at the top of the window, in the first console line and in the exe's file properties. First numbered build: 0.7.0.4. Window tests passed in both themes; the engine code did not change.

## 0.7.0.5 - spoken website request failed
- Owner's test of 0.7.0.4: "go to drudgereport.com" arrived as "Go to you." / "Dreadgeon." / "Dreadge report." / "DredgeReport.com". The AI acted on the first piece only (youtube.com, then you.com), and the run was cut off at 60 s before Enter.
- min_silence_ms is at least 1400 in the embedded engine (was 600). Words that follow a spoken command within 4 s, before the task has touched the desktop, join it and restart it. Later chatter still never changes a task.
- model_timeout_secs now limits each model reply (renewed by every reply and tool result), not the whole task.
- The AI is told that names may be misheard and to use open_url for websites instead of typing them.
- Pause and time-limit messages are in plain words.
- Tests: engine 1316 passed, 0 failed, 8 ignored; window tests passed in both themes. Needs the owner's voice to confirm.

## 0.7.0.6 - three speech choices
- New menu beside Voice Mode, hidden during a run: Small (ggml-base-q5_1, default), Large (ggml-large-v3-turbo-q5_0, 547 MB, MIT) and Online (OpenRouter, mistralai/voxtral-small-transcribe-3-1).
- Saved as `speech` in the preview's own gui-state.json. deskdive.toml is not changed, so installed v0.6.7 is unaffected. The engine reads DESKPILOT_SPEECH at the start of a run and adds the online provider in memory only.
- Large: the relay tells Whisper the clip length and removes repeated phrases. Eight computer-voice sentences: both local models all correct; Small 0.8-1.8 s, Large 1.8-5.2 s.
- Online: uses the saved OpenRouter key, asks for zero data retention, drops noise and DeskPilot's own voice. NOT yet tried against the real service.
- The large model lives in bin\speech-models (git-ignored). The stage 6 installer must include it or offer it separately.
- Tests: engine 1324 passed, 1 failed, 8 ignored. The failure, finishing_a_turn_bounds_a_stalled_pointing_clear (100 ms limit, Gemini pointing, untouched code), passed 11 of 11 repeats. Window tests passed twice in each theme. One earlier window run exited 70 (emergency stop passed its 250 ms limit); not seen in the 8 runs after it, cause unknown.

## 0.7.0.7 - faint second pill, voice over a task, stop speed, first public package
- Second pill: the engine's hidden pill still painted its shadow (and key badge) on the full-screen layer. Nothing is painted for a hidden pill now; confirmation cards still are. New test in overlay/native/tests.rs.
- Voice Mode (or the voice shortcut) during a typed task stops it and listens. Stop while switching wins.
- Exit code 70 in earlier window tests explained: the debug engine needed about 200-260 ms to stop, against a 250 ms limit. Previews now use the release engine: 18-55 ms.
- High-end buttons: Claude Opus 5.6, Claude Fable 5.2, GPT-6.3 Astra, Gemini 4 Carbon. Not tried with real tasks.
- README.md, HANDOFF.md (public) and Package.ps1 added. Builds no longer contain this PC's user folder name.
- Tests: engine 1326 passed, 0 failed, 8 ignored; window tests passed twice in each theme with the release engine. The owner's live test is still to come.

## 0.7.0.7 installed in place of v0.6.7 (owner's request, 2026-12-21)
- %LOCALAPPDATA%\DeskPilotAI now holds 0.7.0.7. The desktop and Start menu shortcuts open DeskPilotAI.exe. Settings and keys were not touched. History from the preview was brought over with its replays.
- v0.6.7 is in Dropbox (v0.6.7-full-package); its old window settings are in DeskPilotAI-backups\pre-0707.
- Done by hand: there is still no installer for other PCs. Uninstall.ps1 in the install folder was adapted by hand (parse-checked, never run) and is not in the package.

## 0.7.0.8 - confirming a long text did nothing (owner's Notepad essay, 2026-12-21 20:10)
- Report: spoken "write a two-paragraph essay" in Notepad; the owner clicked Confirm and nothing was typed.
- Cause: the card's limit was 10 seconds and it showed the whole essay. Card at 20:10:51, click on Confirm at 20:11:01. The engine treats a late Confirm as Cancel and pauses with cause Operator, so the log only said "Paused (Operator)".
- The card appeared because typed text with a line break counted like Enter, which "confirmations off" did not cover. Ordinary words (remove, buy, send, grant) in long text could raise it too.
- Engine: with shell_confirm = "never", typed text with line breaks runs without a card, and texts of 12 words or more skip the word check. Lines that read like shell commands still ask, as do backspace/delete characters, short risky words, keys such as Delete and Ctrl+Enter, and step-by-step mode.
- Engine DLL: cards wait 60 seconds.
- Engine (Windows): a line break in typed text is now a real Enter press, once per line. It was sent as a character that many programs ignore.
- App: a cancelled or expired card now says the step was not done and why.
- App: OpenRouter's bare address answering 404 no longer turns the health badge to CHECK.
- Tests: engine 1329 passed, 0 failed, 8 ignored; window tests passed in both themes. Installed 2026-12-21 at the owner's request; 0.7.0.7 is in DeskPilotAI-backups\0.7.0.7-before-0.7.0.8. Not yet tried by the owner in Notepad.

## 0.7.0.9 - repeat, memory and named skills (owner's requests, 2026-12-21)
- Repeat: N times or until stopped, with an optional wait. The pill button turns it on or off during a task; idle, it repeats the typed or last task. Text tasks only. The series ends on Stop, Escape, the hotkey, "needs you", NOTHING_LEFT, or 3 failed rounds in a row. The box returns to Once afterwards.
- Each round is a new engine session and gets the last round's short report. The stop keys stay watched between rounds. History keeps the newest 10 rounds of a series.
- Memory & Skills: kept in gui-state.json (never packaged), sent with every typed and spoken request through the new `notes` argument of dp_start. Text that looks like a password or key is refused. The engine's own memory is not used: it tells the model not to follow it.
- The screen stays awake during typed tasks. Closing Voice Mode without speaking no longer leaves "NOW RUNNING" on the card.
- Tests: engine 1330 passed, 0 failed, 8 ignored; window tests passed in both themes. Installed 2026-12-21; 0.7.0.8 is in DeskPilotAI-backups\0.7.0.8-before-0.7.0.9. Not yet tried with a real AI model.

## 0.7.0.10 - Teach (owner said "Build Teach", 2026-12-21)
- Teach button on the pill and in the main window. Records clicks (picture from just before the click, ring on the spot), scrolling, named keys and Ctrl/Alt/Windows shortcuts. For typing it only notes that something was typed. Pictures stay in memory. Limits: 15 minutes, 400 events, 20 pictures sent (8 for Mistral).
- Done sends the pictures and the notes to the configured model through dp_describe (no tools offered) and opens the answer in Memory & Skills, unsaved, for the owner to check. The first use explains what is sent and asks.
- The write-up is logged in the usage file under the role "verify", because the brain role is only written by a session.
- Fixed: after Stop, the pill's Repeat button stayed hidden until the next task (0.7.0.9).
- Tests: engine 1332 passed, 0 failed, 8 ignored; window tests passed in both themes; the real recorder ran for a few seconds on the owner's PC. Not yet tried with a real AI model. Installed 2026-12-21; 0.7.0.9 is in DeskPilotAI-backups\0.7.0.9-before-0.7.0.10.

## 0.7.0.11 - Teach button missing in Voice Mode (owner, 2026-12-21)
- The pill hid the Teach button in Voice Mode. It now shows whenever nothing is running.
- Window tests passed in both themes; the engine is unchanged since 0.7.0.10. Installed 2026-12-21; 0.7.0.10 is in DeskPilotAI-backups\0.7.0.10-before-0.7.0.11.

## 0.7.0.12 - speed and bug search (owner, 2026-12-21)
- Owner: slow on websites; later "whatever model I use, it should be on the fastest setting".
- Logs (1,443 steps, 3 days): almost all time is the model, asked once per action (1.7 s DeepSeek Flash to 5.2 s Kimi). 10% of steps only looked again because the picture was taken before the page changed.
- Thinking level: OpenRouter ignored the engine's "no thinking" switch. The window now sends each model's lowest accepted level (public model list, cached in model-prices.json field "e") as DESKPILOT_EFFORT; engine-dll/src/pace.rs applies it in memory. Speed box: Fastest (default), Balanced, Careful. The owner's settings file is not touched.
- src/control/settle.rs: the picture after an action waits until the page reacted and is calm, with limits. DLL only (ControlConfig::settle); the engine's remote control still takes exactly one picture per action (host_suite checks this).
- Edited and follow-up typed tasks now also say to open websites directly.
- Fixed: a run ended when more than 256 engine messages piled up; held keys or buttons were not released after an engine error; gui-state.json busy at start led to an empty history being saved over it; starting DeskPilot twice did nothing; engine start errors hid the reason.
- Reviewed without further findings: every window .cs file except the test files and the second half of Helpers.cs (skimmed), and all engine changes since DeskDive v0.4.2. DeskDive's own older code was not reviewed.
- Not tried with a real model yet. Suggested to the owner, not changed: Action Block (their setting), OpenRouter ":nitro" (can cost more).
- Tests: engine 1336 passed, 0 failed, 8 ignored; window tests passed in both themes (stops in 14 to 32 ms). Built and put in Dropbox; not installed until the owner says so.

## After 0.7.0 is accepted and released: Linux and Rust
- The owner wants a Linux version and asked when to convert to Rust. Suggested to them: do both together, after stage 6, not before.
- The engine is already Rust with Linux code. Left to rewrite: the C# window, pill and speech helper code.

## Linux and all-Rust version started (owner asked to start now, 2026-12-21)
- Plan: DeskDive-Source/docs/linux-app.md. Target: Linux Mint, Cinnamon, X11; exact Mint version still to be confirmed.
- Stage 1 done: DeskDive-Source/app-core, 20 tests passed on Windows, a real settings file (51 runs) unchanged by load and save. Not yet compiled for Linux.
- Next: Linux build tools (owner to approve the download), then compile the engine for Linux.
- Build tools downloaded with approval to ~/DeskPilot-LinuxTools (Zig 0.17.1 checksum verified, cargo-zigbuild 0.25.1) plus the Rust Linux target. app-core and the engine compile for Linux (glibc 2.35, so Mint 21+). Nothing has been RUN on Linux yet.
- First test package is 0.8.0.1 (linux/): engine only, in a terminal.

## Linux 0.8.0.2 - first Linux test fixes (2026-12-21)
- 0.8.0.1 was run on the assistant's Linux computer (Debian 13, X11, not Mint). It worked, and these problems were fixed for 0.8.0.2:
- ./deskpilot --version printed "deskpilot 0.6.2" and the MCP server said 0.4.2. Linux builds now report linux/VERSION (linux/build.sh passes it as DESKPILOT_BUILD_VERSION, build.rs falls back to reading linux/VERSION for Linux targets). Windows builds keep "deskpilot 0.6.2".
- doctor said "[missing] https://openrouter.ai ... HTTP 404". OpenRouter's base address /api/v1 answers 404, while /api/v1/models answers 200. When an address ends in a version such as /v1 and answers 404, doctor now also tries <address>/models. OpenRouter now shows "[ok] https://openrouter.ai connected".
- doctor suggested "sudo apt-get install alsa-utils" for missing arecord/aplay. They are now shown as "[ok] ... not installed (optional, only needed later for voice)". doctor still exits 0, as before.
- try-deskpilot.sh: end of input at the "Press Enter to start" question now skips the task instead of starting it. If no OpenRouter key is stored and none is entered, it says so and skips the live AI test instead of failing with a missing-key error. It checks doctor (output and --json status) and the self-check exit code and ends with a summary instead of always "Finished". The OS line no longer says "(based on ?)" when there is no codename. Scripts keep Unix LF line endings.
- Built from the engine source at b0f01f6 (0.7.0.8) plus these fixes, in a separate work folder, so the unfinished Windows work in DeskDive-Source was not included. Later committed on top of f848934 (0.7.0.9).
- Package: Dropbox\DeskPilot AI\v0.8.0.2-linux-test (DeskPilotAI-0.8.0.2-linux-x64.tar.gz, README.txt, SHA256SUMS.txt).
- Tested on the assistant's Linux computer (Debian 13, X11, isolated home folder, no API key): checksum OK; ldd only libc, libm, ld-linux; --version prints "deskpilot 0.8.0.2"; MCP server version 0.8.0.2; doctor OpenRouter [ok]; self-check all four yes; read-only MCP desktop_observe gave a 1920x1200 JPEG; try-deskpilot.sh with a blank key, with no input (EOF), with a stored placeholder key and EOF at the start question (task skipped), with "n", with no DISPLAY, with Wayland, and the OS line fallbacks. Settings stayed takeover_on_input = hotkey_only, shell_confirm = never, uia_enabled = false, motion_trail = true.
- Windows tests: engine 1313 passed, 0 failed, 8 ignored (plus repeated subsets); app-core 20 passed, 0 failed. Windows deskdive --version still prints "deskpilot 0.6.2".
- Not tested: a live OpenRouter task (no key used), real Linux Mint/Cinnamon, mouse or keyboard actions, stop keys on Linux, voice/audio, a second display.
- Known leftovers: doctor still says "[missing] openrouter missing" when no key is stored, and "[missing]" for the local Whisper address when it is not running, so the script summary then says "Finished with problems". Help text still mentions deskdive in a few places.

## Linux 0.8.0.3 - Stage 3 unified Rust window (2026-12-21)
- New crate DeskDive-Source/linux-app builds one self-contained binary (`deskpilot`) combining the GUI window, in-process Rust engine, and all CLI subcommands (`--version`, `doctor`, `self-check`, `run`, `config`, `credential`, `mcp`).
- UI toolkit: `eframe 0.31` (`egui` + `glow`, X11-only with embedded fonts). Cross-compiles cleanly from Windows with `cargo-zigbuild` for `x86_64-unknown-linux-gnu.2.35` with zero GTK/Qt/C-dev link dependencies (`ldd` links only `libm.so.6`, `libc.so.6`, and `ld-linux-x86-64.so.2`, max symbol `GLIBC_2.35`).
- Window layout mirrors Windows 0.7.0: standard OS title bar with X close button, version badge (`v0.8.0.3 Linux`), Light/Dark theme toggle, API Keys modal (masked input stored in `~/.config/deskdive/env` mode 0600, never shown or logged), clickable Health badge (async check with fixed OpenRouter `/api/v1/models` probe), AI Provider & Model selector with Quick (3) and High-end (4) buttons, Task Prompt with Presets and Run/Emergency Stop buttons, and Live Output Console / Run History tabs wired to `deskpilot-app-core` (`~/.local/share/deskpilot-ai/gui-state.json`).
- Updated `linux/VERSION` to `0.8.0.3`, `linux/build.sh`, `linux/package.sh`, and `linux/README.txt`.
- Package: `Dropbox\DeskPilot AI\v0.8.0.3-linux-window` (`DeskPilotAI-0.8.0.3-linux-x64.tar.gz`, 9,180,664 bytes, SHA-256 `530e6135570447138c08909fa74b0ab09c1af0c9a36eaca4051fd5da3fb87f11`, `README.txt`, `SHA256SUMS.txt`).
- Tested on the assistant's Linux computer (Debian 13, X11 `DISPLAY=:1`, isolated home, no API key): archive checksum OK; `ldd` clean (`libm`, `libc`, `ld-linux`, max `GLIBC_2.35`); `--version` prints `deskpilot 0.8.0.3`; no-DISPLAY guard prints clean message; `doctor` OpenRouter `[ok]`; `self-check` 4/4 yes; `try-deskpilot.sh` blank-key skip OK; live GUI window launched at 960x760, visually verified via screenshot (`/workspace/deskdive-linux-test/v0.8.0.3/window-live.png`), async health check reported `openrouter reachable (HTTP 200)`, closed cleanly via `WM_DELETE_WINDOW` (exit 0), wrote `gui-state.json` (0600) and preserved standing settings (`takeover_on_input=hotkey_only`, `shell_confirm=never`, `uia_enabled=false`, `motion_trail=true`).
- Windows tests: `app-core` 20 passed, 0 failed; `linux-app` 10 passed, 0 failed; engine lib tests passed (0 failed).
- Not tested: Stage 4 floating X11 pill & global stop keys, Stage 5 voice/Whisper, live OpenRouter AI task run (no API key used), interactive Light/Dark & API Key modal clicks on real Linux Mint/Cinnamon, and a second display.

## Linux 0.8.0.4 - Memory & Skills, Repeat, Single Floating X11 Pill & Stop-Key Watchdog (2026-12-21)
- Added `app-core/src/skills.rs` (standing instructions, up to 20 named skills at 4,000 chars each, `check_skills()` secret/key rejection, `notes()` formatter) and `app-core/src/repeat.rs` (1..=1000 or Until stopped, optional wait, `round_prompt()`, `repeat_end()`, 10-round history cap), plus `instructions`/`skills` roundtrip in `app-core/src/state.rs`.
- Added `linux-app/src/pill.rs` (single floating X11 pill window with status dot/text, Repeat toggle, vector mic icon with slashed circle ONLY when muted, and Stop button; engine uses `NoopOverlay` so strictly one pill exists) and `ExternalPillRegistration` in `src/desktop/x11.rs` (tags pill with `_DESKDIVE_PILL` and registers it in DeskDive's `HUD` capture-exclusion registry for XComposite + synchronized unmap/remap fallback).
- Added `linux-app/src/watchdog.rs` (dedicated X11 XI2 raw-keyboard thread watching physical `Escape` and `Ctrl+Alt+Shift+Escape`, ignoring mouse movement/clicks and synthetic XTEST keys, acting as between-rounds Repeat bridge, with immediate `release_all_inputs()` and 250 ms fallback).
- Wired Memory & Skills modal (and `notes` injection into `ControlConfig`), Repeat/Wait controls, and floating pill into `linux-app/src/{model.rs,engine.rs,ui.rs}`.
- Updated `linux/VERSION` to `0.8.0.4` and `linux/README.txt`.
- Package: `Dropbox\DeskPilot AI\v0.8.0.4-linux-pill-skills\DeskPilotAI-0.8.0.4-linux-x64.tar.gz` (9,229,984 bytes, SHA-256 `f6782746d554dab519921442de46a5468d903aa4971db8deba23a6d52beda003`). No stray `Dropbox\DeskPilot` folder.
- Unit tests on Windows: `app-core` 28 passed, `linux-app` 15 passed, `deskdive --lib` 293 passed (0 failed).
- Live Linux verification (Debian 13, X11 `DISPLAY=:1`, isolated HOME, no API key): `sha256sum -c` OK; `ldd` links only `libm.so.6`, `libc.so.6`, `ld-linux-x86-64.so.2` (max `GLIBC_2.35`); `--version` = `deskpilot 0.8.0.4`; no-DISPLAY guard OK; `doctor` all `[ok]`; `self-check` 4/4 `yes`; live GUI + floating pill rendered and visually verified (`/workspace/deskdive-linux-test/v0.8.0.4/window-live.png`); `xprop` confirmed `_DESKDIVE_PILL(CARDINAL) = 1` on pill window; clean close via `WM_DELETE_WINDOW` (exit 0); `gui-state.json` mode `0600`; standing settings preserved (`takeover_on_input=hotkey_only`, `shell_confirm=never`, `uia_enabled=false`, `motion_trail=true`).

## Linux 0.8.0.5 (Stage 5 — OpenRouter Auto Fast Mode, Teach, and Voice, 2026-12-21)
- **OpenRouter Auto Fast Mode (shared Rust engine):** `src/models/brain/chat.rs`, `src/models/brain/transport.rs`, `src/models/exchange/bounded.rs`, and `src/models/routing.rs` now send `"reasoning": {"enabled": false}` for OpenRouter endpoints when Fast Mode is on (no explicit `reasoning_effort` / `thinking = true`). On HTTP 400 indicating reasoning is mandatory, the engine automatically retries once with `"reasoning": {"effort": "low", "exclude": true}`, raises `max_tokens` by `+2048` when set, and caches the model ID in memory so subsequent turns skip the 400 round-trip. Added `⚡ Fast Mode` toggle (default on, persisted as `fastMode` in `gui-state.json`) in `linux-app`.
- **Teach (`app-core/src/teach.rs` + `linux-app/src/teach.rs`):** Ported `Teach.cs` pure logic (`Lesson`, `steps()`, `keep()`, `picture_budget()` 20 default / 8 Mistral, `ask_parts()`, `read_draft()`, `extract_check_lines()`, 15-min / 400-event limits) and built the dedicated Linux X11 XI2 raw mouse+key recorder with 300 ms rolling in-memory 2-frame screenshot buffer and red click-ring JPEG encoding. Enforces strict privacy (typed characters never recorded; Ctrl+Alt counts as typing; frames stay in RAM only; Pause discards waiting frames; Cancel discards everything; no task runs while teaching). Done calls `deskdive::embedded::describe` (one vision call, no tools, 3 min timeout, cancelable) and opens the unsaved draft in Memory & Skills with `CHECK:` lines highlighted. Teach button appears in the main window and floating pill whenever idle (including Voice Mode).
- **Stage 5 Voice (`linux-app/src/voice.rs`, `engine.rs`, `ui.rs`, `pill.rs`):** Added `Voice Mode` (ordinary graceful stop of typed tasks before listening), `Text Only` (mutes mic immediately while letting an active voice task finish), `Speech` selector persisted as `speechChoice` (`Small (Local Whisper)`, `Large (Local Whisper)`, `Online (OpenRouter Voxtral)`) passing `DESKPILOT_SPEECH` and probing local `whisper-server`/`arecord` gracefully without root, plus Mute toggle and mic level meter on both main window and pill (always mic icon; slashed circle only when muted).
- **Package:** `Dropbox\DeskPilot AI\v0.8.0.5-linux-teach-voice-fast\DeskPilotAI-0.8.0.5-linux-x64.tar.gz` (9,285,648 bytes, SHA-256 `a137fd04953e25527f86b8e7a7ea78f2e9d3efd8ee3b656b5b00604f33a13567`).
- **Tests:** `deskdive --lib` 295 passed (0 failed, 3 ignored; +5 OpenRouter Fast Mode & 400 fallback cache tests), `app-core` 32 passed, `linux-app` 22 passed. Live X11 verification on Debian 13 (`DISPLAY=:1`, isolated `HOME`): `sha256sum` OK, `ldd` clean (`libm`, `libc`, `ld-linux`, max `GLIBC_2.35`), `--version` = `deskpilot 0.8.0.5`, `doctor` OK, `self-check` 4/4 `yes`, live GUI + pill rendered (`_DESKDIVE_PILL = 1`), clean `WM_DELETE_WINDOW` close (`exit 0`), `gui-state.json` (`0600`) & standing settings intact.

## Linux 0.8.0.6 - Interactive X11 Debug Pass Fixes & GPT-6.1 Terra Catalog (2026-12-21)
- **Catalog:** Confirmed openai/gpt-6.1-terra and added openai/gpt-6.1-terra-pro in pp-core/src/catalog.rs (available in both OpenRouter and direct OpenAI dropdowns), with unit tests in pp-core and linux-app.
- **Interactive Debug Pass Fixes (from live X11 pass on 0.8.0.5):**
  1. **Light mode contrast (linux-app/src/ui.rs):** Fixed white-on-pale text on LIVE OUTPUT CONSOLE, RUN HISTORY, and idle ■ EMERGENCY STOP buttons in Light mode.
  2. **Re-shown HUD Pill capture exclusion (linux-app/src/pill.rs):** Dropped stale ExternalPillRegistration when Show HUD Pill is hidden so toggling it back on re-registers the new X11 pill window ID with _DESKDIVE_PILL(CARDINAL) = 1.
  3. **Teach first-click recording (linux-app/src/teach.rs):** Checked pointer coordinates against DeskPilot AI window bounds on RawButtonPress instead of skipping whenever _NET_ACTIVE_WINDOW still points to DeskPilot AI, so the first click outside DeskPilot AI is recorded immediately while clicks on DeskPilot AI controls stay ignored.
  4. **Layout polish (linux-app/src/ui.rs, linux-app/src/main.rs):** Moved Speech availability note onto its own clean line beneath the Speech row, centered API Keys and Memory & Skills modals with taller scroll area (430 px), adjusted console scroll height (125..165 px), and increased default window height from 760 to 800 px so the bottom footer never clips.
- **Package:** Dropbox\DeskPilot AI\v0.8.0.6-linux-debugged\DeskPilotAI-0.8.0.6-linux-x64.tar.gz (9,287,717 bytes, SHA-256 66957ca91d6575534cfa023708e6a4d43ed8a6bd86c99c32cdcb80ec49a09492). Verified no stray Dropbox\DeskPilot folder.
- **Tests:** Windows unit tests: pp-core 33 passed, linux-app 23 passed, deskdive --lib 295 passed (0 failed, 3 ignored). Live X11 verification on Debian 13 (DISPLAY=:1, isolated HOME, no API key): sha256sum -c OK, ldd clean (libm, libc, ld-linux, max GLIBC_2.35), --version = deskpilot 0.8.0.6, doctor OK, self-check 4/4 yes, Light mode contrast verified, re-shown pill _DESKDIVE_PILL = 1 verified, Teach outside click (Teaching (1 click)) verified, openai/gpt-6.1-terra & openai/gpt-6.1-terra-pro verified in dropdown & applied to deskdive.toml and gui-state.json ( 600), clean WM_DELETE_WINDOW close (exit 0), standing settings preserved.
