# DeskPilot AI developer handoff (0.7.0.14 preview)

Everything you need to build, test and improve DeskPilot AI. Read `README.md` first for what the program does.

**Status (2026-12-22):** preview. 0.7.0.14 is the newest Windows build and is installed on the owner's PC since 2026-12-22; it has not been used for real work yet. The automated tests pass, but several features have never been tried with a real AI model or on other hardware; see section 10 before you rely on them. The Linux version is a separate test build; see section 14.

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
| `Shell.cs` | Themes, badges, console, health check, recording |
| `Tour.cs`, `Windows\Tour.xaml` | The tutorial. The text is in `TourText.Pages`, with simple marks explained at the top of the file. Raise `TourText.Version` when it should open once more for everybody |
| `Private.cs` | Greys out password managers in Teach and replay pictures. The engine has its own copy for the AI's pictures |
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
| `src/desktop/win32/shield.rs` | Greys out password managers in every picture of the screen |
| `src/desktop/win32/paste.rs` | Long text through the clipboard, and putting the old content back |
| `src/control/instant.rs`, `settle.rs`, `engine-dll/src/pace.rs` | Speed, see section 5b |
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
- A skill may name apps (field `app`, for example `chrome, excel`). `Fitting` then leaves it out of a typed task that starts in another window and mentions neither the app nor the skill. Matching is loose on purpose, so a misspelled skill name still works. Spoken tasks always get every skill, because their words are not known at the start.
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

## 5b. Speed

Where the time goes, from three days of the owner's logs (1,443 steps). Almost all of it is waiting for the model, which is asked once per action. DeskPilot itself adds 0.1 to 0.25 s per action.

| Model | Usual time between actions | Slowest tenth |
|---|---|---|
| DeepSeek V4.1 Flash | 1.7 s | 3.2 s |
| GPT-6.3 Astra | 2.4 s | 2.9 s |
| Claude Opus 5.6 | 3.6 s | 4.9 s |
| Gemini 3.8 Flash | 4.5 s | 7.7 s |
| Qwen4 Max | 4.7 s | 9.5 s |
| Kimi K3.1 Pro | 5.2 s | 11.7 s |

These were measured **before** 0.7.0.12, at each model's own thinking level.

**Thinking level.** DeskDive asks services for no thinking with `chat_template_kwargs`, which OpenRouter ignores, so models used their own default ("max" for Kimi). The window now reads each model's accepted levels from OpenRouter's public model list (kept with the prices in `model-prices.json`, field `e`), picks one in `Effort` (`History.cs`), and passes it in the environment variable `DESKPILOT_EFFORT`. `engine-dll/src/pace.rs` sets it as `reasoning_effort` in memory only. A level or `thinking = true` in the settings file wins. OpenRouter gets the lowest level; OpenAI, Gemini and xAI used directly get at least "low". DeepSeek direct and Ollama know only on and off, and get off. Other direct services are unchanged. Never send "none" to a model whose list says thinking is mandatory: it refuses.

**Waiting for the page** (`src/control/settle.rs`). The picture for the model used to be taken right after a click, often before the page had changed. The model then looked again (10% of all steps) or clicked again (65 times). The engine now looks every 80 ms until the screen has reacted and come to rest, with limits: a click 0.9 s if nothing happens and 1.8 s at most, `open_url` 4 s at most, typing 0.15 s. The DLL switches it on (`ControlConfig::settle`). It stays off for DeskDive's own commands and remote control, which expect one picture per action. Stop ends the wait at once.

A page that turns nearly blank after an action is taken as still loading and gets 1.2 s instead of 0.3 to 0.5 s.

**When a service refuses** (`src/models/brain/chat.rs`). An answer of HTTP 400 or 422 lowers the thinking level (chosen level, then "low", then none sent) and tries again at once. The result is remembered for the rest of the run. As a last step the extras below are dropped too.

**Thinking harder when stuck** (`Effort::note`, `Effort::stuck`). After two actions in a row that did not visibly work, one request asks for "medium", then again after every three more. A model that refuses "medium" keeps its own level. Only levels chosen by the window rise, never one from the settings file.

