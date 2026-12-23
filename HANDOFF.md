# DeskPilot AI developer handoff (0.7.0.34 preview)

**Something went wrong and you want to know why? Read [DEBUGGING.md](DEBUGGING.md) first.** It works without this file.

Everything you need to build, test and improve DeskPilot AI. Read `README.md` first for what the program does.

**Status (2026-12-22):** preview. 0.7.0.34 is the newest Windows build. It is installed on the owner's PC and in the owner's Dropbox. All automated tests pass: 1,433 in the engine, 8 in the engine library, and the window tests in both themes. Several features have never been tried with a real AI model or on other hardware; see section 10 before you rely on them. Quick clicks (section 5g) are on at the owner's with a real Google key, but no model has named a control without a position yet, so Google has not been asked so far. The Linux version is a separate test build and waits; see section 14.

**If you have ten minutes:** read sections 1, 5, 6 and 10. If you are picking up the work, also read section 15.

The short sheet with what is left to do, and the comparison with Hover, is `WHERE-WE-ARE.md`.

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
| `powershell -File Build.ps1 -Fixture` | A task that goes on through a lost connection and an outage, 20 mixed sessions, and deliberately stuck engines |
| `cargo test --locked --no-fail-fast` in `DeskDive-Source` | The engine |
| `cargo test --locked --manifest-path engine-dll/Cargo.toml` | The part that joins engine and window |
| `AudioTests.cs` | Computer-generated speech through the real local Whisper. Compile it with `SpeechHost.cs`; the second argument `large` tests the large model |

Rules that save trouble:

