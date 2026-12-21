<div align="center">

<img src="assets/deskpilot-ai.png" alt="DeskPilot AI logo" width="120" />

# DeskPilot AI

**An open-source, bring-your-own-model Windows alternative to OpenAI Skydive — with a dark-mode WPF Control Center, always-on-top HUD pill, local Whisper voice control, and one-click OpenRouter model switching.**

[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%2F%2011%20x64-0078D6?logo=windows&logoColor=white)](https://github.com/aaronshinkle/DeskPilot-AI/releases)
[![Release](https://img.shields.io/github/v/release/aaronshinkle/DeskPilot-AI?label=release&color=8B7CFF)](https://github.com/aaronshinkle/DeskPilot-AI/releases/latest)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
[![No admin](https://img.shields.io/badge/install-no%20admin%20required-success)](#quick-start)

[Download](https://github.com/aaronshinkle/DeskPilot-AI/releases/latest) · [Quick Start](#quick-start) · [Architecture](#architecture) · [Contributing](CONTRIBUTING.md)

</div>

---

Describe a task in plain English, or say it out loud, and DeskPilot AI moves the mouse and types to get it done in any app on your PC.

Built as a free, open-source Windows competitor to **OpenAI Skydive**: instead of locking you into a ChatGPT Pro subscription and a single model, DeskPilot AI lets you switch between Kimi K3.1 Pro, DeepSeek Flash, Gemini 3.8 Flash, Claude, GPT, and Grok with pay-as-you-go API keys while keeping voice transcription local on your PC.

## Why DeskPilot AI?

- **Zero-admin Windows install.** Double-click `Install.cmd`. It uses the built-in Windows PowerShell 5.1 and WPF, and ships the Rust engine and local Whisper speech recognition. Everything installs into your own user folder.
- **One-click model switching.** Use one [OpenRouter](https://openrouter.ai/keys) key for Kimi K3.1 Pro, DeepSeek Flash, Gemini 3.8 Flash, Claude, GPT, Grok and more, or bring a direct key from OpenAI, Anthropic, Google Gemini, xAI, DeepSeek or Mistral. Quick-switch chips jump between Kimi K3.1 Pro, DeepSeek Flash and Gemini 3.8 Flash.
- **Continuous multi-step runs that don't abort when you bump the mouse.** With `takeover_on_input = "hotkey_only"`, moving, clicking or scrolling the mouse never stops a run. Only the **Stop** button, `Escape`, or `Ctrl+Alt+Shift+Escape` ends it, so you can keep using your PC while the agent works.
- **Unified always-on-top pill.** Start text or voice tasks from a compact HUD pill. It shows a live `MUTED` badge and plays a gentle chime plus a taskbar flash when a run pauses on a limit or needs your input.
- **Local offline voice input.** The bundled Whisper model (`ggml-base-q5_1`) transcribes on your PC, so there is no cloud speech-to-text cost and your voice never leaves the machine. Windows' built-in voice can read results aloud.
- **Built-in safety and transparency.** The installer verifies every file with SHA-256. You get run history with cost estimates, a model scoreboard, optional replay recording (kept on your PC only), and configurable pause limits (`no_progress_limit`, `repeat_action_limit`, `verify_failure_limit`).

## Screenshots

| Dark-mode Control Center | Always-on-top HUD pill |
| --- | --- |
| ![DeskPilot AI v0.6.3 Control Center in dark mode](assets/screenshots/deskpilot-v0.6.3-control-center-dark.png) | ![DeskPilot AI HUD pill](assets/screenshots/deskpilot-v0.6.3-hud-pill.png) |

## DeskPilot AI vs. OpenAI Skydive

| | DeskPilot AI | OpenAI Skydive |
| --- | --- | --- |
| Source | Open source (MIT OR Apache-2.0) | Closed source |
| AI model | Bring your own key: OpenRouter (Kimi, DeepSeek, Gemini, Claude, GPT, Grok and more) or direct provider keys | OpenAI models |
| Cost | Pay-as-you-go API usage, often pennies per task; no subscription | Requires a ChatGPT plan that includes Skydive |
| Voice input | Local offline Whisper on your PC; voice audio stays on your PC | OpenAI cloud service |
| Mouse movement during a run | Does not abort runs with `takeover_on_input = "hotkey_only"`; stop with the Stop button, `Escape` or `Ctrl+Alt+Shift+Escape` | Not compared |
| Install | No admin rights; installs into your user folder | OpenAI desktop app |

## Quick Start

1. **Download** `DeskPilotAI-win-x64.zip` from the [latest release](https://github.com/aaronshinkle/DeskPilot-AI/releases/latest) and extract it.
2. **Extract and run `Install.cmd`** from the extracted `DeskPilotAI` folder. (Optional: run `Check.cmd` first to verify the files without installing.)
3. **Launch DeskPilot AI** from the Start menu or desktop shortcut and add your OpenRouter (or direct provider) API key when asked.

Requirements: Windows 10 or 11 (64-bit) and an API key. The first time, Windows SmartScreen or your antivirus may warn about `deskpilot.exe` or the Whisper server because they are not code-signed. Compare the download against the release `SHA256SUMS.txt` before continuing.

**Stopping a run:** use the Stop button, `Escape`, or `Ctrl+Alt+Shift+Escape`.

**Uninstall:** Start menu > DeskPilot AI > **Uninstall DeskPilot AI**. Your settings and API key in `%USERPROFILE%\.config\deskdive` are kept.

## Architecture

- **Control Center GUI: `DeskPilotAI.ps1`.** A PowerShell 5.1 / WPF app that provides the dark-mode Control Center, the idle HUD pill, model switching, API key management, run history, replays and voice mode.
- **Rust core: `core/` -> `lib\deskpilot_core.dll`.** A small native library for model filtering, session rules, usage and cost accounting, and run summaries.
- **Rust engine: `bin\deskpilot.exe`.** Takes screenshots, asks the AI model what to do, and drives the mouse and keyboard. It is a customized Windows build of the open-source [lymvista/DeskDive](https://github.com/lymvista/DeskDive) engine. Local speech recognition uses [whisper.cpp](https://github.com/ggml-org/whisper.cpp) with C# audio helpers in `whisper/`.

The engine and Whisper binaries are not stored in git. They ship inside the release zip.

## Building from source

See [CONTRIBUTING.md](CONTRIBUTING.md) for the PowerShell, C# and Rust checks. Building a full installer also needs the engine and Whisper binaries from a release zip, because the custom engine source is not in this repository yet.

## What's new in v0.6.3

- Fixed a startup crash on Windows PowerShell 5.1 that made v0.6.2 close immediately on launch.
- Removed a startup console warning: "Voice hotkey setup failed ... '$script:PillSpeak' ...".

See [RELEASE-NOTES.md](RELEASE-NOTES.md).

See [RELEASE-NOTES.md](RELEASE-NOTES.md).

## Credits

DeskPilot AI is built on [lymvista/DeskDive](https://github.com/lymvista/DeskDive) by the DeskDive contributors, which is dual-licensed under MIT OR Apache-2.0. Thank you to the DeskDive authors. Speech recognition comes from [whisper.cpp](https://github.com/ggml-org/whisper.cpp) and the OpenAI Whisper model, both MIT licensed. Third-party notices are in [`LICENSES/`](LICENSES/).

The source for the custom Windows engine patches (engine v0.6.1) will be added to this repository in an upcoming commit.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option, matching upstream DeskDive.

Unless you state otherwise, any contribution you intentionally submit for inclusion in this project, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
