<div align="center">

<img src="assets/deskpilot-ai.png" alt="DeskPilot AI logo" width="120" />

# DeskPilot AI

**An open-source, bring-your-own-model desktop agent for Windows and Linux. Describe a task in plain English, typed or spoken, and DeskPilot AI looks at the screen, moves the mouse and types to get it done in any app.**

[![Windows](https://img.shields.io/badge/Windows%2011%20x64-v0.7.0.34-0078D6?logo=windows&logoColor=white)](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.7.0.34)
[![Linux](https://img.shields.io/badge/Linux%20x64%20(X11)-v0.8.0.9%20test%20build-FCC624?logo=linux&logoColor=black)](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.8.0.9-linux)
[![glibc](https://img.shields.io/badge/Linux-glibc%202.35%2B-informational)](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.8.0.9-linux)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
[![No admin](https://img.shields.io/badge/install-no%20admin%20required-success)](#quick-start)

[Releases](https://github.com/aaronshinkle/DeskPilot-AI/releases) · [Quick Start](#quick-start) · [Features](#features) · [Architecture](#architecture) · [Where we are](WHERE-WE-ARE.md) · [Developer handoff](HANDOFF.md)

</div>

---

DeskPilot AI is a free, open-source alternative to **OpenAI Skydive**. Instead of a subscription and a single model, you bring your own pay-as-you-go API key and pick from Gemini, GPT, Claude, Kimi, DeepSeek, Qwen, Grok, GLM, MiniMax, Mistral and more, through [OpenRouter](https://openrouter.ai/keys) or directly from the provider.

> **Preview software.** Both builds work, but they are still being tested. Several newer features have not yet been tried with a real AI model. Do not leave DeskPilot AI alone with anything important.

## Downloads

| Platform | Version | Release | Package |
| --- | --- | --- | --- |
| Windows 11 x64 (.NET Framework 4.8) | **0.7.0.34** (preview) | [v0.7.0.34](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.7.0.34) | `DeskPilotAI-0.7.0.34-win-x64.zip` |
| Linux x64, X11 session, glibc 2.35+ (Linux Mint 21+ / Ubuntu 22.04+) | **0.8.0.9** (test build) | [v0.8.0.9-linux](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.8.0.9-linux) | `DeskPilotAI-0.8.0.9-linux-x64.tar.gz` |

Every release includes a `SHA256SUMS.txt` so you can check your download.

## Screenshots

| Linux (0.8.0.6 build shown): unified Rust window with the floating HUD pill | Earlier Windows Control Center (v0.6.3) | HUD pill |
| --- | --- | --- |
| ![DeskPilot AI 0.8.0.6 on Linux with the floating pill](assets/screenshots/deskpilot-v0.8.0.6-linux.png) | ![DeskPilot AI v0.6.3 Control Center in dark mode](assets/screenshots/deskpilot-v0.6.3-control-center-dark.png) | ![DeskPilot AI HUD pill](assets/screenshots/deskpilot-v0.6.3-hud-pill.png) |

## Features

### Shared by Windows and Linux

- **One program, one pill.** The window, the floating HUD pill and the engine run as one program. Exactly one always-on-top pill is shown, and it is left out of screenshots so the AI never sees it.
- **Bring your own model.** One OpenRouter key covers most models, or use a direct key from OpenAI, Anthropic, Google Gemini, xAI, DeepSeek or Mistral. Quick buttons jump to Kimi K3.1 Pro, DeepSeek Flash and Gemini 3.8 Flash, and high-end buttons offer Claude Opus 5.6, Claude Fable 5.2, GPT-6.3 Astra and Gemini 4 Carbon. **GPT-6.1 Terra** is in the list.
- **Teach a skill.** Click **Teach**, do a task once yourself, then click **Done**. DeskPilot AI records your clicks, scrolls and shortcuts with a picture of the screen from just before each one, and asks the AI to write the steps. The draft opens in Memory & Skills for you to check and save. Pictures stay in memory and are never written to disk; the keys you type are never recorded (only that something was typed). Typed text can still show up in the pictures, so use **Pause** before anything private.
- **Memory & Skills.** Standing instructions the AI always gets, plus up to 20 named skills you can ask for by typing or speaking. Text that looks like a password or key is refused.
- **Repeat.** Run a typed task a set number of times (up to 1,000) or until you stop it, with an optional wait between rounds. Each round is a fresh AI session.
- **Voice Mode or Text Only.** Three speech choices: Small (fast, local Whisper), Large (more accurate, local Whisper) or Online (OpenRouter). With local speech your voice stays on your computer. The microphone icon always means "listen"; muted adds a circle with a slash.
- **Runs keep going when you use the mouse.** Moving, clicking or scrolling the mouse never stops a run. Only the **Stop** button, `Escape`, or `Ctrl+Alt+Shift+Escape` ends it.
- **Light and Dark themes**, live output console, run history and a health check.

### New in Windows 0.7.0.15 to 0.7.0.34

- **Quick clicks (optional).** The AI plans several clicks at once by name, and Gemini Decision 2, a small fast model from Google, finds each one. A plain "click Next" can skip the main AI completely. Off at first; it needs your own Google Gemini key, and the names of buttons and links on screen go to Google.
- **Clicks by numbered list.** Since 0.7.0.30 the AI picks a button from a numbered list of names together with the picture, so it clicks by name instead of guessing coordinates.
- **It notices wrong clicks.** The AI says what it means to click, DeskPilot AI compares that with what is really there, and a **Clicks** setting decides whether a wrong click is only reported or not made at all. Bad aim is checked before the mouse moves, and a click ring shows the AI where its last click landed.
- **Reads web pages without the browser.** The AI can read a public page as text in about a second. It is never signed in, and every page it reads shows in the console. A box turns it off.
- **Remembers how tasks were done.** After a task of several steps, the AI notes the quickest way to do it again and gets that note when you ask for the same or a similar task. The notes stay on your PC and can be seen, deleted or turned off in Memory & Skills.
- **Remembers what you asked before.** After a Pause, an interruption or a question from the AI, "keep going" continues the same task.
- **Save as Skill.** Turns a finished run in Run History into steps you can check, name and reuse.
- **Shift+Space** starts and stops a task from any window.
- **A card at the pill** shows the last answer, or why a task paused, with a Resume button. A new **Activity tab** lists every step in plain words with its result and time.
- **Waits out bad connections.** A lost connection no longer pauses a task. DeskPilot AI keeps trying for up to 5 minutes, shows "Reconnecting", and takes a fresh look at the screen before going on. Stop works the whole time.
- **Submit goes through without a confirmation card.** Buying, sending and deleting still ask first.
- **Debug Report.** Saves the story of the last run in one file you can hand to any AI (see [DEBUGGING.md](DEBUGGING.md)).
- **Sounds.** An optional soft click tick and an optional lightsaber hum while the AI moves the mouse, each with its own box.
- **Opens programs and websites directly**, and the check at the end of a task is told not to repeat what was already done.
- **Ideas from other desktop agents called Hover** were reviewed and the useful parts built in (credited in `THIRD_PARTY_LICENSES`). Stopping on mouse movement, a card before every action and a step limit were deliberately left out. See [WHERE-WE-ARE.md](WHERE-WE-ARE.md).

### Windows 0.7.0.12 to 0.7.0.14

- **Speed.** Every model runs at the lowest thinking level it accepts. The Speed box also offers Balanced and Careful, and a setting that uses the quickest servers and the provider's paid fast lane (which can cost about double). With the two fastest settings the AI may send up to three steps at once, and long texts are pasted instead of typed. When two actions in a row change nothing, the AI thinks one step through properly, then goes back to fast. DeskPilot AI also waits for a page to react before it takes the next picture.
- **A full tutorial.** 21 short chapters with pointers to the real buttons and example tasks. It opens at start until you turn that off, and the **Tour** button brings it back.
- **Scoreboard** shows the seconds per step for each model.
- **Look closer.** The AI can look at a small part of the screen enlarged, without moving your mouse.
- **Password managers are hidden.** Windows of 1Password, Bitwarden, KeePass and similar programs are covered with grey in every picture. This covers the programs, not a password manager inside your browser.
- **Chat programs.** A message with several lines is sent as one message (line breaks become Shift+Enter in Slack, Discord, Teams, WhatsApp and others).
- **Short commands without the AI.** "scroll down", "page up", "next tab", "new tab", "go back", "refresh", "zoom in", "open https://..." or "press ctrl+t", typed or spoken on their own, are done at once and cost nothing. "again" repeats your last typed task.
- **Skills for certain apps.** A skill can be limited to certain apps; it is then sent only when a typed task starts in that app or mentions it.
- **Websites are opened directly** instead of typing the address.
- **Voice Mode takes over at once.** Turning it on during a task stops the task and starts listening.

### Linux 0.8.0.9 (unified Rust app)

- **One self-contained Rust binary** (`deskpilot`) with the window (eframe/egui) and the engine built in, plus the full command line (`--version`, `doctor`, `self-check`, `run`, `config`).
- **New in 0.8.0.9: speed.** A Speed box (Fastest is the default), the AI gets its picture after the page has reacted, up to three steps per answer, and short commands such as "scroll down", "next tab" or "press ctrl+t" run without the AI. The window steps aside when a task starts so these reach the right program.
- **Remembers earlier requests** ("keep going", "the other one") and **how tasks were done** (notes in `~/.local/share/deskpilot-ai/learned.json`, manageable in Memory & Skills).
- **Floating X11 HUD pill** with status, Repeat, Teach, microphone and Stop, tagged `_DESKDIVE_PILL = 1` and excluded from screen capture, including after you hide and re-show it.
- **X11 emergency stop watchdog.** A dedicated XI2 thread watches physical `Escape` and `Ctrl+Alt+Shift+Escape` and ignores mouse movement, clicks and synthetic keys.
- **Teach on X11** records outside clicks, scrolls and shortcuts with a rolling screenshot buffer kept only in RAM. **Memory & Skills** and **Repeat / Wait**, as on Windows.
- **OpenRouter Auto Fast Mode** with a one-time retry when a model insists on reasoning, and **25 models** in the list including `openai/gpt-6.1-terra` and `openai/gpt-6.1-terra-pro`.
- **Voice Mode / Text Only** with Small, Large or Online speech and graceful fallback when no microphone, local `whisper-server` or key is available.
- Not yet on Linux: the click sound, Pause, the grey area over password managers, Shift+Enter in chat programs, and the Windows-only 0.7.0.15 to 0.7.0.34 features above (Shift+Space, quick clicks, click check, reconnect, Activity tab, and others). New work goes into Windows first.

## Quick Start

### Windows

1. Download `DeskPilotAI-0.7.0.34-win-x64.zip` from the [v0.7.0.34 release](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.7.0.34) and extract it to a folder of your own, such as `Documents\DeskPilotAI`. No admin rights are needed.
2. Run `DeskPilotAI.exe`. Windows may warn you because the program is not signed.
3. Click **API Keys** and add a key. One OpenRouter key covers most models.

Needs 64-bit Windows 11 and .NET Framework 4.8, which Windows 11 includes. Windows 10 is untested.

The optional large speech model is not in the download (547 MB). Get `ggml-large-v3-turbo-q5_0.bin` from [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp/tree/main), put it in the `whisper` folder beside `DeskPilotAI.exe`, and restart.

### Linux

1. Download `DeskPilotAI-0.8.0.9-linux-x64.tar.gz` from the [v0.8.0.9-linux release](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.8.0.9-linux).
2. Extract it (`tar xzf DeskPilotAI-0.8.0.9-linux-x64.tar.gz`) and open the extracted folder.
3. Run `./deskpilot`.
4. Click **API Keys** in the top-right corner and enter your OpenRouter API key. Keys are stored only in `~/.config/deskdive/env` (permissions 0600) and never logged.

Checks from a terminal: `./deskpilot --version`, `./deskpilot doctor`, `./deskpilot self-check`, `./try-deskpilot.sh`.

Needs Linux Mint 21 or newer (or Ubuntu 22.04+) with an **X11** login session, 64-bit Intel or AMD, glibc 2.35 or newer. No root password is needed. The Linux build has been started on Debian 13 with X11 (0.8.0.6 was fully debugged there; 0.8.0.9 was built and packaged on a Windows PC and its test list is still open); it has not yet been run on a Linux Mint computer, and on a native Wayland session the engine can see the screen but cannot click.

**Stopping a task:** use the Stop button, `Escape`, or `Ctrl+Alt+Shift+Escape`. Moving or clicking the mouse does not stop a task.

## Safety and privacy

- Screenshots of your screen are sent to the AI service you choose. On Windows, password manager programs are greyed out; everything else you can see, the AI can see.
- Teach pictures stay in memory and are never saved to disk. They leave your computer only when you click **Done**.
- For long texts DeskPilot AI uses the clipboard and puts your copied text back afterwards.
- With Small or Large speech, your voice stays on your computer. With Online speech, it is sent to OpenRouter.
- Replays and history are kept on your computer only.
- Memory & Skills refuses text that looks like a password or key. It is a safety net, not a guarantee, so never put secrets there.
- DeskPilot AI runs with few confirmations by default (`shell_confirm = "never"`). Watch it while it works.
- Standing defaults: `takeover_on_input = "hotkey_only"`, `shell_confirm = "never"`, `uia_enabled = false`, `motion_trail = true`.

## Architecture

| Part | Folder | What it is |
| --- | --- | --- |
| Windows app | `DeskPilotAI-App/` | C# / WPF / .NET Framework 4.8 window, pill, tutorial, Teach, Repeat, Memory & Skills, speech relay. Compiled with the C# compiler that ships with Windows. |
| Engine | `DeskDive-Source/` | Rust engine, a modified [lymvista/DeskDive](https://github.com/lymvista/DeskDive): AI models, screen capture, mouse and keyboard, safety checks. On Windows it is built as `deskpilot_engine.dll` (`DeskDive-Source/engine-dll`) and loaded by the C# app. |
| Shared core | `DeskDive-Source/app-core/` | Shared Rust catalog, settings, history, Memory & Skills and Teach logic. |
| Linux app | `DeskDive-Source/linux-app/` | Unified Rust desktop app (eframe/egui) with the engine in-process, X11 pill, Teach recorder, voice and the XI2 stop-key watchdog. |
| Linux build scripts | `DeskDive-Source/linux/` | Cross-compile (`build.sh`) and package (`package.sh`) for `x86_64-unknown-linux-gnu.2.35`. |

The long-term goal is one Rust program on both Windows and Linux.

```
DeskPilotAI.exe (Windows, C#)        deskpilot (Linux, Rust)
      |                                     |
      v                                     v
deskpilot_engine.dll (Rust)          engine in the same process (Rust)
```

## Source branches

- `main`: this README plus the source of Windows 0.7.0.34 (`DeskPilotAI-App` and `DeskDive-Source`) and Linux 0.8.0.9 (`DeskDive-Source/linux-app`, one engine for both). Developer docs: [HANDOFF.md](HANDOFF.md), [DEBUGGING.md](DEBUGGING.md), [WHERE-WE-ARE.md](WHERE-WE-ARE.md).
- [`v0.8.0.6-linux`](https://github.com/aaronshinkle/DeskPilot-AI/tree/v0.8.0.6-linux): the earlier Linux 0.8.0.6 Rust source (`DeskDive-Source` at the root, commit `323ced4`).
- Older versions stay available: [`v0.6.7`](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.6.7), [`v0.7.0.7-preview`](https://github.com/aaronshinkle/DeskPilot-AI/tree/v0.7.0.7-preview), [`v0.7.0.11-preview`](https://github.com/aaronshinkle/DeskPilot-AI/tree/v0.7.0.11-preview).

## Build from source

### Windows

The two folders must sit side by side:

```
DeskPilotAI-App     the window, pill and speech helper code (C#)
DeskDive-Source     the engine (Rust)
```

You need Rust and Windows. The build also needs `default-config.toml` and the `whisper` folder from the release zip, placed in `%LOCALAPPDATA%\DeskPilotAI`.

```powershell
powershell -File DeskPilotAI-App\BuildPreview.ps1
```

The result is in `DeskPilotAI-App\bin\VoicePreview`. Tests: `DeskPilotAI-App\RunTests.sh` (Git Bash) and `cargo test` in `DeskDive-Source`. See [HANDOFF.md](HANDOFF.md) for details.

### Linux

From the `DeskDive-Source` folder on `main`:

```bash
cd DeskDive-Source
cargo test --manifest-path app-core/Cargo.toml
cargo test --manifest-path linux-app/Cargo.toml
cargo test --lib
./linux/build.sh      # cross-compiles with Zig and cargo-zigbuild
./linux/package.sh
```

## Credits and licenses

- The engine is a modified version of [DeskDive](https://github.com/lymvista/DeskDive), used under MIT or Apache 2.0. See `LICENSE-MIT`, `LICENSE-APACHE` and `NOTICE`.
- Speech recognition: [whisper.cpp](https://github.com/ggml-org/whisper.cpp) and OpenAI Whisper models, MIT.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option, matching upstream DeskDive.
