# DeskPilot AI on Linux: start here

For Claude Code, or any other AI, working on the owner's Linux computer. Written on 2026-12-22 by the Claude that builds the Windows version. What the owner tells you in the chat comes before anything in this file.

DeskPilot AI does tasks on a computer by looking at the screen and using the mouse and keyboard, led by an AI model the owner chooses. It has two versions with one engine:

| | Windows | Linux |
|---|---|---|
| Version | 0.7.0.35, in use by the owner | 0.8.0.10, first started on 2026-12-22 |
| Window | C#, repository `DeskPilotAI-App` | Rust (egui), folder `linux-app/` here |
| Engine | this repository, `src/` | the same |

## Getting the code

If you read this as `START-HERE.md` in the handoff folder, the code is in the two `.bundle` files next to it. They hold the whole history.

```
git clone -b feature/one-program deskpilot-engine.bundle DeskDive-Source
git clone -b feature/one-program deskpilot-windows-app.bundle DeskPilotAI-App
cd DeskDive-Source && git checkout -b linux-work
```

Keep both folders next to each other and work in `DeskDive-Source`; this file is its `CLAUDE.md`. `DeskPilotAI-App` is only for reading: it has `HANDOFF.md`, `WHERE-WE-ARE.md` and the C# window to compare with. The files are the owner's own copy. `PROGRESS.md` and the history name folders of the owner's PC, so do not publish the bundles.

## Where Linux stands

- **It opens on the owner's computer and shows its version.** Nothing more is confirmed. No AI task, click, key, sound, voice or confirmation has ever been seen working on a real Linux screen.
- It has the features of Windows 0.7.0.35, except those listed below.
- Automatic tests, run **on Windows**: engine 1,441, engine library 8, shared core 43, Linux window 83, none failed. Code that exists only on Linux (`src/desktop/x11*`, parts of `linux-app`) was compiled, not run.
- After 0.8.0.10, in the code but in no build yet: empty tick boxes were almost invisible. `linux/build.sh` and `linux/package.sh` now also work on Linux itself; **that way has not been tried**.

## What to do, in this order

1. **Get one real task to work.** Ask the owner for a Debug Report (button in the window), or read the newest `~/.local/share/deskpilot-ai/logs/deskpilot-*.log`. Follow `linux/DEBUGGING.md`.
2. **Go through the 14 checks in `linux/README.txt` with the owner.** Write down what works, what fails and what was not tried. The riskiest are:
   - names of buttons over AT-SPI (`src/desktop/x11/names.rs`). Browsers must be restarted once
   - clicks through the pill (`reach_behind_pill` in `src/desktop/x11/windows.rs`)
   - the card before Delete or Send: only a real mouse button may confirm (`linux-app/src/confirm.rs`)
   - Shift+Space, Escape and the emergency keys (`linux-app/src/watchdog.rs`)
   - password managers must be grey in every picture (`src/desktop/private.rs`)
3. **Fix what fails**, with a test where one is possible. Then build 0.8.0.11 for the owner to try.
4. **Then what is missing compared with Windows:** screen recording, downloading the Whisper speech programs from the window, the Utilities buttons, editing the text of presets, the tray icon, **Show me where** in the tutorial. Ask the owner which they want.
5. **Later:** an installer with a menu entry that needs no root password, and about twenty everyday tasks in a row with a count of what went wrong.

Quick clicks (Google's Gemini Decision 2) is built in and off. The owner asked whether Linux needs it: no. The numbered list of buttons does most of that work.

## What Windows learned, and Linux now has too

Section numbers are those of `HANDOFF.md` in `DeskPilotAI-App`. They explain why things are as they are. Read a section before you change its part.

| What | Section |
|---|---|
| Speed: low thinking levels, several steps per answer, short commands without an AI | 5b, 5t |
| Remembered tasks, skills, Teach, Repeat | 5a, 5d |
| Checking a click against the name of the button | 5e, 5o |
| Reading web pages without the browser | 5f |
| Card at the pill, Activity list, retries, log | 5h |
| Shift+Space | 5i |
| "It gives me a reply and stops": when a task is really over | 5j, 5t |
| Clicks that follow a page that slides | 5q |
| **Picking buttons from a numbered list.** The biggest gain: on our practice page no click of 32 missed, before 15 of 50 | 5r |
| Submit without a card | 5u |
| Waiting out a bad connection for up to 5 minutes | 5v |
| Double click on icons and files | 5w |

The run loop exists twice: `engine-dll/src/lib.rs` for Windows and `linux-app/src/session.rs` for Linux. A change to one belongs in the other too.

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
- Every build the owner tests gets a new number in `linux/VERSION` and a new folder. Older ones stay. Tell the owner which number to look for.
- Doing what the owner says matters more than talking back. Use plain words, and say what was really tried and what was not.

## Building and testing here

```
linux/build.sh                          # needs rustup (no root) and gcc
linux/package.sh "<new folder>"         # makes the .tar.gz
xvfb-run -a cargo test --locked --no-fail-fast
xvfb-run -a cargo test --locked --manifest-path linux-app/Cargo.toml
cargo test --locked --manifest-path app-core/Cargo.toml
```

- `xvfb-run` (packages `xvfb` and `xauth`) gives the tests a screen of their own, so they do not move the owner's mouse.
- Never run `cargo fmt`; it would change hundreds of lines that nobody touched.
- `cargo test --manifest-path linux-app/Cargo.toml -- --ignored pictures` draws the window into files, see `linux/DEBUGGING.md`. Look at them after every change to the window.
- The first build downloads its parts from crates.io and takes several minutes.
- The login must be X11 (`echo $XDG_SESSION_TYPE`). On Wayland DeskPilot can look but not click.
- **Trials with a real AI cost the owner money and use the real mouse and keyboard.** Ask first. Keep this terminal out of front, or DeskPilot types into it. Use a test page, never a page where something of the owner's could be sent, bought or answered.

## Two of us work on this

- You: `linux-app/`, `linux/`, `src/desktop/x11*` and the other Linux parts, on the branch `linux-work`. Linux numbers from 0.8.0.11 on are yours.
- The Claude on Windows: the Windows version, 0.7.0.x. It leaves the Linux parts alone while you work.
- The rest of `src/` and `app-core/` belongs to both. Change it only when Linux needs it, keep it small, and commit it by itself so that it can be taken over and tested on Windows.
- Write what you did and what you found at the end of `PROGRESS.md`, after each stage.
- To hand your work back: `git bundle create linux-work.bundle feature/one-program..linux-work`, and give the owner that one file.
