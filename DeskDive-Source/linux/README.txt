DeskPilot AI for Linux 0.8.0.20

One program with the window, the floating pill and the engine built in.

Needs: Linux Mint 22 or newer with Cinnamon (X11 login, not Wayland), 64-bit Intel or AMD.
No admin or root password required.

How to run it
1. Copy DeskPilotAI-0.8.0.20-linux-x64.tar.gz to your Linux computer (for example Downloads).
2. Right-click it and choose "Extract Here".
3. Open the extracted folder and run:

   ./deskpilot

   For an icon on the desktop and in the menu, run once:  ./make-icons.sh

4. Click "API Keys" at the top right to enter your OpenRouter key.
   Keys are stored only in ~/.config/deskdive/env and are never shown or logged.
   If you copied that file from another computer, run once:  chmod 600 ~/.config/deskdive/env
5. Close every window of Chrome (or Chromium, Edge, Brave, Vivaldi) once, and let DeskPilot open it.
   Only a browser that DeskPilot started itself tells the names of its buttons, and clicks hit
   much better then. Firefox only needs to be closed and opened once after the first task.

Coming from an older version: your settings, history and keys stay. Just run the new one.

New in 0.8.0.20: everything the Windows version learned up to 0.7.0.67
   Speed     The AI may do up to six steps with one answer, and the waits after each step are
             shorter. An answer that never ends is cut off.
   Pages     The AI reads whole tables and long paragraphs, clicks a row by its number, and sees
             which entry is selected, which box is ticked and which button is switched off.
             It remembers what it read in a list that scrolls.
   Clicks    It can hold the mouse button and keys, drag exactly, set a slider to a number, and
             follow things that move. A last look right before a click keeps it from pressing
             something else when the page moved.
   Confirm   Your Confirm counts although something else on the page moves. Buttons such as
             "Continue as ..." and "Sign in with Google" ask first now.
   Your turn When the AI needs you, for example to sign in, the card has Ready, Skip and Stop.
             Ready goes on with the same task.
   Voice     Words that are not an instruction are ignored, and a card says so. "Do it" on the
             card does them anyway. "Don't" and "wait" hold the next click. "Undo that" takes back
             what it just typed or scrolled. It listens while it works.
   Schedule  A new button: do a task at a set time on the days you choose.
   Backup    "If no answer": another model goes on when yours does not answer three times.
   Skills    Skills as files (SKILL.md): import, export and a folder for them.
   No key    API Keys shows Codex (your ChatGPT plan) and Ollama when they are on this computer.
             Both work without a key.
   Models    New models at OpenRouter show up in the list by themselves.
   Screen    It does not go dark while a task runs. A box turns that off.
   Repair    A model chosen with a key from OpenAI, Google or xAI itself was saved under a name
             that these companies do not know. It is right now.

New in 0.8.0.19
   Approval  The card also comes when the AI picks Send, Delete or Buy by its number, and for
             "Place order".
   Clicks    "Turn it on" and then "turn it off" both count. So does a click after typing.
   Reading   After Resume, and on long pages, the AI gets all the text it scrolled through.
   Voice     The first word from a headset that is silent between words is no longer lost.
   Repair    get-speech.sh finds and replaces damaged parts.

New in 0.8.0.18
   Recording A film ends when DeskPilot crashes. Closing DeskPilot stops a running task first.
   Tabs      Going back and forth between two tabs of the same name is noticed.

New in 0.8.0.17
   Icon      The same icon as the Windows version, on the window, the desktop and in the menu.

