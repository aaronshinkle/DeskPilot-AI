DeskPilot AI for Linux 0.8.0.10

One program with the window, the floating pill and the engine built in.

Needs: Linux Mint 21 or newer with Cinnamon (X11 login, not Wayland), 64-bit Intel or AMD.
No admin or root password required.

How to run it
1. Copy DeskPilotAI-0.8.0.10-linux-x64.tar.gz to your Linux computer (for example Downloads).
2. Right-click it and choose "Extract Here".
3. Open the extracted folder and run:

   ./deskpilot

4. Click "API Keys" at the top right to enter your OpenRouter key.
   Keys are stored only in ~/.config/deskdive/env and are never shown or logged.
   If you copied that file from another computer, run once:  chmod 600 ~/.config/deskdive/env
5. Close your web browser once after the first task and open it again. Only then does it tell
   DeskPilot the names of its buttons, and clicks hit much better.

Coming from an older version: your settings, history and keys stay. Just run the new one.

New in 0.8.0.10: everything the Windows version learned up to 0.7.0.35
   Clicks    The AI sees a list of the buttons with their names and picks from it. A click is
             checked against the name, corrected when the page has moved, and marked in the next
             picture. Desktop icons and files are double-clicked.
   Endings   When the AI says it is done after a longer task, it is asked once whether anything
             was missed. If the connection drops, DeskPilot keeps trying for up to 5 minutes.
   Pill      Buttons for Pause, Resume and changing the task while it runs. Answers and problems
             show in a card under it. Clicks of the AI go through the pill.
   Keys      Shift+Space stops a task, or starts what you typed. Ctrl+Alt+Space listens.
   Questions Before steps such as Delete or Send, the card asks. You have 60 seconds.
   Window    Activity list, history with every run in full, Scoreboard, tutorial, earlier tasks.
   Replays   A small picture every second while a task runs. Play them in the history. They stay
             on this computer, and the newest 20 runs are kept. A box turns them off.
   Sounds    A click, a soft lightsaber hum, and answers read aloud. Each has its own box.
   Private   Windows of password managers are covered in the pictures.
   Debugging Every run is written to a log. "Debug Report" makes one file for any AI to read.
   Quick clicks (Gemini Decision 2) is there too. It needs your own Google Gemini key.

What it changes on your computer
   To read the names of buttons, DeskPilot switches on the accessibility service of the desktop
   (the setting "toolkit-accessibility"). It stays on. To switch it off again:
      gsettings set org.gnome.desktop.interface toolkit-accessibility false
   and choose "Don't check clicks" in the Clicks box.

Remembered tasks
   When a task of several steps is done, the AI notes the quickest way to do it again. It gets
   that note when you ask for the same or a very similar task. The notes stay on this computer in
   ~/.local/share/deskpilot-ai/learned.json. See, delete or turn off: Memory & Skills.

Stopping a task
   Shift+Space, Escape, Ctrl+Alt+Shift+Escape, or the Stop button. Moving the mouse never stops it.

Voice Mode
   Needs a microphone and the package alsa-utils (Mint has it already).
   Choose "Online" for speech, which uses your OpenRouter key and costs a little.
   The two local choices need a Whisper server that you start yourself at
   http://127.0.0.1:18767/v1, or at the address in DESKPILOT_WHISPER_URL.
   Reading answers aloud needs spd-say or espeak-ng.

Please try these. They need a real Linux screen and could not be tested where this was built
 1. Run "Take a screenshot and describe what is currently on my screen."
 2. Close and open the browser once. Then: "Go to wikipedia.org and open today's featured
    article." The console should have few or no CLICK lines.
 3. "Open the folder Documents on the desktop." It should double-click.
 4. Press Shift+Space during a task. It must stop. Press it again: the box on the pill opens.
 5. Press Pause and Resume on the pill. Then the pencil, change the task and press Enter.
 6. Put a file you don't need on the desktop and ask to delete it with the Delete key.
    The card must ask, and only your own click on Confirm may do it.
 7. Drag the pill to the lower edge of the screen and run a task: its card must stay visible.
 8. Put the pill over a button and ask the AI to click that button. It must get through.
 9. Listen for the click, the hum and the spoken answer. Untick what you don't like.
10. Open a password manager next to the browser and ask what is on the screen. It must be grey.
11. Teach: click through a task that opens a menu. The draft should have the menu click.
12. Voice Mode: say a task, then "keep going". Text Only must switch the microphone off.
13. Open the run in History and press Play. The pill must not be in the pictures.
14. Close the window during a task: no key or mouse button may stay pressed.

If something goes wrong, click "Debug Report" and give that one file to any AI.

Not in the Linux version yet: screen recording, and downloading the Whisper speech programs from
inside DeskPilot.

In a terminal (the same program)
   ./deskpilot --version
   ./deskpilot doctor
   ./deskpilot self-check
   ./try-deskpilot.sh        makes a report-*.txt without keys in it

To remove it: delete the extracted folder. Settings, history and logs are in ~/.config/deskdive
and ~/.local/share/deskpilot-ai.
