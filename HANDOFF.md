# DeskPilot AI developer handoff (0.7.0.11 preview)

Everything you need to build, test and improve DeskPilot AI. Read `README.md` first for what the program does.

**Status (2026-12-21):** preview. 0.7.0.11 is the newest Windows build. The automated tests pass, but several features have never been tried with a real AI model or on other hardware; see section 10 before you rely on them. The Linux version is an engine-only test, 0.8.0.2; see section 14.

**If you have ten minutes:** read sections 1, 5, 6 and 10. If you are picking up the work, also read section 15.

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
| `Repeat.cs` | Repeating a task. Each round is a fresh engine session. `bridge` is an `Emergency` without an engine: it watches the stop keys between rounds |
| `Skills.cs` | Standing instructions and named skills: the window, the checks, and `Notes()`, the text the engine adds to every request |
| `Teach.cs` | Teach. `Lesson` records clicks, shortcuts and pictures in memory; `Lesson.Steps` turns them into sentences; `Lesson.Ask` is what the AI is told |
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
| `engine-dll/src/teach.rs`, `src/models/describe.rs` | The question with pictures that Teach asks |
| `src/overlay/meter.rs` | Marks a session as embedded, and keeps microphone levels |
| `src/overlay/native.rs`, `win32.rs`, `native/animation.rs` | Hide the engine's own pill and everything that belongs to it |
| `src/control/owner/dialogue.rs` | Voice patience, joining split speech, time limit per reply |
| `src/control/gate.rs` | When a confirmation is needed |
| `src/models/speech/openai.rs` | Speech upload, with a no-storage request for OpenRouter |

DeskDive's own design is described in `DeskDive-Source/docs/architecture.md`.

### DLL functions

| Function | Meaning |
|---|---|
| `dp_start(path, text, notes, voice)` | Starts a session with a settings file. Empty text plus voice means "listen". Returns a run number, 0 on failure |
| `dp_send(run, op, text)` | 1 command, 2 pause, 3 resume, 4 mute, 5 unmute, 6 edit, 7 cancel edit, 8 text only, 9 voice again, 10 hush, 11 unhush |
| `dp_poll(run, buffer, size)` | Next event as UTF-8 JSON. 0 means none. A negative number is the buffer size needed |
| `dp_stop(run)` | Cancels and releases any held keys and buttons |
| `dp_done(run)` | 1 when finished |
| `dp_command()` | Runs a DeskDive command-line command in a separate copy of the program |
| `dp_describe(path, parts)` | One question with pictures to the chosen AI, outside any session and without tools. Blocks for up to 3 minutes. Returns 1 on success |
| `dp_describe_text(buffer, size)` | The JSON result of the last `dp_describe`: `text` and `micro_usd`, or `error` |
| `dp_describe_cancel()` | Ends a running `dp_describe` |

Events: `state`, `answer`, `turn`, `heard`, `level`, `mute`, `error`, `rejected`, `finished`. `finished` carries `completed`, `needs_input`, `stopped`, `ended` or `failed`.

Text crosses as UTF-8. There are no callbacks into C#; the window polls. Never unload the DLL while a session is running.

A model ends its answer with `TASK_COMPLETE`, `NEEDS_INPUT` or `CONTINUE_TASK`. The last one makes the engine continue by itself, up to three times.

## 5a. Repeat, Memory & Skills, and Teach

These three are the newest parts (0.7.0.9 to 0.7.0.11). They live in the window; the engine only gained the `notes` argument and `dp_describe`.

### Repeat (`Repeat.cs`)

- Typed tasks only. A number of times (up to 1,000) or until stopped, with an optional wait.
- Every round is a **new engine session**, so one round cannot fill up the AI's memory for the next. The AI gets the task, the round number and a short report of the last round, with a warning that the report may be wrong.
- The series ends on Stop, Escape, the hotkey, when the AI needs the person, when it answers `NOTHING_LEFT`, or after 3 failed rounds in a row. `RepeatEnd` holds these rules.
- Between rounds there is no engine to guard, so `bridge` keeps watching the stop keys. If it cannot start, the series ends.
- The history keeps the newest 10 rounds of a series, so a long series does not push out everything else.
- The pill's Repeat button switches repeating on or off during a run. While idle it repeats the typed task, or the last one.