**Reuse of what was already read** (`Extras`, `mark_repeated`). Every request repeats the whole task. Share of it that services took from their cache before this build: DeepSeek 87%, GPT-6.3 Astra 55%, Kimi 52%, Gemini 34%, Qwen4 Max 24%, Claude Opus 5.6 0%. Claude and Qwen need a mark in the request, which now sits right before the newest picture, because that picture is taken out of the conversation in the next request. Every OpenRouter run also sends a random `session_id`, so it stays on the server that already holds its beginning. The mark uses the 5-minute lifetime: steps are seconds apart, and the 1-hour one costs more to write. Gemini gets no marks, because its marked cache needs at least 4,096 tokens and has to be created anew at every step.

**Commands without the model** (`src/control/instant.rs`). "scroll down", "next tab", "press ctrl+t" and a few more are carried out by the engine, through the same safety gate. They must arrive in their exact words, so the DLL sends them without its usual additions and the notes are added only when a request goes to the model. Keys that close something (Ctrl+W, Ctrl+Q, Alt+F4) are left to the model.

**Quickest servers and the fast lane.** The second Speed choice sets `DESKPILOT_ROUTE=throughput`. That becomes OpenRouter's `provider.sort` plus `service_tier: "priority"`, for OpenAI used directly only the latter. Where a service sells a fast lane the request takes it, otherwise the normal one at the normal price. GPT-6.1 Terra costs $2/$10 there instead of $1/$5. If the account may not use it (HTTP 403) the request is repeated without these extras. The cost shown in the window is an estimate from normal prices when the service sends none, so it can be too low.

**Up to three steps in one answer.** With the two fastest Speed choices the window sets `DESKPILOT_STEPS=1`. The DLL then switches on DeskDive's `action_block` in memory and tells the model to use it when it already knows the next steps, such as click, type, Enter. Each step still goes through the safety gate, and the rest is dropped when one fails or cannot be confirmed (`src/control/block.rs`). The owner's settings file keeps `action_block_enabled = false`; Balanced and Careful follow the file.

**Long text is pasted** (`src/desktop/win32/paste.rs`). Typing takes 15 ms a letter, which Notepad needs, so 1,000 letters took 15 s. From 120 letters on the text goes in with Ctrl+V. The old clipboard content is put back 1.5 s later, unless something else was copied in between. It is typed as before when the clipboard holds a picture or files, which could not be put back, and in consoles and remote desktops.

**Compared with Skydive.** The owner wants DeskPilot to be as quick as OpenAI's Skydive (Mac only, December 2026). According to press reports it uses GPT-6.1 Terra in the fast lane and, above all, a live video connection, so the model watches the screen all the time. DeskPilot sends one picture per request. The same model, the fast lane and three steps per answer narrow the gap but cannot close it. The engine already contains live connections for Gemini Live, Qwen Omni and OpenAI Realtime (`src/models/exchange`), so that is the next big step for speed; each needs a key from that company.

**Looked at and left out**, so nobody has to work it out again: opening the connection early (0.06 s once per run); repairing bad tool calls on this side (5 in 1,542 requests); skipping the first picture for "open X" (the picture shows whether X is already open, and without it a second copy opens); Claude through OpenRouter's own Messages API (the marks work the same in the current one).

## 5c. Seeing, privacy and chat

- **Looking closer.** `inspect` with a point adds a second picture: the area around that point, a quarter of the screen wide and high, up to four times enlarged (`media::closer`, called from `src/models/exchange/bounded.rs`). The mouse does not move. Coordinates always refer to the full picture.
- **Password managers are grey** in the pictures for the AI, in replays and in Teach. The programs are found by name (`PRIVATE` in `shield.rs`, `Names` in `Private.cs`; keep both lists alike). Parts hidden by other windows stay as they are. It does **not** cover a password manager inside a browser, password boxes on web pages, or other private windows.
- **Chat programs.** A line break inside a text becomes Shift+Enter in Slack, Discord, WhatsApp, Teams, Telegram, Signal, Messenger, ChatGPT and Claude, as programs or web pages (`is_chat` in `src/desktop/win32.rs`). One at the very end is still Enter and sends. Other chat pages are not known.
- **Check before reporting success** is one sentence in the instructions (`HINTS` in `engine-dll/src/lib.rs`), not an extra request, so it costs no time.
- **Scoreboard:** "Per step" is the time of typed runs divided by their steps.

