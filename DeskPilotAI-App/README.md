# DeskPilot AI

A Windows control center for an AI desktop agent. Describe a task in plain English, typed or spoken, and DeskPilot AI moves the mouse and types to get it done in any app on your PC.

**This is a preview (0.7.0.14).** It works, but it is still being tested. Do not leave it alone with anything important.

## What is new in 0.7.0

- **Speed:** every model runs at the lowest thinking level it accepts. The Speed box in Quick Config also offers Balanced and Careful, which are slower and may make fewer mistakes, and one that also uses the quickest servers and the paid fast lane, which can cost about double. With the two fastest settings the AI may send up to three steps at once, and long texts are pasted instead of typed. When two actions in a row change nothing, the AI thinks one step through properly, then goes back to fast. It also waits for a page to react before it looks at it.
- **A full tutorial:** 21 short chapters with pointers to the real buttons and example tasks. It opens at start until you turn that off, and the Tour button brings it back.
- **GPT-6.1 Terra** and other fast models are in the list, and the Scoreboard shows the seconds per step for each model.
- **Sharper eyes:** the AI can look at a small part of the screen enlarged, without moving your mouse.
- **Password managers are hidden:** windows of 1Password, Bitwarden, KeePass and others are covered with grey in every picture. This works for the programs, not for a password manager inside your browser.
- **Chat programs:** a message with several lines is sent as one message.
- **Short commands:** "scroll down", "page up", "next tab", "new tab", "go back", "refresh", "zoom in", "open https://..." or "press ctrl+t", typed or spoken on their own, are done at once without the AI and cost nothing. The browser ones need a browser in front. "again" repeats your last typed task.
- **Teach:** click Teach a Skill, do a task once yourself, and the AI writes the steps for you to check and save as a skill. It takes a picture of the screen at each click and shortcut and sends them to the AI service you chose when you click Done. The pictures are never saved to disk. The keys you type are not recorded, but typed text can show in the pictures, so use Pause before anything private.
- **Repeat:** do a typed task a set number of times or until you stop it. The Repeat button on the pill also works while a task is running, and Stop, Escape or the emergency hotkey ends all of it. Every round is billed like a run.
- **Memory & Skills:** standing instructions the AI always gets, and named skills you can ask for by typing or speaking. They are stored on your PC and sent to the AI service you chose with every task, so never put passwords in them. A skill can be limited to certain apps; it then goes along only when a typed task starts in that app or mentions it.
- **One program, one pill.** The window, the pill and the engine used to be separate programs. Now they are one. Voice Mode adds only a small speech helper.
- **Voice Mode takes over at once.** Turning it on during a task stops the task and starts listening.
- **Three speech choices:** Small (fast, on your PC), Large (more accurate, on your PC) or Online (OpenRouter).
- **Websites are opened directly** instead of typing the address.
- **High-end model buttons:** Claude Opus 5.6, Claude Fable 5.2, GPT-6.3 Astra and Gemini 4 Carbon.
- **Faster stopping.**

## Install

1. Download `DeskPilotAI-0.7.0.14-win-x64.zip` from Releases and extract it to a folder of your own, such as `Documents\DeskPilotAI`. No admin rights are needed.
2. Run `DeskPilotAI.exe`. Windows may warn you because the program is not signed.
3. Click **API Keys** and add a key. One OpenRouter key covers most models.

Needs 64-bit Windows 11 and .NET Framework 4.8, which Windows 11 includes. Windows 10 is untested.

### Large speech model (optional)

It is not in the download because it is 547 MB. Get `ggml-large-v3-turbo-q5_0.bin` from [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp/tree/main), put it in the `whisper` folder beside `DeskPilotAI.exe`, and restart.

## Stopping a task

Use the Stop button, Escape, or Ctrl+Alt+Shift+Escape. Moving or clicking the mouse does not stop a task.

## Safety and privacy

- Screenshots of your screen are sent to the AI service you choose. Password manager programs are greyed out; everything else you can see, the AI can see.
- For long texts DeskPilot uses the clipboard and puts your copied text back afterwards.
- With Small or Large speech, your voice stays on your PC. With Online speech, it is sent to OpenRouter.
- Replays (small screenshots of each run) and your history are kept on your PC only.
- DeskPilot AI runs with few confirmations by default (`shell_confirm = "never"`). Watch it while it works.

## Build from source

The two folders must sit side by side:

```
DeskPilotAI-App     the window, pill and speech helper code (C#)
DeskDive-Source     the engine (Rust)
```

You need Rust and Windows. The build also needs `default-config.toml` and the `whisper` folder from the release zip, placed in `%LOCALAPPDATA%\DeskPilotAI`.

```powershell
powershell -File DeskPilotAI-App\BuildPreview.ps1
```

The result is in `DeskPilotAI-App\bin\VoicePreview`. Tests: `DeskPilotAI-App\RunTests.sh` (Git Bash) and `cargo test` in `DeskDive-Source`.

## Credits and licenses

- The engine is a modified version of [DeskDive](https://github.com/lymvista/DeskDive), used under MIT or Apache 2.0. See `LICENSE-MIT`, `LICENSE-APACHE` and `NOTICE`.
- Speech recognition: [whisper.cpp](https://github.com/ggml-org/whisper.cpp) and OpenAI Whisper models, MIT. See `whisper\LICENSE`.