- Never run two `cargo test` commands at once.
- Test DLLs contain a fake desktop. Never ship anything from `test\`, and never mix test and real DLLs.
- The window tests save pictures in `test\shots`, and an example of a debug report. Look at them after any layout change.
- `finishing_a_turn_bounds_a_stalled_pointing_clear` allows only 100 ms and can fail on a busy PC. Repeat it before you worry.
- The window tests open real windows. Do not run them while DeskPilot AI is working on a task.

## 4. The app, file by file

| File | Job |
|---|---|
| `Program.cs` | Start-up, the run loop (`Run`, `Worker`, `Event`), drawing the pill and main buttons (`Draw`) |
| `Voice.cs` | Voice Mode, mute, speech choices, level bars, reading answers aloud, click sound |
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
| `Card.cs` | The card at the pill, and the Activity and History tabs |
| `Debug.cs`, `DEBUGGING.md` | The debug log, the Debug Report button, and the guide for reading both |
| `Toggle.cs` | Shift+Space, section 5i |
| `Saber.cs` | Saber sound, section 5k |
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
| `src/control/instant.rs`, `settle.rs`, `src/pace.rs` | Speed, see section 5b |
| `src/steps.rs`, `src/diary.rs` | Every step for the Activity tab, and warnings, crashes and request timings for the debug log |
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

Events: `state`, `answer`, `turn`, `step`, `heard`, `level`, `mute`, `click`, `aim`, `quick`, `read`, `learned`, `network`, `log`, `error`, `rejected`, `finished`. `finished` carries `completed`, `needs_input`, `stopped`, `ended` or `failed`.

Text crosses as UTF-8. There are no callbacks into C#; the window polls. Never unload the DLL while a session is running.

A model ends its answer with `TASK_COMPLETE`, `NEEDS_INPUT` or `CONTINUE_TASK`. The last one makes the engine continue by itself. What happens when it stops is decided in `src/ending.rs`, section 5j.

## 5a. Repeat, Memory & Skills, and Teach

These three came with 0.7.0.9 to 0.7.0.11. They live in the window; the engine only gained the `notes` argument and `dp_describe`.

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

**Thinking level.** DeskDive asks services for no thinking with `chat_template_kwargs`, which OpenRouter ignores, so models used their own default ("max" for Kimi). The window now reads each model's accepted levels from OpenRouter's public model list (kept with the prices in `model-prices.json`, field `e`), picks one in `Effort` (`History.cs`), and passes it in the environment variable `DESKPILOT_EFFORT`. `src/pace.rs` sets it as `reasoning_effort` in memory only. A level or `thinking = true` in the settings file wins. OpenRouter gets the lowest level; OpenAI, Gemini and xAI used directly get at least "low". DeepSeek direct and Ollama know only on and off, and get off. Other direct services are unchanged. Never send "none" to a model whose list says thinking is mandatory: it refuses.

**Waiting for the page** (`src/control/settle.rs`). The picture for the model used to be taken right after a click, often before the page had changed. The model then looked again (10% of all steps) or clicked again (65 times). The engine now looks every 80 ms until the screen has reacted and come to rest, with limits: a click 0.9 s if nothing happens and 1.8 s at most, `open_url` 4 s at most, typing 0.15 s. The DLL switches it on (`ControlConfig::settle`). It stays off for DeskDive's own commands and remote control, which expect one picture per action. Stop ends the wait at once.

A page that turns nearly blank after an action is taken as still loading and gets 1.2 s instead of 0.3 to 0.5 s.

**When a service refuses** (`src/models/brain/chat.rs`). An answer of HTTP 400 or 422 lowers the thinking level (chosen level, then "low", then none sent) and tries again at once. The result is remembered for the rest of the run. As a last step the extras below are dropped too.

**Thinking harder when stuck** (`Effort::note`, `Effort::stuck`). After two actions in a row that did not visibly work, one request asks for "medium", then again after every three more. A model that refuses "medium" keeps its own level. Only levels chosen by the window rise, never one from the settings file.

**Reuse of what was already read** (`Extras`, `mark_repeated`). Every request repeats the whole task. Share of it that services took from their cache before this build: DeepSeek 87%, GPT-6.3 Astra 55%, Kimi 52%, Gemini 34%, Qwen4 Max 24%, Claude Opus 5.6 0%. Claude and Qwen need a mark in the request, which now sits right before the newest picture, because that picture is taken out of the conversation in the next request. Every OpenRouter run also sends a random `session_id`, so it stays on the server that already holds its beginning. The mark uses the 5-minute lifetime: steps are seconds apart, and the 1-hour one costs more to write. Gemini gets no marks, because its marked cache needs at least 4,096 tokens and has to be created anew at every step.

**Commands without the model** (`src/control/instant.rs`). "scroll down", "next tab", "press ctrl+t" and a few more are carried out by the engine, through the same safety gate. They must arrive in their exact words, so the DLL sends them without its usual additions and the notes are added only when a request goes to the model. Keys that close something (Ctrl+W, Ctrl+Q, Alt+F4) are left to the model.

**Quickest servers and the fast lane.** The second Speed choice sets `DESKPILOT_ROUTE=throughput`. That becomes OpenRouter's `provider.sort` plus `service_tier: "priority"`, for OpenAI used directly only the latter. Where a service sells a fast lane the request takes it, otherwise the normal one at the normal price. GPT-6.1 Terra costs $2/$10 there instead of $1/$5. If the account may not use it (HTTP 403) the request is repeated without these extras. The cost shown in the window is an estimate from normal prices when the service sends none, so it can be too low.

**Up to three steps in one answer.** With the two fastest Speed choices the window sets `DESKPILOT_STEPS=1`. The DLL then switches on DeskDive's `action_block` in memory and tells the model to use it when it already knows the next steps, such as click, type, Enter. Each step still goes through the safety gate, and the rest is dropped when one fails or cannot be confirmed (`src/control/block.rs`). The owner's settings file keeps `action_block_enabled = false`; Balanced and Careful follow the file.

**Long text is pasted** (`src/desktop/win32/paste.rs`). Typing takes 15 ms a letter, which Notepad needs, so 1,000 letters took 15 s. From 60 letters on (120 before 0.7.0.33) the text goes in with Ctrl+V. The old clipboard content is put back 1.5 s later, unless something else was copied in between. It is typed as before when the clipboard holds a picture or files, which could not be put back, and in consoles and remote desktops.

**Compared with Skydive.** The owner wants DeskPilot to be as quick as OpenAI's Skydive (Mac only, December 2026). According to press reports it uses GPT-6.1 Terra in the fast lane and, above all, a live video connection, so the model watches the screen all the time. DeskPilot sends one picture per request. The same model, the fast lane and three steps per answer narrow the gap but cannot close it. The engine already contains live connections for Gemini Live, Qwen Omni and OpenAI Realtime (`src/models/exchange`), so that is the next big step for speed; each needs a key from that company.

**Looked at and left out**, so nobody has to work it out again: opening the connection early (0.06 s once per run); repairing bad tool calls on this side (5 in 1,542 requests); skipping the first picture for "open X" (the picture shows whether X is already open, and without it a second copy opens); Claude through OpenRouter's own Messages API (the marks work the same in the current one).

## 5c. Seeing, privacy and chat

- **Looking closer.** `inspect` with a point adds a second picture: the area around that point, a quarter of the screen wide and high, up to four times enlarged (`media::closer`, called from `src/models/exchange/bounded.rs`). The mouse does not move. Coordinates always refer to the full picture.
- **Password managers are grey** in the pictures for the AI, in replays and in Teach. The programs are found by name (`PRIVATE` in `shield.rs`, `Names` in `Private.cs`; keep both lists alike). Parts hidden by other windows stay as they are. It does **not** cover a password manager inside a browser, password boxes on web pages, or other private windows.
- **Chat programs.** A line break inside a text becomes Shift+Enter in Slack, Discord, WhatsApp, Teams, Telegram, Signal, Messenger, ChatGPT and Claude, as programs or web pages (`is_chat` in `src/desktop/win32.rs`). One at the very end is still Enter and sends. Other chat pages are not known.
- **Check before reporting success** is one sentence in the instructions (`HINTS` in `engine-dll/src/lib.rs`), not an extra request, so it costs no time.
- **Scoreboard:** "Per step" is the time of typed runs divided by their steps.

## 5d. Memory and the click sound (0.7.0.15 and 0.7.0.16)

**The problem.** The engine opens a new conversation with the model for each spoken request, after Pause and Resume, and when a typed task is continued. The model then saw only the last sentence. In the owner's quiz that was "Continue the same task from where you paused", so it answered "Done" and waited.

**The fix** (`src/control/owner/earlier.rs`, used in `owner/dialogue.rs`). The engine keeps the last 8 requests of the session, each with the end of the model's answer and whether it was finished. When a new conversation starts, they are added to the request. They live in memory only and are cleared when the session ends. DeskDive's own commands are unchanged; only programs that embed the engine (`meter::unified()`) get this. `pace::carries_on` recognizes "keep going", "continue", "go on" and the like and passes them on without extra wording.

**How tasks were done** (`src/learned.rs`). With each request the model is asked to end a finished task of three or more actions with one line, `HOW_TO_REPEAT:`, that names the quickest way to do it again. `Listener` removes that line while the answer is still arriving, so nobody sees or hears it. `Learned` keeps up to 60 in `learned.json` beside `gui-state.json`. The same request, or one that shares at least three words and two thirds of all of them, gets the note. "Turn on" and "turn off", "open" and "close" or "next" and "previous" never match each other, and when two notes fit equally well none is used. It costs no extra request.

- Not kept: after Stop or an error, when the model waits for the user, for a request that only corrects the one before, and anything that looks like a password or key.
- A note can be wrong. The model is told to ignore it where it does not fit, and to write a better line, which replaces it.
- A web page could try to get words into such a note. It is given to the model as a note and never replaces a confirmation, and the person can read and delete every one in Memory & Skills.
- `DESKPILOT_LEARNED` holds the file name; empty means off. `ShowWays` and `Forget` in `Skills.cs` are the window's side. If the notes turn out poor with real models, change the text in `learned::note` first.
- Skills are written by the person and always go along. These notes are written by the AI and go along only when they fit.

**Click sound.** The engine reports each successful click as `{"event":"click"}`. `Tick()` in `Voice.cs` plays a tone of 25 ms made in memory, so there is no sound file. The box `ChkClickSound` is saved as `clickSound` in `gui-state.json` and is on at first. It must stay this short: Voice Mode listens through the same loudspeakers.

## 5e. Click check and Save as Skill (0.7.0.17)

**Click check.** With a click the model also gives the label it means. `src/desktop/win32/controls.rs` reads the names and places of the front window's controls on its own thread right after each picture, so nothing waits for it (78 controls took about 30 ms). `src/desktop/aim.rs` compares the two when the click is due.

| What is found | What happens |
|---|---|
| The named control is at that point | Click |
| Another named control is there, and exactly one control has the wanted name | `report`: click and note it in the console. `stop`: no click, and the model hears what is there and where the wanted one is |
| Nothing is there, and that control is at most 40 pixels away | The same |
| Anything unclear: no list yet, no name, two controls with that name | Click as before |

- The **Clicks** box (`clickCheck` in `gui-state.json`, `DESKPILOT_CLICKCHECK` for the engine) starts at `report`. Watch the CLICK lines of real runs first. If they are right, make `stop` the default.
- A click is never moved, and this is not `uia_enabled`: that setting stays off and nothing is clicked by name.
- Chrome and Edge work a little more while something reads their control names. That is what the choice "Don't check clicks" is for.
- `aim::name` keeps the label by the exact point, because a new field in `Action::Click` would touch every test and wrapper.
- `ActionFeedback` in `feedback.rs` wraps the desktop. A new `DesktopBackend` method with a default must be passed on there, or it silently does nothing.

**Text on the screen is not an order.** `SCREEN_IS_DATA` in `dialogue.rs` goes with every request. Before, only OpenAI models were told so.

**Save as Skill** (`SaveRun` in `Teach.cs`). For a completed run. If the task is among the remembered ones, its note becomes the draft at no cost. Otherwise the AI writes the steps from up to 12 pictures of the replay, after a question, the same way as Teach. The person checks and saves the draft; `CheckSkills` refuses passwords and keys.

## 5f. Reading web pages without the browser (0.7.0.18)

The AI has a tool `read_page` with an address. `src/reader.rs` in the engine downloads the page, turns it into plain text with a list of links, and gives that back as `ResultMsg::Read`. In a test Wikipedia took 0.3 s and GitHub 1 s.

- Box **Look things up without the browser** in Quick Config: `readPages` in `gui-state.json`, `DESKPILOT_READER` for the engine, on at first. Without the variable the engine does not offer the tool.
- Every address shows in the console as a READ line (event `read`), also when the page could not be read.
- Limits: 12 seconds, 3 MB, 12,000 characters, 40 links, 5 forwards.
- It sends no cookies and no sign-in. It says that it is DeskPilotAI and does not work around a page that refuses programs; the AI then uses the browser.
- Only public addresses. The name is looked up first, every address found is checked, and the connection uses exactly those, also after a forward. This keeps a web page from sending DeskPilot to the router or to programs on this PC. Do not loosen this.
- Pages that are built by JavaScript have almost no text this way. The AI is told to use the browser for them.
- It counts as looking, not as acting (`gate::effect`), so there is no card and nothing on the desktop changes.
- No service such as Firecrawl is involved, and no key.

## 5g. Quick clicks with Gemini Decision 2 (0.7.0.19)

An option, off at first. The main model answers once with up to six steps and names the controls it cannot see yet (`{"query":"Next"}` instead of a point). `src/models/motor/quick.rs` finds each name when its turn comes, so there is no new answer of the main model between two clicks.

1. The controls of the front window come from `controls.rs` (section 5e). It waits up to 0.9 s for a fresh list, less when the window names nothing (section 5m).
2. Exactly one control has that name: click it. Nothing is sent anywhere.
3. Otherwise Google's Decision 2 chooses one from the list, at most 240 controls, within 2.5 s.
4. Unclear, refused or too late: nothing is clicked, the group of steps ends, and the main model gets a new picture.

- A plain "click Next", typed or spoken and nothing more (`named_click` in `instant.rs`), tries this first and needs no main model when it works.
- **Limits** (`judge`): confidence at least 0.8, clearness at least 1.35 of 2. When the click spends, deletes, sends or changes security, 0.95 and 1.65. A name that gives orders to an AI stops the click. Hover measured them; we have not.
- **What Google gets:** the wanted name, and the names and places of the controls. No picture, no window title, no task. `scrub` removes mail addresses and long numbers. Password managers are never listed.
- **The key** is the one of the Google Gemini service in API Keys (`gemini` in the key store, or `GEMINI_API_KEY`). Only the engine reads it. Without a key the engine says so and works as before.
- After three failed calls in a row the rest of the task goes on without the service.
- Switch: `quickClicks` in `gui-state.json`, `DESKPILOT_QUICK` for the engine. It also turns on several steps per answer. Console lines: QUICK (event `quick`).
- Cost: $0.10 per million input tokens, written to `usage-*.jsonl` as role `motor` with its price.
- This is not `uia_enabled`. That stays off; the mouse moves to the middle of the control and clicks, as always.
- Tests: `tests/quick_suite.rs` in the engine and the tests in `quick.rs`, with a small server on this PC in place of Google.

**Also fixed:** a run lost its cost whenever its steps were known, because usage rows carry no session number and the window looked for one.

## 5h. Card, Activity tab, retries and debug log (0.7.0.20)

**The card** (`Card.cs`) shows the last answer, or why a task paused, needs the person or failed, with Resume where it helps. It is part of the pill's own window, so there is still one pill window. That window is always 470 x 236; where nothing is drawn, clicks go to the window behind. Near the lower edge of the screen the card opens upwards and the pill stays where it is. It never takes the keyboard. Box **Reply card** below the prompt, `replyCard` in `gui-state.json`. `Friendly()` turns the engine's messages into something a person can act on; the exact message is always in the console.

**The tabs** at the bottom: Activity (every step in plain words, with result and time), History, and Console, which is unchanged and has everything. `outputTab` remembers the choice. A step comes from the engine as `{"event":"step"}` with `action`, `label`, `result`, `thinking_ms` and `acting_ms`; `src/steps.rs` makes the label. Typed text is only counted.

**Retries.** A request to the AI that fails because of the connection or a short outage of the service (HTTP 408, 500, 502 to 504, 520 to 529) is sent again after 0.25, 0.75, 1.5, 2.5 and 5 seconds and then every 10 seconds, for up to 5 minutes since 0.7.0.34 (section 5v). Nothing was done with the lost answer, so this is safe. Each try shows as NETWORK. Wrong key, no credit and similar errors are not repeated.

**The debug log** (`Debug.cs`, engine `src/diary.rs`): `logs\deskpilot-<date>.log` beside the program, 14 days. It has every console line plus engine states, steps, request timings, engine warnings and crashes with their place in the code. Before this, the engine's own warnings were lost, because nobody listened to them inside the window's process. **Debug Report** puts the last run, the settings that matter, possible problems and the guide into one file for any AI. Only settings on the list in `SafeSettings` are copied; the key file is never opened.

## 5i. Shift+Space (0.7.0.21)

`Toggle.cs`. The owner wanted an easier stop. It stops a running task, and otherwise starts what is typed, opens the box on the pill, or listens in Voice Mode.

- **It is not a Windows hotkey.** Those would also fire when somebody types "NEW YORK" with Shift held. `Toggle.Chord` counts only Shift and then Space with no key between them. It keeps no other keys.
- It has its own thread, and stops through `Emergency.StopByKey`, so it works when the window hangs. The listener is renewed at every run, because Windows drops slow ones silently.
- The space does not reach the program in front. The AI's own typing never counts, and during Teach the keys go through as usual.
- An old task never starts again by accident: the text in the big window counts only while that window is in front (`ToStart`).
- Box **Shift+Space starts/stops**, `shiftSpace` in `gui-state.json`, on at first. Excel uses the same keys to select a row, and some Asian keyboards to change the script.
- Tests: `ToggleTest`. It sends key presses through Windows with a mark that only the test build accepts.

## 5j. When a task is over (0.7.0.22)

The owner: "It seems like it gives me a reply, and stops doing things." The logs and replays showed three causes, all with small fast models:

1. `finish_on_success`. The model may mark an action as the last one, and the run then ended without another look. Gemini marked question 1 of a quiz. The window no longer offers the flag and ignores it (`ending::whole_tasks`). Other programs that use the engine keep it.
2. A note such as "Now let me go on" without an action counted as the final answer.
3. The model claimed that all questions were answered, but began at question 10 and scrolled past 17.

`Ending::next` decides, with these rules:

- `NEEDS_INPUT` always goes to the user. The check never argues with a refusal or a question.
- `CONTINUE_TASK` goes on as often as it likes while steps happen in between, otherwise three times.
- A typed task that ends without `TASK_COMPLETE` is asked again. One that claims to be done is checked once after five or more steps, a spoken one after two.
- The answer to the check is held back, and shown only when it did something or says something new.
- When the answer is there and only the check is left, the engine sends `checking`. The window keeps the answer card, shows Double-checking, and counts a stop at that point as done.
- A check costs one more request, about two seconds. Short tasks do not get one.

A typed task also stays a whole task after a pause. In Voice Mode the heading says LISTENING while nothing is being done. Tests: `src/ending.rs`, and `Early` in `Smoke.cs` with an AI that makes all three mistakes.

The click sound is twice as loud, and a failure to play it is logged once as `SOUND`.

## 5k. Saber sound (0.7.0.23)

The owner asked for a light saber sound with every mouse movement, and found the first, louder one too aggressive. This is the one they picked out of three softer ones: light, with a base tone of 196 Hz. `Saber.cs` makes three swings from sine waves and a little noise; no recording is used, and none should be added, because film sounds are protected.

- The engine reports `{"event":"swing"}` when a glide of 80 pixels or more begins (`travel` in `src/desktop/driver.rs`, `meter::swung`).
- It plays through `waveOut`, not `SoundPlayer`, so the click tick does not cut it off. The device is closed 600 ms after a task.
- It is silent while the microphone is open. It lasts half a second, and the engine could take it for speech and pause the task.
- Box **Lightsaber sound** (`ChkSaber`, two buttons until 0.7.0.25), `saberSound` in `gui-state.json`, on at first. Independent of the click sound.

## 5l. The click ring (0.7.0.24)

The first picture after a click shows the AI where the click landed: a thin magenta ring with a white edge and a clear middle. A model that aimed badly sees its own miss. The idea comes from Hover (`aceparam/hover`, MIT); the code is our own, in `src/desktop/mark.rs`.

- The ring is drawn into the copy for the AI, after it was made smaller (`media::marked`). It is never on the screen, in replays, in the enlarged second picture, or in the comparison of two pictures.
- Each click is marked once. Typing, scrolling, dragging and moving forget it, and so does a group of steps that ends with one of them. A picture taken before the click is not marked.
- The text of the click tool says what the ring means and not to click or mention it. It says so only while the ring is on.
- `clickRing` in `gui-state.json` (default true, no box in the window) turns it off through `DESKPILOT_RING`. Try that first if a model talks about a pink circle or clicks on it.
- Not built into online speech with a live connection (`realtime_jpeg`).
- Tests: `mark.rs`, and `Ring` in `Smoke.cs`, which looks for the ring in the pictures the AI service receives.

## 5m. After an outside review (0.7.0.25)

Another AI reviewed 0.7.0.24 and named 12 problems. All were in the code. What was changed, and where the fix differs from the one it proposed:

| Problem | Change |
|---|---|
| A stopped task was logged as completed, and "Double-checking" stayed on | `rechecking` in `Program.cs` ends with the turn, an error or a pause. Stopping while the check runs still counts as done |
| A plain "yes" to the check led to a second check | `ending.rs`: over when the claim was checked and no step followed. Not whenever it was checked: a model that finds more work and then writes a note would be cut off |
| An answer kept back during the check came out too late | `show_held` in `engine-dll/src/lib.rs` shows it when a pause or an error ends the check |
| Resume in Voice Mode asked for closing words nobody had asked for | `typed` is false for a spoken task that goes on |
| "Done before" note sent again with our own check | `Earlier::told`. After a pause it is still sent, because the model loses an interrupted turn and everything said with it (`Transcript::enter`) |
| The Windows key was ignored in a stop key of one's own | `Emergency.IsExtra` |
| Shift+Space with Shift still held | Starting waits until Shift is up, 1.5 s at most. Stopping never waits. The listener lives until the window is really closed |
| The name of an earlier click stuck to the same point | `aim::name(point, "")` for every click without a name; all names go when a session starts |
| Quick clicks waited 0.9 s in a window without names | `controls_known`. A ready but empty list is asked for once more after 250 ms, because browsers name their controls only when asked |
| A group of steps ended after a click without a visible effect | See below |
| Old click ring | Forgotten on a pause, a new request and a refused click |
| Small memory leak when Windows locks no memory for the clipboard | `paste.rs` |

**Groups of steps after a silent click** (`BlockRun::may_type` in `block.rs`). A click into a field often leaves nothing but a caret, which counts as "no visible effect". The group now goes on when Windows lists a text field at that point (`aim::text_field`), the next step only types, and the text has no line break. After that the text must be visible inside that field (`settle::written`); otherwise the group stops before Enter. All other cases stop as before, also a click that Quick clicks found by its name: only a click with a position sets `Work::field` so far. Adding that is a good next step, because `quick.rs` knows the control it chose. It needs the list of controls, so it does nothing while the Clicks box is off and Quick clicks are off too.

**Two pictures less.** The picture that ended the wait after an action is used as the next one (`adopt` in `driver.rs`), unless the engine's own drawing would be in it. Before typing, only the focus is read, not the screen (`typing_focus`). One capture takes 23 ms at 1920 x 1080 on the owner's PC.

**Why each wait ended** is now in the log, from `settle.rs`: `Waited 412 ms for the screen, because only something small changed. First change after 83 ms, at most 0.4% of it, 5 looks.` Use these lines before changing the limits in `Patience`. A limit that is too short shows the model a page that is still loading, which costs a whole step.

**Google's new API keys** are recognized by their shape (two capitals, a dot, 30 or more characters), next to the old `AIza` ones. Google does not document the form.

**Left for the next version, once there are numbers:** shorter waits, a quicker mouse, pasting shorter texts, the 1.1 s that every start of a task takes, and an enlarged picture after a doubtful click.

## 5n. Opening a program (0.7.0.26)

The owner's first task in 0.7.0.25 was "open chrome and search for the weather in miami". Chrome opened, and the task ended with NEEDS_INPUT and "Stale observation". Two faults, both older than 0.7.0.25:

1. **The wrong window.** `reconcile_foreground` in `src/control/native.rs` fixed on the first window of the program. A browser that is already open adds a second one, which is then in front, so it waited five seconds for the old one. With two old windows it gave up at once. Now any window of the started program counts when it is in front (`win32_plan::launch_windows`). One single window that stays behind is still brought forward once.
2. **The dead end.** After giving up there was no current picture, and `reject` in `owner.rs` refuses every step that does not refer to the current one. Now a picture is taken after a failed search (`work.rs`), and `submit` takes one whenever a step of the model is refused and there is none.

**Mind this:** `Work::wait` cancels the token of the whole step when its time is up. Whoever gives a part of a step a shorter deadline and wants to go on afterwards needs a child token, as `reconcile_foreground` has now.

Tests: `a_launch_accepts_a_new_window_and_never_leaves_the_model_blind` in `control_suite.rs`. By hand, with a real window: `DESKPILOT_TRY_LAUNCH="Google Chrome" cargo test --test control_suite a_real_launch -- --ignored --nocapture`. It prints the id of the new window; close it afterwards. On the owner's PC with Chrome already open: recognized after 1.4 s. The upstream tests in `verify_suite.rs` for this run on Linux only.

Still slow: programs whose window belongs to another process than their name says, such as Calculator. They wait the full five seconds, and then the model goes on with the picture.

## 5o. Bad aim, and questions that were already answered (0.7.0.27)

The owner gave the same task to two models in 0.7.0.26: open Chrome and find next week's weather in Miami.

| | DeepSeek V4.1 Flash | GPT-6.1 Terra |
|---|---|---|
| Result | Paused after six clicks without effect | Answered after 42 s |
| Clicks without effect | 13 of 24 | 1 of 3 |
| Clicks with a name | none | 2 of 3 |

DeepSeek mostly aimed too high (a field at y 0.377 was clicked six times at 0.265 to 0.28) and never said what it meant, so nothing could correct it. Terra had the table on its screen after about 19 s, went on looking for other pages, and after its answer our own check sent it to yet another site until the owner stopped it.

**Clicks**
- The tool now asks for the name with every click and lists it as required. An empty one is still accepted, and so is a click without any. Steps in a group have it too. With Quick clicks on, only the name is required: with a point it corrects the aim, without one it is looked for by itself, as `query` was before (which is still understood).
- With Quick clicks on, a click on no known control is moved to the one control with exactly the given name, if it is no further than a fifth of the screen height away (`aim::mend`, `quick::mend`, called in `work.rs`). A click on another control is not moved. Neither is one outside the front window or over an open menu (`in_front_at`), because the list knows only the front window.
- After a click without effect the model is told what it hit and the five closest controls with their centers (`aim::nearby`). This needs no name. It needs the list, so Quick clicks or the click check must be on.

**Endings**
- A request that only asks something is not checked again when the answer is a real one (`only_asks` and `says_something` in `src/ending.rs`). Words such as quiz, all, write or then rule that out.
- The check for all other tasks says that a given answer counts and no more sources are wanted. The task text says to answer as soon as the screen shows what was asked.

Tests: `quick_suite.rs` (moved, not moved over a menu, told what is close by), `aim.rs`, `ending.rs`. **Not tried with a real model:** whether DeepSeek now gives names, and whether the new texts make Terra answer sooner.

## 5p. Positions in other forms (0.7.0.28)

The owner tried `qwen/qwen4-35b-a3b` in 0.7.0.27. Eight of its nine clicks and scrolls were refused with "Invalid model response", and after three refusals in a row the task paused, three times. The one that was accepted hit a small X exactly, so its aim was fine. It had written the position as a list, `"point":[a,b]`, put `name` or the position beside `target` instead of into it, or lost a bracket (`"point":0.4,"y":0.3`).

`src/models/brain/loose.rs` now reads these forms. It is asked only after a call was refused as it is, never for a model that must give names (`Grounded`), and it gives up on anything unclear: an unknown field, two places, a list of the wrong length, or a `query` beside a position while Quick clicks are off (`issue1_gemini_suite.rs` and `models_brain_suite.rs` insist on that). The console then says `The AI wrote the place of a click in another form. Read it as ...`.

Numbers above 1 are read as thousandths of the picture for Qwen, GLM and Gemini only, which are known to point that way, and for Gemini a list is y before x (`set_model`). For all others they stay an error, because they may be pixels. **This part is from general knowledge of these models, not from a run:** the old log did not show the numbers. It does now, so look at `among_them` and the list in the WARN line when one is refused again.

Tests: `loose.rs`, and `a_place_in_another_form_is_clicked_all_the_same` in `tools.rs`. **Not tried with a real Qwen yet.**

## 5q. Clicks on a page that slides (0.7.0.29)

The owner watched two runs on a course website and said the clicks looked random. The log said nearly all of them landed, because `verified` only means that something on the screen changed. Marking every click of the first run on the last replay picture before it showed 22 good clicks and two that hit nothing. Both followed a click that opened a section. The page rested for a moment, the AI got its picture, and only then the page slid up, by 559 and 550 pixels. The AI had aimed well, at a picture that was out of date.

`src/control/follow.rs` compares the screen with the AI's picture right before each click. If a large part changed and the target is no longer there, it waits up to a second for the page to rest and looks for the target in the same column:

- found clearly: the click goes there. Equal buttons are told apart by what is around them.
- not found, or two places look alike: nothing is clicked, and the AI gets a new picture and is told why. This happens at most once in a row, so that a film on the page cannot block clicking for good.
- Later steps of a group are compared with the picture that the group was planned from (`planned_on`), not with the newest one. A name that Windows lists at that very place wins over the picture.

It finds vertical movement only. A page that starts to slide while the mouse is already on its way can still make a click miss. It is off when `settle` is off, as in most tests.

A scroll that moves nothing now tells the AI that the page has probably ended. In the second run it had scrolled down six more times at the end and was paused.

Tests: `follow.rs`, `tests/follow_suite.rs`, and `follows_a_real_page`, which is ignored and takes two replay pictures and a point from `DESKPILOT_TRY_FOLLOW`. With the pictures of the two misses it found the button both times. It has since worked with a real AI on a practice page (section 5r).

## 5r. Clicking from a numbered list (0.7.0.30)

The owner asked for clicks as good as Hover's, which picks a control by name (`click_element`). DeskPilot now sends a numbered list of the controls with each picture, and the AI may answer with a number instead of a position.

- `src/desktop/listing.rs` makes the list from the names that `controls.rs` reads anyway: at most 80 lines like `12 EXPAND (0.79,0.58)`, and it waits at most 400 ms. `uia_enabled` stays `false`: Windows is only asked for names and places. The mouse still travels and clicks.
- `src/models/brain/tools.rs` adds `item` to every click target, also inside a group. It becomes the middle of that control.
- Close, Minimize and so on in a title bar are marked as belonging to the whole window. In a trial the AI wanted to close a panel, took "Close" from the list and closed the browser window.
- `clickList` in `gui-state.json` (default true, no box in the window) turns it off through `DESKPILOT_LIST`.

Three faults had to be fixed before the list was any better than aiming by eye:

- **Chrome tells Windows late about a scroll.** Measured on a test page: often about 0.5 s, up to 2.5 s after it. The list can be older than its picture. Each control is therefore remembered by its Windows runtime id (`identity` in `controls.rs`), and `follow.rs` asks for its place again right before the click.
- **A page can start to slide while the mouse travels.** The check now runs twice: before the mouse sets out and once it has arrived.
- **A later step of a group aims at something that was not there yet.** Its place is a guess, its name is not. If exactly one control has that name now, the click goes there.

A fourth fault turned up by the way and is older: at the start of each task the engine checked who owns two files with a PowerShell that was not hidden. Windows opened a Terminal window for a moment, which took the front from the page. Both checks are hidden now (`hidden_powershell` in `credentials.rs`). The two launches in `native.rs` are unchanged: opening an address and the spare way to bring a window forward may need the front.

**Comparison, 2026-12-22.** A practice page with 8 sections (open it, the page slides after half a second, press Mark as done) that counts every click itself. Same PC, same task, Gemini 3.8 Flash, two rounds, the order swapped in the second:

| Run | Time | Clicks | Hit nothing | Wrong button | Sections done |
|---|---|---|---|---|---|
| 0.7.0.29, round 1 | 90 s | 29 | 9 | 1 | 8 of 8 |
| 0.7.0.30, round 1 | 36 s | 16 | 0 | 0 | 8 of 8 |
| 0.7.0.29, round 2 | 49 s | 21 | 4 | 1 | 8 of 8 |
| 0.7.0.30, round 2 | 33 s | 16 | 0 | 0 | 8 of 8 |

What this does not show: it is one page, built to slide like the owner's course page, one model and two runs each. The new version was improved on this page between trials; its first two trials were no better than the old version (4 and 5 clicks on nothing). Hover itself was not run. Pages that give Windows no names still depend on the AI's eye.

**If you repeat such a test,** use a full-screen window of its own and end DeskPilot as soon as another window comes to the front. One trial closed the practice window and went on in the owner's own browser until the time was up.

Tests: `listing.rs`, `tools.rs`, and three new ones in `tests/follow_suite.rs`.

## 5s. Small marks far from the click (0.7.0.31)

After 0.7.0.30 the owner ran the course website again. The log said 17 of 25 clicks landed. The replay pictures showed that six of the clicks reported as `applied_unverified` had worked: the AI had clicked the middle of a long answer, and the dot of the answer was up to 190 pixels to the left. Two places look for a change, and neither saw it: the exact comparison covers only 80 pixels to each side of the click (`motion::target_roi`), and the comparison of the whole screen is too coarse for a dot.

When a click seems to have had no effect, `mark_in_line` in `src/frame.rs` now also compares the line that was clicked, 480 pixels to each side and 22 up and down. It counts only one small, compact change of at most 64 pixels in width: a dot, a check mark, a switch. A blinking text cursor, a film, or changes all over the line do not count.

A wrong "no effect" costs more than a bad number in the summary: the AI is told that its click did nothing and may repeat it, and the rest of a group of steps is cancelled.

Tests: `frame.rs`, `tests/follow_suite.rs`, and `a_mark_in_a_real_picture`, which is ignored and takes replay pictures from `DESKPILOT_TRY_MARK`. With the pictures of the owner's run it recognized all six, and still said no effect for a click on a label that is not a button. Not tried yet in a new run with a real AI.

## 5t. Grouped steps, clicks that work elsewhere, and the end of a task (0.7.0.32)

**Grouping.** The model was told two opposite things: the description of `action_block` said to plan ahead and name a button that only appears later, the notes in `src/pace.rs` said never to include such a click. With Quick clicks on, `LONG_STEPS` now says the same as the description, asks for waits inside the group, and keeps a step that submits, sends, pays or deletes on its own. The last point matters: a click on Submit that is only named (without a place) passes `gate::destructive` and shows a confirmation card, which pauses the task after 60 seconds if nobody answers. At that time the owner had approved an exception for plain Enter only; Submit followed in 0.7.0.33 (section 5u). Clicks by place or number never see that check, as before.

**Clicks that change something elsewhere.** On a page where pressing a button loads a text further down, every click was `applied_unverified`. Six in a row paused the task with `NoProgress` although all of them had worked. Such a result also ends a group. Two more rules in `work.rs`, both only after the older checks found nothing:

- `turned`: a large part of the screen changed after the click and came to rest, such as after Next. A film does not come to rest.
- `caused` in `settle.rs`: `follow.rs` keeps a picture from before the mouse sets out and one from when it has arrived. If the screen was still between them, apart from hover effects within 120 pixels, and changed after the click, the click did it. A clock or advert that happens to change at that moment can be mistaken for an effect.

The log says `No effect` only when nothing changed. Otherwise it says `The screen changed, but not where the click was`.

**The end.** After a longer task the model is asked once whether everything is done. In a trial it took that as a new round and did all eight steps again; on a real form that could send something twice. The question in `src/ending.rs` now says that what was done counts and must not be repeated, and to look by scrolling only. The task text says that no page, section or chapter is begun that the request does not cover.

**Trials, 2026-12-22,** Gemini 3.8 Flash, practice pages that count clicks, 0.7.0.31 against 0.7.0.32:

| Page | 0.7.0.31 | 0.7.0.32 |
|---|---|---|
| Form, 3 choices and Next, 5 pages | 34 and 25 s; the AI answered 9 and 5 times | 29, 25, 27 and 33 s; it answered 5 times each |
| 8 parts that load a text elsewhere | paused after 6 clicks, both times | finished both times with the final build |
| Course page with sliding sections | 49 s | 50 s; 96 s in a later run |
| 10 questions with Submit | 68 s | 66 s |

The 96 seconds came from the AI service: the same 16 steps, 9 answers and 15 s of clicking, but about 9 s for each answer instead of 3. So the gain in speed is small and only shows on forms. The real gain is that pages with an effect far from the click no longer stop the task. The parts page is slow in both, since the model waits several seconds after each part. Earlier trials of this version also paused there or repeated the work; the table shows the final rules.

Tests: `settle.rs`, `pace.rs`, and `a_page_that_turned_counts_as_an_effect_and_a_film_does_not` in `tests/follow_suite.rs`.

## 5u. Submit without a card, and a second review (0.7.0.33)

**Submit.** On 2026-12-22 the owner approved Submit buttons without a confirmation card. `needs_card` in `src/control/gate.rs` lets a label with the word submit pass, unless the rest of it also pays, orders, sends or deletes (`MONEY`, `destructive`). `destructive` itself is unchanged, because other code uses it to recognize a click. The parts of an action are judged together, since "Submit" may stand in one and "payment" in another. A second check with its own list comes after the first, `risky_label` in `src/models/decider/local.rs`, and follows the same rule. The test harness switches that second check off (`NoopDecider`), so only a real run showed its card. Cards for buying, sending and deleting stay; the owner was told so. Submit may now be the last step of a group.

**A connection that hangs.** A request got no answer for 54 seconds, then the connection broke. Of the minute that a turn may take, 6 seconds were left for the second try, so the task paused. Of 524 answers half began within 2.1 s, 99 of 100 within 14.5 s, and the slowest after 26.7 s. `send_twice_if_silent` in `src/models/brain/transport.rs` asks once more on a new connection after 20 silent seconds and takes the answer that begins first. The first request is not cut off, so slow models keep their time. In those rare cases the service may charge for both. If both hung, the task still paused until 0.7.0.34 (section 5v). On the same afternoon uploads from the owner's PC hung in spells without DeskPilot too: 17 of 30 with blank data to OpenRouter, and 1 of 8 to a speed test. A few minutes later 16 of 16 went through. The Wi-Fi itself lost nothing (10 of 10 pings to the router). So look at the connection before looking for a fault in the engine.

**The review by another model** covered 0.7.0.32 by reading only. Each point was checked in the code, in the logs, or on a real browser:

| Point | Result |
|---|---|
| The mouse moves before the aim is checked | True. A click that is held back no longer moves the mouse, and a corrected one moves once. `follow_target`, `work.rs` |
| Windows is asked twice for the same place | True, but only on pages that slide. Fixed |
| 100 to 200 ms of pause at every click | Not so. The pause of 50 ms comes after a reading and only counts when the next question comes within it. Shortened to 10 ms anyway |
| The second look after the mouse has arrived is not needed | It is. Pages start to slide while the mouse is on its way (`a_page_that_slides_while_the_mouse_travels_is_followed_too`) |
| Gemini: `[0.2, 0.8]` is read as y, x | True. Only thousandths are read that way now. All pairs seen in real logs were thousandths or the exact middle |
| Numbers of the list as text or beside the action are refused | Not so. `numbered` in `tools.rs` reads both, with tests |
| Open tabs push the page off the list | Not so. With 20 tabs in Edge and in Chrome all 61 buttons of the page were on the list, because browsers name the page first |
| `Clicks = Stop` should refuse on similar names too | Left as it is. "Next" is part of many names, so correct clicks would be refused |
| `Clicks = Stop` should ignore a control without a name | Left as it is. A cross without a name inside a named card is common. Pictures inside a button are not in the list at all |
| Short answers are checked once more | True. "The score was 24-17." now ends the task, "Done." still does not |
| Leave early after a small change | Done for ticks and dots only: 120 ms after the mark stays, instead of 400 or 900 ms. After other small changes a page may still be loading |
| The engine needs 1.1 s to start for each task | 0.5 to 0.65 s in the logs. Not changed |
| Paste from 20 to 30 letters on | From 60 on. Shorter text gains less than half a second, and pasting uses the clipboard |
| Screen pictures are slow | About 17 ms each. Nothing to gain |

Also seen: the very first reading of a browser that has just been opened contains its bars but not its page. The next one is complete.

**Trials, 2026-12-22,** Gemini 3.8 Flash, practice quiz with 10 questions, each with a choice and then Submit:

| Version | Result |
|---|---|
| 0.7.0.32 | 63 and 60 s, the AI answered 20 times each |
| 0.7.0.33, a trial build before the last fix | 39 s, 12 answers, all right. A second run was stopped by the card of the second check, fixed since |
| 0.7.0.33, final build | 8 of 10 questions in 62 s, nothing wrong, no card, then the time limit of the trial. A form with 5 pages: 26 s, all right, after a silent connection at the start that the second request got past |

No complete quiz run with the final build: the connection hung in most of the others. To rule out the new version, both were run in turns, three times each. Of the new version's runs one had no answer at all and one had a single answer; of the old one's, one had none and the others 4 and 2. So it is not the version.

Tests: `plain_submit_needs_no_card_and_everything_else_still_does`, `a_silent_connection_is_not_waited_for`, `gemini_puts_y_first_only_in_its_own_scale`, and in `tests/follow_suite.rs` `a_click_that_is_held_back_does_not_move_the_mouse_either` and `a_tick_ends_the_wait_early`.

## 5v. Waiting out a bad connection (0.7.0.34)

Before, a task paused after four quick tries, or as soon as the minute for one answer was over, even when only the connection was stuck.

- **How long.** `respond` in `src/models/exchange/bounded.rs` sends a lost request again for five times the limit of one answer, at most 5 minutes (`patience`, `again_after` in `src/models/brain/transport.rs`). Then the task pauses as before and Resume works. An answer that was received resets the count.
- **What counts as lost.** A broken connection, an outage of the service (section 5h), and a request to which no answer *began* within its limit (`AttemptError::silent`). When an answer has begun and then takes too long, the model is slow and asking again would only cost more: that still pauses. So does an answer that breaks off after part of its text was shown.
- **Two clocks.** The owner of the session has its own limit for each answer. `BrainEvent::Waiting` is a sign of life that renews it: at half the limit, and at every new try. It does nothing else and Stop works as always, because stopping drops the whole request.
- **The picture is old by then.** The person may have gone on working in another window, and typed text goes to whatever is in front. So when an answer comes 30 s or more after the first sign of trouble, its first action on the desktop is not done. The AI gets a new picture and decides again (`picture_is_old` in `src/control/owner.rs`). That costs one more request.
- **In the window.** The pill says "Reconnecting". From the second lost answer in a row a card explains it, and it goes away by itself (`Offline` in `Card.cs`). The engine sends `{"event":"network","waiting":true}`, and `false` with "The AI service answers again after N s".
- **Cost.** A request that hung may have reached the service, which may then charge for it.
- Only connections that send one request per answer do this. The live audio connections of Voice Mode do not.

**Trials, 2026-12-22,** final build, Gemini 3.8 Flash, the practice quiz of section 5u: three of three runs completed by themselves with 10 of 10 right and no card, in 87, 91 and 116 s including the start. The quiz itself took 75, 75 and 106 s, so longer than the 39 s of the one fast run in section 5u. The clicks took as long as there (about 15 s in all), but one answer of the AI took 3.0 to 3.3 s in the middle instead of 2.0, and there were 18 to 21 requests instead of 12. In two runs it also put 13 and 14 short waits of its own into its groups, about 9 s. The old version was not run at the same hour, so this does not compare versions. The connection held in all three, so the waiting itself has not been seen with a real outage yet.

Tests: `a_connection_that_hangs_is_tried_again_and_the_task_goes_on`, `a_service_that_stays_away_is_reported_after_five_times_the_limit_of_one_answer`, `a_sign_of_life_renews_the_time_limit_and_stop_still_works`, `an_answer_after_a_long_outage_gets_a_new_picture_first`, and the window test for Shift+Space, which also stops while reconnecting.

## 6. Behavior you must not break

- **Only Stop, Shift+Space, Escape and Ctrl+Alt+Shift+Escape end a run**, besides closing the program or switching to Voice Mode. Moving or clicking the mouse must not.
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
| `learned.json` beside the exe | How tasks were done (section 5d). Private |
| `logs\` beside the exe | Debug log and debug reports (section 5h). Private |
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
| A quiz paused by itself | One lost connection to the AI service ended the task ("HTTP request failed") | It asks again for up to 5 minutes (sections 5h and 5v) |
| No Teach button on the pill | It was hidden in Voice Mode | It shows whenever nothing is running |
| Slow on websites | Models ran at their own, sometimes highest, thinking level, and got a picture of the page before it had changed | Lowest level for every model; the picture waits for the page (section 5b) |
| A run ended with "event channel" | The engine sent more than 256 messages faster than they were read | The run catches up and goes on |
| A key or mouse button could stay held after an engine error | An error skipped the normal ending | Held input is released after every kind of ending |
| History, presets and skills could be lost | If `gui-state.json` was busy at start, the window started empty and saved over it | It tries for 1.5 s, then says so and never saves over the file |
| Starting the program twice did nothing | The second copy just ended | The running window comes forward |
| The clipboard was not restored (found before release) | Windows' change counter also moves when the clipboard is closed | The text itself is compared |
| Stop sometimes restarted the program | The debug engine needed about 250 ms to stop | Release build: 18 to 55 ms in tests |

Fixed in 0.7.0.15, mostly found by checking the Linux bug list (`docs/linux-0.8.0.7-audit.md`) against this program:

| Problem | Cause | Now |
|---|---|---|
| A paused or interrupted task was forgotten | New conversation without the earlier requests | They go along (section 5d) |
| Escape while switching to Voice Mode still started listening | Only the end of the task was checked, not what ended it | Escape cancels the switch too |
| Teach: typing right after a click was not noted | Typing counted as a continuation of the field before | Each click starts anew |
| Teach: a click could turn into a drag | A mouse release without its own press was used | It is ignored |
| Teach: teaching again threw away unsaved steps | The draft was replaced | The unsaved draft opens first |
| A skill could hold a key inside a web address | Addresses were skipped | The part after `?` or `#` and `name:password@` are checked |
| A service's error message could show the key | It was printed as received | `Hide` replaces it with "[hidden key]" |
| Unreadable key list showed only "No key" | The reason was dropped | The reason is shown |

