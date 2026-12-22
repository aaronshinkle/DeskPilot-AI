# Stage 5 inventory: every function of the v0.6.7 script

163 functions. "Moved" means the behaviour is in the program; "Retired" means it is no longer needed, with the reason.

## Moved
| Old functions | Now in |
|---|---|
| Convert-ThemeColor, Convert-ThemeText | Catalog.cs `Theme` |
| Get-ProviderInfo | Catalog.cs `Catalog.Find` |
| Test-RecordedFrames, Set-ReplayComplete, Remove-OldReplays, Start-RunReplay, Stop-RunReplay, Show-ReplayWindow | History.cs `Frames`, `FinishReplay`, `CleanReplays`, `StartReplay`, `EndRun`, `ShowReplay` |
| Get-NativeRunCost, Get-RunCostUsd, Get-RunSummaryLines, Format-RunStep, Write-RunSummary | History.cs `RunStats`, `EndRun` |
| Receive-PriceRefresh, Get-ModelPrices, Get-PriceSlug | History.cs `Price`, `PriceSlug` |
| ConvertTo-Win32Arg, Join-Win32Args, Start-ShellOpen, Start-DeskDiveAsync | Tools.cs `Tool`, Shell.cs `Command` |
| New-XamlWindow, Get-UiElement, Set-DarkTitleBar, New-FrozenBrush, Show-Dialog, Invoke-Safely | Shell.cs `Load`, `Dialog`, `TitleBar`, `Box`, `Safely`; Program.cs `Paint` |
| Write-ConsoleLine, Get-ConsoleText, Copy-ConsoleLog, Save-ConsoleLog | Shell.cs `LogView`; Voice.cs `SetupVoice` |
| Set-PillVisual, Set-TaskUiState, Update-TaskElapsed | Shell.cs `Badge`, `TaskBadge` |
| Format-ByteSize, Get-PromptPreview, Format-RunDuration, ConvertFrom-RunDuration | `Size`, `Preview`, `Clock`, `Seconds` |
| Get-JsonProperty, Import-GuiState, Save-GuiState, Restore-WindowGeometry | State.cs `State`; History.cs `SaveState`, `RestoreWindow` |
| New-PresetObject, New-PresetLabel, Find-PresetIndex, Invoke-PresetChip, Remove-Preset, Update-PresetChips, Add-CurrentPromptAsPreset, ConvertTo-PresetEditorText, ConvertFrom-PresetEditorText, Show-PresetEditor | History.cs presets section |
| Add-PromptToHistory, Show-PromptHistoryMenu, Set-PromptText, Test-CtrlPressed, New-DarkContextMenu, New-DarkSeparator, New-DarkMenuItem | History.cs `Remember`, `PromptMenu`, `Put`, `Ctrl`, `Menu`, `Rule`, `Item` |
| Test-ModelSlugFormat, Test-CustomModelForProvider, Add-ModelComboItem, Update-ModelComboItems, Update-ProviderComboItems, Update-ModelPill, Update-QuickModelChips, Invoke-QuickModelSwitch, Invoke-ApplyModel | Settings.cs `Slug`, `Fits`, `FillModels`, `LoadConfig`, `ModelBadge`, `QuickModel`, `ApplyModel` |
| ConvertTo-TomlKeySegment, ConvertFrom-TomlInteger, ConvertFrom-TomlBoolean, Read-DeskDiveConfigState, Get-ProtectedSnapshot, New-ConfigBackup, Invoke-DeskDiveConfigUpdate, Set-BrainProvider | Settings.cs `Config` |
| Get-QuickConfigPending, Update-QuickConfigDirtyState, Update-QuickConfigUi, Invoke-SaveQuickConfig | Settings.cs `TimeoutEntry`, `DrawQuick`, `FillQuick`, `SaveQuick` |
| Update-ConfigUi, Test-ConfigChangedOnDisk, Update-LastRunQuickSummary | Settings.cs `LoadConfig`; Shell.cs `Second`; History.cs `LastRun` |
| Test-ApiKeyPresent, Save-ApiKey, Show-ApiKeyWindow, Remove-VerifiedCredential, Get-SavedCredentialNames, Test-ProviderHasKey, Add-ProviderSection, Show-ApiKeysWindow | Settings.cs `Started` check, `SaveKey`, `ShowKey`, `RemoveKey`, `KeyNames`, `HasKey`, `AddService`, `ShowKeys` |
| Invoke-AttentionAlert | History.cs `Alert` |
| Start-MicGraph, Stop-MicGraph, Initialize-MicGraph | Voice.cs `MakeBars`, `Level` (levels now come from the engine) |
| Update-PillHint, Start-PillTask, Open-PillPrompt, Initialize-Pill, Set-PillPosition, Set-PillVisible, Set-VoiceMute, Set-PillShown, Update-Pill | Program.cs `Draw`, `Start`; Shell.cs `ShowPill`; Voice.cs `Listen` |
| Get-ReplySynth, Stop-SpokenReply, Invoke-SpokenReply, ConvertTo-SpokenText, Get-SpokenReplyText | Voice.cs `SpeakReply`, `Quiet`, `Plain`, `Spoken` |
| Register-VoiceHotkey, Unregister-VoiceHotkey, Invoke-VoiceHotkey, ConvertFrom-HotkeyString | Voice.cs `RegisterVoice`; Program.cs `Hook`; State.cs `Shortcut` |
| Cancel-VoiceStartup, Receive-VoiceStartup, Invoke-RunTask, Start-RunProgress, Update-RunProgress, Update-RunMeta, Complete-RunProgress, Write-RunEndReason, Update-RunForMode, Close-VoiceSession | Program.cs `Run`, `Worker`; History.cs `BeginRun`, `Progress`, `DrawRun`, `EndRun`, `Why`; Voice.cs `TextMode` |
| Invoke-ResumeTask, Update-ResumeFromTaskLine | Program.cs Pause/Resume button and `Event` |
| Get-ModelScores, Show-ScoreboardWindow | History.cs `Scores`, `ShowScores` |
| New-DetailText, New-DetailBubble, Show-RunDetail, Save-EmptyRunHistory, Clear-ManagedHistory, Show-RunHistoryWindow, Show-RunHistoryMenu | History.cs `Words`, `Bubble`, `Detail`, `ClearRuns`, `ShowRuns` |
| Start-ManualRecording, Stop-ManualRecording, Set-RecordingBadgeState, Request-RecordingStatusPoll, Resolve-RecordingStatusFromOutput, Request-LatestRecordingScan, Update-LatestRecordingUi, Open-LatestRecording, Open-RecordingsFolder, Invoke-RecycleLatestRecording | Shell.cs recording section |
| Switch-Theme, Show-TutorialWindow | Shell.cs `SwitchTheme`, `Tour` |
| Start-HealthCheck, Resolve-HealthResult | Shell.cs `Health`, `Healthy`, `Judge` |
| Invoke-EmergencyStop, Register-EmergencyHotkey, Unregister-EmergencyHotkey | Emergency.cs (own threads, never waits for the window) |
| Get-DeskDiveProcessSnapshot, Invoke-KillStuck | Shell.cs `Strays`, `KillStuck` |

