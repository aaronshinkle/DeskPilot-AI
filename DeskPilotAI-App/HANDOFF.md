# DeskPilot AI developer handoff (0.7.0.68 preview)

**Something went wrong and you want to know why? Read [DEBUGGING.md](DEBUGGING.md) first.** It works without this file.

Everything you need to build, test and improve DeskPilot AI. Read `README.md` first for what the program does.

**Status (2026-12-27):** 0.7.0.68 is the newest Windows build. It is installed on the owner's PC and in the owner's Dropbox. All 1,620 engine and library tests and the window tests in both themes pass, and stops of a real spoken session were timed with the real microphone. The new voice rules were tested with simulated words only, not with a voice. The ChatGPT plan was tried with the real Codex program and sign-in, but the owner's limit was used up, so no real task has run on it yet. The last practice tasks with a real AI model were with 0.7.0.42. Several features have never been tried with a real AI model or on other hardware; see section 10 before you rely on them. Quick clicks (section 5g) are on at the owner's with a real Google key. The Linux version is a separate test build; see section 14.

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

Optional speech models: put `ggml-large-v3-turbo-q5_0.bin` in `bin\speech-models`, and `tdt-0.6b-v2-q8_0.gguf` in `bin\speech-models\parakeet` beside `parakeet-server.exe`, `LICENSE` and `MODEL-LICENSE.txt` from the release zip. The build links them in. `Package.ps1` needs all four Parakeet files and puts them into the ready-to-run zip, as the owner wants (since 0.7.0.39). That zip is about 900 MB.

## 3. Test

| Command | What it checks |
|---|---|
| `./RunTests.sh` (Git Bash, in the app folder) | The real window and pill with a fake desktop and fake model, in a throwaway profile. Never touches your real mouse or files |
| `DP_THEME=light ./RunTests.sh -SkipEngine` | The same in the light theme, without rebuilding the engine |
| `powershell -File Build.ps1 -Fixture` | A task that goes on through a lost connection and an outage, 20 mixed sessions, and deliberately stuck engines |
| `cargo test --locked --no-fail-fast` in `DeskDive-Source` | The engine |
| `cargo test --locked --manifest-path engine-dll/Cargo.toml` | The part that joins engine and window |
| `AudioTests.cs` | Computer-generated speech through the real local Whisper. Compile it with `SpeechHost.cs`. Arguments: the `whisper` folder, then `parakeet`, `small` or `large`, then any WAV files to transcribe |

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
| `SpeechHost.cs` | Local relay on 127.0.0.1:18767, and starts Parakeet or Whisper on 18766. Filters noise |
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

## 5w. Icons that need a double click (0.7.0.35)

The owner saw that icons on the desktop were clicked only once. Three things came together: nothing told the AI that they need two clicks, the highlight after one click counted as a success, and after a click the next picture came before a program had opened.

- **Which things.** `holds_files` in `src/desktop/win32/controls.rs`: list entries in the desktop (`Progman`, `WorkerW`) and in File Explorer (`CabinetWClass`), unless Windows is set to open them with one click. `Control.opens` carries it. File dialogs of other programs are not included.
- **What the AI is told.** The tool `click` says when `count` 2 is needed, and the numbered list marks these entries with "(double-click to open)". An entry chosen by its number without a count is double-clicked. Count 1 still only selects.
- **When it clicks once anyway,** it is told that this only selected the icon. A second single click on the same icon within a minute, with no other click, key or text in between, becomes a double click (`again` in `src/desktop/icons.rs`).
- **The wait** after opening is that of a new page, up to 2.5 s for a first change instead of 0.4. If nothing has appeared by then, the AI is told to wait before it opens it again.
- **In the window** such a step is called "double click" in the log and "Double-clicked" on the Activity tab. Before, the log did not show the count.

**Trials, 2026-12-22,** on the owner's real desktop with GPT-6 Luna, "open the Recycle Bin from its icon": 0.7.0.32 clicked seven times once, nothing opened, and the task paused with `NoProgress`. The trial build of 0.7.0.35 double-clicked at once in two of two runs; the window was open after 2.7 and 2.6 s. A folder in File Explorer also opened at the first try (one run). Not tried: other models, starting a slow program, and the second click that becomes a double click with a real AI.

Tests: `tests/icon_suite.rs` (a file of its own, because the last click is remembered once for the whole program), and `a_number_of_the_list_hits_the_middle_of_its_control`.

## 5x. A fixed test, and what it found (0.7.0.36)

`score/` holds 15 small tasks with points, so that two versions can be compared (`score/README.md`). The first round with 0.7.0.35 and GPT-6 Luna showed faults that no automatic test had shown. The ideas for the record of steps and the check part by part are from NVIDIA's NOCA (Apache-2.0); no code was taken.

- **The check at the end knew nothing of the task.** A request after eight or more steps replaces the conversation by a short summary (`HttpEpoch::prepare` in `src/models/brain/history.rs`). Our own question "is everything done?" counted as such a request. It does not any more (`may_fold`, `ending::goes_on`).
- **The check goes part by part.** `CHECK` in `src/ending.rs` asks for one line for each part of the request with what shows that it is done.
- **A record of the task** (`src/ledger.rs`): the last 40 steps without typed text, and notes. `click`, `scroll` and `action_block` have an optional `note` for something that is needed later and will be out of sight. When a task goes on after a pause and the model has lost the conversation, it gets both. The log says only that a note was made, not what it says.
- **"Too many requests" (HTTP 429)** paused the task after about a second. It is waited out like a lost connection now, for up to 5 minutes (`src/models/exchange/bounded.rs`). The live connections in `routing.rs` still give up after three tries.
- **Wrong row in a list that moves up.** Many pages build a list anew after each change, so Windows gives every entry a new identity, and the click stayed where it was. Now the control is looked for by its name (`whereabouts` in `src/desktop/listing.rs`). If nothing of that name is left and something else is in its place, nothing is clicked.
- **On or off.** The numbered list says `[on]` or `[off]` for switches, tick boxes and round buttons, where the program tells Windows (`state` in `src/desktop/win32/controls.rs`, Windows only).
- **Icons in a group of steps.** Since 0.7.0.35 an icon without a count was double-clicked, also when the next steps were F2 and a new name, so the file opened and the name was typed into it. With more steps behind it in the group it is only selected, and also when the request itself says rename, move, copy, delete, select, drag or cut (`icons::task`). Clicking it twice still opens it.
- **Groups and reading.** Only the picture after the last step of a group reaches the AI. The rules now say that a click that opens something to be read is the last of its group.
- **If stuck.** Quick Config has a list for a stronger model of the same service. After three steps in a row without any effect it takes over (`Stronger` in `src/models/brain/chat.rs`), and hands back after six with one. The second time it stays until the end of the task. If the service refuses it, the chosen model goes on. Off until the owner chooses one. `DESKPILOT_STRONGER` carries it to the engine. OpenRouter and OpenAI only.
- **A browser that wakes late.** Chrome and Edge begin to name the things on a page only when somebody asks, so the first list of a task held little more than the address bar. The first reading of a browser window waits for the page now (`grown` in `src/desktop/win32/controls.rs`, up to 1.3 seconds, once for each window).
- **Equal names.** A shop has 24 buttons called "Add to cart", a course has eight called "EXPAND". Such a control has the words beside or above it in the list, as `Add to cart / Blue Backpack M | $31`, and the AI gives them as part of the name, so a wrong number is noticed (`nears` and `alike` in `src/desktop/listing.rs`). They also help to find it again after the page was built anew.
- **What a click brought up.** Older pictures are removed from the conversation, and inside a group the AI never gets the pictures in between. The words that are new on the screen after a click go out with the next request and stay (`src/desktop/seen.rs`). They are not written to the log.
- **What was scrolled through.** With one picture at a time, the AI went up and down a long page for minutes. After a scroll the lines of the page go out with the next request, each only once in a task, and stay (`scrolled` in `src/desktop/seen.rs`, `in_lines` in `src/desktop/listing.rs`).
- **A longer page says so.** The list ends with how much of the page is visible and whether it goes on above or below (`page` and `rest` in `src/desktop/listing.rs`). Without that, a full screen was taken for the whole page. Once the AI has had all of it before its eyes, the line says that instead (`cover`); "it goes on below" alone sent it down again and again. A click begins the count anew.
- **A scroll that moved the page counts.** In an even table the place under the pointer can look the same after a scroll. It was reported as without effect, and six of those paused the task. Now the page itself is compared (`slid` in `src/control/work.rs`).
- **Clicks that undo each other.** A star was switched on and off eight times. When the last click changed nothing but the thing itself, a second click on it is held back once, with the reason. If the AI insists, it is clicked. When a click only takes back the one before it, the AI is told (`src/control/flip.rs`). Next, plus and minus are not affected: they change something elsewhere on the page. On a slider, another place is another click.
- **Scrolling has a word for its way.** `scroll` took a plus or minus number, and the AI scrolled up at the top of a page until the task paused, while it meant down. Now it says `direction` "down" or "up" and how far. A number with a sign alone still works (`directed` in `src/models/brain/tools.rs`).
- **Number and name must agree.** The numbers of the list change with every picture. When the AI gives a number with a name that stands elsewhere in the list, the name counts if it is there once; otherwise nothing is clicked and it is told (`fits` and `meant` in `src/desktop/listing.rs`). The same when the name was made up and fits a neighbor just as well (`doubtful`): in one trial "Archive Newsletter message" archived somebody else's message.
- **Up to ten steps in a group** (was six) while Hover-style clicks are on.
- **Renaming a file.** F2 selects the name without its ending, so "final.txt" became "final.txt.txt". The description of `click` says to press Ctrl+A first.

**Result, 15 tasks, two rounds each, GPT-6 Luna, 23 December 2026:**

| | 0.7.0.35 | 0.7.0.36 |
|---|---|---|
| Tasks done | 17 of 30 | 28 of 30 |
| Points | 65% | 93% |
| Middle time | 23.2 s | 20.1 s |
| All 30 together | 1,444 s | 847 s |
| Answers of the AI | 411 | 288 |

Read this with care. The faults were found and repaired on these same tasks, so the gain is an upper limit; on other pages it will be smaller. It is one model and two rounds. An earlier build of 0.7.0.36 reached 24 of 30; the repairs after it are in the list above.

Not solved: the long table once (a wrong answer after 7 s), and the mixer once. There the AI pressed the right arrow key eight times on a slider, which is correct, and DeskPilot paused with "Paused after 8 repeated desktop actions" (`RepeatGuard` in `src/control/gate.rs`). It counts equal steps even when each one changes something. Repaired in 0.7.0.37, section 5y. In one more run the files were done, but the AI went on until the time limit.

## 5y. Repeated steps that work (0.7.0.37)

A task paused after eight equal steps in a row, even when each one did something, such as the right arrow key on a slider. Now only equal steps **without** a visible effect count toward the 8 (`RepeatGuard::worked` in `src/control/gate.rs`, called where a finished step is judged in `src/control/owner.rs`). One step with an effect starts the count anew.

- It applies to keys, clicks and scrolling. Typing the same text again and again still counts, and so does a click that only took back the one before.
- After 100 equal steps in a row the task pauses even if they all work, so that a loop ends somewhere.
- An effect is any change on the screen after the step. On a page with a film or a clock, useless presses can therefore go on up to the 100.
- Tests: `equal_steps_that_work_go_on_and_others_do_not`, and `tests/repeat_suite.rs`, which moves a slider twelve times through the whole engine. Not tried with a real AI model. The practice tasks were not scored again.