### Memory & Skills (`Skills.cs`)

- Standing instructions plus up to 20 named skills, 4,000 characters each, stored in `gui-state.json`.
- **All of them are sent with every typed or spoken task**, through the `notes` argument of `dp_start`. There is no lookup: the AI recognizes the name in the request. Many long skills therefore make every task cost more.
- `CheckSkills` refuses text that looks like a password or key. It is a safety net, not a guarantee.
- The engine's own memory feature is not used, because it tells the model not to follow what it remembers.

### Teach (`Teach.cs`)

1. **Record.** Mouse and keyboard hooks run on their own thread and only note what happened. A second thread takes a picture about every 300 ms and keeps the last two, so each click gets the screen from just before it, with a red ring on the spot.
2. **Describe.** `Lesson.Steps` turns raw input into sentences (double-click, drag, scroll, shortcut). At most 20 pictures are sent, 8 for Mistral; `Lesson.Keep` always keeps the first and the last.
3. **Write.** `Engine.Describe` asks the chosen AI once, without tools. `Lesson.Ask` is the instruction. **Change that text first if the written steps are poor.**
4. **Check.** The answer opens in Memory & Skills, unsaved. Lines that start with `CHECK:` are questions for the person.

Privacy rules that must stay:

- Typed keys are never recorded, only that something was typed. Named keys and Ctrl, Alt or Windows shortcuts are recorded. Ctrl+Alt counts as typing, because many keyboards type `@` that way.
- Pictures stay in memory and are never written to disk. They leave the PC only when the person clicks Done.
- Pause records nothing and throws away the waiting picture. Cancel throws away everything.
- Typed text can still be visible in the pictures. The first-use notice says so.

Limits: 15 minutes or 400 events. No task can run while teaching. The cost is logged under the role "verify", because only a session writes the normal role.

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
| `shell_confirm` | `never` | Few confirmations. Plain Enter and ordinary typed text, including line breaks, run without a card, so **Enter can send a message or submit a form without asking**. Delete, Ctrl+Enter, Alt+F4, typed shell commands and Send/Buy style buttons still ask |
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
| Confirming a long text did nothing | The card closed after 10 seconds, before the text was read, and a late Confirm counted as Cancel | Long ordinary texts need no card; cards wait 60 seconds and say when time ran out |
| Lines ran together in some programs | A line break was sent as a character they ignore | It is now a real Enter press |
| No Teach button on the pill | It was hidden in Voice Mode | It shows whenever nothing is running |
| Stop sometimes restarted the program | The debug engine needed about 250 ms to stop | Release build: 18 to 55 ms in tests |

## 10. Not tested yet

- Repeat, standing instructions and skills with a real AI model (only with a simulated one).
- **Teach with a real AI model.** The recorder ran for a few seconds on a real PC; a whole lesson has not been done. Not tried with two displays either.
- Writing a long text in Notepad with the 0.7.0.8 fix.
- Online speech with the real service.
- The high-end model buttons with real tasks.
- Saving, replacing and removing API keys in the new window.
- Screen recording, switching the theme in the real build, and Terminal UI.
- A first start on another PC. There is no installer yet.
- Physical Escape and Ctrl+Alt+Shift+Escape in the new program (only simulated).
- AI clicks that land under the pill, 100% and 150% scaling, a second display.
- Twenty real tasks in a row.

## 11. Known limits

- The complete program is Windows only. Linux has the engine alone, in a terminal (section 14).
- All skills are sent with every task, so many long skills cost more (section 5a).
- The program is not signed, so Windows may warn about it.
- The engine still calls itself 0.6.2 on Windows. The number that counts is the one in the window.
- Settings live in a folder called `deskdive`, kept so that existing settings and keys go on working.
- Small models misunderstand names of websites and people.
- Costs depend on the model. High-end models can cost many times more per task than Gemini 3.8 Flash.

## 12. Good next steps