## 6. Behavior you must not break

- **Only Stop, Escape and Ctrl+Alt+Shift+Escape end a run**, besides closing the program or switching to Voice Mode. Moving or clicking the mouse must not.
- **Emergency stop must work even when the engine is stuck.** It has its own threads. If the engine has not stopped after 250 ms, DeskPilot AI starts a fresh copy and ends itself. Physical input only; injected input is ignored. The engine marks its own input with `0x44445645`.
- **Turning on Voice Mode during a typed task stops that task and then listens.** This uses an ordinary stop, not the emergency one.
- **Text Only during a voice task** turns the microphone off at once; the current task finishes first.
- **One pill.** The engine's window layer stays for the pointer trail and confirmation cards only. Nothing may be drawn there that belongs to its old pill.
- **The pill is left out of screenshots** (display affinity 17), so the AI never sees it. You will not see it in your own screenshots either.
- The microphone icon always means "listen". Muted adds a circle with a slash.
- No admin rights, ever.
- Whatever was on the clipboard must be there again after a task pasted something.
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
| Slow on websites | Models ran at their own, sometimes highest, thinking level, and got a picture of the page before it had changed | Lowest level for every model; the picture waits for the page (section 5b) |
| A run ended with "event channel" | The engine sent more than 256 messages faster than they were read | The run catches up and goes on |
| A key or mouse button could stay held after an engine error | An error skipped the normal ending | Held input is released after every kind of ending |
| History, presets and skills could be lost | If `gui-state.json` was busy at start, the window started empty and saved over it | It tries for 1.5 s, then says so and never saves over the file |
| Starting the program twice did nothing | The second copy just ended | The running window comes forward |
| The clipboard was not restored (found before release) | Windows' change counter also moves when the clipboard is closed | The text itself is compared |
| Stop sometimes restarted the program | The debug engine needed about 250 ms to stop | Release build: 18 to 55 ms in tests |

## 10. Not tested yet

- **Everything new in 0.7.0.14 with a real AI model:** the fast lane, three steps per answer, looking closer. Watch for clicks that miss because the page changed between two steps; if that happens often, leave `DESKPILOT_STEPS` empty.
- Pasting in the owner's usual programs, chat line breaks in real chat programs, and the grey area with a real password manager.
- **The speed changes in 0.7.0.12 and 0.7.0.13 with a real AI model.** Check that the lowest thinking level does not cause more mistakes; if it does for one model, try Balanced. Check in `telemetry\usage-*.jsonl` that `cached_tokens` is no longer 0 for Claude and has gone up for Gemini, Kimi and Qwen.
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

- Voice and the pill are Windows only (section 14).
- Skills without an app are sent with every task, so many long skills cost more (section 5a).
- The program is not signed, so Windows may warn about it.
- The engine still calls itself 0.6.2 on Windows. The number that counts is the one in the window.
- Settings live in a folder called `deskdive`, kept so that existing settings and keys go on working.
- Small models misunderstand names of websites and people.
- Costs depend on the model. High-end models can cost many times more per task than Gemini 3.8 Flash.

## 12. Good next steps

1. Time the same three website tasks with Gemini 3.8 Flash and GPT-6.1 Terra, both at Fastest and in the fast lane, and compare "Per step" on the Scoreboard. Then try Teach with a real AI model, then improve `Lesson.Ask` from the result. After that, work through the rest of section 10.
2. **More accurate clicks on websites.** In three days of the owner's logs, 162 of 805 clicks showed no visible change and 10 failed. Some are harmless. First check how many were on websites. If it is most of them, a small browser add-on could give the engine the page's buttons, links and boxes with their exact positions, next to the picture. The cursor travelling across the screen is mostly normal work, not misses.
3. **A live connection** instead of one picture per request, for real Skydive speed (section 5b). Start with one service and keep the current way as the default.
   The ideas the owner collected from Freefall and Benson (both MIT) are built in, without copying their code. Left out: an undo list, because most actions in other programs cannot be undone reliably, and the replays already show every step. **Not wanted:** stopping when the mouse moves, and any limit on steps or time.