New in 0.8.0.16: everything the Windows version learned up to 0.7.0.40
   One file  Speech is in the package now: Parakeet, Whisper and the reading voices. Nothing to
             download afterwards. That makes the package about 1.2 GB.
   Voice     Parakeet (NVIDIA) recognizes speech on this computer in about half a second, and is
             the default. English only, about 1 GB of memory while a voice task runs. If it cannot
             start, Whisper Small is used.
   Names     Memory & Skills has a box "Names You Say" for names that are often misheard.
   If stuck  Quick Config: a stronger model can take over after three steps without any effect.
   Pages     The AI also gets the words, the switches that are on and the position on web pages,
             and keeps short notes about websites that did not work as expected.
   Recording Films the screen without sound (below the console). The first time it gets ffmpeg from
             the software source of your Linux, without a password.
   Tools     Usage, agent history, terminal view, open the settings file, end leftover DeskPilot
             programs, timeout, save the log, edit all presets at once.
   Tutorial  "Show me where" points at the real button.

New in 0.8.0.15
   Clicks    When a click does not seem to work and the AI picks the same button again, DeskPilot presses
             it directly, without the mouse. Works where a program tells the names of its buttons.
   Long      A request with three or more steps ("..., then ..., then ...", or one step on each
             line) goes to the AI as a numbered list, so that none is passed over.

New in 0.8.0.14
   Pill      Every click on a button counts. Before, the first click after using another window
             was often lost, also on Stop. Stop now works from the moment you press it.
   Programs  DeskPilot waits for a program's window, so it no longer opens the program twice.
   Requests  "Open ..." with a name that no program has: the AI is told so, and asks what you
             meant instead of trying things out.

New in 0.8.0.13
   Terminals A terminal that is already open is left alone, unless you ask for it by name.
   Pill      It stays on top when another program opens.
   Voice     Names of programs are understood better. A short request takes about 2 seconds more.
             When a request makes no sense, DeskPilot asks instead of trying things out.

New in 0.8.0.11
   Browsers  The names of buttons now arrive from Chrome and Firefox, also when the text size of
             the desktop is enlarged.
   Voice     When Voice Mode cannot start, the card at the pill says why.
   Window    Empty tick boxes can be seen.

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
   Speech on this computer comes with the package, in the folder "speech" beside the program.
   DeskPilot starts and ends it itself. Parakeet is quick and good with names. Whisper Small and
   Large are there too. If a file is missing, ./get-speech.sh gets it again, without a password.
   A server of your own can be used too: put its address in DESKPILOT_WHISPER_URL.
   "Online" uses your OpenRouter key and costs a little.
   Two natural voices for reading answers aloud are there too. The file speech/voices/voice.txt
   names the one to use: kristin or norman. Without them spd-say or espeak-ng reads.

Please try these. They need a real Linux screen and could not be tested where this was built
 1. Run "Take a screenshot and describe what is currently on my screen."
 2. Close every window of the browser. Then: "Go to wikipedia.org and open today's featured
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
New in 0.8.0.20:
15. "Go to a page with a sign-in, and sign in." The card must say YOUR TURN. Sign in and press
    Ready: it must go on from there.
16. Schedule: plan a task for two minutes from now. The card counts down 10 seconds, then it runs.
    Once more with the screen locked: it must wait until you unlock it.
17. Voice Mode: say something that is no instruction, like "that was a nice day". A card must say
    that it was heard but not done.
18. Move a slider on a settings page: "Set the volume slider to 40."
19. Let a task run longer than your screen takes to go dark. It must stay on.
20. With Codex or Ollama installed: API Keys must show it at the top.

If something goes wrong, click "Debug Report" and give that one file to any AI.

Not in the Linux version yet: choosing the reading voice inside DeskPilot, changing the volume or
pausing a film by voice, hearing the sound of the computer, boxes inside a web page that scroll by
themselves, and the entries of drop-down lists in the list for the AI. Delete in a text box still
asks first.

In a terminal (the same program)
   ./deskpilot --version
   ./deskpilot doctor
   ./deskpilot self-check
   ./try-deskpilot.sh        makes a report-*.txt without keys in it

To remove it: delete the extracted folder. Settings, history and logs are in ~/.config/deskdive
and ~/.local/share/deskpilot-ai.
