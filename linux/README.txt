DeskPilot AI for Linux - Stage 3 unified window build (0.8.0.3)

One self-contained Rust program with the DeskPilot AI window and engine built in.
The floating pill & global stop keys come in Stage 4, and voice comes in Stage 5.

Needs: Linux Mint 21 or newer with Cinnamon (X11 login, not Wayland), 64-bit Intel or AMD.
No admin or root password required.

How to run the window
1. Copy DeskPilotAI-0.8.0.3-linux-x64.tar.gz to your Linux computer (for example Downloads).
2. Right-click it and choose "Extract Here".
3. Open the extracted folder and run:

   ./deskpilot

4. Click "API Keys" in the top-right corner to enter your OpenRouter API key.
   Keys are stored only in ~/.config/deskdive/env (permissions 0600) and never logged.

Terminal diagnostics (still included in the same binary)
   ./deskpilot --version
   ./deskpilot doctor
   ./deskpilot self-check
   ./try-deskpilot.sh

To remove it: delete the extracted folder. Settings live in ~/.config/deskdive and
~/.local/share/deskpilot-ai/gui-state.json.