1. Try Teach with a real AI model, then improve `Lesson.Ask` from the result. After that, work through the rest of section 10.
2. **More accurate clicks on websites.** In three days of the owner's logs, 162 of 805 clicks showed no visible change and 10 failed. Some are harmless. First check how many were on websites. If it is most of them, a small browser add-on could give the engine the page's buttons, links and boxes with their exact positions, next to the picture. The cursor travelling across the screen is mostly normal work, not misses.
3. A no-admin installer that backs up an older version first.
4. Compare the three speech choices with real voices, then choose the default.
5. Whisper on the graphics card, so the large model answers faster.
6. **Linux and an all-Rust version, together** (section 14). What is left is the C# part: the window, pill, emergency stop, speech relay and history. Until then every fix in the window has to be made twice. Emergency stop needs its own Linux design; do not leave it for last.
7. Sign the program.
8. Send general engine fixes back to DeskDive.

## 13. Licenses

DeskDive is MIT or Apache 2.0. Keep `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE` and `THIRD_PARTY_LICENSES` with every copy. whisper.cpp and the Whisper models are MIT; keep `whisper\LICENSE`.

## 14. The Linux version (0.8.0.x)

The plan, with its stages, is in `DeskDive-Source/docs/linux-app.md`. The goal is one Rust program that later replaces the C# window on Windows too.

| Stage | State |
|---|---|
| 1. Shared core (`app-core`): settings, history, models, costs, text | Done, 20 tests |
| 2. Engine on Linux | Builds and starts. Version 0.8.0.2 was checked on Debian 13 with X11: health check, self-check and a screenshot. **No AI task, mouse or keyboard action has been tried** |
| 3 to 7. Window, pill and stop keys, voice, package, then Windows on the same code | Not started |

- Main target: Linux Mint 21 or newer, Cinnamon, X11. Not yet run on a Mint computer. On native Wayland the engine sees the screen but cannot click.
- Build with `linux/build.sh`, package with `linux/package.sh <new folder>`. The build runs on Windows with Zig and cargo-zigbuild; `linux/build.sh` expects them in `~/DeskPilot-LinuxTools`.
- The number is in `linux/VERSION`, separate from the Windows number. The next one is 0.8.0.3.
- `linux/try-deskpilot.sh` is the first test for a person to run. It writes a report file to send back.
- The Linux engine is built from the same source as the Windows engine, so test both after changing shared code.

## 15. Picking up the work

**Where things are on the development PC**

| What | Where |
|---|---|
| Source | `%USERPROFILE%\DeskPilotAI-App` and `%USERPROFILE%\DeskDive-Source`, both on the local branch `feature/one-program` |
| Installed program | `%LOCALAPPDATA%\DeskPilotAI` |
| Earlier installed versions | `%LOCALAPPDATA%\DeskPilotAI-backups` |
| Numbered builds | `DeskPilotAI-App\bin\builds\<number>` |
| Releases | The owner's Dropbox, folder `DeskPilot AI`, one folder per version |
| Work log | `PROGRESS.md`, the same in both source folders. It is internal and left out of the source zip |

The branches are local only. The owner uploads to GitHub.

**Before you start**

1. Run `git status` and `git log` in both folders. More than one assistant has worked here, sometimes at the same time.
2. Check that no `cargo` command and no DeskPilot task is running. Ask before closing DeskPilot.

**Releasing a build**

1. Raise the fourth number in `VERSION.txt` and add a line to `BUILDS.md`. Every build a person tests gets its own number.
2. Run the engine tests, then the window tests in both themes.
3. `BuildPreview.ps1 -Folder staged`, then update `README.md`, this file and `PROGRESS.md`, and commit both folders.
4. `Package.ps1 -Out <new folder>`. It stops if something is uncommitted, if the folder exists, or if it finds a key, a private file or the user's folder name.
5. To install: close DeskPilot, back up the three program files and `gui-state.json`, copy the three files, open it and check the version number and the health badge.

**The owner's standing rules**

- Never read, print, log or package API keys or the `env` file. Never package `gui-state.json`.
- Keep `takeover_on_input = "hotkey_only"`, `shell_confirm = "never"`, `uia_enabled = false` and `motion_trail = true` until the owner says otherwise.
- Keep the normal Windows title bar and the existing layout.
- Keep all older versions. Publish nothing without the owner's approval.
- Doing what the person says matters more than talking back.