## 10. Not tested yet

- **The changes of 0.7.0.25 with a real AI model,** above all typing on after a click without a visible effect. Watch for text in a wrong place.
- **The click ring with a real AI model:** whether it corrects misses, and whether any model clicks on the ring or talks about it.
- **The check at the end with real models.** It was tested with a made-up AI. Watch whether a model repeats something that was already done, such as pressing Submit again.
- **Shift+Space:** stopping works on the owner's keyboard (log of 2026-12-22). Not confirmed: whether the box on the pill always gets the cursor when another program is in front.
- **The retry with a real dropped connection.** Tested with a small server that hangs up. Also the card and the Activity tab during a real task.
- **Quick clicks with the real service and a real AI model.** Only a stand-in for Google was used. Check how often it is right, how long it takes, and whether models use names sensibly. Watch the QUICK lines.
- **Reading pages with a real AI model:** whether models choose it for the right tasks, and not when the person wants to see the page.
- **The click check with a real AI model:** whether models give the label, how often it is right, and whether browsers feel slower.
- **Save as Skill from a replay** with a real AI model.
- **Remembered tasks with a real AI model:** whether the notes are good, whether they save steps, and whether a similar task is recognized too easily or not easily enough.
- **Pause, Resume and follow-ups with a real AI model** (0.7.0.15). Tested from speech to finished task with a simulated one. Also the click sound while Voice Mode listens through loudspeakers.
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

