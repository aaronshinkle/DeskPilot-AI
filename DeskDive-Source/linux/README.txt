DeskPilot AI for Linux 0.8.0.9

One program with the window, the floating pill and the engine built in.

Needs: Linux Mint 21 or newer with Cinnamon (X11 login, not Wayland), 64-bit Intel or AMD.
No admin or root password required.

How to run it
1. Copy DeskPilotAI-0.8.0.9-linux-x64.tar.gz to your Linux computer (for example Downloads).
2. Right-click it and choose "Extract Here".
3. Open the extracted folder and run:

   ./deskpilot

4. Click "API Keys" at the top right to enter your OpenRouter key.
   Keys are stored only in ~/.config/deskdive/env and are never shown or logged.
   If you copied that file from another computer, run once:  chmod 600 ~/.config/deskdive/env

New in 0.8.0.9: speed
   The Speed box next to the model decides how much the AI thinks before each step.
   "Fastest" is the default. The fast-lane choice can cost about twice as much per request.
   The AI now gets its picture after the page has reacted, and can do up to three steps
   in one answer. "scroll down", "next tab" or "press ctrl+t" run without the AI.
   The window steps aside when a task starts, so that these reach the right program.
   A follow-up such as "keep going" or "the other one" now knows what you asked before.

Remembered tasks
   When a task of several steps is done, the AI notes the quickest way to do it again. It gets
   that note when you ask for the same or a very similar task. The notes stay on this computer in
   ~/.local/share/deskpilot-ai/learned.json. See, delete or turn off: Memory & Skills.

Stopping a task
   Press Escape, or Ctrl+Alt+Shift+Escape, or click Stop. Moving the mouse never stops it.

Voice Mode
   Needs a microphone and the package alsa-utils (Mint has it already).
   Choose "Online" for speech, which uses your OpenRouter key and costs a little.
   The two local choices need a Whisper server that you start yourself at
   http://127.0.0.1:18767/v1, or at the address in DESKPILOT_WHISPER_URL.

Please try these. They need a real screen and could not be tested where this was built
 1. Teach: click through a task that opens a menu, pick something in the menu, press Pause,
    Resume and Done. The draft should have the menu click, and no "dragged" step at the end.
 2. Teach: type something while teaching. The draft must say only "Typed something".
 3. Start a task and press Escape. It should stop at once, and Run History should show it once.
 4. Start a task and click Voice Mode. The task stops, then listening starts.
    Do it again and press Escape during the switch: the microphone must stay off.
 5. In Voice Mode, talk: the level next to the microphone should follow your voice.
 6. Click Text Only, then Voice Mode again: it should hear you, not start muted.
 7. Close the window during a task: no key or mouse button may stay pressed.
 8. Run the same website task with Speed on Fastest and on Balanced and compare the times.
 9. Open a browser, then type "scroll down" as the task: the page must scroll, not DeskPilot.
10. In Voice Mode ask for something, then say "keep going": it must know what you meant.

In a terminal (the same program)
   ./deskpilot --version
   ./deskpilot doctor
   ./deskpilot self-check
   ./try-deskpilot.sh        makes a report-*.txt without keys in it

To remove it: delete the extracted folder. Settings are in ~/.config/deskdive and
~/.local/share/deskpilot-ai/gui-state.json.
