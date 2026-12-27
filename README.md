


<div align="center">

<img src="assets/deskpilot-ai.png" alt="DeskPilot AI logo" width="120" />

# DeskPilot AI

### Tell your computer what to do. It does it.

**DeskPilot AI is a free, open-source AI desktop agent for Windows and Linux. Type or say a task in plain English, and it looks at your screen, moves the mouse, clicks and types in any app, step after step, until the job is done.**

[![Windows](https://img.shields.io/badge/Windows%2011%20x64-v0.7.0.68-0078D6?logo=windows&logoColor=white)](https://github.com/aaronshinkle/DeskPilot-AI/releases/latest)
[![Linux](https://img.shields.io/badge/Linux%20x64%20(X11)-v0.8.0.19%20test%20build-FCC624?logo=linux&logoColor=black)](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.8.0.19-linux)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
[![No admin](https://img.shields.io/badge/install-no%20admin%20required-success)](#quick-start)

**[⬇ Download the latest release](https://github.com/aaronshinkle/DeskPilot-AI/releases/latest)** · [Watch the video](#watch-it-take-a-40-question-biology-quiz) · [Quick Start](#quick-start) · [What it can do](#what-it-can-do) · [Features](#features) · [Where we are](WHERE-WE-ARE.md) · [Developer handoff](HANDOFF.md)

</div>

---

## What is DeskPilot AI?

Most AI assistants stop at telling you what to do. **DeskPilot AI does it for you.** Give it a goal the way you would ask a person sitting at your computer:

> "Open Chrome, search for the weather in Denver this weekend, and tell me if I need a jacket."

DeskPilot AI takes a picture of the screen, asks the AI model you chose what to do next, clicks and types, looks again, and keeps going through as many steps as the task needs. A small floating pill shows what it is doing and has a **Stop** button.

It is an open-source alternative to **OpenAI Skydive**, with one big difference: **you bring your own AI model.** There is no subscription. You use a pay-as-you-go key, usually from [OpenRouter](https://openrouter.ai/keys), and pick from Gemini, GPT, Claude, Kimi, DeepSeek, Qwen, Grok, GLM, MiniMax, Mistral and more.

> **Preview software.** It works, but it is still being tested. Watch it while it works, and do not leave it alone with anything important.

## Watch it take a 40-question biology quiz

https://github.com/user-attachments/assets/27899ccf-26c9-40cf-bca0-aa1dda1d06b3

**40 of 40 in 1 minute 25 seconds.** One real run, not cut and not sped up: DeskPilot AI for Windows 0.7.0.47 with Claude Opus 5.6 reads each page, picks the answers, types the numbers and presses Next. It is a practice quiz made for this demo; [see how it was made](demo/README.md).

## What it can do

Everyday jobs you can hand over by typing or speaking:

- **Fill things in.** Work through a multi-page web form or an online course, clicking Next and choosing answers as it goes.
- **Help you take quizzes and tests.** It reads the questions on the screen, picks or types the answers and goes on to the next page: single choice, select all that apply, and number questions. Results depend on the AI model, so check the answers, and use it only where help is allowed.
- **Tidy your files.** Open File Explorer, find files, rename them, or open programs and desktop icons (desktop icons and files are double-clicked so they open).
- **Use websites and apps for you.** Open a website directly, scroll a long list or table to find something, flip switches on or off, and answer questions about what is on the page.
- **Do small chores fast.** "scroll down", "next tab", "go back", "refresh", "open https://..." or "press ctrl+t", typed or spoken on their own, happen at once without calling the AI, so they cost nothing.
- **Repeat work.** Use **Repeat** to run the same typed task a set number of times (up to 1,000) or until you stop it.
- **Learn from you.** Click **Teach**, do a task once yourself, and the AI writes the steps as a skill you can check, save and ask for later by name.
- **Work hands-free.** Switch on Voice Mode and just say what you want.

## Why DeskPilot AI

- **Any app, not just the browser.** It works on the whole desktop: browsers, File Explorer, Calculator, chat programs and other Windows apps.
- **Bring your own model.** One OpenRouter key covers most models, or use a direct key from OpenAI, Anthropic, Google Gemini, xAI, DeepSeek or Mistral. Switch models with one click, and see seconds per step for each model on the **Scoreboard**.
- **Voice that stays on your PC.** Windows 0.7.0.68 and Linux 0.8.0.19 include **NVIDIA Parakeet** speech recognition, about 0.4 seconds per sentence, plus Whisper. Nothing extra to download, and with local speech your voice never leaves your computer.
- **You stay in control.** A floating pill shows the status and has **Stop**. `Escape`, `Ctrl+Alt+Shift+Escape` or `Shift+Space` also stop a task. **Moving or clicking your mouse never stops a run by accident**, so you can keep using your computer while it works.
- **Keeps going.** It works through multi-step tasks until the goal is done or you stop it, waits out lost connections for up to 5 minutes, and retries when the AI service is busy or goes silent.
- **Remembers.** It notes how a task was done and short tips for websites that did not work as expected, and gets those notes next time. The notes stay on your PC.
- **Free and open source** (MIT or Apache 2.0).

## Screenshots

| Linux (0.8.0.6 build shown): window with the floating pill | Earlier Windows Control Center (v0.6.3) | Floating pill |
| --- | --- | --- |
| ![DeskPilot AI 0.8.0.6 on Linux with the floating pill](assets/screenshots/deskpilot-v0.8.0.6-linux.png) | ![DeskPilot AI v0.6.3 Control Center in dark mode](assets/screenshots/deskpilot-v0.6.3-control-center-dark.png) | ![DeskPilot AI floating pill](assets/screenshots/deskpilot-v0.6.3-hud-pill.png) |

## Quick Start

### Windows

1. **Download** `DeskPilotAI-0.7.0.68-win-x64.zip` (about 900 MB, because the Parakeet speech model is included) from the [latest release](https://github.com/aaronshinkle/DeskPilot-AI/releases/latest).
2. **Extract** it to a folder of your own, such as `Documents\DeskPilotAI`. No admin rights are needed.
3. **Run** `DeskPilotAI.exe`. Windows may warn you because the program is not signed.
4. **Add your key:** click **API Keys** and paste a key. One [OpenRouter key](https://openrouter.ai/keys) covers most models.
5. **Give it a task:** type what you want done and press Enter, or turn on Voice Mode and say it.

Needs 64-bit Windows 11 and .NET Framework 4.8, which Windows 11 includes. Windows 10 is untested.

Parakeet runs on your PC, uses about 900 MB of memory while a voice task runs, and understands English only. If it cannot start, Whisper Small is used. The optional Whisper Large model is not in the download (547 MB): get `ggml-large-v3-turbo-q5_0.bin` from [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp/tree/main), put it in the `whisper` folder beside `DeskPilotAI.exe`, and restart.

### Linux

1. Download `DeskPilotAI-0.8.0.19-linux-x64.tar.gz` (about 1.2 GB, because Parakeet, Whisper and the reading voices are included) from the [v0.8.0.19-linux release](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.8.0.19-linux).
2. Extract it (`tar xzf DeskPilotAI-0.8.0.19-linux-x64.tar.gz`) and open the extracted folder.
3. Run `./deskpilot`. For an icon on the desktop and in the menu, run `./make-icons.sh` once.
4. Click **API Keys** in the top-right corner and enter your OpenRouter API key. Keys are stored only in `~/.config/deskdive/env` (permissions 0600) and never logged.

Checks from a terminal: `./deskpilot --version`, `./deskpilot doctor`, `./deskpilot self-check`, `./try-deskpilot.sh`.

Needs Linux Mint 22 or newer (or Ubuntu 24.04+) with an **X11** login session, 64-bit Intel or AMD, glibc 2.39 or newer. No root password is needed. This build was made and tried on the owner's Linux Mint 22.3 laptop. On a native Wayland session the engine can see the screen but cannot click.

**Stopping a task:** use the Stop button, `Escape`, `Ctrl+Alt+Shift+Escape`, or `Shift+Space` on Windows. Moving or clicking the mouse does not stop a task.

## Downloads

| Platform | Version | Release | Package |
| --- | --- | --- | --- |
| Windows 11 x64 (.NET Framework 4.8) | **0.7.0.68** (preview, Latest) | [v0.7.0.68](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.7.0.68) | `DeskPilotAI-0.7.0.68-win-x64.zip` |
| Linux x64, X11 session, glibc 2.39+ (Linux Mint 22+ / Ubuntu 24.04+) | **0.8.0.19** (test build) | [v0.8.0.19-linux](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.8.0.19-linux) | `DeskPilotAI-0.8.0.19-linux-x64.tar.gz` |

Every release includes a `SHA256SUMS.txt` so you can check your download.

## Features

### New in Windows 0.7.0.65 to 0.7.0.68

- **Faster.** Shorter waits after clicks, up to six steps from one answer, and several messages, clients or orders opened and read together. An answer that repeats itself without end is cut and asked again.
- **Reads tables on web pages** and clicks their rows by number. Lists in a box of their own, such as a mailbox, name the entries that are out of sight.
- **Knows what it opened.** A message that says the same as the one before it is passed on to the AI too, so it is not opened again and again.
- **Your Confirm counts, also when something moves on the page.** The same window, button, place, words and prices count. If one of them changed, it asks again.
- **Safer.** An approval counts only for the button that was there when the card came up, never for another one with the same name. Buttons with long names, in other languages or drawn by the page itself ask as well, and so does a button that only says "Order". Delete no longer asks when the cursor is in a text box with text.

### New in Windows 0.7.0.48 to 0.7.0.64

- **Finds more on a page.** Rows, tiles, switches and sliders that a page draws itself are in the AI's list. It knows what is disabled, which boxes scroll by themselves and which tick boxes are out of sight. A slider is set to the exact value with the arrow keys.
- **Holds, drags and follows.** The AI can hold down the mouse button or a key, drag, click with Ctrl or Shift held, and keep the mouse on something that moves.
- **Gets out of circles.** When clicks lead back to the same place or a key does nothing, the AI is told so and tries another way. It stops too early less often on long pages and forms.
- **Hears you from the first word.** "Pause this", "turn it up", "mute" and "undo that" happen at once, without the AI. "Don't" or "wait" holds the next click. When your words were heard but not acted on, a card says so and has a **Do it** button.
- **Hear PC sound (optional, off at first).** The AI gets the words that videos and pages play, in writing. They are understood on your PC.
- **Schedule, Your turn, backup model.** Tasks at a set time while DeskPilot is open; Ready, Skip and Stop when a task needs you; another model when yours does not answer; and the PC can be kept awake during a task.
- **Uses the AI you already have.** At the first start it offers the ChatGPT app, Ollama and saved keys. The model menu lists new models by itself.
- **Skill files.** Skills can be exported and imported as SKILL.md files. Only add files you trust.
- **Safer clicks.** Just before a press or a drop, DeskPilot looks once more at what is under the mouse, so Buy, Pay, Send or Delete is not hit by surprise. "Continue as" and "Sign in with" buttons ask first. A plain tick box such as "Send me the newsletter" does not ask.

### New in Windows 0.7.0.43 to 0.7.0.47

- **0.7.0.47:** What you say while a task runs takes over, and what is taken for talk is shown as "Ignored". A text field that is ready is not clicked again. Small spoken requests end when they are done.
- **0.7.0.46:** Buttons that buy, pay, order, send or delete ask first again, also when the AI clicks by number or place. DeskPilot's own time per click fell from 1,151 to 932 ms in our timer. Teach works with the ChatGPT plan. Online speech no longer hears DeskPilot's own voice.
- **0.7.0.45:** ChatGPT as a choice of AI, on the ChatGPT plan through the Codex program, with no API key. Talk in the room is ignored. "Place order" buttons and disguised delete commands ask first. "Open Paint" and "open Downloads" work without the AI.
- **0.7.0.44:** Stopping a spoken task no longer restarts DeskPilot. "Stop what you're doing" stops the task by voice, and "stop what you're doing and go to ..." goes straight to the new request. "Click next" during a task no longer ends it.
- **0.7.0.43:** Independent voice tasks start fresh, a spoken command can be repeated, and repeated clicks without progress are noticed.

### New in Windows 0.7.0.41 and 0.7.0.42

- **Faster start (0.7.0.42).** Before each task DeskPilot asked PowerShell twice whether the key file is private. It now asks Windows directly, which takes milliseconds, so a task starts up to about 0.4 seconds sooner. The first picture is taken only when your page is in front and DeskPilot's own window is gone. The log shows the speech choice that is really set.
- **About 15 small fixes (0.7.0.41).** The first click of a new task is no longer held back by the last click of the task before. After two steps without effect the AI thinks harder for one step, then goes back to its usual speed. Groups of steps with slightly wrong names are understood. One endless line on a page no longer hides the text after it. DeskPilot gives back up to about 60 MB of memory after a task. A task typed in the main window starts in the window behind it. A cleared Run History is also gone from the History tab. Starting a recording right after stopping one no longer ends the new one. The tutorial names all four speech choices.

### New in Windows 0.7.0.35 to 0.7.0.40

- **Desktop icons and files open.** They are double-clicked, so they open.
- **Better at fiddly pages.** Lists that move, switches (on/off), renaming files, buttons with the same name, and scrolling the right way.
- **Gets out of loops.** The AI is told when it only scrolls back and forth or presses two buttons in a circle, and a star or switch is no longer clicked back and forth.
- **Handles a busy AI service.** It waits when the service has too many requests, and asks again when the service accepts a question and then goes silent, instead of pausing.
- **Optional stronger model when stuck.** An optional stronger model can take over when it is stuck (Quick Config, off until you choose one).
- **Parakeet speech, included.** A new local speech choice (NVIDIA), about 0.4 seconds per sentence and the default. A quiet voice is heard from its first sound.
- **Names You Say.** A list for names that speech recognition gets wrong.
- **Remembers websites.** Short notes are kept for each website about how to get on there.
- **Calculator and sums.** Numbered buttons (as in Calculator) are matched by name, and sums are typed in one go.

### Shared by Windows and Linux

- **One program, one pill.** The window, the floating pill and the engine run as one program. Exactly one always-on-top pill is shown, and it is left out of screenshots so the AI never sees it.
- **Bring your own model.** One OpenRouter key covers most models, or a direct key from OpenAI, Anthropic, Google Gemini, xAI, DeepSeek or Mistral. Quick buttons jump to fast models, and high-end buttons offer Claude Opus 5.6, Claude Fable 5.2, GPT-6.3 Astra and Gemini 4 Carbon. **GPT-6.1 Terra** is in the list.
- **Teach a skill.** Click **Teach**, do a task once yourself, then click **Done**. DeskPilot AI records your clicks, scrolls and shortcuts with a picture of the screen from just before each one, and asks the AI to write the steps. The draft opens in Memory & Skills for you to check and save. Pictures stay in memory and are never written to disk; the keys you type are never recorded (only that something was typed). Typed text can still show up in the pictures, so use **Pause** before anything private.
- **Memory & Skills.** Standing instructions the AI always gets, plus named skills you can ask for by typing or speaking. Text that looks like a password or key is refused.
- **Repeat.** Run a typed task a set number of times or until you stop it, with an optional wait between rounds. Each round is a fresh AI session.
- **Voice Mode or Text Only.** Local speech keeps your voice on your computer; Online speech sends it to OpenRouter. The microphone icon always means "listen"; muted adds a circle with a slash.
- **Runs keep going when you use the mouse.** Moving, clicking or scrolling the mouse never stops a run. Only the **Stop** button, `Escape`, or `Ctrl+Alt+Shift+Escape` ends it.
- **Light and Dark themes**, live output console, run history and a health check.

### Also in Windows (0.7.0.12 to 0.7.0.34)

- **Quick clicks (optional).** The AI plans several clicks at once by name, and Gemini Decision 2, a small fast model from Google, finds each one. Off at first; it needs your own Google Gemini key, and the names of buttons and links on screen go to Google.
- **Clicks by numbered list**, so the AI clicks by name instead of guessing coordinates.
- **It notices wrong clicks.** The AI says what it means to click, DeskPilot AI compares that with what is really there, and a **Clicks** setting decides whether a wrong click is only reported or not made at all.
- **Reads web pages without the browser.** The AI can read a public page as text in about a second. It is never signed in, and every page it reads shows in the console.
- **Remembers how tasks were done** and **what you asked before**: after a Pause, an interruption or a question from the AI, "keep going" continues the same task.
- **Save as Skill** turns a finished run in Run History into steps you can check, name and reuse.
- **Shift+Space** starts and stops a task from any window.
- **A card at the pill** shows the last answer, or why a task paused, with a Resume button. The **Activity tab** lists every step in plain words with its result and time.
- **Waits out bad connections** for up to 5 minutes and shows "Reconnecting". Stop works the whole time.
- **Debug Report** saves the story of the last run in one file you can hand to any AI (see [DEBUGGING.md](DEBUGGING.md)).
- **Speed settings.** Every model runs at the lowest thinking level it accepts; the Speed box also offers Balanced and Careful.
- **A full tutorial** of 21 short chapters; the **Tour** button brings it back.
- **Look closer.** The AI can look at a small part of the screen enlarged, without moving your mouse.
- **Password managers are hidden.** Windows of 1Password, Bitwarden, KeePass and similar programs are covered with grey in every picture.
- **Chat programs.** A message with several lines is sent as one message.
- **Optional sounds:** a soft click tick and a lightsaber hum while the AI moves the mouse.

### Linux 0.8.0.19 (unified Rust app)

- **One self-contained Rust binary** (`deskpilot`) with the window, the floating pill and the engine built in.
- **Speech is in the package.** Parakeet (NVIDIA), Whisper and the reading voices are included, so nothing is downloaded afterwards. That makes the package about 1.2 GB. Parakeet is the default and recognizes English on this computer in about half a second.
- **Windows features through 0.7.0.40**, including Names You Say, an optional stronger model when stuck, notes about websites, screen recording, and "Show me where" in the tutorial.
- **Same icon as Windows**, on the window, the desktop and in the menu.
- **Safer approval.** The card also comes when the AI picks Send, Delete or Buy by its number, and for "Place order".
- **Clicks and reading.** "Turn it on" and then "turn it off" both count, and so does a click after typing. After Resume, and on long pages, the AI gets the text it scrolled through.
- **Voice and recording.** The first word from a headset that is silent between words is no longer lost. A film ends when DeskPilot crashes, and closing DeskPilot stops a running task first.
- **Emergency stop** on the Stop button, `Shift+Space`, physical `Escape` and `Ctrl+Alt+Shift+Escape`. Moving or clicking the mouse never stops a run.

## Safety and privacy

- Screenshots of your screen are sent to the AI service you choose. On Windows, password manager programs are greyed out; everything else you can see, the AI can see.
- Teach pictures stay in memory and are never saved to disk. They leave your computer only when you click **Done**.
- For long texts DeskPilot AI uses the clipboard and puts your copied text back afterwards.
- With Parakeet or Whisper speech, your voice stays on your computer. With Online speech, it is sent to OpenRouter.
- Replays and history are kept on your computer only.
- Memory & Skills refuses text that looks like a password or key. It is a safety net, not a guarantee, so never put secrets there.
- DeskPilot AI runs with few confirmations by default (`shell_confirm = "never"`). Watch it while it works.

## Architecture

| Part | Folder | What it is |
| --- | --- | --- |
| Windows app | `DeskPilotAI-App/` | C# / WPF / .NET Framework 4.8 window, pill, tutorial, Teach, Repeat, Memory & Skills, speech relay. Compiled with the C# compiler that ships with Windows. |
| Engine | `DeskDive-Source/` | Rust engine, a modified [lymvista/DeskDive](https://github.com/lymvista/DeskDive): AI models, screen capture, mouse and keyboard, safety checks. On Windows it is built as `deskpilot_engine.dll` (`DeskDive-Source/engine-dll`) and loaded by the C# app. |
| Shared core | `DeskDive-Source/app-core/` | Shared Rust catalog, settings, history, Memory & Skills and Teach logic. |
| Linux app | `DeskDive-Source/linux-app/` | Unified Rust desktop app (eframe/egui) with the engine in-process, X11 pill, Teach recorder, voice and the stop-key watchdog. |
| Linux build scripts | `DeskDive-Source/linux/` | Cross-compile (`build.sh`) and package (`package.sh`) for `x86_64-unknown-linux-gnu.2.35`. |

```
DeskPilotAI.exe (Windows, C#)        deskpilot (Linux, Rust)
      |                                     |
      v                                     v
deskpilot_engine.dll (Rust)          engine in the same process (Rust)
```

## Source

- `main`: this README plus the source of Windows 0.7.0.68 (`DeskPilotAI-App` and `DeskDive-Source`) and Linux 0.8.0.20 (`DeskDive-Source/linux-app`). Linux 0.8.0.20 has not been tried on a Linux computer yet, so the Linux download is still 0.8.0.19. Developer docs: [HANDOFF.md](HANDOFF.md), [DEBUGGING.md](DEBUGGING.md), [WHERE-WE-ARE.md](WHERE-WE-ARE.md).
- [`v0.8.0.6-linux`](https://github.com/aaronshinkle/DeskPilot-AI/tree/v0.8.0.6-linux): the earlier Linux 0.8.0.6 Rust source.
- Older versions stay available: [`v0.6.7`](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.6.7), [`v0.7.0.7-preview`](https://github.com/aaronshinkle/DeskPilot-AI/tree/v0.7.0.7-preview), [`v0.7.0.11-preview`](https://github.com/aaronshinkle/DeskPilot-AI/tree/v0.7.0.11-preview), [`v0.7.0.34`](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.7.0.34), [`v0.7.0.42`](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.7.0.42), [`v0.7.0.47`](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.7.0.47), [`v0.7.0.64`](https://github.com/aaronshinkle/DeskPilot-AI/releases/tag/v0.7.0.64).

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
- Speech recognition: NVIDIA Parakeet TDT 0.6B V2 (CC-BY-4.0) with [parakeet.cpp](https://github.com/mudler/parakeet.cpp) (MIT).
- Speech recognition: [whisper.cpp](https://github.com/ggml-org/whisper.cpp) and OpenAI Whisper models, MIT.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option, matching upstream DeskDive.