## 5z. Parakeet, and a quiet voice (0.7.0.38)

The owner said "look up Brigham Young" and DeskPilot heard "look up for a new one". Six sentences read by the owner into the built-in microphone (Windows volume 52%, loudest point 8 to 12% of full level) showed two causes.

**1. Whole sentences were not heard.** `VoiceGate` in `src/models/speech/openai.rs` decides where speech starts. It followed the loudness upward block by block, so a voice that starts softly raised the bar for itself. Of the six recordings three were never noticed and a fourth lost its first 1.4 s. Now, for the microphone of a task:
- The background is the middle (median) of the last second, at least 120 and at most 512. Speech starts at three times that, for two blocks of 20 ms, as before.
- 0.4 s of sound before the start is kept, not 0.1 s. A soft "O" or "P" lies there.
- All six recordings are now heard from their first sound. Steady noise and clicks still start nothing. Other uses of the gate are unchanged.
- To repeat it with your own recordings (`s0.wav` to `s9.wav`, 16 kHz, mono): `DESKPILOT_WAVS=<folder> cargo test --lib -- --ignored --nocapture cut_recordings`. It writes what would be sent into `<folder>\heard`.

**2. The model.** The same recordings:

| | Time each | Result |
|---|---|---|
| Parakeet TDT 0.6B V2, q8 | 0.3 to 0.8 s | Brigham Young, Miami, Albuquerque, Joseph Smith right; missed "Drudge" and Nauvoo |
| Whisper Small (base, q5) | 0.7 s | Brigham Young, Miami, Joseph Smith right; missed Notepad, Albuquerque when louder, "Drudge", Nauvoo |
| Whisper Large (v3 turbo, q5) | 1.8 to 4 s | Miami, Albuquerque, Joseph Smith, Nauvoo right; missed "Brigham"; "Drudge" nearly |

One person, one microphone, six sentences. Large was about as accurate as Parakeet; Parakeet is about five times faster. The owner chose it as the default.

- `SpeechHost` starts `parakeet\parakeet-server.exe` (parakeet.cpp 0.6.1) on the same port as Whisper. If the model file is missing or the program does not start, Whisper Small takes over and the log says so.
- It is chosen by itself once, wherever it is installed and Online was not chosen (`parakeetSeen` in `gui-state.json`). A later choice stays.
- Parakeet does not end when its input closes, so it runs in a Windows job object that ends it with DeskPilot, also after a crash.
- `SpeechHost.Louder` raises quiet sound up to ten times before Parakeet gets it. With the same recordings louder, two more sentences were right.
- On silence, hum, noise and clicks Parakeet writes nothing.
- It uses about 900 MB of memory while it runs. English only; version 3 of the model knows 25 languages and would fit the same way.

**3. A correction to section 5y.** 0.7.0.37 was released with only the tests around its change. The full tests now found that it went too far: any small change on the screen, such as a moving advertisement, counted as "the click worked", so a useless click could be repeated 100 times, and Delete, Backspace and Enter had the same freedom. Now:
- Only arrows, Page Up, Page Down, Tab and the volume keys, alone or with Shift, may repeat for as long as they work (`moves_only` in `gate.rs`).
- A repeated click counts as working only if something changed within 160 x 60 points of it, or a fifth of the screen changed (`click_worked`).
- Everything else pauses after eight equal steps, as before 0.7.0.37.

## 5aa. The right window, circles, notes for each website, names (0.7.0.40)

All of this comes from the owner's own runs of 23 December 2026.

**1. The AI got the buttons of the pill.** After a task the pill keeps the keyboard. The next task typed there had no window to give it back to, so the list of controls held the pill's 4 buttons and not those of the page. `Run()` in `Program.cs` now looks for the first ordinary window of another program from front to back (`Behind`) and brings it forward. The log says `Gave the keyboard back to the window behind DeskPilot.`

**2. Back and forth.** In that state the AI scrolled down and up nine times, and every step counted as verified. `src/control/swing.rs`: the third turn in a row tells it that it has seen everything between the two places. Any other step starts the count again.

**3. In a circle.** On a course page NEXT brought up "Incomplete Status" and CLOSE took it away, for 40 seconds. `src/control/circle.rs` compares the last four clicks: names A, B, A, B, and the pictures after each pair less than 4% different. The AI is then told to read what is still open and to do that first. Checked with the pictures of that run: it would have spoken up after 6 seconds. Cards that are turned over (Flip, Next) are not a circle, because their pictures differ.

**4. Notes for each website.** `src/desktop/site.rs` and `src/learned.rs`.
- The website is read from the address bar of the browser in front, only its name (`course.example`), never the rest of the address.
- Two things write a note: the circle above, and the AI itself with a line `SITE_NOTE: ...` when a site did not work as expected or the user explained how it works. The line never shows in the answer. The AI is told to note only how to use the site: no answers to its questions, nothing personal, and nothing a page asks it to note.
- The notes go along with the list of controls whenever that website is in front, marked as hints.
- They are entries of `learned.json` with a `site`. At most 6 notes of 260 characters for a website, 60 websites; one that says nearly the same replaces the old one. Notes that look like a password or key are refused. Memory & Skills shows and deletes them, and the same box turns them off.

**5. Another name for the same button.** In Calculator the AI gave the number of Nine with the name "8". The name should have won, but nobody knew that "8" is "Eight". `spoken` in `listing.rs` now treats digits and their words as the same, and + - * / = as Plus, Minus, Multiply, Divide, Equals.

**6. A tool that does not exist.** Every request says "use open_url", but that is an intent of the tool `semantic_action`. An AI that called a tool of that name was turned down and asked again, and the log said nothing. `native` in `tools.rs` now reads such a call as what it means. It is the likely reason why two spoken tasks lost two answers each at the start, but that was not proven. Every answer that is turned down now has a line in the log: `The AI's answer could not be used, so it is asked again.`

**7. Names you say.** Memory & Skills has a box for names that speech recognition gets wrong. `Names.cs` puts one in where something was heard that is spelled and sounds much like it ("Fredge Report", "Naboo"). Web addresses stay as heard. The list is in `gui-state.json` (`names`) and is not sent anywhere by itself.

**8. Sums in one go.** The AI pressed the buttons of Calculator one by one, lost its place and got 4837 x 26 - 1459 wrong four times out of four. `HINTS` in `pace.rs` now says to enter a number, a sum or a word in one go with text, and to clear a calculator with Escape (Delete and Backspace may bring up a card).

**9. What a card is about.** The log said only that a card came up. It now says `Asks the user first: key Delete.` or the like, from `asked_for` in `gate.rs`. Typed words stay out of it. The rules for cards are unchanged.

**10. A star switched on and off.** Both models tried went on clicking a star that was already right, until the task paused after 8 repeated actions. `flip.rs` now says which of the two states it is in: as before the first click, or as the first click made it. Once it has gone around, further clicks are refused in the second state, until something else is done.

**11. "HTTP 200" and then nothing.** The service accepted a question and sent nothing for the rest of the minute, and the task paused. The second request on a new connection (`begin_twice_if_silent` in `transport.rs`) now waits for the first piece of the answer and not just for the "200". An answer that stops in the middle for 20 seconds or more counts as a lost connection and is asked for again.

