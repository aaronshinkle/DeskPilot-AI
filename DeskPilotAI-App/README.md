# DeskPilot AI

A Windows control center for an AI desktop agent. Describe a task in plain English, typed or spoken, and DeskPilot AI moves the mouse and types to get it done in any app on your PC.

**This is a preview (0.7.0.68).** It works, but it is still being tested. Do not leave it alone with anything important.

## What is new in 0.7.0

- **Finds the AIs you have:** at the first start it offers the ChatGPT app, Ollama and saved keys. Claude Code is found too, but Claude needs an Anthropic API key, because Anthropic does not allow other programs to use a Claude plan.
- **Schedule:** a task at a set time on the days you choose, while DeskPilot is open and the PC is unlocked. Nothing runs in the background.
- **Talks back and forth:** "pause this" pauses a video and "turn it up" changes the volume at once, "undo that" takes back what it just typed, and "don't" or "wait" holds the next click until you have finished your sentence.
- **Your turn:** when a task needs you, for example to sign in, a card has the buttons Ready, Skip and Stop.
- **Skill files:** skills can be exported and imported as SKILL.md, and folders with a SKILL.md file can be dropped into the `skills` folder. Only add files you trust.
- **Backup model (optional):** goes on with a task when your model does not answer. **Keep PC awake** stops the PC from going to sleep during a task.
- **Windows and small things:** the AI can list windows, bring one to the front, start a program by name and zoom into any part of the screen.
- **Speed:** every model runs at the lowest thinking level it accepts. The Speed box in Quick Config also offers Balanced and Careful, which are slower and may make fewer mistakes, and one that also uses the quickest servers and the paid fast lane, which can cost about double. With the two fastest settings the AI may send up to three steps at once, and long texts are pasted instead of typed. When two actions in a row change nothing, the AI thinks one step through properly, then goes back to fast. It also waits for a page to react before it looks at it.
- **A full tutorial:** 22 short chapters with pointers to the real buttons and example tasks. It opens at start until you turn that off, and the Tour button brings it back.
- **GPT-6.1 Terra** and other fast models are in the list, and the Scoreboard shows the seconds per step for each model.
- **Sharper eyes:** the AI can look at a small part of the screen enlarged, without moving your mouse.
- **Password managers are hidden:** windows of 1Password, Bitwarden, KeePass and others are covered with grey in every picture. This works for the programs, not for a password manager inside your browser.
- **Chat programs:** a message with several lines is sent as one message.
- **Short commands:** "scroll down", "page up", "next tab", "new tab", "go back", "refresh", "zoom in", "open https://..." or "press ctrl+t", typed or spoken on their own, are done at once without the AI and cost nothing. The browser ones need a browser in front. "again" repeats your last typed task.
- **Teach:** click Teach a Skill, do a task once yourself, and the AI writes the steps for you to check and save as a skill. It takes a picture of the screen at each click and shortcut and sends them to the AI service you chose when you click Done. The pictures are never saved to disk. The keys you type are not recorded, but typed text can show in the pictures, so use Pause before anything private.
- **ChatGPT plan instead of a key:** With the ChatGPT app for Windows installed and signed in, open API Keys and click Use it next to ChatGPT plan. Tasks count towards the same limit as Codex.
- **Talk in the room:** A spoken session acts only on clear instructions, such as "open", "go to", "find" or "write", on answers to its own questions, and on whatever begins with "DeskPilot".
- **Spoken repeat:** Say 'Repeat' while listening to request the previous spoken task once. Use 'keep going' to continue unfinished work. A new, self-contained instruction such as 'open Notepad' starts fresh. Repeating an action can have real effects.
- **Repeat:** do a typed task a set number of times or until you stop it. The Repeat button on the pill also works while a task is running, and Stop, Escape or the emergency hotkey ends all of it. Every round is billed like a run.
- **Memory & Skills:** standing instructions the AI always gets, and named skills you can ask for by typing or speaking. They are stored on your PC and sent to the AI service you chose with every task, so never put passwords in them. A skill can be limited to certain apps; it then goes along only when a typed task starts in that app or mentions it. Names that speech recognition gets wrong can be listed there too; that list stays on your PC.
- **One program, one pill.** The window, the pill and the engine used to be separate programs. Now they are one. Voice Mode adds only a small speech helper.
- **Voice Mode takes over at once.** Turning it on during a task stops the task and starts listening.
- **It remembers what you asked before.** After Pause, an interruption or a question from the AI, "keep going" continues the same task.
- **It remembers how tasks were done.** After a task of several steps the AI notes the quickest way to do it again, and gets that note when you ask for the same or a very similar task. The notes stay on your PC. It also keeps short notes about websites that did not work as expected and uses them on the next visit. See, delete or turn them off in Memory & Skills.
- **Quick clicks (optional).** The AI plans several clicks at once by name, and Gemini Decision 2, a small fast model from Google, finds each one. A plain "click Next" can skip the main AI completely. Off at first. It needs your own Google Gemini key, and the names of buttons and links on the screen go to Google.
- **It looks things up without the browser.** The AI can read a public web page as text in about a second. It is never signed in, and every page it reads shows in the console. The box **Look things up without the browser** turns this off.
- **It notices wrong clicks.** The AI says what it means to click, and DeskPilot compares that with what is really there. The **Clicks** box decides whether a wrong click is only reported or not made at all.
- **Save as Skill.** Turns a finished run in Run History into steps you can check, name and use again.
- **Shift+Space** starts and stops a task from any window.
- **A card at the pill** shows the last answer, or why a task paused and a Resume button. The **Reply card** box turns it off.
- **Activity tab.** Every step in plain words with its result and time. The full console is one click away.
- **Connection problems no longer pause a task right away.** DeskPilot keeps asking the AI for up to 5 minutes and shows that it is reconnecting. Stop works all the time.
- **Debug Report.** Saves the story of the last run in one file that you can give to any AI. See `DEBUGGING.md`.
- **Click sound.** A soft tick with every click. The box below the task prompt turns it on or off at any time.
- **Lightsaber sound.** A soft hum when the AI moves the mouse, with its own box, separate from the click sound. It is silent while the microphone listens.
- **Four speech choices:** Parakeet (fast and good with names), Whisper Small or Whisper Large, all on your PC, or Online (OpenRouter).
- **Websites are opened directly** instead of typing the address.
- **High-end model buttons:** Claude Opus 5.6, Claude Fable 5.2, GPT-6.3 Astra and Gemini 4 Carbon.
- **Faster stopping.**