- Linux has its own window, pill and voice, which have never run a real task (section 14).
- What keeps API keys out of skills and remembered tasks looks for known beginnings (`KeyLook` in `Skills.cs`, the list in `src/learned.rs`). For Google it only knows `AIza`. Google now makes another kind of key, and we have not checked what those begin with.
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
7. **Ideas from the two programs called Hover** (section 12a).
8. **Linux and an all-Rust version, together** (section 14). What is left is the C# part: the window, pill, emergency stop, speech relay and history. Until then every fix in the window has to be made twice. Emergency stop needs its own Linux design; do not leave it for last.
9. Sign the program.
10. Send general engine fixes back to DeskDive.

## 12a. Hover: what is worth taking

Two open-source programs (both MIT) are called Hover. Their code was read on 2026-12-22; nothing was copied, and neither was run. **A** is `aceparam/hover` (TypeScript, Electron). **B** is `promptadvisers/hover` (Rust), read in the copy `inematds/hover`. The times are their own measurements.

| Idea | From | Worth it | Notes |
|---|---|---|---|
| A small, very fast model picks the click | B, `decision.rs`, `guard.rs` | Built in 0.7.0.19 as an option | Section 5g. Gemini Decision 2 chooses one item from a list of the window's controls in 0.15 to 0.2 s, for about $0.0002. Their whole click took 0.4 s instead of 4.7 s (five tries in a test window). Needs a Google key and the list below. The service is a preview |
| Click a button by its name | A, `drivers.ts`, `target.ts` | Most for accuracy | Reads up to 80 controls of the front window through Windows and clicks the exact middle. Needs `uia_enabled`, which the owner keeps off, so ask first. Measure how long browsers take: A gives up after 0.7 s |
| Stop a click that is next to its target | A, `checkClick` in `target.ts` | Built in 0.7.0.17 | Section 5e |
| Keep the steps of a task that worked | B, `workflow.rs`, `store.rs` | Built in 0.7.0.16 | Section 5d. B saves them after two successes |
| Mark in the next picture where the last click landed | A, `geometry.ts` | Built in 0.7.0.24 | Section 5l |
| Ask the AI at the first pause in speech | A, `agent.ts` (draft), `speech-segmenter.ts` | Good for Voice Mode | About 0.5 s per spoken request. DeskPilot already turns speech into text early, but asks the AI only at the end. A draft that is thrown away still costs money |
| Start the first of several steps while the AI still writes the rest | A, `agent.ts` | Small | Only helps with several steps per answer |
| Microphone check before Voice Mode | B, `mic-check.js` | Nice to have | Eight seconds, stays on the PC |

