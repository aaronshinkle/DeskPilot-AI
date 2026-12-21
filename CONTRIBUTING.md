# Contributing to DeskPilot AI

Thanks for helping improve DeskPilot AI. Bug reports, fixes and ideas are welcome through GitHub Issues and pull requests.

## Ground rules

- **Never commit secrets or personal state.** API keys live in the engine's private credentials file, and GUI state lives in `gui-state.json`. Both are git-ignored. Don't add logs, screenshots, recordings or config files that contain keys or personal paths.
- **Compiled binaries stay out of git.** `.exe`, `.dll`, `.bin` and `.zip` files are ignored. Release packages are attached to GitHub Releases.
- **Back up before overwriting** an installed `DeskPilotAI.ps1`, `deskpilot.exe` or config.
- **Keep the stop behavior.** Moving or clicking the mouse must never abort a run. Only the Stop button, `Escape`, or `Ctrl+Alt+Shift+Escape` ends a run. Multi-step runs keep going until the goal is done or the user stops them.
- **Keep the standard Windows title bar and close (X) button** on the main window.

## Code rules

| Area | Rule |
| --- | --- |
| `DeskPilotAI.ps1`, `*.ps1` | Must run on **Windows PowerShell 5.1**. Keep files **pure ASCII with CRLF line endings**. Under `Set-StrictMode`, initialize every variable before use. |
| C# helpers (`lib/RunRecorder.cs`, `whisper/*.cs`) | Compiled at runtime by PowerShell 5.1's `Add-Type`, which supports **C# 5 only**. No string interpolation, `?.`, `nameof`, expression-bodied members or other C# 6+ syntax. |
| `core/` (Rust) | Keep `Cargo.lock` and use `--locked`. Run the tests before submitting. |

## Checks

On Windows x64, from a folder that has the release binaries next to the scripts:

```bat
Check.cmd
```

`Check.cmd` runs `Install.ps1 -CheckOnly`. It verifies the payload SHA-256 hashes, parses the GUI, loads the Rust core, compiles the C# helpers and validates the WPF windows. It does not install anything, start the agent or read user settings.

> `Install.ps1` lists a SHA-256 for every packaged file. If you change a packaged file, the hashes in `Install.ps1` must be updated to match before `Check.cmd` will pass.

Rust core tests (any OS with Rust installed):

```sh
cargo test --manifest-path core/Cargo.toml --locked
```

To build the core DLL for Windows (cross-compile target `x86_64-pc-windows-gnu`):

```sh
cargo build --manifest-path core/Cargo.toml --release --locked --target x86_64-pc-windows-gnu
```

Quick encoding check for the GUI script (PowerShell):

```powershell
$t = [IO.File]::ReadAllText('.\DeskPilotAI.ps1')
if ($t -match '[^\x00-\x7F]|(?<!\r)\n|\r(?!\n)') { 'FAIL: not ASCII + CRLF' } else { 'OK' }
```

## Pull requests

1. Describe what changed and why.
2. Say which checks you ran and their results.
3. Update `RELEASE-NOTES.md` for user-visible changes.

## License

By contributing, you agree that your contributions are dual licensed under MIT OR Apache-2.0, the same as the project.
