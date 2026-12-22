DeskPilot AI for Linux - first test build

This is only the engine, run from a terminal. The window, the pill with the mute button,
and voice come in later builds. It has not been run on a real Linux computer before.

Needs: Linux Mint 21 or newer with Cinnamon (the normal login, not "Wayland"),
64-bit Intel or AMD. No admin password.

How to test
1. Copy the .tar.gz file to the Mint computer, for example into Downloads.
2. Right-click it and choose "Extract Here".
3. Open the new folder, right-click an empty spot and choose "Open in Terminal".
4. Type this and press Enter:

   ./try-deskpilot.sh

5. The first time, it asks for your OpenRouter API key. Nothing shows while you paste.
   In the terminal, paste with Ctrl+Shift+V.
6. It checks the computer, then describes your screen. It should not click or type.

To stop it: Ctrl+C in the terminal, or Escape twice.

Afterwards, send back the file report-....txt from the same folder. It holds the check
results and the AI's description of your screen, so close anything private first.
Your API key is not in it.

To remove it: delete the folder. Settings and your key are in ~/.config/deskdive.