Already here: waiting until the page rests, short commands without the AI, the enlarged view, low thinking levels, several steps per answer, stopping a repeated useless click, taught skills. **Not wanted:** stopping when the mouse moves (A), a card before every action (A), at most 12 steps per task (B).

**Its windows** (looked at on 2026-12-22). Built in 0.7.0.20: a card with the answer at the pill, and a list of steps in plain words. Not taken: a card to approve every action, a switch between looking and acting, and a full-page voice screen. Still an idea: Quick Config, Recording and Utilities in a menu at the side. Show the owner a picture before changing that.

### Looked into and not built

| Idea | Finding (2026-12-22) |
|---|---|
| Decision 2 (now built, section 5g) | On Google's price list: $0.10 per million input tokens, no charge for output, takes pictures, up to 255 choices per question. Not in OpenRouter's list, so it needs a Google key. On the free tier Google may use the data. Without billing it allows 200 requests a minute |
| Firecrawl for reading web pages | 1,000 free credits a month, one per page. Would also read pages built by JavaScript, but needs a key and tells them every address. DeskPilot reads pages itself since 0.7.0.18 (section 5f) |
| Fish Audio Live 3 | $1.00 per hour of conversation, at most 30 minutes each. Sends everything the microphone hears to them for as long as it is on, and would replace the whole voice part |
| Hiding incognito windows | Edge says InPrivate in its window title, Chrome says nothing, neither there nor in its accessible name. It would work in one browser and look as if it worked in the other. It would also stop DeskPilot from working in such a window |
| Hiding password boxes | Browsers show dots. Their place is known only after the picture was taken |
| Searching the screen for "ignore previous instructions" | Only finds known phrases, and only in what Windows can read. The fixed sentence covers all pages |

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
- The number is in `linux/VERSION`, separate from the Windows number. 0.8.0.9 is the newest. By the owner's decision of 2026-12-22 new work goes into Windows only; Linux follows later. It has the speed work of the Windows version (Speed box, waiting for the page, several steps per answer, short commands) and remembers earlier requests and how tasks were done. It does not have the click sound, Pause, the grey area over password managers or Shift+Enter in chat programs. `linux-app/src/engine.rs` is still a copy of the DLL's session code, so change both.
- `linux/try-deskpilot.sh` is the first test for a person to run. It writes a report file to send back.
- The Linux engine is built from the same source as the Windows engine, so test both after changing shared code.