## Retired
| Old functions | Why |
|---|---|
| Initialize-DeskPilotCore, Get-SessionEvent | `deskpilot_core.dll` helped the script read engine text. The engine now reports typed events directly. |
| Test-DeskDiveBinary, Get-ManagedProcessIds, Invoke-ProcessExitEvent | There is no separate `deskpilot.exe` to find, track or wait for. |
| Cancel-PendingQuit, Complete-IdleSession | The engine session ends itself when a text task is done. |
| Show-MainWindowFront | The pill shows the stopped state; the window comes back by itself without taking the focus. |
| Write-UiErrorOnce, Format-TomlEntryLocation | Only served repeated error text of the old script. |

## How helper commands work now
Doctor, Usage, Agent History, API keys, recording and Terminal UI are still there. The engine's command line is compiled into `deskpilot_engine.dll` (`dp_command`). `DeskPilotAI.exe <command>` runs it in a short-lived hidden copy that never opens a window. Recording and Terminal UI were kept, not dropped.

## Differences from v0.6.7 on purpose
- A preview outside the installed folder keeps its own `gui-state.json` and `replays` beside the exe. It reads the installed state once and never changes it, or the installed replays.
- Recording status is checked at start, after recording commands, on click, and every 4 s only while recording (the old one ran a process every 4 s all day).
- The window minimises when a run starts and comes back when it ends.
- Real engine error text is shown in the console and in "Run ended" again.
