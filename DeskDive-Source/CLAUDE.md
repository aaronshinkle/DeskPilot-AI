# DeskPilot AI on Linux: handoff

For any AI (Claude Code, Codex, Gemini or another) or person who goes on with this work. Written on 2026-12-24 by the Claude that works on the owner's Linux computer, brought up to 0.8.0.20 on 2026-12-27 by the Claude on the owner's Windows PC. It is also the file `CLAUDE.md` in the source. What the owner tells you in the chat comes before anything in this file.

DeskPilot AI does tasks on a computer by looking at the screen and using the mouse and keyboard, led by an AI model the owner chooses. It has two versions with one engine:

| | Windows | Linux |
|---|---|---|
| Version | 0.7.0.67, installed on the owner's PC. GitHub (`aaronshinkle/DeskPilot-AI`) has an older one | **0.8.0.20**, built on Windows, **not started on Linux yet**. The laptop (Linux Mint 22.3) had 0.8.0.19 |
| Window | C#/WPF, `DeskPilotAI-App` | Rust (egui), folder `linux-app/` |
| Engine | Rust, `src/` | the same `src/`, branch `linux-work` |

## 1. Getting the code

The code is in the `.bundle` file beside this one. It holds the whole history of both versions: branch `linux-work` for Linux, `feature/one-program` for the Windows engine. A bundle is a git repository in one file.

```
git clone -b linux-work deskpilot-linux.bundle DeskDive-Source
cd DeskDive-Source
```