### One engine again

For 0.7.0.12 to 0.7.0.14 the Windows engine was on its own branch, `windows-0.7.0.14`, because two assistants had changed the same places. It was merged into `feature/one-program` on 2026-12-22 (commit `3816c00`). Both programs are now built from that branch, and `src/pace.rs` is shared. The old branch can stay as a record.

## 15. Picking up the work

**Where things are on the development PC**

| What | Where |
|---|---|
| Source | `%USERPROFILE%\DeskPilotAI-App` and `%USERPROFILE%\DeskDive-Source`, both on the local branch `feature/one-program`. |
| Installed program | `%LOCALAPPDATA%\DeskPilotAI` |
| Earlier installed versions | `%USERPROFILE%\DeskPilotAI-backups`, one folder per install. The oldest ones are in `%LOCALAPPDATA%\DeskPilotAI-backups` |
| Numbered builds | `DeskPilotAI-App\bin\builds\<number>` |
| Releases | The owner's Dropbox, folder `DeskPilot AI`, one folder per version |
| Work log | `PROGRESS.md` in `DeskPilotAI-App`. It is internal and left out of the source zip |

The branches are local only. The owner uploads to GitHub.

**Before you start**

1. Run `git status` and `git log` in both folders. More than one assistant has worked here, sometimes at the same time.
2. Check that no `cargo` command and no DeskPilot task is running. The owner allows closing DeskPilot for tests and installs; close it normally, so that its history is saved, and open it again afterwards.

**Releasing a build**

1. Raise the fourth number in `VERSION.txt` and add a line to `BUILDS.md`. Every build a person tests gets its own number.
2. Run the engine tests, then the window tests in both themes.
3. `BuildPreview.ps1 -Folder staged`, then update `README.md`, this file and `PROGRESS.md`, and commit both folders.
4. If you added a kind of log line, add it to `DEBUGGING.md`. Then `Package.ps1 -Out <new folder>`. It stops if something is uncommitted, if the folder exists, or if it finds a key, a private file or the user's folder name.
5. To install: close DeskPilot, back up the three program files, `gui-state.json` and `learned.json`, copy the three files, open it and check the version number and the health badge.

**The owner's standing rules**

- Never read, print, log or package API keys or the `env` file. Never package `gui-state.json` or `learned.json`.
- Keep `takeover_on_input = "hotkey_only"`, `shell_confirm = "never"`, `uia_enabled = false` and `motion_trail = true` until the owner says otherwise.
- Keep the normal Windows title bar and the existing layout.
- Keep all older versions. Publish nothing without the owner's approval.
- Doing what the person says matters more than talking back.
