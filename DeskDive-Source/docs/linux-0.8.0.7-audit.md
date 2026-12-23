# Linux 0.8.0.7 - audit of 0.8.0.6 and fixes (2026-12-22)

Audited: 350b2d4, 3576426, 323ced4. Line numbers are those of 323ced4 (0.8.0.6). Everything in the first
three lists is fixed in 0.8.0.7.

## Crash, lost data, wrong stop
1. **Saving a skill with an accent, arrow, dash or curly quote crashed the program.**
   app-core/src/skills.rs:212 cut the text in the middle of a character. Repro: Memory & Skills, add a skill
   named "Café", Save. AI-written Teach drafts often hold such characters.
2. **Escape or Stop did not stop the switch to Voice Mode.** linux-app/src/ui.rs:379. Repro: run a task, click
   Voice Mode, press Escape. The microphone went on anyway.
3. **A forced stop was recorded twice and could stop the next task.** ui.rs:420 and 456. Repro: stop a task whose
   engine needs more than 250 ms, start another at once. The late "finished" of the old one removed the new run.
4. **Closing the window could leave a key or mouse button held down.** ui.rs:1746 did not wait for the release.
   Repro: close during a drag. It now waits up to 1.5 s, then releases by itself. The run is also kept in history.
5. **Settings and history could be overwritten with empty ones.** model.rs:212. Repro: make gui-state.json
   unreadable (chmod 000), open and close DeskPilot, make it readable.
6. **A busy run could end by itself.** engine.rs:546 treated "some messages were skipped" as the end.
   Repro: more than 256 engine events while the window is busy.

## Voice
7. **Any noise interrupted a spoken task, and unmuting during a task did nothing.** engine.rs:363. The engine was
   never told that this is a spoken session (meter::ModeLease), so src/control/owner/dialogue.rs:1908 applied.
8. **After Text Only the next Voice Mode started muted**, also after a restart. ui.rs:225 saved it as muted.
9. **Voice Mode between two Repeat rounds got stuck** at "SWITCHING TO VOICE..." and listening started after a
   later typed task. ui.rs:185.
10. **Without a microphone, clicking Voice Mode blocked typed tasks.** ui.rs:185 switched before checking.
11. **The level meter was made up**: always 25%. engine.rs:481. It now shows the measured level.
12. **"Ready" was wrong.** voice.rs:84 accepted pw-record and parec, which the engine cannot use. voice.rs:113
    accepted an installed but not running whisper-server. DESKPILOT_WHISPER_URL was checked but never used.
13. A spoken session closed with Text Only showed FAILED, and was saved as a typed task called "Voice session"
    that Repeat could run. model.rs:557.

## Teach, privacy, Fast Mode, keys
14. **Clicks in menus were not recorded, and typing could be recorded as shortcuts.** teach.rs:486 asked for
    XInput 2.0, which delivers nothing while a menu is open. A missed Ctrl release turned later letters into
    "Ctrl+H, Ctrl+U, ...". Now 2.2, plus a check of the real key state.
15. **Done or Pause turned the last click into a drag.** teach.rs:683 and app-core/src/teach.rs:187.
    Repro: click once in another window, then Done.
16. **Finishing while paused took a new picture.** teach.rs:716.
17. **Clicks in any window titled "DeskPilot AI..." were ignored**, such as a folder of that name. teach.rs:307.
    Own windows are now recognized by process number.
18. The pill was visible in Teach pictures. Fast clicks were placed late, because pictures were taken on the
    same thread. teach.rs:515. Two threads now, and the pill is covered.
19. Typing in a second field within 1.5 s was lost, and so was the last picture of a full lesson.
    app-core/src/teach.rs:82 and 90. Caps Lock, AltGr and volume keys counted as typing.
20. A Teach draft replaced the 20th skill without asking and dropped unsaved changes. model.rs:363.
    The write-up used the saved model instead of the one shown. ui.rs:296.
21. **Fast Mode: two simultaneous requests to a model that must think: one failed.** src/models/brain/chat.rs:415
    retried only when the model was not known yet. Now each request is retried once, never more.
22. **Keys inside web addresses passed the secret check** (?api_key=..., user:password@). skills.rs:114.
    Keys repeated in error messages are now hidden in the console and in history.
23. **A key file copied from another computer made every key look "Not set"** without a reason. engine.rs:122.
    It now says which chmod command to run.
24. Choosing a model erased other settings of that service, such as reasoning_effort. engine.rs:91.
    A task still started, with another model, when the choice could not be saved. ui.rs:158 and 176.
25. If the stop-key listener lost the screen it stayed off. It now restarts, and a run says so if it is not working.

## Tested
On Windows, all passed: app-core 39 (was 33), linux-app 50 (was 23), engine --lib 298 (was 295, 3 ignored as before).
New tests cover stop, late finish, voice and text switching, Repeat, closing, unreadable settings, privacy of every key
symbol, picture covering, missing microphone/server/key, Fast Mode refusal, retry limit, off switch, and drawing the
window and pill in every state in both themes. The same source compiles for Linux (glibc 2.35).

## Not tested
- Nothing was run on Linux: this computer has none. The X11 code itself (Teach recording, menus, window
  recognition, the stop-key listener, hiding the pill from screenshots, arecord) is compiled only.
- No real AI model, no microphone, no local Whisper server.
- Hiding the pill on a desktop without a compositor, and several monitors.

## Known and not changed
- Wayland: the window says so, but clicking and the stop keys need an X11 login.
- Nothing starts a local Whisper server on Linux. Use Online, or start one.
- With two DeskPilot windows open, the one closed last decides what is saved.
- The Windows speed work (branch windows-0.7.0.14) is not in the Linux version.