4. A no-admin installer that backs up an older version first.
5. Compare the three speech choices with real voices, then choose the default.
6. Whisper on the graphics card, so the large model answers faster.
7. **Linux and an all-Rust version, together** (section 14). What is left is the C# part: the window, pill, emergency stop, speech relay and history. Until then every fix in the window has to be made twice. Emergency stop needs its own Linux design; do not leave it for last.
8. Sign the program.
9. Send general engine fixes back to DeskDive.

## 13. Licenses

DeskDive is MIT or Apache 2.0. Keep `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE` and `THIRD_PARTY_LICENSES` with every copy. whisper.cpp and the Whisper models are MIT; keep `whisper\LICENSE`.

## 14. The Linux version (0.8.0.x)

The plan, with its stages, is in `DeskDive-Source/docs/linux-app.md`. The goal is one Rust program that later replaces the C# window on Windows too.

| Stage | State |
|---|---|
| 1. Shared core (`app-core`): settings, history, models, costs, text | Done |
| 2. Engine on Linux | Builds and starts. Version 0.8.0.2 was checked on Debian 13 with X11: health check, self-check and a screenshot. **No AI task, mouse or keyboard action has been tried** |
| 3. Window (`linux-app`) | Built by another assistant as 0.8.0.3 and started on Debian 13. No AI task has been run |
| 4. Pill and stop keys, Memory & Skills, Repeat | Built by another assistant as 0.8.0.4 and started on Debian 13. No AI task has been run |
| 5. Voice and Teach | Built by another assistant as 0.8.0.5 and started on Debian 13. No AI task has been run. Its notes are in `PROGRESS.md` on that branch |
| 6 and 7. Package, then Windows on the same code | Not started |

- Main target: Linux Mint 21 or newer, Cinnamon, X11. Not yet run on a Mint computer. On native Wayland the engine sees the screen but cannot click.
- Build with `linux/build.sh`, package with `linux/package.sh <new folder>`. The build runs on Windows with Zig and cargo-zigbuild; `linux/build.sh` expects them in `~/DeskPilot-LinuxTools`.
- The number is in `linux/VERSION`, separate from the Windows number. 0.8.0.6 is the newest (commit `323ced4`, by another assistant; its notes are in `PROGRESS.md` on that branch). It has its own way to switch off thinking, but none of the other speed work from 0.7.0.12 on: `linux-app/src/engine.rs` is a copy of the DLL's session code and needs the same `pace`, `settle: true` and `RecvError::Lagged` changes.
- `linux/try-deskpilot.sh` is the first test for a person to run. It writes a report file to send back.
- The Linux engine is built from the same source as the Windows engine, so test both after changing shared code.

### Two sets of engine changes that must be merged

On 2026-12-21 two assistants worked at the same time. The other one's commit `3576426` (Linux 0.8.0.5, on `feature/one-program` in `DeskDive-Source`) also contains its own way to switch off thinking on OpenRouter, in `src/models/brain/chat.rs`, `src/models/brain/transport.rs`, `src/models/exchange/bounded.rs` and `src/models/routing.rs`. This Windows build changes the same places. It starts from the commit before, `350b2d4`. To keep both safe, the Windows engine is on its own branch, `windows-0.7.0.14`, and the other work was not touched.

To merge: check with `git status` that nobody is working there, then merge `windows-0.7.0.14` into `feature/one-program`. In those four files keep the Windows side: it reads each model's accepted levels, steps down when a level is refused and remembers it. From the other side, check whether its extra room for the answer (2,048 tokens when a model insists on thinking) is still useful. Then run all tests, and build Linux again.

## 15. Picking up the work

**Where things are on the development PC**

| What | Where |
|---|---|
| Source | `%USERPROFILE%\DeskPilotAI-App` and `%USERPROFILE%\DeskDive-Source`, both on the local branch `feature/one-program`. The engine for this build is on `windows-0.7.0.14` (section 14) |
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
