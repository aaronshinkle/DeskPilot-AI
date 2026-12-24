# DeskPilot AI for Linux: plan

State on 2026-12-22 (0.8.0.10): stages 1 to 5 are written and have the features of the Windows version 0.7.0.35, apart from screen recording and the Whisper download. They compile and their tests pass, most of them on Windows. **What needs a real X11 screen has never been confirmed**: `linux/README.txt` has the list to try. Finding out why a run went wrong: `linux/DEBUGGING.md`.

Where things are: `linux-app/src/session.rs` leads a run, `ui/flow.rs` shows what happens in it, `ui/panels.rs` has the lists and choices, `ui/tour.rs` the tutorial, `pill.rs` the pill with its card, `confirm.rs` the question before a risky step, `watchdog.rs` the keys, `journal.rs` the log, `sound.rs` the sounds, `replay.rs` the pictures of a run. The engine's Linux side is `src/desktop/x11.rs` with `x11/names.rs` (names of buttons), `x11/windows.rs` (windows, password managers, clicks through the pill), `roles.rs` and `programs.rs`.

One Rust program with the same window, pill, voice and settings as DeskPilot AI for Windows. The same code replaces the C# window on Windows once it does everything 0.7.0 does. Until then the Windows app stays as it is.

Main target: Linux Mint 21 or newer (glibc 2.35), Cinnamon, X11, 64-bit Intel or AMD. The engine already has X11 screen capture, clicking and typing, a pill, confirmation cards, sound and screen recording. None of it has been tried with our changes on a real Linux computer yet. On native Wayland the engine can see the screen but not click, so Wayland is not a first target.

## Stages
1. **Shared core (done).** `app-core`: settings and history in the same file format, models, services, presets, theme colours, run results, cost, shortcuts, text cleaning. Pure Rust, no window, 20 tests. Checked against a real settings file.
2. **Engine on Linux (compiles; never run yet).** Build with `linux/build.sh`, package with `linux/package.sh <new folder>`. `linux/try-deskpilot.sh` is the first test on Mint. Run its tests on Linux. Start one text task on Mint. The program checks the Mint/glibc version and says so plainly when it is too old.
3. **Window.** The 0.7.0 layout in a Rust window toolkit: task box, models, presets, live output, history, API keys, light and dark. The engine runs inside the program. One program.
4. **Pill and stop keys.** One pill, never in the AI's screenshots. Ctrl+Alt+Shift+Escape and Escape end a run even with a stuck engine. Mouse movement never does.
5. **Voice.** Microphone, mute, level bars, local Whisper (Small and Large) and online speech.
6. **Package.** An archive or AppImage that needs no root password, with a menu entry and an uninstaller. Then the owner's test on Mint.
7. **Windows on the same code.** Only after the owner accepts the Linux version and nothing from 0.7.0 is missing.

## Rules that carry over
- Settings: `takeover_on_input = "hotkey_only"`, `shell_confirm = "never"`, `uia_enabled = false`, `motion_trail = true`.
- Keys stay in the engine's own credential file. The window never shows, logs or packages them.
- Every build the owner tests gets its own number. Linux builds start at 0.8.0.1.

## Where it is built and tested
- Build: on the Windows PC with the Rust Linux target and Zig as the linker (no admin rights), or on Linux directly.
- Automatic tests: any Linux with Xvfb. The upstream CI does this on Ubuntu 24.04.
- Real test: the owner's Linux Mint computer. Clicking, voice, the pill and stop keys can only be judged there.

## Settings file
`~/.local/share/deskpilot-ai/gui-state.json` (or under `XDG_DATA_HOME`), readable only by the user. A damaged file is kept as `.corrupt-<n>`.