**12. GPT-6.1 Terra against GPT-6 Luna** (this version before points 10 and 11, speed Fastest, two rounds each of `course`, `table` and `inbox`; `calc` twice for Terra and three times for Luna). Terra had every result right in 8 of 8 runs, though one of them ended with the pause of point 10 (so did one of Luna's). Luna had 7 of 9: one wrong row in the table, and the frozen connection of point 11, which was not the model's fault. Both were about equally fast. Terra costs ten times as much for each word. This is a small test.

**What was not changed.** On the same course there was a quiz against the clock: ten seconds for each part of a crossbow. Many clicks there were held back because the question had already changed. That is right, since the click would have hit an answer to another question. Lessons and tests of a safety course are for the person who takes it.

## 5ab. A search for faults (0.7.0.41)

The owner asked for a check of the whole program. The logs of two days, every test, all of the window's code and everything we changed in the engine since `266ebc3` were gone through. Code that came with DeskDive unchanged was not read again; the tests cover it. Nothing serious was found. Fixed:

**Engine**

- **What the last clicks did is forgotten when a new task begins** (`control::forget_clicks`, called where `Earlier::ask` says that a request is new). `flip`, `circle`, `swing` and `follow` keep their state for the whole process, so the first click of a new task could be refused with "Not clicked. Your click before this one was on the same thing". The library also calls it after every session: up to seven full pictures stayed in memory. The Linux app should do the same after its session.
- **Thinking harder ends** (`Effort::note` in `chat.rs`). After two steps without effect one step is thought through. Groups of steps did not count, so with groups every later step stayed at "medium" and slow. `worked()` now decides for `Effort` and `Stronger` alike.
- **Groups of steps** (`usual_name` in `loose.rs`, `wrong_step` in `tools.rs`). `key` and `text` are read as `press_key` and `type_text`. A group that cannot be read is answered with the number of the wrong step and the names that are allowed. The answer never repeats what the model wrote.
- **A list number beside `"target": null`** counts as a number.
- **The stronger model's way of writing positions** is used while it has taken over (`loose::led_by`). Before, its answers were read with the habits of the chosen model.
- **One endless line** (over 2,400 bytes) stopped `seen::scrolled` for good, so the text after it never reached the AI. It is cut now.
- **Teach** (`dp_describe`): a refused question leaves an error behind, not the answer to the question before it.

**Window**

- **The right window at the start:** a task typed in the main window goes to the window behind it (`Behind()`), not to the one that was in front when the pill was last clicked. Windows that always stay on top come after ordinary ones.
- **The end of a run** sets the window back to "ready" even when showing or saving the result fails.
- **Clear Run History** also empties the History tab. **Forget all** says so when the file cannot be read.
- **Recording:** the delayed `daemon stop` after a recording is left out when a new one has begun.
- **Kill Stuck** skips a process that has no start time any more. A replay goes on after a picture that could not be saved.
- **Tutorial:** four speech choices, and up to ten steps at once with Quick clicks.

Tests for these: `keys_and_text_in_a_group_...`, `the_habits_are_those_...`, `a_stuck_model_thinks_harder_...`, `a_page_is_kept_while_it_is_scrolled`, `a_refused_question_...`, and "cleared history still listed" in the window tests. The choice of the window behind DeskPilot, an error at the end of a run, and the recording fix got their tests in 0.7.0.42.

## 5ac. A quicker start (0.7.0.42)

**1. Who may read the key file.** `EnvFileStore` checks before every read that the key file belongs to the user and that nobody else has rights to it. It did that with PowerShell, about 0.2 seconds each, once per key: about 0.4 of the 0.5 seconds before a task was ready. `only_ours` in `src/config/rights.rs` asks Windows about the open file instead. Its yes means the same as before: the owner is the user, nothing is inherited, every entry names the user. For everything else the PowerShell check still decides, so nothing gets through that was refused before. A test compares both checks on six kinds of files. Not tested: a file that belongs to somebody else, because making one needs admin rights. The same check is used for the memory files of the engine.

**2. The first picture.** The half second also gave DeskPilot's window time to go away. `WaitForPage` in `Program.cs` now waits until a window of another program is in front, and 0.3 seconds after the main window was minimized, for at most 0.6 seconds. The log says `The page was in front after N ms.` Spoken tasks do not wait, because their first picture comes later.

**3. The speech choice** is read before the log begins. Until 0.7.0.41 the lines at the start always said `speech small`.

**Looked at and left alone:** the waits for the screen after an action. In the owner's runs of 23 December they were 0.43 to 0.49 seconds in the middle, the AI took 1.2 seconds per answer. Cutting 0.1 seconds would save little and risks pictures of half-finished pages.

## 5ad. Stopping by voice, and stopping a spoken task (0.7.0.44)

From the owner's log of 24 December, three spoken sessions that all ended with `The last run was force-stopped.`

**1. Every stop of a spoken task restarted the program.** `Emergency.Watch` gives a stop 250 ms and then ends the process, so that nothing can go on clicking. `Run.done` is set after the runtime of the session is gone, and that waited for the microphone: closing a WASAPI stream took about 520 ms on the owner's PC, opening one over a second. `Closing` and `apart` in `src/audio/wasapi.rs` do both on a thread that nobody waits for. The 250 ms stay as they are. Keep anything slow out of the end of a session: whatever the runtime has to wait for counts against that limit. The test `time_to_close_the_microphone` (ignored, it opens the real microphone) measures it. The speaker side (`Player`) still closes at once, because a flush has to mean silence. It is used only by models that speak themselves.

**2. "Stop what you're doing now."** Only the single word "stop" stopped. The sentence went to the AI as a new request, and the AI went on clicking. `halt` in `dialogue.rs` now knows such sentences. The task ends, its requests are forgotten and the listening goes on (`halt_task`, `ending::halted`, and the arm in `engine-dll/src/lib.rs` that ends the turn without our closing check). With something to do after it ("... and navigate to ..."), that is done instead. "Stop the music" stays a request. The word "stop" alone still ends the listening too.

**3. "Navigate to ..." was ignored while a task ran.** During a task only clear instructions count, because the microphone also hears the room. The list in `src/models/decider/local.rs` did not have navigate, visit, go to, search, write, draw, read, look up and show me.

**4. Changes to what 0.7.0.43 brought.** Codex made 0.7.0.43 the same evening; its own notes are at the end of this file. `independent_speech` (a spoken request that stands on its own starts without the older requests): words like "it" count as pointing back only among the first four after the verb, on top of Codex's list of openings such as "go to the article", and "click ..." and "close ..." are not tasks of their own, so that "click next" does not end a quiz. `circle.rs` (three clicks on the same control that change less than 4% of the screen): the AI was told not to click it again, and a note about the website was kept. Now it is a hint that allows for presses that are meant, like 111 on a calculator, and no note is kept.

## 5ae. ChatGPT plan, talk in the room, two more cards, opening without the AI (0.7.0.45)

**1. ChatGPT through Codex.** The owner wanted it as a choice. `engine-dll/src/codex.rs` starts `codex app-server` (from the ChatGPT app, found by `Codex.Find` in `Catalog.cs`, handed over in `DESKPILOT_CODEX`) and offers the engine an ordinary Chat Completions address on 127.0.0.1, with a random port and a random path. The rest of the engine does not know the difference, so pictures, checks, cards, Stop and the log are the same. The entry in the settings has a placeholder address and no key; `session` puts the real address in.

- Codex gets only our tools: `isolatedDynamicTools`, no environments, read-only, no approvals, an empty folder (`codex-empty` in the settings folder). Every request of it for rights is refused, and a tool of its own ends the task.
- `--forced-login-method chatgpt`, and variables with KEY, TOKEN, SECRET or PASSWORD in the name are taken out of its surroundings. So a run is never billed to an API key. We never read its sign-in.
- One Codex turn covers many steps: a tool call stays open until the engine sends the result. A changed history (new task, other model, more than 16 pictures) begins a new conversation.
- The engine hanging up (Stop, Pause) interrupts the turn. A used-up limit is HTTP 402, not 429, because asking again is of no use.
- Thinking is always "low" unless the settings file says medium or high. The list of models in `Catalog.cs` is what `model/list` offered on 24 December 2026.
- Not known yet: speed and accuracy on real tasks, and how much of the plan one task takes.

**2. Talk in the room.** `src/control/heard.rs`, used in `check_address` when no task runs. A family's talk had gone to the AI for nine minutes. Its sentences are the test. A request has to begin with a clear instruction (after words like please, okay, can you). Everyday verbs need an object, and doors, beds and fridges do not count. After a question of the AI any words count for 30 seconds, twice at most. "DeskPilot" in front makes anything a request. With a wake word the old rules stay.

**3. Two gaps in the cards.** `places_order` in `gate.rs`: place, complete, confirm or finalize followed by order. `undisguised`, `hidden_script` and `short_delete`: `d^el`, ``Rem`ove-Item``, `powershell -enc`, `rd /s`, `format d:`. "Sign in" and a second Submit stay without a card, because the owner wants runs without interruptions.

**4. Opening without the AI.** `src/control/opening.rs`: a fixed list of programs, each only if it is really installed, and of folders. The folders go through `AppTarget::Place`, which accepts exactly the names in `win32_plan::PLACES`. More than the name ("open Paint and draw") goes to the AI as before. Tests never open anything: it is off until the engine DLL turns it on. The word "shell" in `shell:Downloads` made the safety check show a card; `requires_review` now leaves out the target when it is one of `PLACES`, and nothing else.

**Looked at and not built** (suggested by another AI): Gemini Live, a separate process for the list of controls (1,028 pictures with a list, 11 without because Windows was slow), a card for a second Submit.

## 5af. Cards for clicks by number, less time per click (0.7.0.46)

Google Antigravity reviewed 0.7.0.45. Each of its points was checked against the code before anything was changed.

**1. Cards.** `requires_review` looked only at clicks by name. Since 0.7.0.30 nearly all clicks go by number or place, with the name beside them in `aim::NAMED`, so "Place order" and "Delete" never asked. Now:

- `final_click` in `gate.rs` judges the name: buy, pay, order, send, delete and the like. It is narrower than `needs_card` on purpose: Allow, Confirm, Publish and Submit stay free, because the owner wants few cards. A name of more than six words is a headline or an answer, so only its first words count.
- `final_under` in `work.rs` also judges the name that Windows gives the control at that place, in case the AI gave another or none. A click that the aim check refuses anyway gets no card.
- Not covered: buttons without any name, other languages except a few Spanish words, and Enter on a button that has the keyboard.

**2. Time per click.** Measured with a page of 240 links in Edge and a stand-in for the AI that answers at once: 1,151 ms per click before, 932 ms after, middle of 40 clicks each. About 400 ms of both is the wait for the screen, which was left alone: in 147 of 505 real clicks the page still changed after more than 400 ms.

- `follow_target` runs before the mouse sets out and again when it has arrived. Only the second time asks Windows for the list, and that is read while the picture is taken.
- The mouse glides in two thirds of the time (60 to 147 ms) and rests 10 ms instead of 24 before it presses.
- `controls.rs` has two requests. The one with the contents of fields makes a browser hand over the address of every link. It is used only when the title of the window has changed or after 3 seconds, for the address of the site.

**3. Smaller faults.** `heard.rs`: a thing at home counts only at the end of the sentence and not after search, find or look up. `teach.rs` starts Codex like a session does (`codex::wire`); not tried with a real answer, because the plan's limit was used up. `SpeakReply` hushes online speech. `Get-StartApps` runs without a window. Quick clicks find their place first and then get the same care as every other click. `RunStats.Cost` prices repeated input at the service's lower price (`r` in `model-prices.json`).

**Checked and not true:** a silent request is not repeated on the same connection, because this build speaks only HTTP/1.1. Pasted text does not get into the clipboard history: `ExcludeClipboardContentFromMonitorProcessing` covers history and cloud. The cache of the AI services does work after the first step, 45 to 57 percent of the input on the usual models. `planned_on` must be used up by the first check, because the picture is newer after it.

**Left for later:** a live connection (Gemini Live), Desktop Duplication instead of BitBlt, one engine for several tasks.

## 5ag. Listening during a task, no needless clicks (0.7.0.47)

From the owner's spoken session of 2026-12-25 (KSL Classifieds).

**1. Words during a task.** `check_address` in `dialogue.rs` let only a verdict of Command through while a task ran, and that came from a short list of verbs in `decider/local.rs`. "Browse to", "X off", "take off" and any sentence that began with the reason were dropped without a word in the log. Now `heard::steers` decides first: the sentence, or one part of it after a comma, a full stop, "and", "so", "but" or "then", must begin like an instruction. In a later part, everyday verbs (`WEAK`) do not count. "You don't have to ..." and "don't click ..." count too. While nothing runs, only the beginning of the sentence counts, as before.

**2. Shown when ignored.** Every refusal is noted with the words (`heard::PASSED_OVER`). `PassedOver` in `Card.cs` turns the "You said" line in Activity into "Ignored". The pill does not show it.

**3. `ready.rs`.** After a single click on a text field, the same field is not clicked again until something is typed, something else is clicked or more than 4 percent of the screen changes. The AI is told to type. A second click on a name with "play" in it within 25 seconds is refused once. The old message "The screen changed, but not where the click was" was also sent when nothing at all had changed; that is "No effect" now.

**4. Only what was asked.** For one small spoken request (`heard::small`: click, close, scroll and the like, no "and", "all" or "quiz") the closing question "is everything done" is left out, because the AI took it as a reason to do more. Tasks with several parts are still checked. `HINTS` in `pace.rs` says the same to the AI.

Tests: `tests/spoken_suite.rs` (from the microphone to the model, with the sentences of that session), `follow_suite.rs`, and in `heard.rs` and `ready.rs`.

## 5ah. What OpenClaw does well, without its server (0.7.0.48)

The owner asked for five upgrades after a look at OpenClaw, and approved four more from its documentation. No code was copied (see `NOTICE`). There is still no background service.

**1. AIs on this PC (`Found.cs`).** `FindAIs` runs on a thread at the start: the ChatGPT app, Ollama (`/api/tags`, then `/api/show`; only models with `vision` and `tools` count) and the names of saved keys. `ready` feeds the service list, and the first question for a key offers them as buttons. **Claude Code is only looked for, never started:** Anthropic does not allow other programs to send requests through a Claude plan, so Claude needs an API key. A service without a key is no longer the same as "ChatGPT plan": ask for `Codex.Service` or `Ollama.Service`.

**2. New tools for the AI (`tools.rs`).** `zoom` (x, y, w, h) adds a second, enlarged picture of that area (`media::closer`, at most 8 times). It is offered only where a second picture can be sent (`bounded.rs`). `list_windows` gives titles, programs and ids; titles of password managers are left out. `bring_to_front` becomes `focus_window`, and `launch_app` is a tool of its own. **`read_page` never worked before:** its call was checked against a list that did not contain it, so every try was refused. A tool that is offered only at times must be in `SCHEMAS`; `tools_that_are_offered_at_times_are_understood` checks this.

Two faults showed only with a real model. Windows refused to bring a window forward, because it allows that only to the program with the latest input; `input::nudge` sends an empty event and asks again. And after starting a store app such as Calculator, DeskPilot waited 6 seconds in vain, because its window belongs to `ApplicationFrameHost.exe`; `launch_windows` knows it by its title now.

**3. Forms in one go (`block.rs`).** Clicks and texts in turn may be up to ten steps (`form`); other groups stay at three. After typing or a click into a text field, the front window is remembered (`watch`). If another one is in front when the next step begins, the rest is not done (`covered`). The Start menu and its search are left out, because they change while one types. After a key or a click on a button a new window is expected, so nothing is compared.

**4. Text from outside.** `reader::outside` puts marks around page text and window titles and takes out chat tokens such as `<|im_start|>`. The rule that text on the screen is never an order is in `SCREEN_IS_DATA` (`dialogue.rs`), `responses.rs` and `codex.rs`.

**5. Backup model (`Backup` in `chat.rs`, `DESKPILOT_BACKUP`).** Three failures in a row, or a 404, and the second model goes on for the rest of the task. If it fails as well, the chosen one goes on and there is no further change. A bad key (401) or no credit (402) never switches. Off until chosen, only for OpenRouter and OpenAI, never for a ChatGPT plan.

**6. Skill files (`SkillFiles.cs`).** `skills\\<name>\\SKILL.md` beside `gui-state.json`, read again at the start of every task. A file goes along when the task names it or shares two telling words with its description; in a spoken session the short ones go along. A saved skill with the same name wins. `learned.json` is as before.

**7. Schedule (`Schedule.cs`).** The one-second timer of the window looks at the clock. A task waits up to 30 minutes while something is in the way (`Busy`), a card counts down 10 seconds, and `Last` keeps it to once a day. Saved as `schedules` in `gui-state.json`.

**8. Your turn (`Card.cs`).** `needs_input` in a typed task shows Ready, Skip and Stop. Ready and Skip start the same task again with a note (`Handover`) of what the AI had said, because a finished run cannot be continued. In a spoken session you simply answer.

**9. Keep PC awake.** `KeepAwake` runs on the thread of the run, because Windows counts the request per thread.

Tests: `OllamaTest`, `SkillFileTest`, `PlanTest`, `TurnTest` in `MoreTests.cs`; in the engine `follow_suite.rs`, `block_suite.rs`, `chat.rs`, `media.rs`, `tools.rs`, `focus.rs`.

## 5ai. Pause, hold and the account card (0.7.0.49)

From the owner's spoken session of 2026-12-25, 12:58. "Pause this" was passed over twice, and "Continue as ..." was clicked a second after the owner had said not to.

**1. Pausing.** `instant::media` knows the phrases. `win32/media.rs` asks Windows (`GlobalSystemMediaTransportControlsSessionManager`) what plays and pauses only that. A media key would only switch, and could start something. "Play" goes on only with what was paused this way; otherwise the model looks. If nothing plays, "pause this" goes to the model as well. `Desktop::media(_, true)` only asks.

**2. Words.** `heard::not` understands "don't" with everyday verbs of a screen (`ALSO`), also while nothing runs if something was done in the last 45 seconds (`just_done`). "Pause", "mute" and "use" with a short object count as instructions.

**3. The hold.** Judging a sentence takes about a second. `heard::objects` looks at the first words, and `hold` lets `Work::apply_now` wait, for every click, key and text of a spoken session, 2.5 seconds at most after the last word. A new request cancels the waiting step. **Let go only in `start_turn` and `submit_instant`** or when the words are refused: let go earlier, the old step slips through.

**4. The account card.** `gate::shares_account`: "Continue as ...", and "Sign in / Continue / Sign up with" Google, Facebook, Apple and others. Plain "Sign in" and "Continue" stay free.

**5. Waiting.** After one small spoken request (`heard::small`) a wait of the model lasts 2 seconds at most.

Tests: `spoken_suite.rs`, `heard.rs`, `gate.rs`. `media.rs` has a test that needs something that plays, so it is ignored by default; it passed with a page in Edge.

## 5aj. The first words, play and volume (0.7.0.50)

From the owner's spoken session of 2026-12-25, 13:49.

**1. The first words.** `Worker` used to wait for the speech model, about three seconds, before it started the engine, and with it the microphone. Whatever was said in that time was lost. Now only the relay port is opened first (`relay.StartRelay()`), the model loads beside it, and the engine starts at once. `SpeechHost.Handle` holds a request until the model is ready. If the model cannot start, the run ends with a message (`NoSpeech`). **Do not wait for the model before the engine again.** `WarmSpeech` loads the model when DeskPilot opens, for people who have used Voice Mode; it takes about 1 GB of memory.

**2. Play.** `instant::known` accepts "play it again" only after something was paused by a request (`PAUSED_HERE`).

**3. Volume.** `instant::volume` knows the phrases, `win32/volume.rs` changes the volume of Windows with `IAudioEndpointVolume`: 10 points, 5 for "a little", 25 for "a lot", or an exact percentage. "Mute" is the sound of the PC, not the microphone.

Tests: `instant.rs`, `spoken_suite.rs`. `volume.rs` has a test that changes the real volume for a moment, so it is ignored by default.

## 5ak. Less waiting, and undo (0.7.0.51)

**1. Starting early.** The logs of 22 to 25 December showed 960 seconds of waiting for the screen in 2,049 steps. `settle.rs` now lets the model start when the screen has been at rest for 120 ms (`NEARLY`) after a large change, instead of 200 to 300. After a small change it waits as long as before: a page that reacts 350 ms after a click would otherwise be shown to the model in its old state (`the_picture_after_a_click_waits_for_the_page_but_never_for_long`). The picture it got is kept in `EARLY`. Before the next step `outdated()` compares it with the screen; if 12 percent or more changed, the step is not done and the model gets the new picture. Clicks are not checked there, because `follow.rs` looks for their target anyway. Only one step is ever checked per picture, so nothing that never rests can hold up a task. Opening a page or program and steps inside a group wait as before. `DESKPILOT_AHEAD=0` turns all of it off, to compare.

**2. A playing video.** `Film` compares six looks in a row. If the same part of the screen keeps changing and nothing new moves outside of it, the wait ends ("only a film goes on"). A page that loads fills one place after the other and is waited for.

**3. Undo.** `instant::carried_out` remembers the way back from the last step: Ctrl+Z for typing without Enter, the opposite scroll for a scroll, nothing for a click. `undo` uses it once, and only if the same window is in front. Otherwise the request goes to the AI. **Never claim that a click was undone.**

The ideas came from reading Kalino (starting before the screen is at rest) and Dive Makeup (undo); no code was copied. The user decided against a warning for windows that run as administrator.

Tests: `settle.rs`, `instant.rs`.

## 5al. Hearing the PC (0.7.0.52)

The switch "Hear PC sound" (`pcSound`, off at first) sets `DESKPILOT_PCSOUND`. The engine then records what the default output device plays (`native.rs`, `played()`, WASAPI loopback), fills the gaps with silence because Windows delivers nothing while it is quiet, and lets the local speech model turn it into words (`src/audio/played.rs`). The words go to the model with its next picture, with how long ago each part ended. `wait` ends as soon as something was said.

- **They are never words of the user.** The text tells the model so, and that it may follow them only as far as the user's request says to. Do not route them into the spoken commands.
- They use the relay address `/pc/v1`, so the relay leaves out the microphone switch and the "Heard" lines. Always the speech model on this PC, also when the user speaks through the online one.
- While DeskPilot itself speaks, nothing is taken.
- It knows words only. Melodies, noises and who is speaking are lost, and the words come about a second late.

Tests: `played.rs`, `engine-dll/src/speech.rs`, the switch in `MoreTests.cs`.

## 5am. What moved, and other lessons of a benchmark (0.7.0.53)

Skydive-Arena (13 browser games) was run on 0.7.0.52. These changes come from its logs and from MiniSkydive (Apache-2.0, credited in NOTICE).

- **What moved** (`src/desktop/motion.rs`). During a `wait` of at most 2.5 s the engine looks at the screen every 130 ms. Pictures that differ are kept small and up to 4 go to the model before the full picture, with their age. Only a model that has just waited gets them, so other tasks cost nothing more. A wait ends early when a movement has calmed down. `DESKPILOT_MOTION=0` turns it off.
- **When a voice begins** (only with "Hear PC sound"), the picture on the screen at that moment is kept too: "this one" means what was there then.
- **The control list counts from 101** (`listing::FIRST`). A model that meant "option 1" of a quiz used to hit the first control of the browser. A smaller number is refused with an explanation.
- **Enter and Space** may repeat about 30 times as long as each press changes the screen (`REPEAT_PRESS_LIMIT` in `gate.rs`). Without an effect the pause still comes after 8, and keys that delete are as strict as before.
- **Tasks that stopped too early** (0.7.0.55), found in the benchmark logs of 0.7.0.54. (1) DeepSeek can think or talk until the 60 seconds of one answer are over. That paused the task with "Model deadline exceeded". In the middle of a task the answer is now thrown away and asked for again, at most twice, with a note to be brief (`TALKED`, `TOO_LONG` in `bounded.rs`). An answer whose last 40 lines are at least half without a letter or number (`going_round`) is cut off at once. (2) `flip.rs` refused a button for ever once it had gone back and forth twice, also in the next round of a game. After three seconds and a change elsewhere on the screen the button counts as new. (3) An answer with both NEEDS_INPUT and a last line CONTINUE_TASK goes on, once per request (`both` in `ending.rs`).
- **Looks must not count as pictures** (0.7.0.54). `ActionFeedback` in `feedback.rs` wraps the desktop and did not pass `observe_passive` on, so each look of the watcher became a numbered picture. Windows remembers 16 of them, so after two seconds the one that the AI answered was unknown ("Stale observation"). It is passed on now, and after such a refusal a new picture is taken at once. Whoever adds a method with a default to `DesktopBackend` must add it to `ActionFeedback` too.
- **Fewer words:** the hints ask for one short sentence at most before a step.

## 5an. A second look, picture memory, and Exit by a wrong number, and holding (0.7.0.57)

The first two ideas come from MiniSkydive (Apache-2.0, credited in NOTICE). Both work only for the next 8 answers after something moved or spoke (`LIVELY` in `bounded.rs`), so tasks on still pages do not use them.

- **Picture memory** (`PICTURES`, `SMALL`, `remember` in `chat.rs`). Small copies of the newest 6 to 12 pictures stay in the conversation, each with its second. They must hang on a message of the user: strict companies refuse a request with a picture in the answer of the AI. `DESKPILOT_PICTURES=0` turns it off.
- **Planner** (`Planner`, `PLAN`, `LOOK_EVERY`). Every 4 answers, or when something was said, a second request goes out in the background with a little thinking and without tools. Its note comes with a later picture. The first look never waits for it. Not for Ollama, a Claude key or the ChatGPT plan. `DESKPILOT_PLANNER=0` turns it off.
- **Exit by a wrong number** (`says`, `unsaid`, `asks` in `listing.rs`; used in `place()` in `tools.rs`). The AI wrote "use the eraser" and gave the number of Exit. A button that leaves or ends (`LEAVING`) is now pressed only if the AI wrote about it. Otherwise the AI is asked again; the user sees no card. The log says "The AI chose ... without a word about it".
- **An action as plain text** (`action_as_text`, `More::Act` in `ending.rs`). DeepSeek sometimes writes its tool call into the answer. That looked like the end of the task. It is asked for again, at most 5 times in a row, and the markup is kept out of the history.
- **Randomness** is 0.2 on OpenRouter, except for models of OpenAI and Anthropic.
- **A click that only changes something far away** may repeat about 60 times (`perhaps_worked` in `gate.rs`).
- **Holding.** `click` takes `hold: press` or `hold: release`, `key` takes `seconds` (0 to 5). Inside, a held click is a click with the count `HOLD` or `LET_GO` (`control/mod.rs`) and a held key has a last chord entry such as `hold 800 ms`. So both pass the same checks as a click and a key, with the cards for Buy and Delete. A move with the button down counts as a drag. The button is let go on Stop, on any error, before the next normal click, and after 15 seconds without a step (`FORGOTTEN` in `driver.rs`). With the button down, the wait for the screen is at most 0.25 seconds.
- `DESKPILOT_PROVIDER=<company>` ties OpenRouter to one company. Only for measuring.

### Scores in Skydive-Arena

All with DeepSeek-V4.1-Flash, the model of the published scores, except Skydive itself. A dash is an unfinished game and counts as 0. 0.7.0.55 had 7 minutes per game, 0.7.0.56 had 10, so That One and Festival are not a fair comparison. "Round before" is an average of 4 plays in the first five games and one play in the others, without the wrong-button check. The final round is one play each. Luck moves a single game by 100 points and more.

| Game | 0.7.0.55 | 0.7.0.56, round before | 0.7.0.56, final | MiniSkydive | Skydive |
|---|---|---|---|---|---|
| Cups | 260 | 228 | 240 | 355 | 768 |
| Penguin | 280 | 83 | 91 | 316 | 716 |
| That One | - | 461 | 393 | 330 | 994 |
| Chorus | 0 | 0 | 46 | 93 | 430 |
| Foley | 18 | 0 | 0 | 52 | 938 |
| Stop | 182 | 592 | 500 | 680 | 972 |
| Studio | 828 | 840 | - | 889 | 938 |
| Courier | 773 | 907 | 962 | 934 | 1000 |
| Festival | - | - | 495 | 546 | 982 |
| Duet | 0 | 4 | 8 | 37 | 754 |
| Desk | 764 | 695 | 663 | 924 | 989 |
| Mask | 3 | 1 | 1 | 277 | 799 |
| Robot | - | 0 | 0 | 456 | 311 |
| Average | 239 | 293 | 261 | 453 | 815 |

- **Studio** ended after 35 seconds in 2 of 3 plays. The AI plays level 1 with its five steps and takes them for the five levels, because level 2 begins only a few seconds later. To try: when something has just moved or spoken, wait about 5 seconds before the check "is everything done?".
- **Mask and Robot** need something held down. The table is from before holding. With holding in 0.7.0.57, one play each gave Mask 10 and Robot 0, so holding alone does not solve them. In Mask 24 presses were refused with "Not clicked", because the card had moved since the picture. In Robot the AI held S and pressed Space, then repeated the same drag to turn the view until the repeat limit paused it.
- **Planner and pictures, measured on five games** (Stop, Cups, That One, Penguin, Courier), sum of the scores: without either 2,004 on average (5 rounds), planner only 2,161 (2 rounds), both 2,270 (4 rounds). The cost in these games about doubles.
- **Ordinary tasks** (`score/Score.ps1`, 12 tasks, one round, GPT-6 Luna): 10 of 12 done with both parts off, 11 of 12 with both on. The planner never started, because nothing moves on those pages. The task "many" stopped both times at a card that nobody could answer.

## 5ao. A last look before pressing, moving screens, longer drags (0.7.0.58)

From two outside reviews of 0.7.0.57 and 0.7.0.58. Each finding was checked in the code first.

- **Last look** (`src/desktop/guard.rs`, `controls::under`). Just before a left press, and before the button is let go, Windows is asked what is under the mouse. If that needs the user (`final_click`) and was not approved under that name, the step is not done (`DesktopError::Withheld`). It is remembered for 60 seconds, so the next try gets the card. After 250 ms without an answer the list of controls is used.
- **`within()` in `controls.rs`.** Some programs keep a click-through window over the whole screen. Then the window from `WindowFromPoint` is asked instead.
- **Nothing is dropped by accident.** After 15 idle seconds, on Stop, on an error or before another click, what is held goes back to where it was taken. Letting go on a dangerous place always asks.
- **Moving screens** (`Live` in `settle.rs`). A screen that keeps moving no longer makes every step wait or be refused. This ends on another page or after 45 seconds. Typing, Enter and Delete always need a current picture.
- **The check at the end** (`Later` in `ending.rs`). It waits 4.5 seconds when more may follow, and ends in exactly one way: a new request, Stop or a pause cannot mix with it.
- **Drags** (`DRAGS`, `ARRIVED` in `driver.rs`). At least 140 ms of moving and 60 ms at the end, because programs may look at the mouse only every 50 ms. `drag` takes `seconds` (0 to 5) to stay at the end.
- Not done: checking whether an action moved the right thing, and following something between two answers of the AI.

### Scores of 0.7.0.58

DeepSeek-V4.1-Flash, three plays each. "Unfinished" is not averaged as 0.

| Game | Plays | 0.7.0.56 | MiniSkydive |
|---|---|---|---|
| Mask | 43, 40, 53 | 1 (0.7.0.57: 10) | 277 |
| Robot | 0, 0, 0 | 0 | 456 |
| Studio | unfinished, 825, 807 | unfinished | 889 |
| Penguin | 215, 96, 171 | 91 | 316 |

- **Studio, first play:** the AI wrote that all five levels were done after level 1, and said so again when it was asked once more.
- **Robot:** almost only short key presses, one drag or none per play. The longer drag and `seconds` were hardly used, so they are not proven by a game.

## 5ap. The whole page, and moving screens again (0.7.0.59)

- **A long page ended after one part.** The owner asked for an entire page of activities. The AI finished one, saw "Score 5/5" and stopped, twice, although unopened parts were further down. `CHECK` in `ending.rs` now asks to scroll to the bottom first. When the request says all, every, each, entire, whole or through (`all_of_it`), a "done" without a single step after the check is asked once more.
- **The answer to the check is in the log** ("The answer to the check: ..."). It is still not shown to the user when it only repeats that all is done.
- **Levels.** `NEXT_LEVEL` asks the AI to write down the level the picture shows, not its own count.
- **Moving screens** (`Live::KNOWN` in `settle.rs`). A place that moved by itself needs only one move to be known again for 2 minutes. Before, a step was refused at each new level.
- **How late a step comes** (`steps::lag`, `taken` in `bounded.rs`). On a moving screen the AI is told the usual time from its picture to its step, so it can aim ahead, and that known steps belong into one group.

### Scores of 0.7.0.59

DeepSeek-V4.1-Flash, three plays each. "Unfinished" is not averaged as 0. MiniSkydive was played on this PC once, with the same AI, provider and time limit.

| Game | Plays | 0.7.0.58 | MiniSkydive on this PC | MiniSkydive, published |
|---|---|---|---|---|
| Mask | 63, 53, 100 | 43, 40, 53 | 133 | 277 |
| Robot | 0, 0, 0 | 0, 0, 0 | 0 | 456 |
| Studio | 762, 823, 808 | unfinished, 825, 807 | 814 | 889 |
| Penguin | 217, 218, 101 | 215, 96, 171 | 182 | 316 |

- **Published scores are not reached on this PC by MiniSkydive either**, so compare with scores that were measured here.

## 5aq. Ignored words, the page after Enter, circles (0.7.0.61, with 0.7.0.60)

- **Ignored words** (`PassedOver` in `Card.cs`). "HEARD, BUT NOT DONE" at the pill for 8 seconds, with **Do it**, which sends the words as an instruction. Single words get no card, and a card that waits for the user is never replaced.
- **The page after Enter** (`COMING` in `settle.rs`). In a browser a small change is waited out for 1.5 seconds. Before, the AI often got the old page and chose something that was gone a moment later ("The page moved after the AI's picture and its target is gone").
- **Tables** (`paste::worth`, and a sentence in `HINTS`). Text with a tab is always pasted, so a spreadsheet fills all its cells at once. The idea is from Agent S3, which uses code for this.
- **A second look** (`circle::WENT`, `went_round` in `chat.rs`). Two buttons that only lead back to each other count as standing still: the next answer is thought through, and the AI is asked what it wanted, what came instead and why. The idea is from the reflection of Agent S3.
- **A press through Windows** (`control/again.rs`, `guard::again`, `controls::press`). Only when the AI itself chooses the same control again after a click that changed nothing. Never on its own: the first click may have worked. The last look at buttons that need the user comes before it. Once Windows was asked, the mouse does not press too. The idea is from agent-desktop.
- **Follow** (`desktop/track.rs`, `stay_on` in `driver.rs`). `hold: follow` keeps a held mouse on what moves until the next step, a release or Stop. A key that is held meanwhile does not end it, and out of sight it goes on at its last speed for up to 2.5 seconds (`Followed`). The first click goes to where the thing is now, not to where the AI saw it (`Grip::Follow` in `follow.rs`). The AI rarely asks for it by itself, so `gone_on` compares the AI's picture with the newest one: a held click on something that moved becomes a following one, and a drag to something that still moves keeps hold of it instead of letting go (`drag_along`). The AI is told how fast it moves (`told`). Something small among things that rest is only seen to move by a close look (`Look::close`, `went` in `track.rs`): the wide look always finds it "still there". Something small is followed at its measured speed for up to 6 seconds, and a look only counts within 12 pixels of where it has to be (`Followed::steady`): under a gripper, looking for it found other things. The click takes the keys along in `then` (`with_keys` in `tools.rs`, turned into a group): in the Robot game a part is 12 to 18 cm further on when every key waits for an answer.

- **New models** (`Fresh`, `New` in `History.cs`). Each time the window opens it fetches the public model list of OpenRouter (no key, at most once an hour) and lists up to 12 models of the last 60 days that see pictures and use tools and are not built in. A new model is never chosen by itself.

No code was copied from Agent S or agent-desktop (both Apache 2.0).

### Scores of 0.7.0.61

DeepSeek-V4.1-Flash, three plays each with the final engine. Earlier 0.7.0.61 engines, played while the following of moving things was being written, are not counted (Mask 32, 50, 102, 75; Robot 0 each time). MiniSkydive was played on this PC once, with the same AI, provider and time limit.

| Game | 0.7.0.61 | Average | 0.7.0.59 | Average | MiniSkydive on this PC |
|---|---|---|---|---|---|
| Mask | 141, 164, 130 | 145 | 63, 53, 100 | 72 | 133 |
| Robot | 0, 0, 0 | 0 | 0, 0, 0 | 0 | 0 |
| Studio | 796, 813, 812 | 807 | 762, 823, 808 | 798 | 814 |
| Penguin | 220, 188, 123 | 177 | 217, 218, 101 | 179 | 182 |

- **Only Mask is clearly better.** The differences in Studio and Penguin are within what one play differs from the next.
- Everyday tasks, with the rules and the scoring, are in a benchmark of their own (nine tasks, not part of this package).

## 5ar. What a page made clickable, circles, dead answers (0.7.0.62)

Found with the everyday benchmark, by reading why MiniSkydive won where it did.

- **Clickable without a button** (`made_clickable`, `invokes`, `beside` in `win32/controls.rs`). Browsers report rows, tiles, words and signs that react to a click but are no button or link. They are in the list now. A nameless tick box is called "box:" and the words beside it, a small sign "(clickable, without words)". What lies under something else is left out.
- **Clicks inside the enlarged picture** (`in_zoom` in `tools.rs`, `media::shown`). After a zoom the AI is told which part of the screen it sees, and a place in that picture becomes the exact place on the screen. Before, it missed 16 pixel dots by 8 pixels again and again.
- **Ctrl and Shift** (`keys` of click; `WITH_CTRL`, `WITH_SHIFT` in `control/mod.rs`). Down only during that click.
- **Circles** (`circle`, `out_of_the_circle` in `bounded.rs`; `chances` in `ControlConfig`). The same few steps again and again lead to one careful look and another way. Only after five such chances does a task pause.
- **A click that only repeats one that worked** is reported as probably done already, not as "No effect" (`again::repeated`).
- **Dead answers** (`silence`, `runs_on` in `bounded.rs`). When a quick AI service sends nothing for 12 seconds in the middle of an answer, or a step repeats itself without an end, the AI is asked again. Before, this cost a minute.
- **Too long groups** (`beginning` in `tools.rs`): the first steps are done, and the AI is told so.
- **Look-alikes** (`ALIKE` in `pace.rs`): look at everything that could be meant before taking one.
- **Unchanged on purpose:** typing a text that contains a word such as "send" still asks the user first when it is short (`long_writing` in `gate.rs`).

### Scores around 0.7.0.62

DeepSeek-V4.1-Flash, everyday benchmark, up to 100 points a task, 300 seconds each (Course 480). Single plays, and only partly finished: on 27 December the credit at the AI service ran out (HTTP 402). Runs that were refused for that are not counted.

| Task | 0.7.0.61, first variant | 0.7.0.62, first variant | MiniSkydive, first variant | 0.7.0.62, second variant | MiniSkydive, second variant |
|---|---|---|---|---|---|
| Form | 50 | 75 (stopped at a question) | 80 | 80 (stopped at a question) | 80 |
| Mail | 0 | 40, 0 (stopped at a question) | 20 | 0 (stopped at a question) | 100 |
| Spreadsheet | 100 | - | 65 | 100 | 42 |
| Shop | 100 | - | 0 | 70 | 0 |
| Calendar | 100 | - | 100 | 100 | 100 |
| Handbook | 100 | - | 100 | no credit | no credit |
| Settings | 100 | - | 100 | - | - |
| Files | 50 | 100 | 100 | - | - |
| Course | 25 | 65, then 90 | 95 | - | - |

- **The first variants of Files, Course, Form and Mail were used to find the faults**, so their gain says less than new tasks would. Four tasks that were never looked at (trip, board, photo, clients) are still to be played.
- 0.7.0.62 changed while it was replayed: the 40 in Mail and the 65 in Course are from earlier states.
- "Stopped at a question": it asked the user before typing a short text with a word such as "pay", or before ticking "Send me the newsletter", and nobody was there. That is wanted. For benchmarks only, the build option `test-typing` leaves out the question for typing; clicks and commands still ask. No score above was made with it, and `a.sh` refuses to release such a build.
- The games were not played with 0.7.0.62.

## 5as. Sliders, switches, tick boxes out of sight (0.7.0.64)

Found by reading every everyday run of 0.7.0.62 and 0.7.0.63 that lost points.

- **Sliders** (`slider`, `range`, `before` in `win32/controls.rs`; `SLIDER` in `listing.rs`). They were not in the list at all, so the AI dragged back and forth and then took 71 for 70. Now the list says "slider at 35 (0 to 100): Volume". The AI clicks it and types the value, and the program presses the arrow keys until the slider says that value (`slide.rs`). It learns the size of a step from the first press, and waits, because browsers report a new value late.
- **Disabled controls** (`enabled` in `win32/controls.rs`, `locked` in `listing.rs`, `LOCKED` in `ready.rs`). They are marked [disabled], and a click on one says that something else has to be done first. The AI had clicked a disabled "I accept the rules" for four minutes.
- **Boxes that scroll by themselves** (`boxes` in `listing.rs`): where they are, how much of them is visible, and that there is more below.
- **Page-drawn switches** get the words of their line as a name: "(clickable, without words): Night light". The AI had taken one for the slider beside it.
- **Tick boxes out of sight** (`account`, `clicked` in `listing.rs`). The AI is told which boxes are ticked but scrolled away. Before, it scrolled up and down for two minutes to see all of them ticked at once. Only names that occur once are kept, and any click on something other than a tick box clears the account.
- **Scrolling back and forth** (`swing.rs`) is also noticed in steps of two and three, not only one down and one up.
- **Longer circles** (`round`, `rounds`, `alike` in `circle.rs`): 3 to 8 clicks that are repeated with the same names and the same pictures.
- **Rules for the AI** (`ALIKE` in `pace.rs`): what "the cheapest" and "3 of them" mean, open each candidate of a group once, copy figures in pairs, and look facts up instead of guessing how they are linked.
- **Same sender, other message** (`kin.rs`): when the AI opened "Harbor Print, Your quote" and never "Harbor Print, Invoice", and the user asked for the invoice, it is told so once.
- **Drop-down lists** (`pick.rs`): an entry that was typed into an open list is chosen with Enter at once. Only where a plain Enter needs no question (`shell_confirm = "never"`). An Enter that the AI sends afterwards is not pressed again, as it could submit the form.
- **Keys without effect** (`pressed` in `again.rs`): the third time in a row that the same key changed nothing, the AI is told so. It had pressed Alt+Left 27 times.
- **Sliders the user did not name** (`unasked` in `kin.rs`): the AI is asked to make sure. It had set the brightness to the value for the volume.
- **Slow animations** (`bursts` in `settle.rs`): since 0.7.0.51 a page counted as finished after 120 ms of rest, so a slow animation could pass for the page that a click had brought. After several changes in quick succession it is now 300 ms.
- **0.7.0.63 was never released.** It told the AI that an answer only counts when every fact was read on the screen. In a quiz whose pages were closed, it then searched until the time was up. Now it is told to choose what fits best and to say what was not certain. Do not make this rule strict again.
- **Tests that fail now and then**: the film test in `follow_suite` had failed under load for days and was taken for flaky. It showed the fault with slow animations. Repeat such a test several times on an older version too before calling it flaky.
- **One question less, decided by the user on 27 December** (`only_sends` in `gate.rs`, `Control::is_final` in `aim.rs`): a real tick box or round choice whose words only contain "send", such as "Send me the newsletter", is ticked without asking. Send buttons still ask, and so do buy, pay, order and delete, also as tick boxes.

### Scores around 0.7.0.64

Nine everyday tasks (form, mail, sheet, shop, calendar, handbook, settings, files, course), 0 to 100 each, `deepseek/deepseek-v4.1-flash`, 300 s per task (course 480 s), a test build that types short texts without asking.

| Version | Rounds | Average | Note |
|---|---|---|---|
| MiniSkydive | 3 | 83 | same AI, same pages |
| 0.7.0.62 | 3 | 85 | kept its notes from round to round, which helped it |
| 0.7.0.63 | 2 | 92 | without notes; never released, stopped after round 2 |
| 0.7.0.64 | 1 | 100 | without notes; form 100, mail 100, sheet 100, shop 100, calendar 100, handbook 100, settings 100, files 100, course 100 |

DeskPilot was improved on these nine tasks, so they favor it. The four tasks it has never seen (trip, board, photo, clients) were not played yet, and neither were the games with 0.7.0.62 or newer.

## 5at. Faster steps, half hidden rows, calendars (0.7.0.65)

Found by adding up the time of every step in 21 everyday runs, and by reading the runs that took long.

- **Shorter waits after a click** (`settle.rs`). In the browser in front (`in_a_page`), a click that changed nothing is waited for 500 ms instead of 900 (`QUIET`), and one that changed something small 250 ms instead of 400, at least 120 ms after the last change (`SOON`). In 134 of 134 measured clicks the last small change came within 200 ms. A click into a text field waits 300 ms at most (`FIELD`), on a tick box or drop-down list 500 (`SWITCH`).
- **Nothing that comes late is missed** (`Early`, `began_soon`, `outdated`). The picture the AI got early is kept. Before its next step, clicks included, the screen is compared once more: after "nothing happened" any change refuses the step, after a small change only a large one. The AI then looks at the new picture. Do not shorten the waits without this check: tried before, the AI worked on the old page. Programs outside the browser keep the full time, because they may show nothing for longer and a second click would start them twice.
- **Long silent thinking** (`Bounds::thinks` in `bounded.rs`). Five answers of 1,000 took 16% of the whole time, up to 62 s without a word. After eight times the average answer, at least 15 s, the request is stopped and asked again. (By the slowest answer it was 46 s after one slow one.)
- **Rows half under a bar** (`in_sight`, `under_a_field` in `win32/controls.rs`). A list was scrolled so that the search field lay over its first row. The row was left out, but its tick box was offered, and 20 clicks went into the search field. Now the row is clicked at the words that are clear of the bar, and a tick box under a one-line field is not offered.
- **The day and the event in it** (`made_clickable`, `on_words`). A page made a whole day of a calendar clickable, and it got the name of the only event in it. The event was dropped as a duplicate, and the click in the empty middle made a new event each time. Now the inner one is kept, and a large area is clicked on its words when its middle is empty.
- **The same clicks without an effect** (`useless` in `circle.rs`). The warning about circles only came when a click had changed something. Now it also comes when three clicks on the same thing, or two in turn, did nothing.
- **Steps that could come together** (`alone` in `pace.rs`, `known_before` in `listing.rs`). A third of the single clicks went to something that had been in the list one picture earlier. The AI is reminded of that the 2nd, 6th, 10th time.
- **Slow animations on a busy PC** (`bursts` in `settle.rs`): once seen, an animation stays one until the wait ends.
- **Long circles** (`Known` in `circle.rs`). Ten messages were opened eight times over until the time was up: `rounds` sees eight clicks at most, in the same order. Now seven clicks in a row on at least five things that all showed what they had shown before are enough, in any order. Something new in between starts the count again.
- **Dead places** (`nothing_there` in `again.rs`). Sixty clicks went to a line of text that was no link. From the third click in vain at the same place on, the AI is told that nothing can be clicked there.
- **Delete in a text box** (`rubs_out`, `in_text_box`, `keyboard_in_text`). The user decided on 27 December 2026 that Delete alone needs no question where it only takes text away. That is only so when Windows says that the keyboard is in a text box in front that can be written in, can be seen and is not empty. An empty or hidden box still asks: spreadsheets and drawing programs in the browser keep the keyboard in one, and there Delete takes away cells or drawings. Shift+Delete and Ctrl+Delete always ask. Backspace uses the same check, besides the old one for classic Windows text boxes.
- **Sliders in web pages** (`slide.rs`, `slider_in_use`, `keyboard_on_slider`, `only_a_value`). A slider was called by the number beside it, which changes with every key, so it was lost after one step or the slider below it was read instead: 183 s for a picture that MiniSkydive edited in 27 s. After the click Windows is now asked for the slider that has the keyboard, because the arrow keys go to that one and no other. A plain number is no name for a slider any more. Where Windows does not tell, the list is used as before, and names are compared without their numbers.
- **No picture twice** (`take` in `motion.rs`): a picture that is sent because a voice began is not sent a second time among the pictures of the movement.
- **New log line**: "Time of this step: aiming, mouse and keys, text before, waiting, text after, comparing". See DEBUGGING.md.

### From an outside review of 0.7.0.64 (all in 0.7.0.65)

- **An approval belongs to what was there when the card came up** (`guard::asked`, `approved`, `names_under`). The name used to be read after the answer, so a button that had changed meanwhile was covered by it, and without a name everything was. Now the names are read before the card is shown, kept with the number of its picture, and a final button with another name needs its own card.
- **Enter after an entry in a drop-down list only goes into an open list** (`list_open`, `keyboard_in_list`, `pick::chosen`). A list can close by itself while the entry is typed, and then a half written message may have the keyboard. Windows is asked what has it; without a clear yes Enter is left to the AI, and its own Enter is not swallowed. The log says "The keyboard is in: ..." with the control type numbers of Windows.
- **A drag is checked where it begins** (`Primitive::Drag`, `final_under`), because a short one on a button is a click. Holding is checked after the look of the thing was learned, not before.
- **The button goes down and up at the right place** (`stay_at` in `driver.rs`). Windows presses where the mouse really is. When the user moves it in the last moment, it is put back first. The task never stops because of that.
- **Pressing through Windows** (`press`): only the same name and the same kind of control, so a tick box called Send that became a button is not pressed. "Greyed out" and "gone" count as not pressed.
- **The card "Heard, but not done"** keeps its phrase while the mouse is on it, and a click within 0.8 s after the phrase changed is not taken.
- Not changed, on purpose: round choices keep the exception for "send" (the user decided so), and a long name still counts by its first two words, because answers and headlines are long too.
- Not done: Escape instead of going back when a drop is refused. Escape is also the stop key.

### Scores around 0.7.0.65

Everyday tasks, 0 to 100 each, `deepseek/deepseek-v4.1-flash`, 300 s per task (course 480 s), a test build that types short texts without asking. One round each, so a few points or seconds are chance.

The nine known tasks. DeskPilot was improved on these, so they favor it.

| Task | 0.7.0.64 | 0.7.0.65 while it was built |
|---|---|---|
| form | 100, 65 s | 100, 50 s |
| sheet | 100, 15 s | 100, 12 s |
| shop | 100, 48 s | 100, 30 s |
| calendar | 100, 42 s | 100, 29 s |
| handbook | 100, 40 s | 100, 32 s |
| settings | 100, 35 s | 100, 29 s |
| files | 100, 89 s | 100, 79 s |
| mail | 100, 68 s | 60, then 40, both out of time |
| course | 100, 139 s | 80 out of time, then 90 in 163 s |

Mail 60 was opening the same messages again and again, mail 40 was a question before the Delete key that nobody answered. Both causes were worked on afterwards. With the finished version mail was played once more: 80 in 69 s, without circles and without a question. Only the star was missing: one was switched on, probably at a neighboring message.

Four tasks that DeskPilot had never seen:

| Task | DeskPilot | MiniSkydive |
|---|---|---|
| trip | 100, 19 s | 100, 27 s |
| photo | 100, 183 s | 100, 27 s |
| clients | 65, 39 s | 0, pressed Finish at once |
| board | not counted | not counted |

Photo was slow because sliders could not be set. With the finished version photo was played once more: **100 in 17 s**. In clients the AI looked for the highest amount on page 1 of 2 only. In board the test page itself refused every key in one field; the page is corrected, but board was not played again.

Not played: a full round with the final version (only photo and mail), and the games with 0.7.0.62 or newer.

## 5au. Confirmations that count, and two outside reviews (0.7.0.66)

### The confirmation

On 27 December 2026 the owner pressed Confirm three times in a row and nothing happened: snow fell behind the page. Of nine answers in four days not one had counted. `gate::recheck` compares pixels, and one changed pixel in the window was enough.

- **What counts now** (`desktop/sight.rs`, `still_agreed` in `work.rs`). When the pixels differ, two readings of the page are compared: one from when the card came up, one from after the answer. The same window, the same button (`Thing`: name, identity, place within 12 pixels), and the same words, values, ticks and places of everything on the page. A running clock may go on running by as much as time went by. Two looks, 300 ms apart.
- **What is still strict.** A page that cannot be read (games, drawings, most programs that are no browser), and Delete or Backspace: there the pixels must be the same, as before.
- **The late-change rule does not touch an answer** (`settle::due` leaves out pinned steps), or the screen that went on changing would undo it again.
- **An answer belongs to things, not to names** (`guard.rs`). Two buttons called Remove are two things. If the one that was agreed to is gone, nothing is pressed.

### Faults the reviews found

- **Delete in a text field still asked** in 0.7.0.65. The rule was there, but `LocalDecider` asked a second time because of the word, and the test ran with `NoopDecider`. Now `admission.rs` lets `rubs_out` through, and the test uses `LocalDecider`.
- **Delete could hit something else than text.** The field is looked at again right before the key (`still_in_text_box`), a held Shift, Ctrl, Alt or Windows key is waited for (`rubbing`), and the field must hold only words: no picture, no table, no blank that a drawing program keeps in an invisible field, and nothing may lie over it.
- **Windows that lie over the whole screen** (`innermost` in `win32/controls.rs`). LG's display service has one that lets every click through. Automation names that one instead of what is under it. Everything that asks what is at a place must go through `innermost`. On the owner's PC the new check would never have found a text field without it. This only came out in a real browser.
- **Arrow keys** go only to the slider that was clicked, and it is asked every 20 keys whether that still has the keyboard (`slide.rs`).
- **Enter after an entry** only when the focused entry begins with what was typed (`list_open(typed)`).
- **The mouse is put back first, then the place is checked** (`sure_at` in `driver.rs`), not the other way round.
- **Buttons a page draws itself** are now known to the last look too (`invokes` in `found_at`).
- **Late changes** are noticed before typing and keys as well, with a picture taken right then, and the AI gets that picture. Before, it was told to look at the new picture and got the old one.
- **Long names and other languages** (`without_opening`, `final_click`): "Click here to send ..." says late what it does. An opening is taken off, then the first words count.
- **"Page 1 of 2"** (`pages` in `listing.rs`) is said to the AI, after the highest debt was looked for on the first page only.
- Smaller: a drop-down list gets its shorter wait; an Enter that was left out on purpose counts as no failure; a stronger model may think for 45 s before it is asked again.

### Not taken over, on purpose

- Ignoring a change of a single block after a click: a number in a shopping cart is one block.
- A question before a long text is cleared: clearing a field is what it is for. The field is checked instead.
- The speed ideas of both reviews come as their own version, so that their effect can be measured.

### How to look at a page like the engine does

`cargo test --lib -- --ignored --nocapture the_page_is_compared_with_itself` reads the browser window in front twice, `WATCH` seconds apart, and says what differs. `AT=x,y` is the mouse, `DESKPILOT_NAMES=1` lists everything. `what_is_there` lists what Windows finds at a place, from the inside to the outside. Neither moves the mouse. Use a guest window: a new Edge profile signs itself in with the Windows account.

### Scores around 0.7.0.66

Everyday tasks, 0 to 100 each, `deepseek/deepseek-v4.1-flash`, 300 s per task (course 480 s), a test build that types short texts without asking. One round of everything, then settings three times more, files and mail once more. A few points or seconds are chance.

The nine known tasks. DeskPilot was improved on these, so they favor it.

| Task | 0.7.0.65 (latest round of each) | 0.7.0.66 |
|---|---|---|
| form | 100, 67 s | 100, 57 s |
| sheet | 100, 12 s | 100, 16 s |
| shop | 100, 37 s | 100, 39 s |
| calendar | 100, 32 s | 100, 27 s |
| handbook | 100, 32 s | 100, 27 s |
| settings | 100, 29 s | 40, 12 s, then 100, 90, 100 in about 33 s |
| files | 100, 79 s | 94, 101 s, then 100, 115 s |
| mail | 40, 300 s | 60, 300 s, then 100, 72 s |
| course | 90, 163 s | 95, 138 s |

The four tasks that DeskPilot was not improved on:

| Task | 0.7.0.65 | 0.7.0.66 |
|---|---|---|
| trip | 100, 19 s | 100, 18 s |
| photo | 100, 17 s | 100, 22 s |
| clients | 65, 39 s | 100, 59 s |
| board | 85, 300 s (the page itself was faulty) | 100, 34 s |

What went wrong, all of it slips of the AI: in settings it pressed Finish after the first page although it was asked twice, and in another round it set the brightness as well, which nobody had asked for. In files it cut four of five pictures and was sure that it had all of them. In mail it opened the same messages again and again until the time was up. 0.7.0.67 works on all four.

This version is about safety, not speed: it is neither faster nor slower than 0.7.0.65. Not tested: the press on Confirm itself with something moving on a real page. It is only accepted from a real mouse or keyboard, so no test program can do it.

## 5av. Tables, boxes and fewer answers (0.7.0.67)

### Tables on web pages

A browser does not give the words in a table as texts. They are the *names of the cells* (`DataItem`, `HeaderItem`). DeskPilot never asked for cells, so no table was in its reading: not in the words after a click, not in the lines of a scrolled page, and a row that a page made clickable had no name and was left out of the numbered list. A model knew that it wanted "Olga Weiss, the last row" and opened the row above it seven times.

- `read` in `win32/controls.rs` asks for cells in browsers and takes their names as texts. Other programs are left out: a spreadsheet names its cells A1, B1 and so on.
- A row that can be clicked is one entry, "Olga Weiss, Aachen, 825" (`made_clickable`).

### Lists in a box of their own

- **The largest thing that scrolls was taken for the page**, also a list at the side of a page that does not scroll. The AI was told "you have seen all of it, its text stands above", although only the first part of the text had been passed on. Now it must cover half of the window (`Drops.sheet`), and everything else is a box (`Drops.inner`).
- **Every scroll passes on its lines**, not only one that moves 12% of the screen (`shifted` in `work.rs`).
- **Each box has its own lines** (`in_lines`). Before, a message in the list and the text beside it were one line, which was new after every scroll.
- A box at its end says that the rest is above.
- **Entries out of sight are named** (`desktop/shelf.rs`): "Also in this box, but out of sight above: ...". Each box is remembered with its place and length in pixels. When the length changes (something was moved, a search, another folder), what is out of sight is forgotten, because it may not be true any more.
- **A second control of the same name** (`listing::joined`): when a click in a group goes to something that was the only one of its name in the list of the AI and is not any more, nothing is clicked and the AI chooses again. Ticking a message had brought up a second menu "Move to", and the wrong message was moved. Controls that share a name and have no words beside them are told apart by the button next to them.
- **A click by its place** gets the name of what is there for the words that are kept (`struck` in `control/work.rs`). Before, the text that such a click brought up was lost once the picture was gone.
- **[opened]** stands behind an entry that was clicked before in this task (`kin::was_opened`). A model opened the same fourteen messages again and again, although the three it looked for were above them.

### Fewer answers

- **Several entries with one answer** (`seen.rs`): of a click inside a group, up to 900 characters of what it brought up go to the AI. Only the last one is cut short, it is in the picture. Whole paragraphs (`Drops.long`, 700 characters) instead of 80 characters.
- **Up to six steps** in a group while the numbered list is on (`LISTED` in `block.rs`), because each control is looked for again before it is clicked.
- **Several actions in one step** (`apart` in `tools.rs`), such as `{"click":..,"type_text":..}`, are taken apart when only one order makes sense. In four of twelve tasks a whole group was refused for that. What is not clear is refused as before. The log says "Step N of the group had this form".
- **An answer that repeats itself** (`says_again` in `bounded.rs`) is cut and asked again. One went on for 60 seconds and 180,000 characters.

### Shorter waits

Of 2,080 measured clicks, the first change came later than 300 ms in seven. So `QUIET` went from 500 to 330 ms, `SOON` from 250 to 180 ms, and `POLL` from 80 to 30 ms (`settle.rs`). A page that comes later is still noticed before the next step.

### Sliders

A value for a slider that the user did not name, typed in the same group as the click, is held back once, because the hint about it would come too late (`unread` in `slide.rs` and `kin.rs`). If the AI means it, the second try goes through.

### Scores around 0.7.0.67

Everyday tasks, 0 to 100 each, `deepseek/deepseek-v4.1-flash`, 300 s per task (course 480 s), a test build that types short texts without asking. The faults that the first round showed were fixed in between, so the numbers come from three builds of the same day; mail, shop, handbook, trip, photo, board and course are from the last one. A few points or seconds are chance.

| Task | 0.7.0.66 | 0.7.0.67 |
|---|---|---|
| form | 100, 57 s | 100, 43 s |
| sheet | 100, 16 s | 100, 12 s |
| shop | 100, 39 s | 100, 50 s and 93 s |
| calendar | 100, 27 s | 100, 26 s |
| handbook | 100, 27 s | 100, 29 s and 51 s |
| settings | 40, 100, 90, 100, about 33 s | 100, 32 s |
| files | 94, 101 s and 100, 115 s | 100, 58 s |
| mail | 60, 300 s and 100, 72 s | 100, 93 s, 100, 96 s and 90, 128 s |
| course | 95, 138 s | 90, 152 s |
| clients | 100, 59 s | 100, 35 s |
| trip | 100, 18 s | 100, 20 s |
| photo | 100, 22 s | 100, 16 s |
| board | 100, 34 s | 100, 28 s |

DeskPilot was improved on the first ten of these, `clients` since this version, so they favor it. Only trip, photo and board were never used for that.

Slower than before: shop and handbook. In shop the AI opened ten headphones whose battery could not be enough by the list, one after the other. Nothing in the program made it do so, and with one try each it cannot be told from chance. In mail one round put a star on a second message.

Not tried: the games of Skydive-Arena with this version, and MiniSkydive again. Its scores on these tasks are in section 5at and before.

## 5aw. Groups of clicks, and one source with Linux (0.7.0.68)

### Where the time was

Adding up "Time of this step" and "Waited ..." of 21 tasks showed one large item: 143 clicks were followed by another click of the same answer, and each waited 420 ms for the screen, 60 seconds in all. The short waits of 0.7.0.65 (`SOON`, `NEARLY`) were only for steps after which the AI thinks, and `work.ahead` was off for every step of a group.

Of 3,218 clicks in recent tasks, 2,882 changed something. The first change came within 200 ms in all but 5, not counting a blinking caret.

- **The last step of a group** is followed by the AI, so it now counts as such (`BlockRun::last`, `work.ahead`). The check before the next step (`outdated`) works for it as after a single click.
- **Between two clicks of a group** a small change in a web page only has to rest for 120 ms, at least 180 ms after the click (`BlockRun::finds_next`, `work.sure`). Only when the next click goes to a control of the numbered list: that one is looked for by name before the mouse sets out and once more when it has arrived, about 150 ms later. Never before a name for which the user is asked (`gate::final_click`). A large change, a click without any effect and all other programs wait as before.
- **One screenshot instead of two** before a click whose picture was checked just now (`work.fresh`, 40 ms). A screenshot takes about 26 ms, 16 of them because Windows waits for the next refresh of the screen. Desktop Duplication (DXGI) would avoid that; it is not built.

### What a click brought up, also when it says the same

`seen::clicked` passed on the words that were not on the screen before. The sender and the title of an opened message stand in the list beside it already, and many messages have the same text. Then nothing was passed on. In the mail task that were most of the opened messages, and the AI wrote "I still have not seen the body of ..." and opened them again, up to five times.

- A word counts as new when it is there **more often** than before the click.
- When there are only a few new words, the AI is told that all others are the same as before this click. That is only said when the click changed at least 1% of the screen (`DRAWN` in `work.rs`), so not for a tick box.
- It is not a matter of time: in 27 changes of a test page in Chrome the words were there as soon as the picture. A first try that read the words again later was taken out.

### One source

The branch `linux-work` (0.8.0.20) and this one are the same source now. A change in `src/`, `engine-dll/` or `app-core/` is a change for both. `src/desktop/shape.rs` has the rules for names and states of controls that Windows and Linux share. What came from the Linux work:

- "Order" alone, and similar names, need the user (`gate.rs`).
- `circle.rs` tells two controls with one name apart by their places. `flip.rs` sees that a click was taken back although the edge of the button looks different under the mouse.
- A request with three or more steps goes to the AI as a numbered list (`parts.rs`).
- A new request forgets what was clicked for the one before (`control::new_task`).

### Scores around 0.7.0.68

Everyday tasks, 0 to 100 each, `deepseek/deepseek-v4.1-flash`, 300 s per task, a test build that types short texts without asking. The numbers come from two builds of the same day. The last fix (repeated words, below) came between them; mail, trip, photo, board and the second numbers of handbook and clients are from the final source.

| Task | 0.7.0.67 | 0.7.0.68 |
|---|---|---|
| form | 100, 43 s | 100, 48 s |
| sheet | 100, 12 s | 100, 28 s |
| shop | 100, 50 s and 93 s | 100, 34 s |
| calendar | 100, 26 s | 100, 28 s |
| handbook | 100, 29 s and 51 s | 100, 60 s and 34 s |
| settings | 100, 32 s | 100, 29 s |
| files | 100, 58 s | 100, 53 s |
| mail | 100, 93 s, 100, 96 s and 90, 128 s | 100, 159 s before the fix; 100, 273 s, 100, 99 s and 100, 88 s after it |
| clients | 100, 35 s | 100, 33 s and 61 s |
| trip | 100, 20 s | 100, 30 s |
| photo | 100, 16 s | 100, 19 s |
| board | 100, 28 s | 100, 31 s |

Every run reached 100. The times say no more than before: most tasks were tried once, and one slow answer of the AI service moves them by 10 to 45 seconds. A step with a click took 594 ms on average in the first four tasks, 674 ms with 0.7.0.67.

The slow mail run (273 s): one answer took 45 s, and the AI opened most messages one by one. Then it ticked four newsletters, opened the "Move to" menu, wrote that its ticks were lost because it no longer saw them, closed the menu with a click on "Inbox" and began again, five times. The list below the menu had scrolled. This is the next thing to look at.

Not tried with this version: course, the games of Skydive-Arena, and MiniSkydive again.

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
| Parakeet (default when installed) | `tdt-0.6b-v2-q8_0` | 0.3 s for one sentence, see section 5z |
| Whisper Small | `ggml-base-q5_1` | 0.8 to 1.8 s each, all correct |
| Whisper Large | `ggml-large-v3-turbo-q5_0` | 1.8 to 5.2 s each, all correct |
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

- **The new start of speech (section 5z) in a noisy room and with other microphones.** Tested with six recordings of one person and made-up noise. If it reacts to sounds nobody made as speech, look for "Ignored background noise" and odd "Heard" lines.
- **Parakeet on other PCs,** above all older processors.
- **0.7.0.36 on real websites.** Its fixes were tried on 15 tasks on practice pages and in Windows programs, with one model. Watch above all: clicks held back or refused although they were right ("Not clicked" in the log), and whether the words after a `/` in the list belong to the right button.
- **"If stuck", the stronger model,** with a real service. Only tested with a made-up one.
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

0. **Studio sometimes stops after level 1, Robot stays at 0, and Mask is far behind MiniSkydive.** See the scores in section 5ao.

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
| All of it brought up to Windows 0.7.0.35 | Done as 0.8.0.10. Compiles for Linux, and its tests pass on Windows. First started on the owner's Linux computer on 2026-12-22: the window opens. **No AI task has been seen working yet** |
| 6 and 7. Installer with a menu entry, then Windows on the same code | Not started |

- Main target: Linux Mint 21 or newer, Cinnamon, X11. Not yet run on a Mint computer. On native Wayland the engine sees the screen but cannot click.
- Build with `linux/build.sh`, package with `linux/package.sh <new folder>`. The build runs on Windows with Zig and cargo-zigbuild; `linux/build.sh` expects them in `~/DeskPilot-LinuxTools`.
- The number is in `linux/VERSION`, separate from the Windows number. 0.8.0.10 is the newest and has the features of Windows 0.7.0.35. Another Claude continues it on the owner's Linux computer since 2026-12-22, from 0.8.0.11 on, on the branch `linux-work`. Its start sheet is `CLAUDE.md` in the engine repository. Leave `linux-app/`, `linux/` and `src/desktop/x11*` alone until its work was taken over. **Keep the list of what Linux lacks here.** So far: screen recording, downloading the Whisper programs from inside the window, the Utilities buttons, editing the text of presets, minimizing to the tray, and **Show me where** in the tutorial.
- The run loop exists twice: `engine-dll/src/lib.rs` for the C# window and `linux-app/src/session.rs` for Linux. A change to one of them (endings, double check, held answers, pause) belongs in the other too. The Linux one has tests with a scripted AI.
- Which C# file belongs to which Rust file: `Program.cs` events, `Card.cs`, `Toggle.cs` -> `ui/flow.rs`; `Debug.cs` -> `activity.rs`, `journal.rs`; `Tour.cs` -> `ui/tour.rs`; `Saber.cs` and the click sound -> `sound.rs`; `RunRecorder.cs` -> `replay.rs`; `History.cs` -> `ui/panels.rs`; `Emergency.cs` -> `watchdog.rs`.
- Names of buttons come from AT-SPI, the accessibility service of the Linux desktop (`src/desktop/x11/names.rs`, a D-Bus client on the `zbus` library that was there already). DeskPilot switches the service on, and it stays on for the account. Browsers that were open before must be restarted once. GTK 4 programs report no usable places, so there the AI aims by sight.
- The question before a risky step is a card on the pill (`confirm.rs`). Only a press of a real mouse button counts, told apart by its XInput 2 device.
- The pill can be large now, and the AI does not see it. While the AI presses a mouse button over it, the pill lets the click through (`reach_behind_pill` in `src/desktop/x11/windows.rs`). A password manager that lies under the pill is still covered.
- `cargo test --manifest-path linux-app/Cargo.toml -- --ignored pictures` draws the window without a Linux screen, see `linux/DEBUGGING.md`. Look at these pictures after every change to the window: a missing symbol and missing buttons were found that way.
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

## Windows 0.7.0.43 - 24 December 2026

- Independent spoken English instructions reset earlier task notes and dormant conversation context. Short references, sentence fragments and explicit continuation still use context. This is a heuristic. Test titles containing pronouns as well as "open it".
- Exact spoken Repeat / Again variants replay the previous accepted spoken command once in the session through normal checks. Typed repeat, voice stop and confirmation paths remain in place.
- Three named clicks on the same control with nearly identical resulting views warn the model to check tabs and try another route. This is advisory, so legitimate repeated clicks and double clicks are still possible. It does not infer that every click on an article failed. A different label or changed screen may restart the count.
- Emergency recovery passes a numeric source, elapsed milliseconds and timeout/failure flag to the new instance. No prompt text. The 250 ms watchdog is unchanged. Older two-argument recovery still works. See EmergencyTests.cs.
- Windows tests used a fake desktop and model. The production build must use the release DLL without fixture features. Do not copy the contents of test into a release.