It is the owner's own copy. `PROGRESS.md` and the history name folders of the owner's computers, so do not publish it. The Windows window (C#) is not in it; its public source is on GitHub.

The program itself is in `DeskPilotAI-0.8.0.20-linux-x64.tar.gz`. `bash install.sh .` in that folder checks it, backs up the old one and installs it.

## 2. Where it stands

Works, seen with a real AI (Gemini 3.8 Flash over OpenRouter):

| What | Seen on |
|---|---|
| Typed tasks: calculator, Wikipedia, four steps in one request | the owner's screen, 0.8.0.14 and 0.8.0.15 |
| Stop button, about 250 ms; pill stays on top; an open terminal is left alone | the owner's screen, 0.8.0.14 and 0.8.0.15 |
| Three-part task (calculator, Downloads, answer) in 30 s, Stop, pill, terminal | the owner's screen, 0.8.0.17 |
| Pressing a button directly when a click had no effect | the owner's screen, 0.8.0.15 |
| Spoken task (made voice) through Parakeet: "Open calculator" | hidden desktop, 0.8.0.16 |
| Practice pages: 6 of 6 switches in 18 s, the right shop item in 24 s | hidden desktop, 0.8.0.16 |
| Recording, usage, tutorial pointer, names box, icon, start in an empty home without downloads | hidden desktop, 0.8.0.16 and 0.8.0.17 |

Automatic tests of 0.8.0.20 on Windows: engine library 510 passed, app-core 56, window 110, none failed; all of them compile for Linux. On Linux with 0.8.0.19: engine 1,642 passed, app-core 43, window 103. **Two always fail**, and did before: `isolated_xvfb` in `platform_suite` (the engine's own pill waits for a click) and `bench_writes_real_capture_reports_and_only_runs_gui_when_requested` in `cli_suite`. The DeskPilot window uses neither.

**Never tried:** the owner's own voice, Shift+Space on the real keyboard (made key presses are ignored on purpose), Whisper stepping in for Parakeet, a stronger model taking over in a real run, a full-screen program over the pill, any computer other than the owner's.

**Known weak spots**
1. A code review of `feature/one-program...linux-work` at level medium was done on 2026-12-24 (the owner chose medium after level max had stopped three times at the usage limit). Its 16 findings are fixed in 0.8.0.19, with tests for most. Without a test: the stronger model at its own price and after an overload in a real run, notes in live (realtime) sessions, the natural voice failing at its start, a browser that is gone. The two-tabs warning was never tried with a real AI.
2. A build made on this computer needs glibc 2.39: Linux Mint 22, Ubuntu 24.04 or newer. Only the build with Zig on Windows (see `linux/build.sh`) also runs on Mint 21; `whisper-server` needs 2.38 in any case.
3. Wayland: it can look but not click. The login must be X11.
4. The program and the speech files are 1.25 GB. The owner wants all of it in one package.

### 0.8.0.20: read this first

It was written and built on the Windows PC on 2026-12-27, because the owner asked for the Linux version to be brought up to Windows 0.7.0.67. **None of the new parts has run on a real X11 screen.** Start here, not from 0.8.0.19, and use 0.8.0.21 for your next build.

| New on Linux | Where | What to look at first |
|---|---|---|
| The run loop as on Windows: ignored words, hold on "don't", up to six steps in an answer | `linux-app/src/session.rs` | A spoken task with a correction in the middle |
| States over AT-SPI: ticked, selected, switched off, sliders, table rows, paragraphs | `src/desktop/x11/names.rs`, `x11.rs`, shared rules in `src/desktop/shape.rs` and `roles.rs` | `DESKPILOT_NAMES=1` writes the list for the AI into the log. Only for pages of your own |
| What was on the screen at the question, compared when the person confirms | `sight()` in `src/desktop/x11.rs`, `src/desktop/sight.rs` | Confirm on a page where something moves |
| Card kinds: Your turn, Heard but not done, Scheduled task | `linux-app/src/model.rs` (`CardKind`), `pill.rs`, `ui/flow.rs` | README, checks 15 to 17 |
| Schedule, skill files, keyless services | `linux-app/src/ui/plan.rs`, `found.rs`, `app-core/src/schedule.rs`, `skill_files.rs` | `locked()` in `front.rs` on Cinnamon |
| ChatGPT plan through the Codex program | `engine-dll/src/codex.rs`, included by `linux-app/src/main.rs` | Needs `codex login`. Never tried on Linux |
| The screen stays on | `stay_awake()` in `linux-app/src/front.rs` | A task longer than the screen timeout |

Not taken over: scrolling boxes inside a page and entries of drop-down lists in the numbered list, Delete without a question in a text box, volume, media and PC sound.

## 3. What was done on Linux, version by version

| Version | What |
|---|---|
| 0.8.0.11, 0.8.0.12 | First builds made on Linux itself. The pill says why Voice Mode cannot start. Local Whisper, noise suppression, a natural reading voice |
| 0.8.0.13 | Pill stays on top. Open terminals are left alone (`src/desktop/terminal.rs`). Names of programs understood. Ideas from NVIDIA NOCA |
| 0.8.0.14 | Every click on the pill counts, Stop is reliable, programs open once, unknown names lead to a question (`src/desktop/programs.rs`) |
| 0.8.0.15 | A second try presses the button through accessibility (`src/desktop/press.rs`). Long requests are numbered (`src/parts.rs`) |
| 0.8.0.16 | Everything of Windows 0.7.0.40 (below), all speech in the package, Parakeet as the default |
| 0.8.0.17 | The icon of the Windows version; `make-icons.sh` |
| 0.8.0.20 | Everything of Windows 0.7.0.41 to 0.7.0.67, made on Windows |
| 0.8.0.19 | The card also for buttons picked by number and for Place order; 16 findings of the code review |
| 0.8.0.18 | Films end with DeskPilot, closing stops the task first, two tabs of one name |

The reasons, the traps and what was measured are in `PROGRESS.md`, newest at the end. **Read its Linux sections before you change something.**

### Taken over from Windows 0.7.0.40
Engine: guards against repeating, circles and switching back and forth; waiting when a service says "too many requests"; notes per website; a stronger model when stuck; states of switches, words and position on web pages; quiet voices. Window: Parakeet, Names You Say, If stuck, screen recording, utilities, timeout, Action Block, Edit Presets, Save Log, "Show me where", run a preset at once with Ctrl.
Left out: the PowerShell runner `Score.ps1` (its pages are in `linux/score/`, the wording of the tasks is in `Score.ps1`; without that wording the pages make no sense to an AI), and choosing the reading voice in the window. Windows' own source has no tray icon.

## 4. Where things are

| Path | What |
|---|---|
| `linux-app/src/ui.rs`, `ui/*.rs` | The window. `flow.rs` events and pill, `panels.rs` settings and console, `tools.rs` recording, utilities, presets, `tour.rs` tutorial |
| `linux-app/src/model.rs` | What the window knows, saved in `gui-state.json` |
| `linux-app/src/engine.rs`, `session.rs` | Starting a run, and the loop of a run. Windows has its own copy of the loop in `engine-dll/src/lib.rs`: a change to one belongs in the other |
| `linux-app/src/whisper.rs`, `voice.rs`, `hear.rs`, `names.rs` | Speech: Parakeet and Whisper servers on 127.0.0.1:18767, microphone, names |
| `linux-app/src/pill.rs`, `front.rs`, `confirm.rs`, `watchdog.rs` | Pill, which window is in front, the card before risky steps, stop keys |
| `linux-app/src/recorder.rs`, `replay.rs` | Films with ffmpeg; small pictures for the history |
| `src/control/` | What the AI may do and how each step is checked (`work.rs` is the heart) |
| `src/desktop/x11.rs`, `x11/` | Mouse, keyboard, pictures, windows, names of buttons over AT-SPI (`names.rs`) |
| `src/desktop/listing.rs`, `aim.rs`, `roles.rs` | The numbered list of buttons that the AI picks from. The biggest gain for hitting the right thing |
| `src/pace.rs`, `ending.rs`, `learned.rs` | Speed, when a task is over, remembered tasks |
| `app-core/` | What both windows share |
| `linux/` | `VERSION`, build, package, install, `README.txt` for users, `DEBUGGING.md` |

On the owner's computer: work folder `~/DeskPilotAI-handoff` (`builds/<version>`, `github-windows`), program `~/.local/share/DeskPilotAI`, backups `~/.local/share/DeskPilotAI-backups`, settings `~/.config/deskdive/deskdive.toml`, state, logs and history `~/.local/share/deskpilot-ai`.

Reasons for the shared design are in `github-windows/HANDOFF.md`: 5b and 5t speed, 5e and 5o checking clicks, 5j when a task is over, 5q pages that slide, 5r the numbered list, 5v bad connections, 5x to 5aa the newest parts.

## The owner's rules

- **Never read, print, log, copy or package `~/.config/deskdive/env` or any API key.** Also never package `gui-state.json`, `learned.json`, `replays`, `logs` or `report-*.txt`.
- Leave the owner's model, settings and personal data alone. These stay as they are: `takeover_on_input = "hotkey_only"`, `shell_confirm = "never"`, `uia_enabled = false`, `motion_trail = true`.
- **Only Stop, Shift+Space, Escape and Ctrl+Alt+Shift+Escape stop a task.** Moving or clicking the mouse never does. No limit on steps or time.
- The card before Delete, Send, Buy, pay or order, and before shell commands, stays. Submit and plain Enter need none. Do not loosen it further without asking.
- One pill. The microphone picture always means "listen"; a circle with a slash means muted.
- Keep the look and the functions of the window. Ask before changing the layout.
- Nothing that gets around CAPTCHAs, attestations or a model's refusal. Courses, quizzes and exams that certify the owner are theirs to do.
- No root password to install or run DeskPilot. Ask before you install anything with `sudo`.
- **Nothing to GitHub or any public place without a clear yes.** Commit on this computer only and never push. The engine began as somebody else's project (DeskDive, MIT or Apache-2.0).
- Every build the owner tests gets a new number in `linux/VERSION` and a new folder. Older ones stay. Tell the owner which number to look for. Then install it with `linux/install.sh <that folder>`, always, so that the desktop icon opens the newest build (asked for on 2026-12-23).
- Doing what the owner says matters more than talking back. Use plain words, and say what was really tried and what was not.
- **Trials on the owner's real screen need no question** (said on 2026-12-24: "In the future, don't ask for my screen. just do it."). Wait until mouse and keyboard are still. A locked screen stays locked: use a hidden desktop instead.

## 5. Building, testing, installing

```
linux/build.sh                              # needs rustup (no root) and gcc; about 5 minutes
linux/get-speech.sh "$PWD/target/speech"    # once, 1.3 GB; package.sh also does it by itself
linux/build-whisper.sh                      # once, makes target/whisper/whisper-server
linux/package.sh "<new folder>/<version>"   # one .tar.gz with everything
linux/install.sh "<that folder>"            # backs up the old one, sets the icons
cargo test --locked --no-fail-fast          # engine
cargo test --locked --manifest-path linux-app/Cargo.toml
cargo test --locked --manifest-path app-core/Cargo.toml
```

- Give the tests a screen of their own (`xvfb-run -a ...`), and a `HOME`, `XDG_CONFIG_HOME` and `XDG_RUNTIME_DIR` of their own, or they move the owner's mouse.
- **A hidden desktop** for trials: start `Xvfb :95 -screen 0 1500x1400x24`, then in `dbus-run-session` with `DISPLAY=:95` and an own `HOME` start `cinnamon`, wait 6 seconds, then DeskPilot. For a real AI, link the owner's `~/.config/deskdive` into that home; never copy or open the `env` file in it. One run at a time: the lock is in that folder.
- **Never let a test use the real microphone.** Put a stand-in `arecord` first in `PATH` that plays a WAV file. `PULSE_SOURCE` does not help.
- Typing a web address with made keys needs all of `:/?=&`. A trial failed only because the test tool dropped them.
- Check the exit code, `deskpilot --version` and a new string in the program before you trust a build.
- Never run `cargo fmt`; it would change hundreds of lines that nobody touched.
- `cargo test --manifest-path linux-app/Cargo.toml -- --ignored pictures` draws the window into files. Look at them after a change.
- Trials with a real AI cost the owner a little money. Keep this terminal out of front. Use a practice page, never a page where something of the owner's could be sent, bought or answered.

## 6. What to do next

1. Let the owner try their own voice: Voice Mode, wait for "Listening", "Open up Google Chrome". Then Shift+Space during a task.
2. The 14 checks in `linux/README.txt`, with the owner.
3. Try the parts that weak spot 1 lists as untested.
4. About twenty everyday tasks in a row, with a count of what went wrong.
5. Ask the owner about: a build for Mint 21, choosing the reading voice, deleting the old speech files in `~/.local/share/deskpilot-ai/speech` (1.3 GB, not used since 0.8.0.16).

If something fails, ask for the file from the button **Debug Report**, or read the newest log in `~/.local/share/deskpilot-ai/logs`. `linux/DEBUGGING.md` has a table from what is seen to the file to look in.

## 7. Two work on this

- Linux: `linux-app/`, `linux/`, `src/desktop/x11*`, branch `linux-work`, numbers 0.8.0.x.
- Windows: numbers 0.7.0.x. The rest of `src/` and `app-core/` belongs to both. Keep changes there small and commit them by themselves.
- Write what you did and found at the end of `PROGRESS.md`, after each stage, and keep this file up to date.
- To hand work back: `git bundle create deskpilot-linux.bundle --branches`.
