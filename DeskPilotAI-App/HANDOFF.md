# DeskPilot AI developer handoff (0.7.0.7 preview)

Everything you need to build, test and improve DeskPilot AI. Read `README.md` first for what the program does.

**Status:** preview. The automated tests are described below. Several things have never been tried on real hardware or with a real service; see "Not tested yet" before you rely on them.

## 1. The big picture

DeskPilot AI looks at the screen, asks an AI model what to do next, and moves the mouse or types. It repeats this until the task is done.

Up to 0.6.7 it was two programs: a PowerShell window and a separate Rust engine, each with its own floating pill. Version 0.7.0 merges them into one process:

```
DeskPilotAI.exe                      C#, WPF, .NET Framework 4.8
  main window, pill, history, settings, emergency stop
      |
      |  C functions, JSON events
      v
deskpilot_engine.dll                 Rust, a modified DeskDive
  AI models, screen capture, mouse and keyboard, microphone, safety checks

whisper-server.exe                   separate helper, only for local speech
```

The two source folders must sit side by side with these names, because the build scripts look for each other:

| Folder | What it is |
|---|---|
| `DeskPilotAI-App` | The window, the pill, the speech relay, the build scripts |
| `DeskDive-Source` | The engine. Upstream: https://github.com/lymvista/DeskDive, v0.4.2 plus our changes |

## 2. Build

You need Windows 11 x64, Rust (with the MSVC build tools) and .NET Framework 4.8. The C# side uses the compiler that comes with Windows (`Framework64\v4.0.30319\csc.exe`), so **only C# 5 syntax works**: no `$"..."`, no `?.`, no `nameof`.

Before the first build, copy `default-config.toml` and the `whisper` folder from the release zip into `%LOCALAPPDATA%\DeskPilotAI`. The build script takes them from there.

```powershell
powershell -File DeskPilotAI-App\BuildPreview.ps1
```

- The result is in `DeskPilotAI-App\bin\VoicePreview`. Add `-Folder name` to build somewhere else, for example while a copy is open.
- Raise the fourth number in `VERSION.txt` and add a line to `BUILDS.md` for every build that someone tests. The script refuses to reuse a number and keeps a copy in `bin\builds\<number>`.
- The engine is built with `--release`. Keep it that way: a debug engine needs about 250 ms to stop, which is the emergency stop's limit (see section 6).
- `--remap-path-prefix` keeps your user folder name out of the DLL.

Optional large speech model: put `ggml-large-v3-turbo-q5_0.bin` in `bin\speech-models` and the build links it in.

## 3. Test

| Command | What it checks |
|---|---|
| `./RunTests.sh` (Git Bash, in the app folder) | The real window and pill with a fake desktop and fake model, in a throwaway profile. Never touches your real mouse or files |
| `DP_THEME=light ./RunTests.sh -SkipEngine` | The same in the light theme, without rebuilding the engine |
| `powershell -File Build.ps1 -Fixture` | 20 mixed sessions and deliberately stuck engines |
| `cargo test --locked --no-fail-fast` in `DeskDive-Source` | The engine |
| `cargo test --locked --manifest-path engine-dll/Cargo.toml` | The part that joins engine and window |
| `AudioTests.cs` | Computer-generated speech through the real local Whisper. Compile it with `SpeechHost.cs`; the second argument `large` tests the large model |

Rules that save trouble:

- Never run two `cargo test` commands at once.
- Test DLLs contain a fake desktop. Never ship anything from `test\`, and never mix test and real DLLs.
- The window tests save pictures in `test\shots`. Look at them after any layout change.
- `finishing_a_turn_bounds_a_stalled_pointing_clear` allows only 100 ms and can fail on a busy PC. Repeat it before you worry.
- The window tests open real windows. Do not run them while DeskPilot AI is working on a task.

## 4. The app, file by file

| File | Job |
|---|---|
| `Program.cs` | Start-up, the run loop (`Run`, `Worker`, `Event`), drawing the pill and main buttons (`Draw`) |
| `Voice.cs` | Voice Mode, mute, speech choices, level bars, reading answers aloud |
| `SpeechHost.cs` | Local relay on 127.0.0.1:18767, and starts Whisper on 18766. Filters noise |
| `Engine.cs` | The C# side of the DLL |
| `Emergency.cs` | Emergency stop on its own threads |
| `Shell.cs` | Themes, badges, console, health check, recording, tour |
| `Settings.cs` | The settings file, models, API keys |
| `Catalog.cs` | List of services, models and colors. Add new models here |
| `History.cs` | Run history, replays, costs, scoreboard, presets |
| `State.cs` | Window settings (`gui-state.json`) and shortcuts |
| `Tools.cs`, `Helpers.cs`, `RunRecorder.cs` | Running commands, older helper code, replay screenshots |
| `Main.xaml`, `Pill.xaml`, `Windows\*.xaml` | Layouts |
| `PreviewTests.cs`, `MoreTests.cs`, `Smoke.cs`, `EmergencyTests.cs` | Tests |
| `STAGE5.md` | Where every function of the old PowerShell script went |

## 5. The engine, and how the two sides talk

Our changes on top of DeskDive are mainly in these places:

| Place | What we changed |
|---|---|
| `engine-dll/src/lib.rs` | The DLL: one session at a time, commands in, events out |
| `engine-dll/src/speech.rs` | Online speech recognition |
| `src/overlay/meter.rs` | Marks a session as embedded, and keeps microphone levels |
| `src/overlay/native.rs`, `win32.rs`, `native/animation.rs` | Hide the engine's own pill and everything that belongs to it |
| `src/control/owner/dialogue.rs` | Voice patience, joining split speech, time limit per reply |
| `src/control/gate.rs` | When a confirmation is needed |
| `src/models/speech/openai.rs` | Speech upload, with a no-storage request for OpenRouter |

DeskDive's own design is described in `DeskDive-Source/docs/architecture.md`.

### DLL functions

| Function | Meaning |
|---|---|
| `dp_start(path, text, voice)` | Starts a session with a settings file. Empty text plus voice means "listen". Returns a run number, 0 on failure |
| `dp_send(run, op, text)` | 1 command, 2 pause, 3 resume, 4 mute, 5 unmute, 6 edit, 7 cancel edit, 8 text only, 9 voice again, 10 hush, 11 unhush |
| `dp_poll(run, buffer, size)` | Next event as UTF-8 JSON. 0 means none. A negative number is the buffer size needed |
| `dp_stop(run)` | Cancels and releases any held keys and buttons |
| `dp_done(run)` | 1 when finished |
| `dp_command()` | Runs a DeskDive command-line command in a separate copy of the program |

Events: `state`, `answer`, `turn`, `heard`, `level`, `mute`, `error`, `rejected`, `finished`. `finished` carries `completed`, `needs_input`, `stopped`, `ended` or `failed`.

Text crosses as UTF-8. There are no callbacks into C#; the window polls. Never unload the DLL while a session is running.

A model ends its answer with `TASK_COMPLETE`, `NEEDS_INPUT` or `CONTINUE_TASK`. The last one makes the engine continue by itself, up to three times.

## 6. Behavior you must not break

- **Only Stop, Escape and Ctrl+Alt+Shift+Escape end a run**, besides closing the program or switching to Voice Mode. Moving or clicking the mouse must not.
- **Emergency stop must work even when the engine is stuck.** It has its own threads. If the engine has not stopped after 250 ms, DeskPilot AI starts a fresh copy and ends itself. Physical input only; injected input is ignored. The engine marks its own input with `0x44445645`.
- **Turning on Voice Mode during a typed task stops that task and then listens.** This uses an ordinary stop, not the emergency one.
- **Text Only during a voice task** turns the microphone off at once; the current task finishes first.
- **One pill.** The engine's window layer stays for the pointer trail and confirmation cards only. Nothing may be drawn there that belongs to its old pill.
- **The pill is left out of screenshots** (display affinity 17), so the AI never sees it. You will not see it in your own screenshots either.
- The microphone icon always means "listen". Muted adds a circle with a slash.
- No admin rights, ever.
- Settings changes make a backup first. Never print, log or package API keys.
- Do not add anything that gets around CAPTCHAs, attestations or a model's refusal.

## 7. Settings and files

| File | Contents |
|---|---|
| `%USERPROFILE%\.config\deskdive\deskdive.toml` | Engine settings: services, models, limits. Created from `default-config.toml` on first start |
| `%USERPROFILE%\.config\deskdive\env` | API keys. **Never read, print, commit or package it** |
| `gui-state.json` beside the exe | Window settings, prompts, run history. Private |
| `replays\` beside the exe | Screenshots of each run. Private |

Important settings:

| Setting | Value | Why |
|---|---|---|
| `takeover_on_input` | `hotkey_only` | Mouse movement must not stop a run |
| `shell_confirm` | `never` | Few confirmations. Plain Enter runs without a card, so **Enter can send a message or submit a form without asking**. Delete, Ctrl+Enter, Alt+F4, typed shell commands and Send/Buy style buttons still ask |
| `uia_enabled` | `false` | Clicking by screen position worked better in our runs than clicking named elements |
| `motion_trail` | `true` | Shows where the pointer goes |
| `model_timeout_secs` | 60 or more | Limit for each AI reply, not for the whole task |

## 8. Voice

| Choice | Model | Time for 8 computer-voice sentences |
|---|---|---|
| Small (default) | `ggml-base-q5_1` | 0.8 to 1.8 s each, all correct |
| Large | `ggml-large-v3-turbo-q5_0` | 1.8 to 5.2 s each, all correct |
| Online | `mistralai/voxtral-small-transcribe-3-1` through OpenRouter | not tried yet |

Measured on one laptop without a separate graphics card. A computer voice is easier than a person, so do not read these as real accuracy.

- The window passes the choice to the engine in the environment variable `DESKPILOT_SPEECH`, and the online service is added in memory only.
- The large model is told how long the clip is (`audio_ctx`); without that it took 15 to 19 seconds. It can then repeat a short phrase, which `SpeechHost.Once` removes.
- A hint text for Whisper made results worse. We do not use one.
- The engine waits at least 1.4 s of silence. Words that follow within 4 s, before the task has touched anything, join the request.

## 9. Problems we already solved

| What people saw | Cause | Fix |
|---|---|---|
| Two pills | Two programs, each with its own | One process; the engine's pill is hidden |
| A faint second pill on white pages | The hidden pill's shadow was still painted on the full-screen layer | Nothing from a hidden pill is painted; there is a test for it |
| Confirm did nothing | The page repainted, so the "same screen?" check cancelled the step | Plain Enter checks only the window; other steps look again |
| "Go to drudgereport.com" typed the wrong site | A short pause split the sentence, and the AI acted on the first part | Longer patience, joined speech, websites opened directly |
| A task was cut off after 60 s | The limit covered the whole task | The limit covers each reply |
| Any noise cancelled a voice task | Every sound counted as a new command | Noise and chatter are ignored during a task |
| Stop sometimes restarted the program | The debug engine needed about 250 ms to stop | Release build: 18 to 55 ms in tests |

## 10. Not tested yet

- Online speech with the real service.
- The high-end model buttons with real tasks.
- Saving, replacing and removing API keys in the new window.
- Screen recording, switching the theme in the real build, and Terminal UI.
- A first start on another PC. There is no installer yet.
- Physical Escape and Ctrl+Alt+Shift+Escape in the new program (only simulated).
- AI clicks that land under the pill, 100% and 150% scaling, a second display.
- Twenty real tasks in a row.

## 11. Known limits

- Windows only.
- The program is not signed, so Windows may warn about it.
- The engine still reports an older version number of its own.
- Settings live in a folder called `deskdive`, kept so that existing settings and keys go on working.
- Small models misunderstand names of websites and people.
- Costs depend on the model. High-end models can cost many times more per task than Gemini 3.8 Flash.

## 12. Good next steps

1. Work through section 10 on real hardware.
2. A no-admin installer that backs up an older version first.
3. Compare the three speech choices with real voices, then choose the default.
4. Whisper on the graphics card, so the large model answers faster.
5. **Linux and an all-Rust version, together.** The engine is already Rust and has Linux code (X11 and Wayland). What is left is the C# part: the window, pill, emergency stop, speech relay and history. Do this after the Windows version has settled, otherwise every fix has to be made twice. Emergency stop needs its own Linux design; do not leave it for last.
6. Sign the program.
7. Send general engine fixes back to DeskDive.

## 13. Licenses

DeskDive is MIT or Apache 2.0. Keep `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE` and `THIRD_PARTY_LICENSES` with every copy. whisper.cpp and the Whisper models are MIT; keep `whisper\LICENSE`.
