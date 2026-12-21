# DeskPilot AI 0.7.0 merge

## Stage 1 - engine DLL
- Local base feature/unified-pill 8e171b8 preserves the four 0.6.2 files. Work on feature/one-program. Live GUI 0.6.7 untouched. Five backups in DeskPilotAI-backups/pre-070-20261221-155441.
- Sibling repositories DeskDive-Source and DeskPilotAI-App. Run powershell -NoProfile -ExecutionPolicy Bypass -File .\Build.ps1 -Fixture from the app repository. Omit -Fixture to build the real desktop DLL in bin. Never distribute the test folder.
- 20 consecutive sessions inside Smoke.exe, alternating text and simulated audio. Real Rust controller, fake desktop/audio, no-op display and loopback model. Checked edit/cancel/resume, stop, mute/unmute, Unicode, final events and mode reset. 9 threads after warm-up, 35 to 41 MB working set. Physical mic, cards and trail still require interactive validation.
- One serialized run lease per DLL. CLI unchanged. Linux-only session.rs REQUESTED does not compile on Windows. dp_start takes UTF-8 path/prompt and mode, dp_send uses Engine.Op, dp_poll returns byte count or negative capacity, dp_stop and dp_done take the run ID. Never unload during a run. In production use the existing config path. Tests use generated fixture profiles only.
- Run cargo test --locked --no-fail-fast once at a time. Full suite in progress at checkpoint. Next stage is the independent stop and restart guard. No UI port or release yet.