## Install

1. Download `DeskPilotAI-0.7.0.68-win-x64.zip` from Releases and extract it to a folder of your own, such as `Documents\DeskPilotAI`. No admin rights are needed.
2. Run `DeskPilotAI.exe`. Windows may warn you because the program is not signed.
3. Click **API Keys** and add a key. One OpenRouter key covers most models.

Needs 64-bit Windows 11 and .NET Framework 4.8, which Windows 11 includes. Windows 10 is untested.

### Parakeet speech

Included, nothing to download. It is the reason why the download is about 900 MB. It runs on your PC, uses about 900 MB of memory while a voice task runs, and understands English only. If it cannot start on your PC, Whisper Small is used.

### Whisper Large speech model (optional)

It is not in the download because it is 547 MB. Get `ggml-large-v3-turbo-q5_0.bin` from [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp/tree/main), put it in the `whisper` folder beside `DeskPilotAI.exe`, and restart.

## Stopping a task

Press Shift+Space, or use the Stop button, Escape, or Ctrl+Alt+Shift+Escape. Shift+Space also starts a task. It counts only when no letter comes between the two keys, so typing capitals with Shift held does nothing. The box **Shift+Space starts/stops** turns it off. Moving or clicking the mouse does not stop a task.

## Safety and privacy

- Screenshots of your screen are sent to the AI service you choose. Password manager programs are greyed out; everything else you can see, the AI can see.
- For long texts DeskPilot uses the clipboard and puts your copied text back afterwards.
- With Parakeet or Whisper speech, your voice stays on your PC. With Online speech, it is sent to OpenRouter.
- Replays (small screenshots of each run), your history and the debug log are kept on your PC only. The log has your tasks and the AI's answers, but no keys and no typed text.
- DeskPilot AI runs with few confirmations by default (`shell_confirm = "never"`). Buttons that buy, pay, order, send or delete, or that give a website your account, ask first, by their name. A button without a name, or with an unusual one, does not. Watch it while it works.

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
- Speech recognition: NVIDIA Parakeet TDT 0.6B V2 (CC-BY-4.0) with [parakeet.cpp](https://github.com/mudler/parakeet.cpp) (MIT). See the `parakeet` folder.
- Speech recognition: [whisper.cpp](https://github.com/ggml-org/whisper.cpp) and OpenAI Whisper models, MIT. See `whisper\LICENSE`.
