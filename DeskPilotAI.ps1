#Requires -Version 5.1
<#
.SYNOPSIS
    DeskPilot AI v0.6.7 Desktop Control Center (WPF / Windows PowerShell 5.1+)

.DESCRIPTION
    Single-file, zero-dependency, dark-mode WPF desktop wrapper for DeskPilot AI engine v0.6.2.

    Features
      * Async task execution with a live, colour-coded streaming output console.
      * Emergency Stop button plus a real Win32 global hotkey (RegisterHotKey,
        default Ctrl+Alt+Shift+Escape) that works while DeskPilot AI drives other windows.
      * AI provider / model switcher with an editable model list. Writes BOTH
        [providers.<p>].model and [routing].brain.model (or brain.provider) through a
        line-preserving TOML updater: timestamped backup, atomic write, read-back check.
      * Quick config controls for model_timeout_secs and action_block_enabled.
      * Prompt history (last 20) and editable quick-preset chips, saved to
        %LOCALAPPDATA%\DeskDive\gui-state.json.
      * Non-blocking startup "DeskPilot doctor" health check (green / amber / red pill).
      * "Kill Stuck DeskPilot AI" for orphaned deskdive.exe processes.
      * Screen recording controls with a live REC badge, latest-recording readout,
        Open Latest and Recycle Latest (Windows Recycle Bin only, never permanent delete).
      * Copy Log / Save Log on the console toolbar.

    Threading model
      All PowerShell code runs on the WPF UI thread. Child processes, status polls and
      folder scans run in compiled C# helpers on thread-pool threads and hand results
      back through concurrent queues that a DispatcherTimer drains on the UI thread.
      No PowerShell script block ever runs on a background thread.

.NOTES
    The script is pure ASCII on purpose, so Windows PowerShell 5.1 reads it correctly
    whatever encoding it is saved with. Non-ASCII glyphs come from XML character
    references (XAML) or [char] codes (PowerShell).

.EXAMPLE
    powershell.exe -STA -ExecutionPolicy Bypass -File DeskPilotAI.ps1
#>

[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# ============================================================================
# Single-Threaded Apartment (STA) relaunch - WPF requires STA
# ============================================================================
if ([System.Threading.Thread]::CurrentThread.GetApartmentState() -ne [System.Threading.ApartmentState]::STA) {
    if ($PSCommandPath -and (Test-Path -LiteralPath $PSCommandPath)) {
        $relaunchHost = $null
        try { $relaunchHost = (Get-Process -Id $PID).Path } catch { $relaunchHost = $null }
        $hostLeaf = ''
        if (-not [string]::IsNullOrEmpty($relaunchHost)) { $hostLeaf = [System.IO.Path]::GetFileName($relaunchHost) }
        if ($hostLeaf -notmatch '^(?i:powershell|pwsh)\.exe$') {
            $relaunchHost = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
        }
        # Windows PowerShell 5.1 does not quote -ArgumentList items, so pass one pre-quoted string.
        $relaunchArgs = '-NoProfile -STA -ExecutionPolicy Bypass -File "{0}"' -f $PSCommandPath
        Start-Process -FilePath $relaunchHost -ArgumentList $relaunchArgs
        return
    }
    throw 'WPF requires Single-Threaded Apartment (STA) mode. Re-run with: powershell.exe -STA -ExecutionPolicy Bypass -File DeskPilotAI.ps1'
}

# ============================================================================
# Built-in .NET / WPF assemblies (no external dependencies)
# ============================================================================
Add-Type -AssemblyName PresentationFramework
Add-Type -AssemblyName PresentationCore
Add-Type -AssemblyName WindowsBase
Add-Type -AssemblyName System.Xaml
try { Add-Type -AssemblyName Microsoft.VisualBasic } catch { Write-Verbose 'Microsoft.VisualBasic could not be loaded; Recycle Latest will be unavailable.' }

# ============================================================================
# Configuration Constants
# ============================================================================
$script:AppVersion      = '0.6.7'
$script:AppTitle        = 'DeskPilot AI ' + [char]0x2014 + ' Control Center'

# Quick rename: prefer bin\deskpilot.exe (upgraded engine v0.4.1-win-upgraded);
# fall back to bin\deskdive.exe only if deskpilot.exe is missing.
# Everything the app ships with sits next to this script, so the folder can be installed anywhere.
$script:AppDir          = $PSScriptRoot
if ([string]::IsNullOrEmpty($script:AppDir)) { $script:AppDir = Split-Path -Parent $MyInvocation.MyCommand.Path }
$script:UserHome        = [Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile)
if ([string]::IsNullOrEmpty($script:UserHome)) { $script:UserHome = $env:USERPROFILE }
$script:DeskPilotExe    = Join-Path $script:AppDir 'bin\deskpilot.exe'
$script:DeskDiveLegacyExe = Join-Path $script:AppDir 'bin\deskdive.exe'
$script:DeskDiveExe     = $script:DeskPilotExe
if (-not (Test-Path -LiteralPath $script:DeskPilotExe -PathType Leaf) -and (Test-Path -LiteralPath $script:DeskDiveLegacyExe -PathType Leaf)) {
    $script:DeskDiveExe = $script:DeskDiveLegacyExe
}
# Engine process names targeted by Emergency Stop / Kill Stuck (new name first, legacy name kept
# so orphaned deskdive.exe processes from the old binary are still found).
$script:EngineProcessNames    = @('deskpilot', 'deskdive')
$script:EngineProcessExeNames = @('deskpilot.exe', 'deskdive.exe')
$script:DeskDiveIcon    = Join-Path $script:AppDir 'deskpilot-ai.ico'
$script:DeskDiveIconFallback = Join-Path $script:AppDir 'deskdive.ico'
$script:ConfigPath      = Join-Path $script:UserHome '.config\deskdive\deskdive.toml'
$script:RecordingsDir   = Join-Path (Split-Path -Parent $script:ConfigPath) 'recordings'
$script:ReplaysDir      = Join-Path $script:UserHome '.config\deskdive\replays'
$script:MaxReplays      = 20
$script:ConfigBackupDir = Join-Path (Split-Path -Parent $script:ConfigPath) 'backups'

# First launch on a new PC: start from the bundled default settings (no API key inside).
if (-not (Test-Path -LiteralPath $script:ConfigPath -PathType Leaf)) {
    $defaultConfig = Join-Path $script:AppDir 'default-config.toml'
    if (Test-Path -LiteralPath $defaultConfig -PathType Leaf) {
        try {
            [void](New-Item -ItemType Directory -Force -Path (Split-Path -Parent $script:ConfigPath))
            Copy-Item -LiteralPath $defaultConfig -Destination $script:ConfigPath
        }
        catch { Write-Verbose ('Could not create the default config: ' + $_.Exception.Message) }
    }
}

$script:LocalAppDataDir = [Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData)
if ([string]::IsNullOrEmpty($script:LocalAppDataDir)) { $script:LocalAppDataDir = $env:LOCALAPPDATA }
# Per-user GUI state lives with the app (installed per user, so it is writable).
$script:GuiStateDir     = $script:AppDir
$script:GuiStatePath    = Join-Path $script:GuiStateDir 'gui-state.json'

# ----------------------------------------------------------------------------
# Themes. The XAML and code are written with the dark palette; the light theme (in the style of
# Webull's light mode: white panels, light-grey surfaces, blue accent, green/red status) is produced
# by mapping each dark colour to its light counterpart when windows and brushes are created.
# The choice is stored as "theme" in gui-state.json and applied on start (the toggle restarts the window).
# ----------------------------------------------------------------------------
$script:Theme = 'dark'
try {
    if (Test-Path -LiteralPath $script:GuiStatePath) {
        $themeState = [System.IO.File]::ReadAllText($script:GuiStatePath) | ConvertFrom-Json
        if ([string]$themeState.theme -eq 'light') { $script:Theme = 'light' }
    }
}
catch { Write-Verbose 'Theme preference unreadable; using dark.' }

$script:LightThemeMap = @{
    '#111114' = '#F5F6F8'; '#1A1A1F' = '#FFFFFF'; '#0C0C0F' = '#F7F8FA'; '#2C2C34' = '#E3E6EB'
    '#26262D' = '#E8EAEE'; '#16161B' = '#F0F2F5'; '#1C1C22' = '#EEF1F5'; '#52525B' = '#B8BCC5'
    '#71717A' = '#8A8F99'; '#A1A1AA' = '#6B7079'; '#D4D4D8' = '#3A3F47'; '#E4E4E7' = '#262A31'
    '#F4F4F5' = '#16191F'; '#FAFAFA' = '#111418'
    '#8B7CFF' = '#1E6FF1'; '#A497FF' = '#4A8BF5'; '#7363F5' = '#155BD0'; '#6D5EF0' = '#9CC2FB'
    '#2B2752' = '#DCE8FD'; '#1F1B3D' = '#E8F0FE'; '#25213F' = '#E3EDFD'; '#2E2A55' = '#C9DCFB'
    '#17151F' = '#F3F7FF'; '#C4B5FD' = '#3B63C4'
    '#34D399' = '#00A66E'; '#10B981' = '#00A66E'; '#A7F3D0' = '#006B47'; '#062A1E' = '#E3F6EE'
    '#16261F' = '#E6F6EF'; '#065F46' = '#E3F6EE'; '#ECFDF5' = '#00804F'; '#064E3B' = '#D2EFE3'
    '#0F2E2A' = '#E3F6EE'
    '#F87171' = '#E5384B'; '#EF4444' = '#F23645'; '#FCA5A5' = '#D42A3C'; '#FECACA' = '#B3261E'
    '#450A0A' = '#FDE7E9'; '#2A1616' = '#FDECEE'
    '#991B1C' = '#FDECEE'; '#FEE2E3' = '#D42A3C'; '#DC2627' = '#FAD4D8'
    '#FBBF24' = '#C98A00'; '#FDE68A' = '#8A5A00'; '#422006' = '#FFF4DB'; '#2A2212' = '#FFF6E0'
    '#F59E0B' = '#E39A00'
    '#172334' = '#EAF1FB'; '#12324A' = '#DCE8FD'; '#162A3E' = '#E6EEFA'
    # Pill: see-through colours are #AARRGGBB (body, hover, pressed), then border and MUTED badge.
    '#F2141418' = '#F7FFFFFF'; '#2EFFFFFF' = '#1A000000'; '#44FFFFFF' = '#2E000000'
    '#3A3460' = '#B4BDCC'; '#3B2B0A' = '#FFF4DB'
}

function Convert-ThemeColor {
    param([string]$Hex)
    if ($script:Theme -ne 'light' -or [string]::IsNullOrEmpty($Hex)) { return $Hex }
    $key = $Hex.ToUpperInvariant()
    if ($script:LightThemeMap.ContainsKey($key)) { return $script:LightThemeMap[$key] }
    return $Hex
}

function Convert-ThemeText {
    param([string]$Text)
    if ($script:Theme -ne 'light') { return $Text }
    return [regex]::Replace($Text, '#(?:[0-9A-Fa-f]{8}|[0-9A-Fa-f]{6})\b', [System.Text.RegularExpressions.MatchEvaluator]{ param($m) Convert-ThemeColor $m.Value })
}

$script:MaxConfigBackups   = 10       # timestamped deskdive.toml backups kept in .\backups
$script:MaxPromptHistory   = 20
$script:MaxPresets         = 24
$script:MaxCustomModels    = 15
$script:MaxPromptChars     = 8000     # stays well below the 32,767-char Windows command-line limit
$script:MaxLogLines        = 2500
$script:PollIntervalSec    = 4
$script:StatusTimeoutMs    = 4500
$script:DoctorTimeoutMs    = 45000
$script:RecStopTimeoutMs   = 8000
$script:RecordingScanDepth = 2
$script:RecordingScanEvery = 3        # status-poll ticks between background recording-folder scans
$script:RecordingExtensions = @('.mp4', '.mkv', '.webm', '.mov', '.avi', '.wmv', '.m4v', '.gif', '.flv', '.ts')

$script:HotkeyId        = 0x0D1E
$script:DefaultHotkey   = 'Ctrl+Alt+Shift+Escape'
# Tried in order after the saved custom hotkey. Ctrl+Shift+Esc is not used: Windows keeps it for Task Manager.
# The engine's own [control] emergency_hotkey should name the same combination.
$script:FallbackHotkeys = @('Ctrl+Alt+Shift+Escape', 'Ctrl+Alt+Shift+X')


$script:TimeoutChoices  = @(60, 90, 120, 180, 300)
$script:TimeoutMinSecs  = 5
$script:TimeoutMaxSecs  = 3600

# OpenRouter vision-capable model presets (any other OpenRouter slug can be typed).
$script:ModelPresets = @(
    # Checked on OpenRouter 2026-12-20: every entry reads screenshots and supports tool calls.
    # Notes show tested status and price per million input/output tokens.
    [pscustomobject]@{ Slug = 'google/gemini-3.8-flash';           Note = 'Default - tested, clicks well ($0.82/$4.12)' },
    [pscustomobject]@{ Slug = 'qwen/qwen4-max';                    Note = 'Tested, works with UIA off ($1.42/$4.27)' },
    [pscustomobject]@{ Slug = 'google/gemini-helium';              Note = 'Newest Google ($1.50/$7.50)' },
    [pscustomobject]@{ Slug = 'google/gemini-4-hydrogen';          Note = 'Google mid-range ($1.50/$7.50)' },
    [pscustomobject]@{ Slug = 'google/gemini-4-neon';              Note = 'Google high-end ($3/$15)' },
    [pscustomobject]@{ Slug = 'google/gemini-4-carbon';            Note = 'Google top tier ($4/$20)' },
    [pscustomobject]@{ Slug = 'anthropic/claude-fable-5.2';        Note = 'Anthropic top tier ($8/$40)' },
    [pscustomobject]@{ Slug = 'anthropic/claude-mythos-5.2';       Note = 'Anthropic top tier ($8/$40)' },
    [pscustomobject]@{ Slug = 'openai/gpt-6.3-astra';              Note = 'Newest OpenAI, top tier ($8/$40)' },
    [pscustomobject]@{ Slug = 'openai/gpt-6.2-sol';                Note = 'OpenAI mid-range ($2/$10)' },
    [pscustomobject]@{ Slug = 'openai/gpt-6.1-terra';              Note = 'OpenAI budget ($1/$5)' },
    [pscustomobject]@{ Slug = 'openai/gpt-5.6-luna';               Note = 'OpenAI low cost ($0.20/$1.20)' },
    [pscustomobject]@{ Slug = 'x-ai/grok-4.7';                     Note = 'Newest Grok ($2/$6)' },
    [pscustomobject]@{ Slug = 'x-ai/grok-4.3';                     Note = 'Grok, cheaper ($1.25/$2.50)' },
    [pscustomobject]@{ Slug = 'moonshotai/kimi-k3.1-pro';          Note = 'Kimi ($0.23/$8.99)' },
    [pscustomobject]@{ Slug = 'moonshotai/kimi-k2.5';              Note = 'Kimi cheaper output ($0.60/$3.00)' },
    [pscustomobject]@{ Slug = 'z-ai/glm-5.4';                      Note = 'GLM ($1.40/$4.40)' },
    [pscustomobject]@{ Slug = 'minimax/minimax-m4';                Note = 'MiniMax ($0.80/$3.10)' },
    [pscustomobject]@{ Slug = 'meta/muse-glimmer-1.5';             Note = 'Meta ($0.30/$1.20)' },
    [pscustomobject]@{ Slug = 'deepseek/deepseek-v4.1-flash-1214'; Note = 'DeepSeek, very cheap ($0.03/$0.35)' },
    [pscustomobject]@{ Slug = 'qwen/qwen4-35b-a3b';                Note = 'Qwen small, very cheap ($0.02/$0.15)' },
    [pscustomobject]@{ Slug = 'mistralai/mistral-5-flash';         Note = 'Mistral, very cheap ($0.08/$0.24)' }
)


# AI providers DeskPilot AI can set up from the GUI (API Keys window and first-run setup).
# Endpoints were checked against each service. Vendor = the OpenRouter slug prefix used to
# filter the model list; direct providers use the model name without that prefix.
$script:ProviderCatalog = @(
    [pscustomobject]@{ Id = 'openrouter'; Label = 'OpenRouter (every model, one key)'; Kind = 'openai-compat'; Endpoint = 'https://openrouter.ai/api/v1'
        KeyEnv = 'OPENROUTER_API_KEY'; KeyUrl = 'https://openrouter.ai/keys'; Vendor = $null; DefaultModel = 'google/gemini-3.8-flash'; Models = @() },
    [pscustomobject]@{ Id = 'openai'; Label = 'OpenAI (GPT)'; Kind = 'openai-compat'; Endpoint = 'https://api.openai.com/v1'
        KeyEnv = 'OPENAI_API_KEY'; KeyUrl = 'https://platform.openai.com/api-keys'; Vendor = 'openai'; DefaultModel = 'gpt-6.2-sol'; Models = @() },
    [pscustomobject]@{ Id = 'anthropic'; Label = 'Anthropic (Claude)'; Kind = 'anthropic'; Endpoint = 'https://api.anthropic.com/v1'
        KeyEnv = 'ANTHROPIC_API_KEY'; KeyUrl = 'https://console.anthropic.com/settings/keys'; Vendor = 'anthropic'; DefaultModel = 'claude-sonnet-5-5'
        Models = @(
            [pscustomobject]@{ Slug = 'anthropic/claude-opus-5-5';   Note = 'Claude Opus 5.5 (direct)' },
            [pscustomobject]@{ Slug = 'anthropic/claude-sonnet-5-5'; Note = 'Claude Sonnet 5.5 (direct)' },
            [pscustomobject]@{ Slug = 'anthropic/claude-haiku-5-5';  Note = 'Claude Haiku 5.5, cheapest (direct)' }) },
    [pscustomobject]@{ Id = 'gemini'; Label = 'Google Gemini'; Kind = 'openai-compat'; Endpoint = 'https://generativelanguage.googleapis.com/v1beta/openai'
        KeyEnv = 'GEMINI_API_KEY'; KeyUrl = 'https://aistudio.google.com/apikey'; Vendor = 'google'; DefaultModel = 'gemini-3.8-flash'; Models = @() },
    [pscustomobject]@{ Id = 'xai'; Label = 'xAI (Grok)'; Kind = 'openai-compat'; Endpoint = 'https://api.x.ai/v1'
        KeyEnv = 'XAI_API_KEY'; KeyUrl = 'https://console.x.ai'; Vendor = 'x-ai'; DefaultModel = 'grok-4.7'; Models = @() },
    [pscustomobject]@{ Id = 'deepseek'; Label = 'DeepSeek'; Kind = 'openai-compat'; Endpoint = 'https://api.deepseek.com/v1'
        KeyEnv = 'DEEPSEEK_API_KEY'; KeyUrl = 'https://platform.deepseek.com/api_keys'; Vendor = 'deepseek'; DefaultModel = 'deepseek-flash'
        Models = @(
            [pscustomobject]@{ Slug = 'deepseek/deepseek-flash';   Note = 'DeepSeek direct API name; reads screenshots (vision)' },
            [pscustomobject]@{ Slug = 'deepseek/deepseek-v4-pro';  Note = 'DeepSeek direct API name; text only, cannot read screenshots' }) },
    [pscustomobject]@{ Id = 'mistral'; Label = 'Mistral'; Kind = 'openai-compat'; Endpoint = 'https://api.mistral.ai/v1'
        KeyEnv = 'MISTRAL_API_KEY'; KeyUrl = 'https://console.mistral.ai/api-keys'; Vendor = 'mistralai'; DefaultModel = 'mistral-5-flash'; Models = @() }
)

function Get-ProviderInfo {
    param([string]$Id)
    foreach ($p in $script:ProviderCatalog) { if ($p.Id -eq $Id) { return $p } }
    return $null
}

# Expected vendor prefix of an OpenRouter slug for each direct provider section.
$script:ProviderVendorMap = @{
    'gemini'    = @('google')
    'google'    = @('google')
    'anthropic' = @('anthropic')
    'claude'    = @('anthropic')
    'openai'    = @('openai')
    'qwen'      = @('qwen')
    'dashscope' = @('qwen')
    'xai'       = @('x-ai')
    'grok'      = @('x-ai')
    'deepseek'  = @('deepseek')
    'mistral'   = @('mistralai')
}

# First-run quick presets (editable in the GUI, persisted to gui-state.json).
$script:DefaultPresets = @(
    [pscustomobject]@{ Label = 'Describe screen'; Prompt = 'Take a screenshot and describe what is currently on my screen.' },
    [pscustomobject]@{ Label = 'Open Notepad';    Prompt = 'Open Notepad and type: Hello from DeskPilot AI.' },
    [pscustomobject]@{ Label = 'List windows';    Prompt = 'List the application windows that are currently open.' },
    [pscustomobject]@{ Label = 'Weather search';  Prompt = 'Open the default web browser and search for today''s weather forecast.' }
)

# Glyphs built from code points so the file stays pure ASCII.
$script:G = @{
    Play    = [string][char]0x25B6
    Square  = [string][char]0x25A0
    Dot     = [string][char]0x25CF
    Bullet  = [string][char]0x2022
    Dash    = [string][char]0x2014
    Mid     = [string][char]0x00B7
    Ellip   = [string][char]0x2026
    Return  = [string][char]0x23CE
    Warn    = [string][char]0x26A0
}

# ============================================================================
# Single instance guard (a second copy would fight over the global hotkey)
# ============================================================================
$script:InstanceMutex     = $null
$script:OwnsInstanceMutex = $false
try {
    $script:InstanceMutex = New-Object System.Threading.Mutex($false, 'Local\DeskDiveControlCenter_v041')
    try {
        $waitMs = 0
        if ($env:DESKPILOT_THEME_RESTART -eq '1') { $waitMs = 15000; Remove-Item Env:\DESKPILOT_THEME_RESTART -ErrorAction SilentlyContinue }
        $script:OwnsInstanceMutex = $script:InstanceMutex.WaitOne($waitMs)
    }
    catch {
        # An abandoned mutex (previous instance crashed) is now owned by this thread.
        if ($_.Exception.GetBaseException() -is [System.Threading.AbandonedMutexException]) {
            $script:OwnsInstanceMutex = $true
        }
        else { throw }
    }
}
catch {
    if ($null -ne $script:InstanceMutex) {
        try { $script:InstanceMutex.Dispose() } catch { Write-Verbose 'Mutex dispose failed.' }
    }
    $script:InstanceMutex     = $null
    $script:OwnsInstanceMutex = $false
}

if ($null -ne $script:InstanceMutex -and -not $script:OwnsInstanceMutex) {
    $activatedExisting = $false
    try {
        [Microsoft.VisualBasic.Interaction]::AppActivate($script:AppTitle)
        $activatedExisting = $true
    }
    catch { $activatedExisting = $false }
    if (-not $activatedExisting) {
        [void][System.Windows.MessageBox]::Show(
            'DeskPilot AI Control Center is already running.',
            'DeskPilot AI',
            [System.Windows.MessageBoxButton]::OK,
            [System.Windows.MessageBoxImage]::Information)
    }
    try { $script:InstanceMutex.Dispose() } catch { Write-Verbose 'Mutex dispose failed.' }
    return
}

# Everything from here to ShowDialog runs inside try/finally so a startup failure
# (Add-Type, XAML, state import) still releases the single-instance mutex.
try {

# ============================================================================
# Compiled helpers (C# 5 / .NET Framework 4.x compatible - no C# 6+ syntax)
#   * ManagedProcess    : streams child stdout/stderr into a ConcurrentQueue
#   * AsyncQuickRunner  : short captured runs (status poll, doctor) off the UI thread
#   * LatestFileScanner : finds the newest recording without blocking the UI
#   * GlobalHotkey      : RegisterHotKey / UnregisterHotKey + WndProc callback
#   * AtomicFile        : temp-file + File.Replace atomic writes
#   * TextFileCodec     : byte-exact encoding round-trip (BOM, UTF-8, Latin-1)
#   * TomlEditor        : line-preserving TOML reader/updater
# A versioned namespace avoids clashes with types from older script versions that
# may already be loaded in the same PowerShell session.
# ============================================================================
$script:HelperSource = @'
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace DeskDiveGuiHost2
{
    public sealed class ConsoleEntry
    {
        public DateTime Timestamp;
        public string Tag;
        public string Stream;
        public string Text;

        public Guid SessionToken;
        public ConsoleEntry(string tag, string stream, string text, Guid token)
        {
            SessionToken = token;
            Timestamp = DateTime.Now;
            Tag = tag;
            Stream = stream;
            Text = text;
        }
    }

    public sealed class ProcessExitEvent
    {
        public string Tag;
        public int ProcessId;
        public int ExitCode;
        public bool WasKilled;
        public bool OutputDrained;

        public Guid SessionToken;
        public ProcessExitEvent(string tag, int processId, int exitCode, bool wasKilled, bool outputDrained, Guid token)
        {
            SessionToken = token;
            Tag = tag;
            ProcessId = processId;
            ExitCode = exitCode;
            WasKilled = wasKilled;
            OutputDrained = outputDrained;
        }
    }

    public sealed class QuickResult
    {
        public string Tag;
        public bool Success;
        public bool TimedOut;
        public int ExitCode;
        public string StdOut;
        public string StdErr;
        public string ErrorMessage;
        public long DurationMs;
    }

    public sealed class FileScanResult
    {
        public string Directory;
        public bool DirectoryMissing;
        public bool Found;
        public string FullPath;
        public string Name;
        public long Length;
        public DateTime LastWriteTime;
        public int FileCount;
        public string ErrorMessage;
    }

    public static class TextUtil
    {
        private static readonly Regex Ansi = new Regex(
            @"\x1B\][^\x07\x1B]*(?:\x07|\x1B\\)|\x1B(?:[@-Z\\-_]|\[[0-?]*[ -/]*[@-~])",
            RegexOptions.Compiled);

        private static readonly Regex Controls = new Regex(
            @"[\x00-\x08\x0B\x0C\x0E-\x1F\x7F]",
            RegexOptions.Compiled);

        public static string CleanLine(string s)
        {
            if (string.IsNullOrEmpty(s)) return string.Empty;
            string t = Ansi.Replace(s, string.Empty);
            int cr = t.LastIndexOf('\r');
            while (cr >= 0)
            {
                string tail = t.Substring(cr + 1);
                if (tail.Length > 0) { t = tail; break; }
                t = t.Substring(0, cr);
                cr = t.LastIndexOf('\r');
            }
            return Controls.Replace(t, string.Empty);
        }

        public static string CleanBlock(string s)
        {
            if (string.IsNullOrEmpty(s)) return string.Empty;
            return Controls.Replace(Ansi.Replace(s, string.Empty), string.Empty);
        }
    }

    public sealed class ManagedProcess : IDisposable
    {
        private const int OutputDrainTimeoutMs = 2500;
        private const int MaxQueuedEntries = 5000;

        /// <summary>Lines dropped because the shared console queue was full (read and reset by the UI pump).</summary>
        public static int DroppedLogLines;

        private readonly Process _process;
        private readonly ConcurrentQueue<ConsoleEntry> _logQueue;
        private readonly ConcurrentQueue<ProcessExitEvent> _exitQueue;
        // Not disposed on purpose: late reader callbacks may still signal them.
        private readonly ManualResetEvent _stdoutClosed = new ManualResetEvent(false);
        private readonly ManualResetEvent _stderrClosed = new ManualResetEvent(false);
        private readonly string _tag;
        private int _isRunning;
        private int _wasKilled;
        private int _exitNotified;
        private int _disposed;
        public readonly Guid SessionToken = Guid.NewGuid();
        private int _processId = -1;

        // Read from the thread-pool exit callback; written on the starter thread.
        public int ProcessId { get { return Interlocked.CompareExchange(ref _processId, 0, 0); } }
        public DateTime StartedAt { get; private set; }
        public string Arguments { get; private set; }
        public string Tag { get { return _tag; } }
        public bool IsRunning { get { return Interlocked.CompareExchange(ref _isRunning, 0, 0) == 1; } }
        public bool WasKilled { get { return Interlocked.CompareExchange(ref _wasKilled, 0, 0) == 1; } }

        public ManagedProcess(
            string fileName,
            string arguments,
            string workingDirectory,
            string tag,
            ConcurrentQueue<ConsoleEntry> logQueue,
            ConcurrentQueue<ProcessExitEvent> exitQueue)
        {
            _tag = tag;
            _logQueue = logQueue;
            _exitQueue = exitQueue;
            Arguments = arguments;

            ProcessStartInfo psi = new ProcessStartInfo();
            psi.FileName = fileName;
            psi.Arguments = arguments;
            psi.UseShellExecute = false;
            psi.CreateNoWindow = true;
            psi.RedirectStandardOutput = true;
            psi.RedirectStandardError = true;
            // Stdin is piped (and kept open for the life of the run) so the GUI can send
            // session commands such as /resume. Never closed early: EOF would end the session.
            psi.RedirectStandardInput = true;
            psi.StandardOutputEncoding = Encoding.UTF8;
            psi.StandardErrorEncoding = Encoding.UTF8;
            if (!string.IsNullOrEmpty(workingDirectory))
            {
                psi.WorkingDirectory = workingDirectory;
            }

            _process = new Process();
            _process.StartInfo = psi;
            // EnableRaisingEvents is turned on in Start() only after ProcessId is captured,
            // so a child that exits instantly can never report PID -1.
            _process.OutputDataReceived += OnOutputDataReceived;
            _process.ErrorDataReceived += OnErrorDataReceived;
            _process.Exited += OnExited;
        }

        public void Start()
        {
            Interlocked.Exchange(ref _isRunning, 1);
            try
            {
                if (!_process.Start())
                {
                    throw new InvalidOperationException("Failed to start process.");
                }
                StartedAt = DateTime.UtcNow;
                try { Interlocked.Exchange(ref _processId, _process.Id); } catch { Interlocked.Exchange(ref _processId, -1); }
                // Stdout is read in raw chunks, not lines: the engine streams narration without
                // newlines while stdin is piped, so a line reader would hold it back until the turn ends.
                Thread stdoutThread = new Thread(StdoutLoop);
                stdoutThread.IsBackground = true;
                stdoutThread.Start();
                _process.BeginErrorReadLine();
                _process.EnableRaisingEvents = true;
                // If the child already exited before events were enabled, make sure its exit is reported
                // (OnExited is idempotent through _exitNotified).
                try { if (_process.HasExited) OnExited(_process, EventArgs.Empty); } catch { }
            }
            catch
            {
                Interlocked.Exchange(ref _isRunning, 0);
                throw;
            }
        }

        private void OnOutputDataReceived(object sender, DataReceivedEventArgs e)
        {
            try
            {
                if (e.Data == null) { _stdoutClosed.Set(); return; }
                if (_logQueue.Count >= MaxQueuedEntries) { Interlocked.Increment(ref DroppedLogLines); return; }
                _logQueue.Enqueue(new ConsoleEntry(_tag, "OUT", TextUtil.CleanLine(e.Data), SessionToken));
            }
            catch { }
        }

        private const int PartialFlushMs = 250;

        private void EnqueueOut(string text)
        {
            try
            {
                if (_logQueue.Count >= MaxQueuedEntries) { Interlocked.Increment(ref DroppedLogLines); return; }
                _logQueue.Enqueue(new ConsoleEntry(_tag, "OUT", TextUtil.CleanLine(text), SessionToken));
            }
            catch { }
        }

        // Emits complete lines at once and a trailing partial line after a short quiet gap, so
        // streamed narration appears live without splitting words that arrive in quick bursts.
        private void StdoutLoop()
        {
            StringBuilder pending = new StringBuilder();
            try
            {
                StreamReader reader = _process.StandardOutput;
                char[] buf = new char[4096];
                Task<int> readTask = null;
                while (true)
                {
                    if (readTask == null) readTask = reader.ReadAsync(buf, 0, buf.Length);
                    if (pending.Length > 0 && !readTask.Wait(PartialFlushMs))
                    {
                        EnqueueOut(pending.ToString());
                        pending.Length = 0;
                        continue;
                    }
                    int n = readTask.Result;
                    readTask = null;
                    if (n <= 0) break;
                    pending.Append(buf, 0, n);
                    string s = pending.ToString();
                    int start = 0;
                    int idx;
                    while ((idx = s.IndexOf('\n', start)) >= 0)
                    {
                        EnqueueOut(s.Substring(start, idx - start));
                        start = idx + 1;
                    }
                    pending.Length = 0;
                    if (start < s.Length) pending.Append(s, start, s.Length - start);
                }
            }
            catch { }
            finally
            {
                if (pending.Length > 0) EnqueueOut(pending.ToString());
                _stdoutClosed.Set();
            }
        }

        private void OnErrorDataReceived(object sender, DataReceivedEventArgs e)
        {
            try
            {
                if (e.Data == null) { _stderrClosed.Set(); return; }
                if (_logQueue.Count >= MaxQueuedEntries) { Interlocked.Increment(ref DroppedLogLines); return; }
                _logQueue.Enqueue(new ConsoleEntry(_tag, "ERR", TextUtil.CleanLine(e.Data), SessionToken));
            }
            catch { }
        }

        private void OnExited(object sender, EventArgs e)
        {
            ThreadPool.QueueUserWorkItem(delegate
            {
                int code = -1;
                bool drained = true;
                try
                {
                    bool skipDrain = WasKilled || Interlocked.CompareExchange(ref _disposed, 0, 0) == 1;
                    // Bounded wait for stdout/stderr EOF. An unbounded WaitForExit() would hang
                    // forever if a detached grandchild (e.g. a recorder) inherited the pipes.
                    Stopwatch sw = Stopwatch.StartNew();
                    if (!skipDrain)
                    {
                        if (!_stdoutClosed.WaitOne(OutputDrainTimeoutMs)) drained = false;
                        int remaining = OutputDrainTimeoutMs - (int)sw.ElapsedMilliseconds;
                        if (remaining < 0) remaining = 0;
                        if (!_stderrClosed.WaitOne(remaining)) drained = false;
                    }
                    code = _process.ExitCode;
                }
                catch
                {
                    code = -1;
                }
                finally
                {
                    Interlocked.Exchange(ref _isRunning, 0);
                    if (Interlocked.Exchange(ref _exitNotified, 1) == 0)
                    {
                        _exitQueue.Enqueue(new ProcessExitEvent(_tag, ProcessId, code, WasKilled, drained, SessionToken));
                    }
                }
            });
        }

        /// <summary>Writes one line to the engine's stdin (e.g. "/resume"). Returns false if it could not be delivered.</summary>
        public bool SendLine(string text)
        {
            try
            {
                if (Interlocked.CompareExchange(ref _isRunning, 0, 0) == 0 || _process.HasExited) return false;
                _process.StandardInput.WriteLine(text);
                _process.StandardInput.Flush();
                return true;
            }
            catch
            {
                return false;
            }
        }

        /// <summary>Immediate hard kill (used by Emergency Stop). Returns true if a kill was issued.</summary>
        public bool KillNow()
        {
            Interlocked.Exchange(ref _wasKilled, 1);
            try
            {
                if (!_process.HasExited)
                {
                    _process.Kill();
                    return true;
                }
            }
            catch { }
            return false;
        }

        public void StopGracefully(int waitMs)
        {
            if (Interlocked.CompareExchange(ref _isRunning, 0, 0) == 0) return;
            Interlocked.Exchange(ref _wasKilled, 1);
            try
            {
                if (!_process.HasExited)
                {
                    try { _process.CloseMainWindow(); } catch { }
                    if (!_process.WaitForExit(waitMs))
                    {
                        try { _process.Kill(); } catch { }
                    }
                }
            }
            catch { }
        }

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _disposed, 1) == 1) return;
            try
            {
                _process.OutputDataReceived -= OnOutputDataReceived;
                _process.ErrorDataReceived -= OnErrorDataReceived;
                _process.Exited -= OnExited;
                _process.Dispose();
            }
            catch { }
            // Detached readers can no longer signal EOF; release any pending drain wait.
            try { _stdoutClosed.Set(); } catch { }
            try { _stderrClosed.Set(); } catch { }
        }
    }

    public sealed class AsyncQuickRunner
    {
        private const int MaxCaptureChars = 262144;

        private readonly ConcurrentQueue<QuickResult> _results;
        private readonly ConcurrentDictionary<string, byte> _inFlight =
            new ConcurrentDictionary<string, byte>(StringComparer.OrdinalIgnoreCase);

        // PIDs of short-lived children (doctor, record status, ...) currently running.
        private static readonly ConcurrentDictionary<int, byte> _activePids = new ConcurrentDictionary<int, byte>();

        public static int[] GetActiveProcessIds()
        {
            List<int> ids = new List<int>(_activePids.Keys);
            return ids.ToArray();
        }

        public AsyncQuickRunner(ConcurrentQueue<QuickResult> results)
        {
            _results = results;
        }

        public bool IsBusy(string tag)
        {
            return _inFlight.ContainsKey(tag ?? string.Empty);
        }

        public bool RunIfIdle(string tag, string fileName, string arguments, string workingDirectory, int timeoutMs)
        {
            string t = string.IsNullOrEmpty(tag) ? "QUICK" : tag;
            if (!_inFlight.TryAdd(t, 0)) return false;

            string f = fileName;
            string a = arguments;
            string w = workingDirectory;
            int ms = timeoutMs;

            ThreadPool.QueueUserWorkItem(delegate
            {
                QuickResult r = null;
                try
                {
                    r = RunBlocking(t, f, a, w, ms);
                }
                catch (Exception ex)
                {
                    r = new QuickResult();
                    r.Tag = t;
                    r.ExitCode = -1;
                    r.ErrorMessage = ex.Message;
                }
                finally
                {
                    byte ignored;
                    _inFlight.TryRemove(t, out ignored);
                    if (r != null) _results.Enqueue(r);
                }
            });
            return true;
        }

        public static QuickResult RunBlocking(string tag, string fileName, string arguments, string workingDirectory, int timeoutMs)
        {
            QuickResult result = new QuickResult();
            result.Tag = tag;
            result.ExitCode = -1;

            Stopwatch sw = Stopwatch.StartNew();
            StringBuilder outSb = new StringBuilder();
            StringBuilder errSb = new StringBuilder();
            object sync = new object();
            ManualResetEvent outDone = new ManualResetEvent(false);
            ManualResetEvent errDone = new ManualResetEvent(false);
            int trackedPid = -1;

            try
            {
                ProcessStartInfo psi = new ProcessStartInfo();
                psi.FileName = fileName;
                psi.Arguments = arguments;
                psi.UseShellExecute = false;
                psi.CreateNoWindow = true;
                psi.RedirectStandardOutput = true;
                psi.RedirectStandardError = true;
                psi.StandardOutputEncoding = Encoding.UTF8;
                psi.StandardErrorEncoding = Encoding.UTF8;
                if (!string.IsNullOrEmpty(workingDirectory))
                {
                    psi.WorkingDirectory = workingDirectory;
                }

                using (Process proc = new Process())
                {
                    proc.StartInfo = psi;
                    proc.OutputDataReceived += delegate(object s, DataReceivedEventArgs e)
                    {
                        try
                        {
                            if (e.Data == null) { outDone.Set(); return; }
                            lock (sync) { if (outSb.Length < MaxCaptureChars) outSb.AppendLine(e.Data); }
                        }
                        catch { }
                    };
                    proc.ErrorDataReceived += delegate(object s, DataReceivedEventArgs e)
                    {
                        try
                        {
                            if (e.Data == null) { errDone.Set(); return; }
                            lock (sync) { if (errSb.Length < MaxCaptureChars) errSb.AppendLine(e.Data); }
                        }
                        catch { }
                    };

                    proc.Start();
                    try { trackedPid = proc.Id; _activePids[trackedPid] = 0; } catch { trackedPid = -1; }
                    proc.BeginOutputReadLine();
                    proc.BeginErrorReadLine();

                    if (proc.WaitForExit(Math.Max(1, timeoutMs)))
                    {
                        outDone.WaitOne(1500);
                        errDone.WaitOne(1500);
                        result.ExitCode = proc.ExitCode;
                        result.Success = (proc.ExitCode == 0);
                    }
                    else
                    {
                        result.TimedOut = true;
                        result.Success = false;
                        result.ErrorMessage = "Timed out after " + timeoutMs + " ms.";
                        try { proc.Kill(); } catch { }
                        try { proc.WaitForExit(2000); } catch { }
                    }

                    try { proc.CancelOutputRead(); } catch { }
                    try { proc.CancelErrorRead(); } catch { }
                }
            }
            catch (Exception ex)
            {
                result.Success = false;
                result.ErrorMessage = ex.Message;
            }
            finally
            {
                if (trackedPid > 0)
                {
                    byte ignoredPid;
                    _activePids.TryRemove(trackedPid, out ignoredPid);
                }
                lock (sync)
                {
                    result.StdOut = TextUtil.CleanBlock(outSb.ToString()).Trim();
                    result.StdErr = TextUtil.CleanBlock(errSb.ToString()).Trim();
                }
                result.DurationMs = sw.ElapsedMilliseconds;
                // Release the kernel handles; late callbacks wrap .Set() in try/catch.
                try { outDone.Dispose(); } catch { }
                try { errDone.Dispose(); } catch { }
            }
            return result;
        }
    }

    public sealed class LatestFileScanner
    {
        private readonly ConcurrentQueue<FileScanResult> _results;
        private int _inFlight;

        public LatestFileScanner(ConcurrentQueue<FileScanResult> results)
        {
            _results = results;
        }

        public bool ScanIfIdle(string directory, string[] extensions, int maxDepth)
        {
            if (Interlocked.CompareExchange(ref _inFlight, 1, 0) != 0) return false;

            string dir = directory;
            string[] exts = (extensions == null) ? new string[0] : (string[])extensions.Clone();
            int depth = maxDepth;

            ThreadPool.QueueUserWorkItem(delegate
            {
                FileScanResult r = null;
                try
                {
                    r = Scan(dir, exts, depth);
                }
                catch (Exception ex)
                {
                    r = new FileScanResult();
                    r.Directory = dir;
                    r.ErrorMessage = ex.Message;
                }
                finally
                {
                    Interlocked.Exchange(ref _inFlight, 0);
                    if (r != null) _results.Enqueue(r);
                }
            });
            return true;
        }

        public static FileScanResult Scan(string directory, string[] extensions, int maxDepth)
        {
            FileScanResult r = new FileScanResult();
            r.Directory = directory;
            if (string.IsNullOrEmpty(directory) || !System.IO.Directory.Exists(directory))
            {
                r.DirectoryMissing = true;
                return r;
            }

            Dictionary<string, bool> extSet = new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);
            if (extensions != null)
            {
                foreach (string e in extensions)
                {
                    if (string.IsNullOrEmpty(e)) continue;
                    extSet[e.StartsWith(".") ? e : "." + e] = true;
                }
            }

            Stack<KeyValuePair<string, int>> stack = new Stack<KeyValuePair<string, int>>();
            stack.Push(new KeyValuePair<string, int>(directory, 0));
            FileInfo best = null;
            int count = 0;

            while (stack.Count > 0)
            {
                KeyValuePair<string, int> cur = stack.Pop();
                string[] files;
                try { files = System.IO.Directory.GetFiles(cur.Key); } catch { continue; }

                foreach (string f in files)
                {
                    string ext = Path.GetExtension(f);
                    if (extSet.Count > 0 && (string.IsNullOrEmpty(ext) || !extSet.ContainsKey(ext))) continue;
                    FileInfo fi;
                    try
                    {
                        fi = new FileInfo(f);
                        if ((fi.Attributes & (FileAttributes.Hidden | FileAttributes.System)) != 0) continue;
                    }
                    catch { continue; }
                    count++;
                    if (best == null || fi.LastWriteTimeUtc > best.LastWriteTimeUtc) best = fi;
                }

                if (cur.Value < maxDepth)
                {
                    string[] dirs;
                    try { dirs = System.IO.Directory.GetDirectories(cur.Key); } catch { continue; }
                    foreach (string d in dirs)
                    {
                        try
                        {
                            if ((File.GetAttributes(d) & FileAttributes.ReparsePoint) != 0) continue;
                        }
                        catch { continue; }
                        stack.Push(new KeyValuePair<string, int>(d, cur.Value + 1));
                    }
                }
            }

            r.FileCount = count;
            if (best != null)
            {
                r.FullPath = best.FullName;
                r.Name = best.Name;
                try
                {
                    best.Refresh();
                    r.Length = best.Length;
                    r.LastWriteTime = best.LastWriteTime;
                    r.Found = true;
                }
                catch
                {
                    // File vanished mid-scan: report not found instead of a bogus entry.
                    r.Found = false;
                    r.Length = -1;
                }
            }
            return r;
        }
    }

    /// <summary>
    /// Win32 global hotkey. PowerShell attaches WndProc to the WPF window with
    /// HwndSource.AddHook (via Delegate.CreateDelegate), so this class needs no WPF references.
    /// </summary>
    public sealed class GlobalHotkey : IDisposable
    {
        public const int WM_HOTKEY = 0x0312;
        public const uint MOD_ALT = 0x0001;
        public const uint MOD_CONTROL = 0x0002;
        public const uint MOD_SHIFT = 0x0004;
        public const uint MOD_WIN = 0x0008;
        public const uint MOD_NOREPEAT = 0x4000;

        [DllImport("user32.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool RegisterHotKey(IntPtr hWnd, int id, uint fsModifiers, uint vk);

        [DllImport("user32.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool UnregisterHotKey(IntPtr hWnd, int id);

        private readonly int _id;
        private IntPtr _hwnd = IntPtr.Zero;
        private bool _registered;
        private int _lastError;
        private int _pressCount;
        private int _pendingPresses;
        private int _disposed;
        private uint _modifiers;
        private uint _virtualKey;

        public event EventHandler Pressed;

        public GlobalHotkey(int id)
        {
            _id = id;
        }

        public int Id { get { return _id; } }
        public bool IsRegistered { get { return _registered; } }
        public int LastError { get { return _lastError; } }
        public uint Modifiers { get { return _modifiers; } }
        public uint VirtualKey { get { return _virtualKey; } }
        public int PressCount { get { return Interlocked.CompareExchange(ref _pressCount, 0, 0); } }
        public string LastHandlerError { get; private set; }

        public bool TryRegister(IntPtr hwnd, uint modifiers, uint virtualKey)
        {
            if (Interlocked.CompareExchange(ref _disposed, 0, 0) != 0) return false;
            Unregister();
            _lastError = 0;
            if (hwnd == IntPtr.Zero)
            {
                _lastError = 1400; // ERROR_INVALID_WINDOW_HANDLE
                return false;
            }

            if (RegisterHotKey(hwnd, _id, modifiers | MOD_NOREPEAT, virtualKey))
            {
                MarkRegistered(hwnd, modifiers, virtualKey);
                return true;
            }

            int err = Marshal.GetLastWin32Error();
            if (err == 87)
            {
                // ERROR_INVALID_PARAMETER: MOD_NOREPEAT is not supported before Windows 7.
                if (RegisterHotKey(hwnd, _id, modifiers, virtualKey))
                {
                    MarkRegistered(hwnd, modifiers, virtualKey);
                    return true;
                }
                err = Marshal.GetLastWin32Error();
            }
            _lastError = err;
            return false;
        }

        private void MarkRegistered(IntPtr hwnd, uint modifiers, uint virtualKey)
        {
            _hwnd = hwnd;
            _modifiers = modifiers;
            _virtualKey = virtualKey;
            _registered = true;
        }

        public void Unregister()
        {
            if (!_registered) return;
            try { UnregisterHotKey(_hwnd, _id); } catch { }
            _registered = false;
        }

        /// <summary>Matches System.Windows.Interop.HwndSourceHook.</summary>
        public IntPtr WndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
        {
            if (msg == WM_HOTKEY && _registered && wParam.ToInt64() == _id)
            {
                handled = true;
                Interlocked.Increment(ref _pressCount);
                // Never run PowerShell handlers on the WndProc call stack: record the press and
                // let the UI pump timer (60 ms) drain it via ConsumePendingPresses().
                Interlocked.Increment(ref _pendingPresses);
            }
            return IntPtr.Zero;
        }

        /// <summary>Returns and clears the number of hotkey presses not yet handled by the UI.</summary>
        public int ConsumePendingPresses()
        {
            return Interlocked.Exchange(ref _pendingPresses, 0);
        }

        private void RaisePressed()
        {
            EventHandler handler = Pressed;
            if (handler == null) return;
            try
            {
                handler(this, EventArgs.Empty);
            }
            catch (Exception ex)
            {
                LastHandlerError = ex.Message;
            }
        }

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _disposed, 1) == 1) return;
            Unregister();
            Pressed = null;
        }
    }

    public static class AtomicFile
    {
        /// <summary>Write to a temp file in the same folder, flush to disk, then File.Replace.</summary>
        public static void WriteAllBytes(string path, byte[] bytes)
        {
            string full = Path.GetFullPath(path);
            string dir = Path.GetDirectoryName(full);
            if (!string.IsNullOrEmpty(dir) && !System.IO.Directory.Exists(dir))
            {
                System.IO.Directory.CreateDirectory(dir);
            }

            string tmp = Path.Combine(dir, Path.GetFileName(full) + ".tmp-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            try
            {
                using (FileStream fs = new FileStream(tmp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                {
                    fs.Write(bytes, 0, bytes.Length);
                    fs.Flush(true);
                }

                if (File.Exists(full))
                {
                    try
                    {
                        File.Replace(tmp, full, null, true);
                    }
                    catch (IOException)
                    {
                        File.Copy(tmp, full, true);
                    }
                    catch (PlatformNotSupportedException)
                    {
                        File.Copy(tmp, full, true);
                    }
                }
                else
                {
                    File.Move(tmp, full);
                }
            }
            finally
            {
                try { if (File.Exists(tmp)) File.Delete(tmp); } catch { }
            }
        }
    }

    public sealed class TextFileContent
    {
        public string Text;
        public string EncodingKind;
        public byte[] OriginalBytes;
    }

    public static class TextFileCodec
    {
        public static TextFileContent Read(string path)
        {
            return Decode(File.ReadAllBytes(path));
        }

        public static TextFileContent Decode(byte[] bytes)
        {
            TextFileContent r = new TextFileContent();
            r.OriginalBytes = bytes ?? new byte[0];
            byte[] b = r.OriginalBytes;

            if (b.Length >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF)
            {
                r.EncodingKind = "utf8bom";
                r.Text = new UTF8Encoding(false, false).GetString(b, 3, b.Length - 3);
                return r;
            }
            if (b.Length >= 2 && b[0] == 0xFF && b[1] == 0xFE)
            {
                r.EncodingKind = "utf16le";
                r.Text = Encoding.Unicode.GetString(b, 2, b.Length - 2);
                return r;
            }
            if (b.Length >= 2 && b[0] == 0xFE && b[1] == 0xFF)
            {
                r.EncodingKind = "utf16be";
                r.Text = Encoding.BigEndianUnicode.GetString(b, 2, b.Length - 2);
                return r;
            }
            try
            {
                r.Text = new UTF8Encoding(false, true).GetString(b);
                r.EncodingKind = "utf8";
            }
            catch (DecoderFallbackException)
            {
                // Latin-1 maps every byte 1:1, so untouched content survives a rewrite byte-for-byte.
                r.Text = Encoding.GetEncoding(28591).GetString(b);
                r.EncodingKind = "latin1";
            }
            return r;
        }

        public static byte[] Encode(string text, string kind)
        {
            string t = text ?? string.Empty;
            switch (kind)
            {
                case "utf8bom":
                    return Prefix(new byte[] { 0xEF, 0xBB, 0xBF }, new UTF8Encoding(false).GetBytes(t));
                case "utf16le":
                    return Prefix(new byte[] { 0xFF, 0xFE }, Encoding.Unicode.GetBytes(t));
                case "utf16be":
                    return Prefix(new byte[] { 0xFE, 0xFF }, Encoding.BigEndianUnicode.GetBytes(t));
                case "latin1":
                    return Encoding.GetEncoding(28591).GetBytes(t);
                default:
                    return new UTF8Encoding(false).GetBytes(t);
            }
        }

        public static bool RoundTrips(TextFileContent c)
        {
            if (c == null || c.OriginalBytes == null) return true;
            byte[] again = Encode(c.Text, c.EncodingKind);
            if (again.Length != c.OriginalBytes.Length) return false;
            for (int i = 0; i < again.Length; i++)
            {
                if (again[i] != c.OriginalBytes[i]) return false;
            }
            return true;
        }

        private static byte[] Prefix(byte[] head, byte[] body)
        {
            byte[] all = new byte[head.Length + body.Length];
            Buffer.BlockCopy(head, 0, all, 0, head.Length);
            Buffer.BlockCopy(body, 0, all, head.Length, body.Length);
            return all;
        }
    }

    public sealed class TomlEditResult
    {
        public bool Success;
        public string Message;
        public string Path;

        public TomlEditResult(bool success, string message, string path)
        {
            Success = success;
            Message = message;
            Path = path;
        }

        public override string ToString()
        {
            return (Success ? "OK: " : "FAILED: ") + Message;
        }
    }

    public sealed class TomlEntry
    {
        public string FullPath;
        public string TablePath;
        public string RelKey;
        public int Line;
        public int EndLine;
        public int ValueStart;
        public int ValueEnd;
        public bool MultiLine;
        public bool InArrayTable;
        public bool InsideInline;
        public bool IsInlineTable;
        public int InlineOpen;
        public int InlineClose;
        public string Raw;
    }

    public sealed class TomlTable
    {
        public string Path;
        public int HeaderLine;
        public bool IsArray;
        public int LastContentLine;
    }

    /// <summary>
    /// Minimal line-preserving TOML editor. It understands tables, arrays of tables,
    /// dotted keys, quoted keys, inline tables, multi-line strings/arrays and comments,
    /// and only ever rewrites the exact value span of the key being changed (or inserts
    /// one new line). Every other byte, comment and line ending is kept as-is.
    /// </summary>
    public sealed class TomlEditor
    {
        private enum StrState { None, Basic, Literal, MultiBasic, MultiLiteral }

        // Key segments the GUI must never write (environment / credential settings).
        private static readonly Regex ProtectedSegment = new Regex(
            @"^(?:env|.*api[_-]?key.*|.*secret.*|.*token.*|.*password.*|.*credential.*)$",
            RegexOptions.IgnoreCase | RegexOptions.Compiled);

        public static bool IsProtectedPath(string fullPath)
        {
            foreach (string seg in SplitPath(fullPath ?? string.Empty))
            {
                if (ProtectedSegment.IsMatch(Unquote(seg))) return true;
            }
            return false;
        }

        private readonly List<string> _content = new List<string>();
        private readonly List<string> _term = new List<string>();
        private readonly List<TomlEntry> _entries = new List<TomlEntry>();
        private readonly List<TomlTable> _tables = new List<TomlTable>();
        private readonly List<string> _warnings = new List<string>();
        private string _newline = "\r\n";
        private int _rootLastContentLine = -1;
        private int _firstHeaderLine = -1;
        private int _changeCount;

        private TomlEditor()
        {
        }

        public static TomlEditor Parse(string text)
        {
            TomlEditor ed = new TomlEditor();
            ed.Load(text ?? string.Empty);
            return ed;
        }

        public string NewLine { get { return _newline; } }
        public int LineCount { get { return _content.Count; } }
        public int ChangeCount { get { return _changeCount; } }
        public string[] Warnings { get { return _warnings.ToArray(); } }
        public TomlEntry[] Entries { get { return _entries.ToArray(); } }
        public TomlTable[] Tables { get { return _tables.ToArray(); } }

        public string ToText()
        {
            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < _content.Count; i++)
            {
                sb.Append(_content[i]);
                sb.Append(_term[i]);
            }
            return sb.ToString();
        }

        // ------------------------------------------------------------------ reading

        public TomlEntry FindEntry(string fullPath)
        {
            string p = NormalizePathText(fullPath);
            if (p == null) return null;
            foreach (TomlEntry e in _entries)
            {
                if (!e.InArrayTable && string.Equals(e.FullPath, p, StringComparison.Ordinal)) return e;
            }
            return null;
        }

        public string GetRaw(string fullPath)
        {
            TomlEntry e = FindEntry(fullPath);
            return (e == null) ? null : e.Raw;
        }

        public string GetString(string fullPath)
        {
            string raw = GetRaw(fullPath);
            return (raw == null) ? null : DecodeScalar(raw);
        }

        public bool HasTable(string path)
        {
            string p = NormalizePathText(path);
            return p != null && FindTable(p) != null;
        }

        /// <summary>Full path of the best match for a key name anywhere in the file, or null.</summary>
        public string FindKeyByName(string name)
        {
            TomlEntry best = null;
            int bestRank = int.MaxValue;
            foreach (TomlEntry e in _entries)
            {
                if (e.InArrayTable) continue;
                string[] segs = SplitPath(e.FullPath);
                if (segs.Length == 0 || !string.Equals(segs[segs.Length - 1], name, StringComparison.Ordinal)) continue;
                int rank;
                if (segs.Length == 1) rank = 0;
                else if (segs[0] != "providers" && segs[0] != "routing") rank = 1;
                else rank = 2;
                if (e.InsideInline) rank += 3;
                if (rank < bestRank)
                {
                    best = e;
                    bestRank = rank;
                }
            }
            return (best == null) ? null : best.FullPath;
        }

        /// <summary>Names X of provider sections: [providers.X], providers.X = {..} or providers.X.key = ..</summary>
        public string[] GetProviderNames()
        {
            List<string> names = new List<string>();
            foreach (TomlTable t in _tables)
            {
                if (t.IsArray) continue;
                string[] segs = SplitPath(t.Path);
                if (segs.Length >= 2 && segs[0] == "providers") AddUnique(names, Unquote(segs[1]));
            }
            foreach (TomlEntry e in _entries)
            {
                if (e.InArrayTable) continue;
                string[] segs = SplitPath(e.FullPath);
                if (segs.Length >= 3 && segs[0] == "providers") AddUnique(names, Unquote(segs[1]));
                else if (segs.Length == 2 && segs[0] == "providers" && e.IsInlineTable) AddUnique(names, Unquote(segs[1]));
            }
            return names.ToArray();
        }

        // ------------------------------------------------------------------ writing

        public TomlEditResult SetString(string tableHint, string relKey, string value)
        {
            if (value == null) value = string.Empty;
            return SetCore(tableHint, relKey, FormatBasicString(value), value);
        }

        public TomlEditResult SetInteger(string tableHint, string relKey, long value)
        {
            return SetCore(tableHint, relKey, value.ToString(System.Globalization.CultureInfo.InvariantCulture), null);
        }

        public TomlEditResult SetBoolean(string tableHint, string relKey, bool value)
        {
            return SetCore(tableHint, relKey, value ? "true" : "false", null);
        }

        private TomlEditResult SetCore(string tableHint, string relKey, string literal, string stringValue)
        {
            string hint = NormalizePathText(tableHint ?? string.Empty);
            string rel = NormalizePathText(relKey ?? string.Empty);
            if (hint == null) return new TomlEditResult(false, "Invalid table name: " + tableHint, tableHint);
            if (string.IsNullOrEmpty(rel)) return new TomlEditResult(false, "Invalid key: " + relKey, relKey);
            string full = CombinePath(hint, rel);
            if (IsProtectedPath(full))
            {
                return new TomlEditResult(false, full + " looks like an environment or API-key setting; the GUI never edits those.", full);
            }

            TomlEntry existing = FindEntry(full);
            if (existing != null)
            {
                if (existing.MultiLine) return new TomlEditResult(false, full + " spans several lines; edit it manually.", full);
                if (existing.IsInlineTable) return new TomlEditResult(false, full + " is a table, not a value.", full);
                string lit = (stringValue != null) ? FormatStringLike(existing.Raw, stringValue) : literal;
                string before = existing.Raw;
                if (string.Equals(before, lit, StringComparison.Ordinal))
                {
                    return new TomlEditResult(true, full + " already " + lit, full);
                }
                ReplaceValue(existing, lit);
                return new TomlEditResult(true, "updated " + full + ": " + Shorten(before) + " -> " + lit, full);
            }

            string[] segs = SplitPath(full);
            int minLen = (hint.Length == 0) ? 0 : SplitPath(hint).Length;
            for (int k = segs.Length - 1; k >= minLen; k--)
            {
                string rest = string.Join(".", segs, k, segs.Length - k);
                if (k == 0)
                {
                    InsertAtRoot(rest, literal);
                    return new TomlEditResult(true, "added top-level " + rest + " = " + literal, full);
                }

                string prefix = string.Join(".", segs, 0, k);
                if (HasArrayTable(prefix))
                {
                    return new TomlEditResult(false, "[[" + prefix + "]] is an array of tables; not edited.", full);
                }

                TomlTable t = FindTable(prefix);
                if (t != null)
                {
                    InsertIntoTable(t, rest, literal);
                    return new TomlEditResult(true, "added " + rest + " = " + literal + " to [" + prefix + "]", full);
                }

                TomlEntry container = FindEntry(prefix);
                if (container != null)
                {
                    if (container.IsInlineTable && !container.MultiLine)
                    {
                        InsertIntoInline(container, rest, literal);
                        return new TomlEditResult(true, "added " + rest + " = " + literal + " inside inline table " + prefix, full);
                    }
                    return new TomlEditResult(false, prefix + " is a value, not a table; not edited.", full);
                }

                TomlEntry sibling = FindLastDottedSibling(prefix);
                if (sibling != null)
                {
                    string relToTable = (sibling.TablePath.Length == 0) ? full : full.Substring(sibling.TablePath.Length + 1);
                    InsertLine(sibling.EndLine + 1, LeadingWhitespace(_content[sibling.Line]) + relToTable + " = " + literal);
                    Reparse();
                    return new TomlEditResult(true, "added " + relToTable + " = " + literal + " next to " + sibling.FullPath, full);
                }
            }

            // Ancestors shorter than the table hint were not inspected above. If one of them is an
            // inline table, a scalar or an array of tables, appending [hint] would produce invalid TOML.
            for (int a = 1; a < minLen && a < segs.Length; a++)
            {
                string anc = string.Join(".", segs, 0, a);
                if (HasArrayTable(anc))
                {
                    return new TomlEditResult(false, "[[" + anc + "]] is an array of tables; not edited.", full);
                }
                TomlEntry ancEntry = FindEntry(anc);
                if (ancEntry != null)
                {
                    return new TomlEditResult(false, anc + " is an inline table or value and cannot be extended with [" + hint + "].", full);
                }
            }

            AppendTable(hint, rel, literal);
            return new TomlEditResult(true, "created [" + hint + "] with " + rel + " = " + literal, full);
        }

        private void ReplaceValue(TomlEntry e, string literal)
        {
            string s = _content[e.Line];
            string updated = s.Substring(0, e.ValueStart) + literal + s.Substring(e.ValueEnd);
            if (!string.Equals(updated, s, StringComparison.Ordinal))
            {
                _content[e.Line] = updated;
                _changeCount++;
            }
            Reparse();
        }

        private void InsertLine(int index, string text)
        {
            if (index < 0) index = 0;
            if (index > _content.Count) index = _content.Count;
            if (index > 0 && _term[index - 1].Length == 0)
            {
                // The previous line was the last line and had no line ending.
                _term[index - 1] = _newline;
                _content.Insert(index, text);
                _term.Insert(index, string.Empty);
            }
            else
            {
                _content.Insert(index, text);
                _term.Insert(index, _newline);
            }
            _changeCount++;
        }

        private void InsertIntoTable(TomlTable t, string rel, string literal)
        {
            TomlEntry last = null;
            foreach (TomlEntry e in _entries)
            {
                if (e.InsideInline || e.InArrayTable) continue;
                if (!string.Equals(e.TablePath, t.Path, StringComparison.Ordinal)) continue;
                if (e.Line <= t.HeaderLine || e.Line > t.LastContentLine) continue;
                if (last == null || e.Line > last.Line) last = e;
            }
            string indent = (last != null) ? LeadingWhitespace(_content[last.Line]) : string.Empty;
            InsertLine(t.LastContentLine + 1, indent + rel + " = " + literal);
            Reparse();
        }

        private void InsertIntoInline(TomlEntry parent, string rel, string literal)
        {
            string s = _content[parent.Line];
            int open = parent.InlineOpen;
            int close = parent.InlineClose;
            string inner = s.Substring(open + 1, close - open - 1);
            string updated;
            if (inner.Trim().Length == 0)
            {
                updated = s.Substring(0, open + 1) + " " + rel + " = " + literal + " " + s.Substring(close);
            }
            else
            {
                int k = close - 1;
                while (k > open && (s[k] == ' ' || s[k] == '\t')) k--;
                string sep = (s[k] == ',') ? " " : ", ";
                updated = s.Substring(0, k + 1) + sep + rel + " = " + literal + s.Substring(k + 1);
            }
            _content[parent.Line] = updated;
            _changeCount++;
            Reparse();
        }

        private void InsertAtRoot(string rel, string literal)
        {
            string line = rel + " = " + literal;
            if (_rootLastContentLine >= 0)
            {
                InsertLine(_rootLastContentLine + 1, line);
            }
            else if (_firstHeaderLine >= 0)
            {
                int idx = _firstHeaderLine;
                while (idx > 0 && IsCommentLine(_content[idx - 1])) idx--;
                InsertLine(idx, line);
                InsertLine(idx + 1, string.Empty);
            }
            else
            {
                InsertLine(_content.Count, line);
            }
            Reparse();
        }

        private void AppendTable(string table, string rel, string literal)
        {
            if (_content.Count > 0 && _content[_content.Count - 1].Trim().Length > 0)
            {
                InsertLine(_content.Count, string.Empty);
            }
            InsertLine(_content.Count, "[" + table + "]");
            InsertLine(_content.Count, rel + " = " + literal);
            if (_term.Count > 0 && _term[_term.Count - 1].Length == 0) _term[_term.Count - 1] = _newline;
            Reparse();
        }

        private TomlTable FindTable(string path)
        {
            foreach (TomlTable t in _tables)
            {
                if (!t.IsArray && string.Equals(t.Path, path, StringComparison.Ordinal)) return t;
            }
            return null;
        }

        private bool HasArrayTable(string path)
        {
            foreach (TomlTable t in _tables)
            {
                if (t.IsArray && string.Equals(t.Path, path, StringComparison.Ordinal)) return true;
            }
            return false;
        }

        // Last dotted key (outside inline tables) that already defines keys under prefix,
        // written in a table at or above prefix, e.g. "brain.provider = .." inside [routing].
        private TomlEntry FindLastDottedSibling(string prefix)
        {
            string dotted = prefix + ".";
            TomlEntry best = null;
            foreach (TomlEntry e in _entries)
            {
                if (e.InsideInline || e.InArrayTable) continue;
                if (!e.FullPath.StartsWith(dotted, StringComparison.Ordinal)) continue;
                bool tableAbove = e.TablePath.Length == 0
                    || string.Equals(prefix, e.TablePath, StringComparison.Ordinal)
                    || prefix.StartsWith(e.TablePath + ".", StringComparison.Ordinal);
                if (!tableAbove) continue;
                if (best == null || e.EndLine > best.EndLine) best = e;
            }
            return best;
        }

        // ------------------------------------------------------------------ parsing

        private void Load(string text)
        {
            _content.Clear();
            _term.Clear();
            int crlf = 0;
            int lf = 0;
            int start = 0;
            for (int i = 0; i < text.Length; i++)
            {
                if (text[i] != '\n') continue;
                if (i > start && text[i - 1] == '\r')
                {
                    _content.Add(text.Substring(start, i - 1 - start));
                    _term.Add("\r\n");
                    crlf++;
                }
                else
                {
                    _content.Add(text.Substring(start, i - start));
                    _term.Add("\n");
                    lf++;
                }
                start = i + 1;
            }
            if (start < text.Length)
            {
                _content.Add(text.Substring(start));
                _term.Add(string.Empty);
            }
            _newline = (lf > crlf) ? "\n" : "\r\n";
            Reparse();
        }

        private void MarkContent(TomlTable t, int line)
        {
            if (t != null) t.LastContentLine = line;
            else _rootLastContentLine = line;
        }

        private void Reparse()
        {
            _entries.Clear();
            _tables.Clear();
            _warnings.Clear();
            _rootLastContentLine = -1;
            _firstHeaderLine = -1;

            string table = string.Empty;
            bool tableIsArray = false;
            TomlTable current = null;
            bool inMulti = false;
            StrState mstate = StrState.None;
            int mdepth = 0;
            TomlEntry pending = null;

            for (int li = 0; li < _content.Count; li++)
            {
                string s = _content[li];

                if (inMulti)
                {
                    int pos = 0;
                    int ignoredEnd;
                    bool done = ScanValue(s, ref pos, ref mstate, ref mdepth, out ignoredEnd);
                    MarkContent(current, li);
                    if (pending != null)
                    {
                        pending.EndLine = li;
                        string mlTerm = (li > 0) ? _term[li - 1] : "\n";
                        if (done)
                        {
                            int mlEnd = ignoredEnd;
                            if (mlEnd < 0) mlEnd = 0;
                            if (mlEnd > s.Length) mlEnd = s.Length;
                            pending.Raw = pending.Raw + mlTerm + s.Substring(0, mlEnd);
                        }
                        else
                        {
                            pending.Raw = pending.Raw + mlTerm + s;
                        }
                    }
                    if (done)
                    {
                        inMulti = false;
                        pending = null;
                    }
                    continue;
                }

                int p = SkipWs(s, 0, s.Length);
                if (p >= s.Length || s[p] == '#') continue;

                if (s[p] == '[')
                {
                    bool isArray = (p + 1 < s.Length && s[p + 1] == '[');
                    List<string> hsegs;
                    int hafter;
                    TomlTable t = new TomlTable();
                    t.HeaderLine = li;
                    t.LastContentLine = li;
                    if (!TryParseKey(s, p + (isArray ? 2 : 1), s.Length, out hsegs, out hafter))
                    {
                        // Unknown header: fence off its keys so they are never edited.
                        _warnings.Add("Line " + (li + 1) + ": unrecognised table header.");
                        t.Path = "?line" + (li + 1);
                        t.IsArray = true;
                    }
                    else
                    {
                        int q = SkipWs(s, hafter, s.Length);
                        bool closedOk = isArray
                            ? (q + 1 < s.Length && s[q] == ']' && s[q + 1] == ']')
                            : (q < s.Length && s[q] == ']');
                        if (!closedOk) _warnings.Add("Line " + (li + 1) + ": table header is not closed.");
                        t.Path = JoinSegs(hsegs);
                        t.IsArray = isArray;
                    }
                    _tables.Add(t);
                    current = t;
                    table = t.Path;
                    tableIsArray = t.IsArray;
                    if (_firstHeaderLine < 0) _firstHeaderLine = li;
                    continue;
                }

                List<string> ksegs;
                int kafter;
                if (!TryParseKey(s, p, s.Length, out ksegs, out kafter))
                {
                    _warnings.Add("Line " + (li + 1) + ": unrecognised line.");
                    MarkContent(current, li);
                    continue;
                }
                int eq = SkipWs(s, kafter, s.Length);
                if (eq >= s.Length || s[eq] != '=')
                {
                    _warnings.Add("Line " + (li + 1) + ": expected '=' after key.");
                    MarkContent(current, li);
                    continue;
                }

                int vs = SkipWs(s, eq + 1, s.Length);
                int scanPos = vs;
                StrState st = StrState.None;
                int depth = 0;
                int valueEnd;
                bool complete = ScanValue(s, ref scanPos, ref st, ref depth, out valueEnd);
                if (valueEnd < vs) valueEnd = vs;

                TomlEntry entry = new TomlEntry();
                entry.RelKey = JoinSegs(ksegs);
                entry.TablePath = table;
                entry.FullPath = CombinePath(table, entry.RelKey);
                entry.Line = li;
                entry.EndLine = li;
                entry.ValueStart = vs;
                entry.ValueEnd = valueEnd;
                entry.MultiLine = !complete;
                entry.InArrayTable = tableIsArray;
                entry.Raw = s.Substring(vs, valueEnd - vs);
                _entries.Add(entry);
                MarkContent(current, li);

                if (!complete)
                {
                    inMulti = true;
                    mstate = st;
                    mdepth = depth;
                    pending = entry;
                }
                else if (entry.Raw.Length >= 2 && entry.Raw[0] == '{' && entry.Raw[entry.Raw.Length - 1] == '}')
                {
                    entry.IsInlineTable = true;
                    entry.InlineOpen = vs;
                    entry.InlineClose = valueEnd - 1;
                    ParseInline(li, s, entry.InlineOpen, entry.InlineClose, entry.FullPath, table, tableIsArray, 0);
                }
            }
        }

        private void ParseInline(int li, string s, int open, int close, string basePath, string tablePath, bool inArray, int level)
        {
            if (level > 8) return;
            int p = open + 1;
            while (p < close)
            {
                p = SkipWs(s, p, close);
                if (p >= close) break;
                if (s[p] == ',')
                {
                    p++;
                    continue;
                }
                List<string> segs;
                int after;
                if (!TryParseKey(s, p, close, out segs, out after)) return;
                int eq = SkipWs(s, after, close);
                if (eq >= close || s[eq] != '=') return;
                int vs = SkipWs(s, eq + 1, close);
                int ve = FindInlineValueEnd(s, vs, close);
                int te = ve;
                while (te > vs && (s[te - 1] == ' ' || s[te - 1] == '\t')) te--;

                TomlEntry e = new TomlEntry();
                e.RelKey = JoinSegs(segs);
                e.FullPath = CombinePath(basePath, e.RelKey);
                e.TablePath = tablePath;
                e.Line = li;
                e.EndLine = li;
                e.ValueStart = vs;
                e.ValueEnd = te;
                e.InsideInline = true;
                e.InArrayTable = inArray;
                e.Raw = s.Substring(vs, te - vs);
                _entries.Add(e);

                if (te - vs >= 2 && s[vs] == '{' && s[te - 1] == '}')
                {
                    e.IsInlineTable = true;
                    e.InlineOpen = vs;
                    e.InlineClose = te - 1;
                    ParseInline(li, s, vs, te - 1, e.FullPath, tablePath, inArray, level + 1);
                }
                p = (ve > p) ? ve : p + 1;
            }
        }

        private static int FindInlineValueEnd(string s, int start, int limit)
        {
            int depth = 0;
            StrState st = StrState.None;
            int i = start;
            while (i < limit)
            {
                char c = s[i];
                if (st == StrState.Basic)
                {
                    if (c == '\\') { i += 2; continue; }
                    if (c == '"') st = StrState.None;
                    i++;
                    continue;
                }
                if (st == StrState.Literal)
                {
                    if (c == '\'') st = StrState.None;
                    i++;
                    continue;
                }
                if (st == StrState.MultiBasic)
                {
                    if (c == '\\') { i += 2; continue; }
                    if (c == '"' && At(s, i, "\"\"\""))
                    {
                        int j = i + 3;
                        while (j < limit && s[j] == '"' && j - i < 5) j++;
                        st = StrState.None;
                        i = j;
                        continue;
                    }
                    i++;
                    continue;
                }
                if (st == StrState.MultiLiteral)
                {
                    if (c == '\'' && At(s, i, "'''"))
                    {
                        int j = i + 3;
                        while (j < limit && s[j] == '\'' && j - i < 5) j++;
                        st = StrState.None;
                        i = j;
                        continue;
                    }
                    i++;
                    continue;
                }
                if (c == '"')
                {
                    if (At(s, i, "\"\"\"")) { st = StrState.MultiBasic; i += 3; }
                    else { st = StrState.Basic; i++; }
                    continue;
                }
                if (c == '\'')
                {
                    if (At(s, i, "'''")) { st = StrState.MultiLiteral; i += 3; }
                    else { st = StrState.Literal; i++; }
                    continue;
                }
                if (c == '[' || c == '{') { depth++; i++; continue; }
                if (c == ']' || c == '}') { if (depth > 0) depth--; i++; continue; }
                if (c == ',' && depth == 0) return i;
                i++;
            }
            return limit;
        }

        // Scans a value (or the continuation of a multi-line value). Returns true when the
        // value is complete on this line; valueEnd is the end of the value before any
        // trailing whitespace or comment.
        private static bool ScanValue(string s, ref int pos, ref StrState st, ref int depth, out int valueEnd)
        {
            int n = s.Length;
            int i = pos;
            int lastSig = pos;
            while (i < n)
            {
                char c = s[i];
                if (st == StrState.Basic)
                {
                    if (c == '\\') { i += 2; lastSig = Math.Min(i, n); continue; }
                    if (c == '"') st = StrState.None;
                    i++;
                    lastSig = i;
                    continue;
                }
                if (st == StrState.Literal)
                {
                    if (c == '\'') st = StrState.None;
                    i++;
                    lastSig = i;
                    continue;
                }
                if (st == StrState.MultiBasic)
                {
                    if (c == '\\') { i += 2; lastSig = Math.Min(i, n); continue; }
                    if (c == '"' && At(s, i, "\"\"\""))
                    {
                        int j = i + 3;
                        while (j < n && s[j] == '"' && j - i < 5) j++;
                        st = StrState.None;
                        i = j;
                        lastSig = i;
                        continue;
                    }
                    i++;
                    lastSig = i;
                    continue;
                }
                if (st == StrState.MultiLiteral)
                {
                    if (c == '\'' && At(s, i, "'''"))
                    {
                        int j = i + 3;
                        while (j < n && s[j] == '\'' && j - i < 5) j++;
                        st = StrState.None;
                        i = j;
                        lastSig = i;
                        continue;
                    }
                    i++;
                    lastSig = i;
                    continue;
                }

                if (c == '#')
                {
                    valueEnd = lastSig;
                    pos = n;
                    return depth == 0;
                }
                if (c == '"')
                {
                    if (At(s, i, "\"\"\"")) { st = StrState.MultiBasic; i += 3; }
                    else { st = StrState.Basic; i++; }
                    lastSig = i;
                    continue;
                }
                if (c == '\'')
                {
                    if (At(s, i, "'''")) { st = StrState.MultiLiteral; i += 3; }
                    else { st = StrState.Literal; i++; }
                    lastSig = i;
                    continue;
                }
                if (c == '[' || c == '{')
                {
                    depth++;
                    i++;
                    lastSig = i;
                    continue;
                }
                if (c == ']' || c == '}')
                {
                    if (depth > 0) depth--;
                    i++;
                    lastSig = i;
                    continue;
                }
                if (c == ' ' || c == '\t')
                {
                    i++;
                    continue;
                }
                i++;
                lastSig = i;
            }

            if (lastSig > n) lastSig = n;
            valueEnd = lastSig;
            pos = n;
            // Single-line strings cannot continue on the next line; do not swallow following lines.
            if (st == StrState.Basic || st == StrState.Literal) st = StrState.None;
            return st == StrState.None && depth == 0;
        }

        private static bool TryParseKey(string s, int p, int limit, out List<string> segs, out int after)
        {
            segs = new List<string>();
            after = p;
            int i = SkipWs(s, p, limit);
            while (true)
            {
                if (i >= limit) return false;
                char c = s[i];
                string seg;
                if (c == '"')
                {
                    int j = i + 1;
                    bool closed = false;
                    while (j < limit)
                    {
                        if (s[j] == '\\') { j += 2; continue; }
                        if (s[j] == '"') { closed = true; break; }
                        j++;
                    }
                    if (!closed) return false;
                    seg = UnescapeBasic(s.Substring(i + 1, j - i - 1));
                    i = j + 1;
                }
                else if (c == '\'')
                {
                    int j = s.IndexOf('\'', i + 1);
                    if (j < 0 || j >= limit) return false;
                    seg = s.Substring(i + 1, j - i - 1);
                    i = j + 1;
                }
                else
                {
                    int j = i;
                    while (j < limit && IsBareKeyChar(s[j])) j++;
                    if (j == i) return false;
                    seg = s.Substring(i, j - i);
                    i = j;
                }
                segs.Add(NormalizeSegment(seg));
                int k = SkipWs(s, i, limit);
                if (k < limit && s[k] == '.')
                {
                    i = SkipWs(s, k + 1, limit);
                    continue;
                }
                after = i;
                return true;
            }
        }

        // ------------------------------------------------------------------ helpers

        private static string NormalizePathText(string path)
        {
            if (path == null) return null;
            string p = path.Trim();
            if (p.Length == 0) return string.Empty;
            List<string> segs;
            int after;
            if (!TryParseKey(p, 0, p.Length, out segs, out after)) return null;
            if (SkipWs(p, after, p.Length) != p.Length) return null;
            return JoinSegs(segs);
        }

        private static string NormalizeSegment(string seg)
        {
            if (seg.Length > 0)
            {
                bool bare = true;
                foreach (char c in seg)
                {
                    if (!IsBareKeyChar(c)) { bare = false; break; }
                }
                if (bare) return seg;
            }
            return FormatBasicString(seg);
        }

        private static string Unquote(string seg)
        {
            if (seg.Length >= 2 && seg[0] == '"' && seg[seg.Length - 1] == '"') return UnescapeBasic(seg.Substring(1, seg.Length - 2));
            return seg;
        }

        private static string JoinSegs(List<string> segs)
        {
            return string.Join(".", segs.ToArray());
        }

        public static string CombinePath(string table, string rel)
        {
            if (string.IsNullOrEmpty(table)) return rel ?? string.Empty;
            if (string.IsNullOrEmpty(rel)) return table;
            return table + "." + rel;
        }

        public static string[] SplitPath(string path)
        {
            List<string> parts = new List<string>();
            if (string.IsNullOrEmpty(path)) return parts.ToArray();
            StringBuilder sb = new StringBuilder();
            bool inQuote = false;
            for (int i = 0; i < path.Length; i++)
            {
                char c = path[i];
                if (inQuote)
                {
                    sb.Append(c);
                    if (c == '\\' && i + 1 < path.Length)
                    {
                        sb.Append(path[i + 1]);
                        i++;
                        continue;
                    }
                    if (c == '"') inQuote = false;
                    continue;
                }
                if (c == '"') { inQuote = true; sb.Append(c); continue; }
                if (c == '.') { parts.Add(sb.ToString()); sb.Length = 0; continue; }
                sb.Append(c);
            }
            parts.Add(sb.ToString());
            return parts.ToArray();
        }

        private static void AddUnique(List<string> list, string value)
        {
            if (!string.IsNullOrEmpty(value) && !list.Contains(value)) list.Add(value);
        }

        private static bool IsBareKeyChar(char c)
        {
            return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_' || c == '-';
        }

        private static int SkipWs(string s, int p, int limit)
        {
            while (p < limit && (s[p] == ' ' || s[p] == '\t')) p++;
            return p;
        }

        private static bool At(string s, int i, string token)
        {
            return i + token.Length <= s.Length && string.CompareOrdinal(s, i, token, 0, token.Length) == 0;
        }

        private static bool IsCommentLine(string s)
        {
            string t = s.TrimStart(' ', '\t');
            return t.Length > 0 && t[0] == '#';
        }

        private static string LeadingWhitespace(string s)
        {
            int i = 0;
            while (i < s.Length && (s[i] == ' ' || s[i] == '\t')) i++;
            return s.Substring(0, i);
        }

        private static string Shorten(string s)
        {
            if (s == null) return string.Empty;
            return (s.Length > 60) ? s.Substring(0, 57) + "..." : s;
        }

        private static string FormatStringLike(string oldRaw, string value)
        {
            // Keep a literal ('...') string literal when the new value can be written that way.
            if (oldRaw != null && oldRaw.Length >= 2 && oldRaw[0] == '\'' && !oldRaw.StartsWith("'''"))
            {
                bool ok = value.IndexOf('\'') < 0;
                foreach (char c in value)
                {
                    if ((c < 0x20 && c != '\t') || c == 0x7F) { ok = false; break; }
                }
                if (ok) return "'" + value + "'";
            }
            return FormatBasicString(value);
        }

        public static string FormatBasicString(string value)
        {
            StringBuilder sb = new StringBuilder("\"");
            foreach (char c in value ?? string.Empty)
            {
                switch (c)
                {
                    case '"': sb.Append("\\\""); break;
                    case '\\': sb.Append("\\\\"); break;
                    case '\b': sb.Append("\\b"); break;
                    case '\t': sb.Append("\\t"); break;
                    case '\n': sb.Append("\\n"); break;
                    case '\f': sb.Append("\\f"); break;
                    case '\r': sb.Append("\\r"); break;
                    default:
                        if (c < 0x20 || c == 0x7F) sb.Append("\\u").Append(((int)c).ToString("X4"));
                        else sb.Append(c);
                        break;
                }
            }
            sb.Append('"');
            return sb.ToString();
        }

        public static string DecodeScalar(string raw)
        {
            if (raw == null) return null;
            string t = raw.Trim();
            if (t.Length >= 6 && t.StartsWith("\"\"\"") && t.EndsWith("\"\"\""))
            {
                string inner = t.Substring(3, t.Length - 6);
                if (inner.StartsWith("\r\n")) inner = inner.Substring(2);
                else if (inner.StartsWith("\n")) inner = inner.Substring(1);
                return UnescapeBasic(inner);
            }
            if (t.Length >= 6 && t.StartsWith("'''") && t.EndsWith("'''"))
            {
                string litInner = t.Substring(3, t.Length - 6);
                if (litInner.StartsWith("\r\n")) litInner = litInner.Substring(2);
                else if (litInner.StartsWith("\n")) litInner = litInner.Substring(1);
                return litInner;
            }
            if (t.Length >= 2 && t[0] == '"' && t[t.Length - 1] == '"') return UnescapeBasic(t.Substring(1, t.Length - 2));
            if (t.Length >= 2 && t[0] == '\'' && t[t.Length - 1] == '\'') return t.Substring(1, t.Length - 2);
            return t;
        }

        public static string UnescapeBasic(string s)
        {
            if (string.IsNullOrEmpty(s) || s.IndexOf('\\') < 0) return s ?? string.Empty;
            StringBuilder sb = new StringBuilder(s.Length);
            for (int i = 0; i < s.Length; i++)
            {
                char c = s[i];
                if (c != '\\' || i + 1 >= s.Length)
                {
                    sb.Append(c);
                    continue;
                }
                i++;
                char n = s[i];
                switch (n)
                {
                    case 'b': sb.Append('\b'); break;
                    case 't': sb.Append('\t'); break;
                    case 'n': sb.Append('\n'); break;
                    case 'f': sb.Append('\f'); break;
                    case 'r': sb.Append('\r'); break;
                    case 'e': sb.Append('\u001B'); break;
                    case '"': sb.Append('"'); break;
                    case '\\': sb.Append('\\'); break;
                    case 'u':
                    case 'U':
                        {
                            int len = (n == 'u') ? 4 : 8;
                            int cp;
                            if (i + len < s.Length
                                && int.TryParse(s.Substring(i + 1, len), System.Globalization.NumberStyles.HexNumber,
                                    System.Globalization.CultureInfo.InvariantCulture, out cp))
                            {
                                try { sb.Append(char.ConvertFromUtf32(cp)); }
                                catch { sb.Append('\uFFFD'); }
                                i += len;
                            }
                            else
                            {
                                sb.Append('\\').Append(n);
                            }
                            break;
                        }
                    default:
                        sb.Append('\\').Append(n);
                        break;
                }
            }
            return sb.ToString();
        }
    }

    public static class WindowAlert
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct FLASHWINFO
        {
            public uint cbSize;
            public IntPtr hwnd;
            public uint dwFlags;
            public uint uCount;
            public uint dwTimeout;
        }

        [DllImport("user32.dll")]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool FlashWindowEx(ref FLASHWINFO pwfi);

        public static void FlashTaskbar(IntPtr hwnd, uint count)
        {
            if (hwnd == IntPtr.Zero) return;
            FLASHWINFO fi = new FLASHWINFO();
            fi.cbSize = (uint)Marshal.SizeOf(typeof(FLASHWINFO));
            fi.hwnd = hwnd;
            fi.dwFlags = 0x00000002u | 0x0000000Cu; // FLASHW_TRAY | FLASHW_TIMERNOFG
            fi.uCount = count;
            fi.dwTimeout = 0;
            try { FlashWindowEx(ref fi); } catch { }
        }
    }
}
'@

if (-not ('DeskDiveGuiHost2.TomlEditor' -as [type])) {
    # -IgnoreWarnings: Windows PowerShell 5.1 otherwise treats compiler warnings as errors.
    Add-Type -TypeDefinition $script:HelperSource -Language CSharp -IgnoreWarnings
}

# Only load the exact native build shipped with this GUI, from its absolute path.
function Initialize-DeskPilotCore {
    param([string]$Library,[string]$Expected)
    if (-not [Environment]::Is64BitProcess) { return $false }
    try {
        $file = Get-Item -LiteralPath $Library -Force -ErrorAction Stop
        if (($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or ($file.Directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return $false }
        if ((Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash -ine $Expected) { return $false }
        $source = @'
using System;
using System.Text;
using System.Runtime.InteropServices;

public static class DeskPilotNative050 {
    private const string Library = @"__CORE_PATH__";
    [DllImport(Library, CallingConvention=CallingConvention.Cdecl, ExactSpelling=true)]
    public static extern int dp_abi();
    [DllImport(Library, CallingConvention=CallingConvention.Cdecl, ExactSpelling=true)]
    private static extern int dp_rule(int op, byte[] a, int n, byte[] b, int m, int flags);
    [DllImport(Library, CallingConvention=CallingConvention.Cdecl, ExactSpelling=true)]
    private static extern double dp_cost(byte[] data, int n);
    [DllImport(Library, CallingConvention=CallingConvention.Cdecl, ExactSpelling=true)]
    private static extern int dp_history(byte[] input, int n, [Out] byte[] output, int capacity);
    public static string History(string request) {
        byte[] input = Encoding.UTF8.GetBytes(request);
        byte[] output = new byte[32768];
        int n = dp_history(input,input.Length,output,output.Length);
        return n > 0 ? Encoding.UTF8.GetString(output,0,n) : "";
    }
    public static int Rule(int op, string a, string b, int flags) {
        byte[] x = Encoding.UTF8.GetBytes(a ?? "");
        byte[] y = Encoding.UTF8.GetBytes(b ?? "");
        return dp_rule(op,x,x.Length,y,y.Length,flags);
    }
    public static double Cost(string request) {
        byte[] data = Encoding.UTF8.GetBytes(request);
        return dp_cost(data,data.Length);
    }
}
'@
        if ('DeskPilotNative050' -as [type]) { return $false }
        Add-Type -TypeDefinition ($source.Replace('__CORE_PATH__',$file.FullName.Replace('"','""'))) -Language CSharp -ErrorAction Stop
        return ([DeskPilotNative050]::dp_abi() -eq 500 -and [DeskPilotNative050]::Rule(4,'','',3) -eq 1 -and [DeskPilotNative050]::Cost('{}') -eq -1 -and [DeskPilotNative050]::History('{}') -eq '')
    } catch { return $false }
}

$script:UsageSession = ''
$script:CoreHash = '0d7203e938fb3b7693ebe0d2c04fb9550d0bcd257f72aa332f4f47bb491b4b38'
$script:NativeCore = Initialize-DeskPilotCore (Join-Path $script:AppDir 'lib\deskpilot_core.dll') $script:CoreHash

function Get-SessionEvent {
    param([string]$Line,[bool]$Running,[bool]$Complete,[bool]$Resuming)
    if ($script:NativeCore) {
        $bits = [int]$Running + 2 * [int]$Complete + 4 * [int]$Resuming
        $eventCode = [DeskPilotNative050]::Rule(3,$Line,'',$bits)
        if ($eventCode -ge 0) { return $eventCode }
    }
    if ($Line -match '^Running\b') { return 1 }
    if ($Line -match '^Paused\b') { return 2 }
    if ($Line -match '^Confirm action\b') { return 3 }
    if ($Line -match '^Ready\b') {
        if ($Resuming) { return 4 }
        if ($Running -or $Complete) { return 5 }
        return 0
    }
    if ($Line -match '\bTASK_COMPLETE\b') { return 6 }
    return 0
}

function Test-RecordedFrames {
    param([string[]]$Names, [int]$Count)
    if ($Count -lt 1 -or $Names.Count -ne $Count) { return $false }
    if ($script:NativeCore) {
        return ([DeskPilotNative050]::Rule(5,($Names -join [char]10),'',$Count) -eq 1)
    }
    $seen = @{}
    foreach ($name in $Names) {
        if ($name -cnotmatch '^([0-9]{5,6})\.jpg$') { return $false }
        $i = [int]$Matches[1]
        if ($i -lt 1 -or $i -gt $Count -or $seen.ContainsKey($i) -or $name -cne ('{0:D5}.jpg' -f $i)) { return $false }
        $seen[$i] = $true
    }
    return $true
}

function Get-NativeRunCost {
    param([datetime]$Since,[long]$StartMs,[long]$EndMs,[string]$PriceSlug)
    $paths = New-Object 'System.Collections.Generic.List[string]'
    foreach ($app in 'deskpilot','deskdive') {
        $dir = Join-Path $script:UserHome ('.config/' + $app + '/telemetry')
        if (-not (Test-Path -LiteralPath $dir -PathType Container)) { continue }
        foreach ($file in @(Get-ChildItem -LiteralPath $dir -Filter 'usage-*.jsonl' -File -ErrorAction Stop)) {
            if ($file.LastWriteTime -ge $Since.AddMinutes(-1)) { $paths.Add($file.FullName) }
        }
    }
    if ($paths.Count -eq 0) { return $null }
    $request = @{start=$StartMs; end=$EndMs; files=$paths.ToArray(); session=$script:UsageSession}
    $total = [DeskPilotNative050]::Cost((ConvertTo-Json -InputObject $request -Depth 3 -Compress))
    if ($total -eq -2 -and $PriceSlug) {
        $price = (Get-ModelPrices)[$PriceSlug]
        if ($null -eq $price) { return $null }
        $request.prompt = [double]$price.p
        $request.completion = [double]$price.c
        $total = [DeskPilotNative050]::Cost((ConvertTo-Json -InputObject $request -Depth 3 -Compress))
    }
    if ($total -lt 0) { return $null }
    return [Math]::Round($total,5)
}

# Built-in speech-to-text (bundled whisper.cpp in .\whisper). Started on demand for Voice Mode runs.
$script:WhisperDir  = Join-Path $PSScriptRoot 'whisper'
$script:SpeechHost  = $null
$script:VoiceMuted  = $false
$script:LastHeard   = ''
$script:SpeechError = $null
try {
    if (-not ('DeskPilotSpeech.SpeechHost' -as [type])) {
        Add-Type -AssemblyName System.Net.Http
        Add-Type -TypeDefinition ([System.IO.File]::ReadAllText((Join-Path $script:WhisperDir 'SpeechHost.cs'))) -ReferencedAssemblies System.Net.Http -IgnoreWarnings
    }
    $script:SpeechHost = New-Object DeskPilotSpeech.SpeechHost -ArgumentList $script:WhisperDir
    try { $script:SpeechHost.Muted = ($script:VoiceMuted -eq $true) } catch { Write-Verbose 'mute flag' }
}
catch { $script:SpeechError = $_.Exception.GetBaseException().Message }

# Run replays (lib\RunRecorder.cs): small screenshots about once a second while a task runs.
$script:ReplayRecorder = $null
$script:ReplayError    = $null
try {
    if (-not ('DeskPilotReplay.RunRecorder' -as [type])) {
        Add-Type -TypeDefinition ([System.IO.File]::ReadAllText((Join-Path (Join-Path $PSScriptRoot 'lib') 'RunRecorder.cs'))) -ReferencedAssemblies System.Drawing -IgnoreWarnings
    }
    $script:ReplayRecorder = New-Object DeskPilotReplay.RunRecorder
}
catch { $script:ReplayError = $_.Exception.GetBaseException().Message }

# ============================================================================
# Safe Win32 Command-Line Argument Escaping (CommandLineToArgvW compliant)
# ============================================================================
function ConvertTo-Win32Arg {
    param(
        [AllowEmptyString()]
        [AllowNull()]
        [string]$Value
    )

    if ($null -eq $Value -or $Value.Length -eq 0) {
        return '""'
    }

    if ($Value -notmatch '[\s"]') {
        return $Value
    }

    $sb = New-Object System.Text.StringBuilder
    [void]$sb.Append('"')
    $backslashCount = 0

    for ($i = 0; $i -lt $Value.Length; $i++) {
        $ch = $Value[$i]
        if ($ch -eq '\') {
            $backslashCount++
        }
        elseif ($ch -eq '"') {
            # Backslashes before a quote are doubled, then the quote itself is escaped.
            if ($backslashCount -gt 0) {
                [void]$sb.Append('\', $backslashCount * 2)
                $backslashCount = 0
            }
            [void]$sb.Append('\"')
        }
        else {
            if ($backslashCount -gt 0) {
                [void]$sb.Append('\', $backslashCount)
                $backslashCount = 0
            }
            [void]$sb.Append($ch)
        }
    }

    # Trailing backslashes are doubled so they do not escape the closing quote.
    if ($backslashCount -gt 0) {
        [void]$sb.Append('\', $backslashCount * 2)
    }

    [void]$sb.Append('"')
    return $sb.ToString()
}

function Join-Win32Args {
    param([string[]]$Arguments)
    if ($null -eq $Arguments -or $Arguments.Count -eq 0) { return '' }
    return (($Arguments | ForEach-Object { ConvertTo-Win32Arg $_ }) -join ' ')
}

# ============================================================================
# Shared WPF resources (brushes + dark control styles)
# Injected into the <Window.Resources> of the main window and of the preset editor
# dialog, so both can use {StaticResource ...} at load time.
# ============================================================================
$script:SharedResourcesXaml = @'
        <!-- Colour palette -->
        <SolidColorBrush x:Key="BgDeepBrush" Color="#111114"/>
        <SolidColorBrush x:Key="BgCardBrush" Color="#1A1A1F"/>
        <SolidColorBrush x:Key="BgInputBrush" Color="#0C0C0F"/>
        <SolidColorBrush x:Key="BorderBrushSubtle" Color="#2C2C34"/>
        <SolidColorBrush x:Key="AccentCyanBrush" Color="#8B7CFF"/>
        <SolidColorBrush x:Key="AccentCyanHoverBrush" Color="#A497FF"/>
        <SolidColorBrush x:Key="AccentCyanPressedBrush" Color="#7363F5"/>
        <SolidColorBrush x:Key="TextPrimaryBrush" Color="#F4F4F5"/>
        <SolidColorBrush x:Key="TextMutedBrush" Color="#A1A1AA"/>
        <SolidColorBrush x:Key="DangerRedBrush" Color="#DC2626"/>
        <SolidColorBrush x:Key="DangerRedHoverBrush" Color="#EF4444"/>
        <SolidColorBrush x:Key="DangerRedPressedBrush" Color="#B91C1C"/>

        <!-- Card container -->
        <Style x:Key="CardStyle" TargetType="Border">
            <Setter Property="Background" Value="{StaticResource BgCardBrush}"/>
            <Setter Property="BorderBrush" Value="{StaticResource BorderBrushSubtle}"/>
            <Setter Property="BorderThickness" Value="1"/>
            <Setter Property="CornerRadius" Value="14"/>
            <Setter Property="Padding" Value="16"/>
        </Style>

        <!-- Section header label -->
        <Style x:Key="SectionTitleStyle" TargetType="TextBlock">
            <Setter Property="FontSize" Value="11"/>
            <Setter Property="FontWeight" Value="Bold"/>
            <Setter Property="Foreground" Value="#8B7CFF"/>
            <Setter Property="VerticalAlignment" Value="Center"/>
        </Style>

        <!-- Status pill -->
        <Style x:Key="PillStyle" TargetType="Border">
            <Setter Property="Background" Value="#1A1A1F"/>
            <Setter Property="BorderBrush" Value="#2C2C34"/>
            <Setter Property="BorderThickness" Value="1"/>
            <Setter Property="CornerRadius" Value="14"/>
            <Setter Property="Padding" Value="12,5"/>
            <Setter Property="Margin" Value="0,0,8,0"/>
        </Style>

        <!-- Primary cyan action button -->
        <Style x:Key="PrimaryButtonStyle" TargetType="Button">
            <Setter Property="Background" Value="{StaticResource AccentCyanBrush}"/>
            <Setter Property="Foreground" Value="#FFFFFF"/>
            <Setter Property="FontWeight" Value="Bold"/>
            <Setter Property="FontSize" Value="13.5"/>
            <Setter Property="Padding" Value="20,10"/>
            <Setter Property="Cursor" Value="Hand"/>
            <Setter Property="BorderThickness" Value="0"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="Button">
                        <Border x:Name="Bd"
                                Background="{TemplateBinding Background}"
                                CornerRadius="10"
                                Padding="{TemplateBinding Padding}">
                            <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
                        </Border>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsMouseOver" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="{StaticResource AccentCyanHoverBrush}"/>
                            </Trigger>
                            <Trigger Property="IsPressed" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="{StaticResource AccentCyanPressedBrush}"/>
                            </Trigger>
                            <Trigger Property="IsEnabled" Value="False">
                                <Setter TargetName="Bd" Property="Background" Value="#2B2752"/>
                                <Setter Property="Foreground" Value="#71717A"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <!-- Emergency stop button (big unmistakable red, never disabled) -->
        <Style x:Key="EmergencyButtonStyle" TargetType="Button">
            <Setter Property="Background" Value="#DC2626"/>
            <Setter Property="Foreground" Value="#FFFFFF"/>
            <Setter Property="FontWeight" Value="ExtraBold"/>
            <Setter Property="FontSize" Value="13.5"/>
            <Setter Property="Padding" Value="18,8"/>
            <Setter Property="Cursor" Value="Hand"/>
            <Setter Property="BorderBrush" Value="#F87171"/>
            <Setter Property="BorderThickness" Value="1.5"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="Button">
                        <Border x:Name="Bd"
                                Background="{TemplateBinding Background}"
                                BorderBrush="{TemplateBinding BorderBrush}"
                                BorderThickness="{TemplateBinding BorderThickness}"
                                CornerRadius="10"
                                Padding="{TemplateBinding Padding}">
                            <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
                        </Border>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsMouseOver" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#EF4444"/>
                                <Setter TargetName="Bd" Property="BorderBrush" Value="#FCA5A5"/>
                            </Trigger>
                            <Trigger Property="IsPressed" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#991B1B"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <!-- Small red button (Stop Recording, Kill Stuck, Recycle Latest) -->
        <Style x:Key="DangerSmallButtonStyle" TargetType="Button">
            <Setter Property="Background" Value="#991B1C"/>
            <Setter Property="Foreground" Value="#FEE2E3"/>
            <Setter Property="FontWeight" Value="SemiBold"/>
            <Setter Property="FontSize" Value="12.5"/>
            <Setter Property="Padding" Value="14,8"/>
            <Setter Property="Cursor" Value="Hand"/>
            <Setter Property="BorderBrush" Value="#EF4444"/>
            <Setter Property="BorderThickness" Value="1"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="Button">
                        <Border x:Name="Bd"
                                Background="{TemplateBinding Background}"
                                BorderBrush="{TemplateBinding BorderBrush}"
                                BorderThickness="{TemplateBinding BorderThickness}"
                                CornerRadius="9"
                                Padding="{TemplateBinding Padding}">
                            <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
                        </Border>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsMouseOver" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#DC2627"/>
                                <Setter Property="Foreground" Value="#FFFFFF"/>
                            </Trigger>
                            <Trigger Property="IsPressed" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#7F1D1D"/>
                            </Trigger>
                            <Trigger Property="IsEnabled" Value="False">
                                <Setter TargetName="Bd" Property="Opacity" Value="0.4"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <!-- Start recording button (emerald accent) -->
        <Style x:Key="RecordStartButtonStyle" TargetType="Button">
            <Setter Property="Background" Value="#0F2E2A"/>
            <Setter Property="Foreground" Value="#34D399"/>
            <Setter Property="FontWeight" Value="SemiBold"/>
            <Setter Property="FontSize" Value="12.5"/>
            <Setter Property="Padding" Value="14,8"/>
            <Setter Property="Cursor" Value="Hand"/>
            <Setter Property="BorderBrush" Value="#10B981"/>
            <Setter Property="BorderThickness" Value="1"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="Button">
                        <Border x:Name="Bd"
                                Background="{TemplateBinding Background}"
                                BorderBrush="{TemplateBinding BorderBrush}"
                                BorderThickness="{TemplateBinding BorderThickness}"
                                CornerRadius="9"
                                Padding="{TemplateBinding Padding}">
                            <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
                        </Border>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsMouseOver" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#065F46"/>
                                <Setter Property="Foreground" Value="#ECFDF5"/>
                            </Trigger>
                            <Trigger Property="IsPressed" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#064E3B"/>
                            </Trigger>
                            <Trigger Property="IsEnabled" Value="False">
                                <Setter TargetName="Bd" Property="Opacity" Value="0.4"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <!-- Secondary slate button -->
        <Style x:Key="SecondaryButtonStyle" TargetType="Button">
            <Setter Property="Background" Value="#111114"/>
            <Setter Property="Foreground" Value="#E4E4E7"/>
            <Setter Property="FontWeight" Value="SemiBold"/>
            <Setter Property="FontSize" Value="12.5"/>
            <Setter Property="Padding" Value="13,8"/>
            <Setter Property="Cursor" Value="Hand"/>
            <Setter Property="BorderBrush" Value="#2C2C34"/>
            <Setter Property="BorderThickness" Value="1"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="Button">
                        <Border x:Name="Bd"
                                Background="{TemplateBinding Background}"
                                BorderBrush="{TemplateBinding BorderBrush}"
                                BorderThickness="{TemplateBinding BorderThickness}"
                                CornerRadius="9"
                                Padding="{TemplateBinding Padding}">
                            <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
                        </Border>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsMouseOver" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#26262D"/>
                                <Setter TargetName="Bd" Property="BorderBrush" Value="#8B7CFF"/>
                                <Setter Property="Foreground" Value="#FFFFFF"/>
                            </Trigger>
                            <Trigger Property="IsPressed" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#172334"/>
                            </Trigger>
                            <Trigger Property="IsEnabled" Value="False">
                                <Setter TargetName="Bd" Property="Opacity" Value="0.45"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <!-- Compact toolbar button -->
        <Style x:Key="GhostButtonStyle" TargetType="Button">
            <Setter Property="Background" Value="Transparent"/>
            <Setter Property="Foreground" Value="#A1A1AA"/>
            <Setter Property="FontSize" Value="12"/>
            <Setter Property="FontWeight" Value="SemiBold"/>
            <Setter Property="Padding" Value="10,4"/>
            <Setter Property="Cursor" Value="Hand"/>
            <Setter Property="BorderBrush" Value="#2C2C34"/>
            <Setter Property="BorderThickness" Value="1"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="Button">
                        <Border x:Name="Bd"
                                Background="{TemplateBinding Background}"
                                BorderBrush="{TemplateBinding BorderBrush}"
                                BorderThickness="{TemplateBinding BorderThickness}"
                                CornerRadius="6"
                                Padding="{TemplateBinding Padding}">
                            <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
                        </Border>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsMouseOver" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#26262D"/>
                                <Setter Property="Foreground" Value="#F4F4F5"/>
                                <Setter TargetName="Bd" Property="BorderBrush" Value="#52525B"/>
                            </Trigger>
                            <Trigger Property="IsPressed" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#111114"/>
                            </Trigger>
                            <Trigger Property="IsEnabled" Value="False">
                                <Setter TargetName="Bd" Property="Opacity" Value="0.4"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <!-- Quick preset chip -->
        <Style x:Key="PresetChipStyle" TargetType="Button">
            <Setter Property="Background" Value="#111114"/>
            <Setter Property="Foreground" Value="#D4D4D8"/>
            <Setter Property="BorderBrush" Value="#2C2C34"/>
            <Setter Property="BorderThickness" Value="1"/>
            <Setter Property="FontSize" Value="12"/>
            <Setter Property="FontWeight" Value="SemiBold"/>
            <Setter Property="Padding" Value="11,4"/>
            <Setter Property="Margin" Value="0,0,6,6"/>
            <Setter Property="Cursor" Value="Hand"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="Button">
                        <Border x:Name="Bd"
                                Background="{TemplateBinding Background}"
                                BorderBrush="{TemplateBinding BorderBrush}"
                                BorderThickness="{TemplateBinding BorderThickness}"
                                CornerRadius="13"
                                Padding="{TemplateBinding Padding}">
                            <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
                        </Border>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsMouseOver" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#12324A"/>
                                <Setter TargetName="Bd" Property="BorderBrush" Value="#8B7CFF"/>
                                <Setter Property="Foreground" Value="#FFFFFF"/>
                            </Trigger>
                            <Trigger Property="IsPressed" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#1F1B3D"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <!-- Segmented mode toggle -->
        <Style x:Key="SegmentedToggleStyle" TargetType="RadioButton">
            <Setter Property="Foreground" Value="#A1A1AA"/>
            <Setter Property="FontSize" Value="12.5"/>
            <Setter Property="FontWeight" Value="SemiBold"/>
            <Setter Property="Padding" Value="14,7"/>
            <Setter Property="Cursor" Value="Hand"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="RadioButton">
                        <Border x:Name="Bd" Background="Transparent" CornerRadius="6" Padding="{TemplateBinding Padding}">
                            <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
                        </Border>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsMouseOver" Value="True">
                                <Setter Property="Foreground" Value="#F4F4F5"/>
                            </Trigger>
                            <Trigger Property="IsChecked" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#8B7CFF"/>
                                <Setter Property="Foreground" Value="#FFFFFF"/>
                                <Setter Property="FontWeight" Value="Bold"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <!-- Dark checkbox -->
        <Style x:Key="ModernCheckBoxStyle" TargetType="CheckBox">
            <Setter Property="Foreground" Value="#E4E4E7"/>
            <Setter Property="FontSize" Value="13"/>
            <Setter Property="FontWeight" Value="Medium"/>
            <Setter Property="Cursor" Value="Hand"/>
            <Setter Property="VerticalContentAlignment" Value="Center"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="CheckBox">
                        <StackPanel Orientation="Horizontal" VerticalAlignment="Center" Background="Transparent">
                            <Border x:Name="Box"
                                    Width="18"
                                    Height="18"
                                    CornerRadius="4"
                                    Background="#111114"
                                    BorderBrush="#52525B"
                                    BorderThickness="1.5"
                                    VerticalAlignment="Center">
                                <Path x:Name="CheckMark"
                                      Data="M 3.5,8.5 L 7,12 L 13.5,4.5"
                                      Stroke="#FFFFFF"
                                      StrokeThickness="2.2"
                                      StrokeStartLineCap="Round"
                                      StrokeEndLineCap="Round"
                                      Visibility="Collapsed"/>
                            </Border>
                            <ContentPresenter Margin="8,0,0,0" VerticalAlignment="Center"/>
                        </StackPanel>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsChecked" Value="True">
                                <Setter TargetName="Box" Property="Background" Value="#8B7CFF"/>
                                <Setter TargetName="Box" Property="BorderBrush" Value="#8B7CFF"/>
                                <Setter TargetName="CheckMark" Property="Visibility" Value="Visible"/>
                            </Trigger>
                            <Trigger Property="IsMouseOver" Value="True">
                                <Setter TargetName="Box" Property="BorderBrush" Value="#8B7CFF"/>
                            </Trigger>
                            <Trigger Property="IsEnabled" Value="False">
                                <Setter Property="Opacity" Value="0.45"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <!-- Dark ComboBox (editable and non-editable) -->
        <ControlTemplate x:Key="DarkComboToggleTemplate" TargetType="ToggleButton">
            <Border x:Name="Bd" Background="#0C0C0F" BorderBrush="#2C2C34" BorderThickness="1" CornerRadius="9">
                <Grid>
                    <Grid.ColumnDefinitions>
                        <ColumnDefinition Width="*"/>
                        <ColumnDefinition Width="26"/>
                    </Grid.ColumnDefinitions>
                    <Path Grid.Column="1"
                          Data="M 0,0 L 4,4 L 8,0"
                          Stroke="#A1A1AA"
                          StrokeThickness="1.6"
                          HorizontalAlignment="Center"
                          VerticalAlignment="Center"/>
                </Grid>
            </Border>
            <ControlTemplate.Triggers>
                <Trigger Property="IsMouseOver" Value="True">
                    <Setter TargetName="Bd" Property="BorderBrush" Value="#8B7CFF"/>
                </Trigger>
                <Trigger Property="IsChecked" Value="True">
                    <Setter TargetName="Bd" Property="BorderBrush" Value="#8B7CFF"/>
                </Trigger>
            </ControlTemplate.Triggers>
        </ControlTemplate>

        <Style x:Key="DarkComboItemStyle" TargetType="ComboBoxItem">
            <Setter Property="Foreground" Value="#E4E4E7"/>
            <Setter Property="Padding" Value="10,6"/>
            <Setter Property="Cursor" Value="Hand"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="ComboBoxItem">
                        <Border x:Name="Bd" Background="Transparent" CornerRadius="6" Padding="{TemplateBinding Padding}" Margin="3,1">
                            <ContentPresenter/>
                        </Border>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsHighlighted" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#2B2752"/>
                            </Trigger>
                            <Trigger Property="IsSelected" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#1F1B3D"/>
                                <Setter Property="Foreground" Value="#8B7CFF"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <Style x:Key="DarkComboBoxStyle" TargetType="ComboBox">
            <Setter Property="Foreground" Value="#F4F4F5"/>
            <Setter Property="FontSize" Value="12.5"/>
            <Setter Property="Height" Value="32"/>
            <Setter Property="SnapsToDevicePixels" Value="True"/>
            <Setter Property="MaxDropDownHeight" Value="340"/>
            <Setter Property="ItemContainerStyle" Value="{StaticResource DarkComboItemStyle}"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="ComboBox">
                        <Grid>
                            <ToggleButton x:Name="ToggleButton"
                                          Template="{StaticResource DarkComboToggleTemplate}"
                                          Focusable="False"
                                          ClickMode="Press"
                                          IsChecked="{Binding IsDropDownOpen, Mode=TwoWay, RelativeSource={RelativeSource TemplatedParent}}"/>
                            <ContentPresenter x:Name="ContentSite"
                                              IsHitTestVisible="False"
                                              Content="{TemplateBinding SelectionBoxItem}"
                                              ContentTemplate="{TemplateBinding SelectionBoxItemTemplate}"
                                              ContentTemplateSelector="{TemplateBinding ItemTemplateSelector}"
                                              Margin="10,0,28,0"
                                              VerticalAlignment="Center"
                                              HorizontalAlignment="Left"/>
                            <TextBox x:Name="PART_EditableTextBox"
                                     Style="{x:Null}"
                                     Visibility="Hidden"
                                     IsReadOnly="{TemplateBinding IsReadOnly}"
                                     Background="Transparent"
                                     Foreground="#FAFAFA"
                                     CaretBrush="#8B7CFF"
                                     SelectionBrush="#6D5EF0"
                                     BorderThickness="0"
                                     FontSize="{TemplateBinding FontSize}"
                                     Margin="7,0,28,0"
                                     VerticalAlignment="Center"
                                     Focusable="True"/>
                            <Popup x:Name="PART_Popup"
                                   Placement="Bottom"
                                   IsOpen="{TemplateBinding IsDropDownOpen}"
                                   AllowsTransparency="True"
                                   Focusable="False"
                                   PopupAnimation="Fade">
                                <Border x:Name="DropDownBorder"
                                        Background="#16161B"
                                        BorderBrush="#8B7CFF"
                                        BorderThickness="1"
                                        CornerRadius="9"
                                        Margin="0,3,0,0"
                                        MinWidth="{Binding ActualWidth, RelativeSource={RelativeSource TemplatedParent}}"
                                        MaxHeight="{TemplateBinding MaxDropDownHeight}">
                                    <ScrollViewer SnapsToDevicePixels="True" Margin="0,3" VerticalScrollBarVisibility="Auto" HorizontalScrollBarVisibility="Disabled">
                                        <StackPanel IsItemsHost="True" KeyboardNavigation.DirectionalNavigation="Contained"/>
                                    </ScrollViewer>
                                </Border>
                            </Popup>
                        </Grid>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsEditable" Value="True">
                                <Setter TargetName="PART_EditableTextBox" Property="Visibility" Value="Visible"/>
                                <Setter TargetName="ContentSite" Property="Visibility" Value="Hidden"/>
                            </Trigger>
                            <Trigger Property="IsEnabled" Value="False">
                                <Setter Property="Opacity" Value="0.5"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <!-- Dark context menus (prompt history, preset chips) -->
        <Style x:Key="DarkContextMenuStyle" TargetType="ContextMenu">
            <Setter Property="Foreground" Value="#E4E4E7"/>
            <Setter Property="FontSize" Value="12.5"/>
            <Setter Property="HasDropShadow" Value="False"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="ContextMenu">
                        <Border Background="#16161B" BorderBrush="#8B7CFF" BorderThickness="1" CornerRadius="4" Padding="4">
                            <ScrollViewer VerticalScrollBarVisibility="Auto" MaxHeight="460">
                                <StackPanel IsItemsHost="True" KeyboardNavigation.DirectionalNavigation="Cycle"/>
                            </ScrollViewer>
                        </Border>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <Style x:Key="DarkMenuItemStyle" TargetType="MenuItem">
            <Setter Property="Foreground" Value="#E4E4E7"/>
            <Setter Property="Padding" Value="10,6"/>
            <Setter Property="Cursor" Value="Hand"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="MenuItem">
                        <Border x:Name="Bd" Background="Transparent" CornerRadius="4" Padding="{TemplateBinding Padding}" MaxWidth="620">
                            <ContentPresenter ContentSource="Header" RecognizesAccessKey="False"/>
                        </Border>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsHighlighted" Value="True">
                                <Setter TargetName="Bd" Property="Background" Value="#2B2752"/>
                                <Setter Property="Foreground" Value="#FFFFFF"/>
                            </Trigger>
                            <Trigger Property="IsEnabled" Value="False">
                                <Setter Property="Foreground" Value="#71717A"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <Style x:Key="DarkMenuSeparatorStyle" TargetType="Separator">
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="Separator">
                        <Border Height="1" Background="#2C2C34" Margin="6,4"/>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <!-- Implicit dark tooltip -->
        <Style TargetType="ToolTip">
            <Setter Property="Background" Value="#16161B"/>
            <Setter Property="Foreground" Value="#E4E4E7"/>
            <Setter Property="BorderBrush" Value="#2C2C34"/>
            <Setter Property="BorderThickness" Value="1"/>
            <Setter Property="Padding" Value="9,6"/>
            <Setter Property="FontSize" Value="12"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="ToolTip">
                        <Border Background="{TemplateBinding Background}"
                                BorderBrush="{TemplateBinding BorderBrush}"
                                BorderThickness="{TemplateBinding BorderThickness}"
                                CornerRadius="6"
                                Padding="{TemplateBinding Padding}"
                                MaxWidth="560">
                            <ContentPresenter>
                                <ContentPresenter.Resources>
                                    <Style TargetType="TextBlock">
                                        <Setter Property="TextWrapping" Value="Wrap"/>
                                    </Style>
                                </ContentPresenter.Resources>
                            </ContentPresenter>
                        </Border>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <!-- Implicit dark scroll bars -->
        <Style x:Key="DarkScrollPageButton" TargetType="RepeatButton">
            <Setter Property="Focusable" Value="False"/>
            <Setter Property="IsTabStop" Value="False"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="RepeatButton">
                        <Border Background="Transparent"/>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <Style x:Key="DarkScrollThumb" TargetType="Thumb">
            <Setter Property="Focusable" Value="False"/>
            <Setter Property="IsTabStop" Value="False"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="Thumb">
                        <Border x:Name="ThumbBd" Background="#2C2C34" CornerRadius="4" Margin="2"/>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsMouseOver" Value="True">
                                <Setter TargetName="ThumbBd" Property="Background" Value="#52525B"/>
                            </Trigger>
                            <Trigger Property="IsDragging" Value="True">
                                <Setter TargetName="ThumbBd" Property="Background" Value="#8B7CFF"/>
                            </Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>

        <Style TargetType="ScrollBar">
            <Setter Property="Background" Value="Transparent"/>
            <Setter Property="Width" Value="12"/>
            <Setter Property="MinWidth" Value="12"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="ScrollBar">
                        <Grid Background="{TemplateBinding Background}">
                            <Track x:Name="PART_Track" IsDirectionReversed="True" Focusable="False">
                                <Track.DecreaseRepeatButton>
                                    <RepeatButton Style="{StaticResource DarkScrollPageButton}" Command="{x:Static ScrollBar.PageUpCommand}"/>
                                </Track.DecreaseRepeatButton>
                                <Track.Thumb>
                                    <Thumb Style="{StaticResource DarkScrollThumb}"/>
                                </Track.Thumb>
                                <Track.IncreaseRepeatButton>
                                    <RepeatButton Style="{StaticResource DarkScrollPageButton}" Command="{x:Static ScrollBar.PageDownCommand}"/>
                                </Track.IncreaseRepeatButton>
                            </Track>
                        </Grid>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
            <Style.Triggers>
                <Trigger Property="Orientation" Value="Horizontal">
                    <Setter Property="Width" Value="Auto"/>
                    <Setter Property="MinWidth" Value="0"/>
                    <Setter Property="Height" Value="12"/>
                    <Setter Property="MinHeight" Value="12"/>
                    <Setter Property="Template">
                        <Setter.Value>
                            <ControlTemplate TargetType="ScrollBar">
                                <Grid Background="{TemplateBinding Background}">
                                    <Track x:Name="PART_Track" IsDirectionReversed="False" Focusable="False">
                                        <Track.DecreaseRepeatButton>
                                            <RepeatButton Style="{StaticResource DarkScrollPageButton}" Command="{x:Static ScrollBar.PageLeftCommand}"/>
                                        </Track.DecreaseRepeatButton>
                                        <Track.Thumb>
                                            <Thumb Style="{StaticResource DarkScrollThumb}"/>
                                        </Track.Thumb>
                                        <Track.IncreaseRepeatButton>
                                            <RepeatButton Style="{StaticResource DarkScrollPageButton}" Command="{x:Static ScrollBar.PageRightCommand}"/>
                                        </Track.IncreaseRepeatButton>
                                    </Track>
                                </Grid>
                            </ControlTemplate>
                        </Setter.Value>
                    </Setter>
                </Trigger>
            </Style.Triggers>
        </Style>
'@

# ============================================================================
# Main window XAML
# ============================================================================
$script:MainWindowXaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="DeskPilot AI &#x2014; Control Center"
        Width="1180"
        Height="900"
        MinWidth="1000"
        MinHeight="680"
        WindowStartupLocation="CenterScreen"
        Background="#111114"
        Foreground="#F4F4F5"
        FontFamily="Segoe UI Variable Text, Segoe UI"
        UseLayoutRounding="True"
        SnapsToDevicePixels="True">

    <Window.Resources>
<!--@SHARED_RESOURCES@-->
    </Window.Resources>

    <ScrollViewer x:Name="SvMain" VerticalScrollBarVisibility="Auto" HorizontalScrollBarVisibility="Disabled" Focusable="False">
    <Grid Margin="18,14,18,12">
        <Grid.RowDefinitions>
            <RowDefinition Height="Auto"/>
            <RowDefinition Height="Auto"/>
            <RowDefinition Height="Auto"/>
            <RowDefinition Height="Auto"/>
            <RowDefinition Height="Auto"/>
            <RowDefinition Height="Auto"/>
        </Grid.RowDefinitions>

        <!-- ============================================================ -->
        <!-- ROW 0: Header bar + live status pills                        -->
        <!-- ============================================================ -->
        <Grid Grid.Row="0" Margin="0,0,0,14">
            <Grid.ColumnDefinitions>
                <ColumnDefinition Width="*"/>
                <ColumnDefinition Width="Auto"/>
            </Grid.ColumnDefinitions>

            <StackPanel Grid.Column="0" Orientation="Horizontal" VerticalAlignment="Center">
                <Border Width="10" Height="28" CornerRadius="4" Background="#8B7CFF" Margin="0,0,12,0"/>
                <StackPanel VerticalAlignment="Center">
                    <StackPanel Orientation="Horizontal" VerticalAlignment="Center">
                        <TextBlock Text="DeskPilot AI" FontSize="22" FontWeight="Bold" Foreground="#FAFAFA"/>
                        <Border Background="#162A3E" BorderBrush="#8B7CFF" BorderThickness="1" CornerRadius="6"
                                Padding="7,2" Margin="10,2,0,0" VerticalAlignment="Center">
                            <TextBlock Text="v0.6.7" FontSize="11" FontWeight="Bold" Foreground="#8B7CFF"/>
                        </Border>
                    </StackPanel>
                    <TextBlock Text="Desktop Agent Control Center" FontSize="12" Foreground="#A1A1AA" Margin="0,1,0,0"/>
                </StackPanel>
            </StackPanel>

            <StackPanel Grid.Column="1" Orientation="Horizontal" VerticalAlignment="Center">
                <!-- API keys for every supported AI service -->
                <Button x:Name="BtnApiKeys" Content="API Keys" Style="{StaticResource GhostButtonStyle}"
                        Padding="12,5" Margin="0,0,8,0" VerticalAlignment="Center"
                        ToolTip="Add, replace or remove API keys for OpenRouter, OpenAI, Anthropic, Google, xAI, DeepSeek and Mistral."/>
                <!-- First-launch tutorial (reopen any time) -->
                <Button x:Name="BtnTour" Content="Tour" Style="{StaticResource GhostButtonStyle}"
                        Padding="12,5" Margin="0,0,8,0" VerticalAlignment="Center"
                        ToolTip="Show the quick tour of DeskPilot AI again."/>
                <!-- Light / dark theme toggle -->
                <Button x:Name="BtnThemeToggle" Content="Light mode" Style="{StaticResource GhostButtonStyle}"
                        Padding="12,5" Margin="0,0,10,0" VerticalAlignment="Center"
                        ToolTip="Switch between the dark and light themes. The window reloads in a couple of seconds."/>
                <!-- Health pill (click to re-run doctor) -->
                <Border x:Name="BdrHealthStatus" Style="{StaticResource PillStyle}" Cursor="Hand"
                        ToolTip="DeskPilot doctor health check. Click to run it again.">
                    <StackPanel Orientation="Horizontal" VerticalAlignment="Center">
                        <Ellipse x:Name="DotHealthStatus" Width="8" Height="8" Fill="#71717A" Margin="0,0,7,0"/>
                        <TextBlock x:Name="LblHealthStatus" Text="HEALTH: ..." FontSize="11.5" FontWeight="Bold" Foreground="#D4D4D8"/>
                    </StackPanel>
                </Border>

                <!-- Active model pill -->
                <Border x:Name="BdrModelStatus" Style="{StaticResource PillStyle}" MaxWidth="330"
                        ToolTip="Active brain provider and model read from the config file">
                    <StackPanel Orientation="Horizontal" VerticalAlignment="Center">
                        <Ellipse x:Name="DotModelStatus" Width="8" Height="8" Fill="#71717A" Margin="0,0,7,0"/>
                        <TextBlock x:Name="LblModelStatus" Text="MODEL: ..." FontSize="11.5" FontWeight="Bold"
                                   Foreground="#D4D4D8" TextTrimming="CharacterEllipsis"/>
                    </StackPanel>
                </Border>

                <!-- Task engine pill -->
                <Border x:Name="BdrTaskStatus" Style="{StaticResource PillStyle}">
                    <StackPanel Orientation="Horizontal" VerticalAlignment="Center">
                        <Ellipse x:Name="DotTaskStatus" Width="8" Height="8" Fill="#10B981" Margin="0,0,7,0"/>
                        <TextBlock x:Name="LblTaskStatus" Text="AGENT READY" FontSize="11.5" FontWeight="Bold" Foreground="#D4D4D8"/>
                    </StackPanel>
                </Border>

                <!-- Recording pill (click to force a poll) -->
                <Border x:Name="BdrRecStatus" Style="{StaticResource PillStyle}" Margin="0" Cursor="Hand"
                        ToolTip="Recording status (polled automatically every 4 s). Click to refresh now.">
                    <StackPanel Orientation="Horizontal" VerticalAlignment="Center">
                        <Ellipse x:Name="DotRecStatus" Width="9" Height="9" Fill="#71717A" Margin="0,0,7,0"/>
                        <TextBlock x:Name="LblRecStatus" Text="REC: IDLE" FontSize="11.5" FontWeight="Bold" Foreground="#D4D4D8"/>
                    </StackPanel>
                </Border>
            </StackPanel>
        </Grid>

        <!-- ============================================================ -->
        <!-- ROW 1: Provider / model switcher + quick config              -->
        <!-- ============================================================ -->
        <Grid Grid.Row="1" Margin="0,0,0,12">
            <Grid.ColumnDefinitions>
                <ColumnDefinition Width="*"/>
                <ColumnDefinition Width="12"/>
                <ColumnDefinition Width="Auto"/>
            </Grid.ColumnDefinitions>

            <Border Grid.Column="0" Style="{StaticResource CardStyle}" Padding="14,12">
                <StackPanel>
                    <Grid Margin="0,0,0,8">
                        <TextBlock Text="AI PROVIDER &amp; MODEL" Style="{StaticResource SectionTitleStyle}"/>
                        <TextBlock x:Name="LblModelSource" Text="" FontSize="11" Foreground="#71717A"
                                   HorizontalAlignment="Right" VerticalAlignment="Center"
                                   TextTrimming="CharacterEllipsis" Margin="170,0,0,0"/>
                    </Grid>
                    <Grid>
                        <Grid.ColumnDefinitions>
                            <ColumnDefinition Width="Auto"/>
                            <ColumnDefinition Width="*"/>
                            <ColumnDefinition Width="Auto"/>
                            <ColumnDefinition Width="Auto"/>
                        </Grid.ColumnDefinitions>
                        <ComboBox x:Name="CmbProvider" Grid.Column="0" Width="128" Margin="0,0,8,0"
                                  Style="{StaticResource DarkComboBoxStyle}"
                                  ToolTip="Provider for [routing].brain. Lists the [providers.*] sections found in config file."/>
                        <ComboBox x:Name="CmbModel" Grid.Column="1" Margin="0,0,8,0"
                                  IsEditable="True" IsTextSearchEnabled="False"
                                  Style="{StaticResource DarkComboBoxStyle}"
                                  ToolTip="Pick a preset or type any OpenRouter model slug (vendor/model). Enter applies."/>
                        <Button x:Name="BtnApplyModel" Grid.Column="2" Content="Apply Model"
                                Style="{StaticResource PrimaryButtonStyle}" FontSize="12.5" Padding="16,7" Margin="0,0,8,0"
                                ToolTip="Back up the config file, then update the provider model and [routing].brain"/>
                        <Button x:Name="BtnReloadConfig" Grid.Column="3" Content="&#x21BB;"
                                Style="{StaticResource SecondaryButtonStyle}" FontSize="14" Padding="11,4"
                                ToolTip="Reload the config file"/>
                    </Grid>
                    <Grid Margin="0,8,0,0">
                        <Grid.ColumnDefinitions>
                            <ColumnDefinition Width="Auto"/>
                            <ColumnDefinition Width="*"/>
                        </Grid.ColumnDefinitions>
                        <StackPanel Grid.Column="0" Orientation="Horizontal" VerticalAlignment="Center">
                            <TextBlock Text="Quick:" FontSize="11" Foreground="#71717A" VerticalAlignment="Center" Margin="0,0,6,0"/>
                            <Button x:Name="BtnQuickKimi" Content="Kimi K3.1 Pro" Style="{StaticResource GhostButtonStyle}"
                                    FontSize="11" Padding="8,3" Margin="0,0,5,0"
                                    ToolTip="Switch to OpenRouter moonshotai/kimi-k3.1-pro ($0.23/$8.99 per 1M tokens)"/>
                            <Button x:Name="BtnQuickDeepSeek" Content="DeepSeek Flash" Style="{StaticResource GhostButtonStyle}"
                                    FontSize="11" Padding="8,3" Margin="0,0,5,0"
                                    ToolTip="Switch to OpenRouter deepseek/deepseek-v4.1-flash-1214"/>
                            <Button x:Name="BtnQuickGemini" Content="Gemini 3.8 Flash" Style="{StaticResource GhostButtonStyle}"
                                    FontSize="11" Padding="8,3" Margin="0,0,8,0"
                                    ToolTip="Switch to OpenRouter google/gemini-3.8-flash"/>
                        </StackPanel>
                        <TextBlock x:Name="LblLastRunQuick" Grid.Column="1" Text="Last run: none yet" FontSize="11"
                                   Foreground="#A1A1AA" HorizontalAlignment="Right" VerticalAlignment="Center"
                                   TextTrimming="CharacterEllipsis" Margin="8,0,0,0"/>
                    </Grid>
                </StackPanel>
            </Border>

            <Border Grid.Column="2" Style="{StaticResource CardStyle}" Padding="14,12">
                <StackPanel>
                    <Grid Margin="0,0,0,8">
                        <TextBlock Text="QUICK CONFIG" Style="{StaticResource SectionTitleStyle}"/>
                        <TextBlock x:Name="LblQuickConfigState" Text="" FontSize="11" FontWeight="Bold" Foreground="#71717A"
                                   HorizontalAlignment="Right" VerticalAlignment="Center" Margin="110,0,0,0"/>
                    </Grid>
                    <StackPanel Orientation="Horizontal">
                        <TextBlock Text="Timeout" Foreground="#A1A1AA" FontSize="12.5" VerticalAlignment="Center" Margin="0,0,8,0"/>
                        <ComboBox x:Name="CmbTimeout" Width="84" IsEditable="True" IsTextSearchEnabled="False"
                                  Style="{StaticResource DarkComboBoxStyle}"
                                  ToolTip="model_timeout_secs in config file (seconds)"/>
                        <TextBlock Text="s" Foreground="#71717A" FontSize="12" VerticalAlignment="Center" Margin="5,0,14,0"/>
                        <CheckBox x:Name="ChkActionBlock" Content="Action Block" FontSize="12.5"
                                  Style="{StaticResource ModernCheckBoxStyle}" Margin="0,0,14,0"
                                  ToolTip="action_block_enabled in config file"/>
                        <Button x:Name="BtnSaveQuickConfig" Content="Save" IsEnabled="False"
                                Style="{StaticResource SecondaryButtonStyle}" Padding="14,6"
                                ToolTip="Save changed values to the config file (backup + atomic write)"/>
                    </StackPanel>
                </StackPanel>
            </Border>
        </Grid>

        <!-- ============================================================ -->
        <!-- ROW 2: Prompt, presets and run controls                      -->
        <!-- ============================================================ -->
        <Border Grid.Row="2" Style="{StaticResource CardStyle}" Margin="0,0,0,12" Padding="16,14">
            <Grid>
                <Grid.RowDefinitions>
                    <RowDefinition Height="Auto"/>
                    <RowDefinition Height="Auto"/>
                    <RowDefinition Height="Auto"/>
                    <RowDefinition Height="Auto"/>
                    <RowDefinition Height="Auto"/>
                </Grid.RowDefinitions>

                <Grid Grid.Row="0" Margin="0,0,0,8">
                    <StackPanel Orientation="Horizontal" VerticalAlignment="Center">
                        <TextBlock Text="TASK PROMPT" Style="{StaticResource SectionTitleStyle}"/>
                        <Button x:Name="BtnPromptHistory" Content="History &#x25BE;" Style="{StaticResource GhostButtonStyle}"
                                Margin="12,0,0,0"
                                ToolTip="Recall one of your last 20 prompts. Ctrl+Click an entry to run it immediately."/>
                        <Button x:Name="BtnRunHistory" Content="Run History" Style="{StaticResource GhostButtonStyle}"
                                Margin="8,0,0,0"
                                ToolTip="See past runs: your prompt, every step DeskPilot took, and the result. Load or re-run any of them."/>
                        <Button x:Name="BtnScoreboard" Content="Scoreboard" Style="{StaticResource GhostButtonStyle}"
                                Margin="8,0,0,0"
                                ToolTip="Which models have clicked best on this PC, how often they finished, and what they cost."/>
                        <CheckBox x:Name="ChkRecordReplay" Content="Record replays" IsChecked="True" VerticalAlignment="Center"
                                  Style="{StaticResource ModernCheckBoxStyle}" Margin="16,0,0,0"
                                  ToolTip="Saves a small screenshot about once a second while a task runs, so you can watch it back from Run History. Kept on this PC; only the newest 20 are kept."/>
                        <CheckBox x:Name="ChkSpeakReplies" Content="Speak replies" IsChecked="True" VerticalAlignment="Center"
                                  Style="{StaticResource ModernCheckBoxStyle}" Margin="12,0,0,0"
                                  ToolTip="After a typed or spoken task, read the answer aloud with Windows' built-in voice (works offline, about 30 seconds at most). Untick to silence it."/>
                    </StackPanel>
                    <TextBlock Text="Enter or Ctrl+Enter to Run  &#x2022;  Shift+Enter for New Line"
                               FontSize="11.5" Foreground="#71717A" HorizontalAlignment="Right" VerticalAlignment="Center"/>
                </Grid>

                <Border Grid.Row="1" Background="#0C0C0F" BorderBrush="#2C2C34" BorderThickness="1.2"
                        CornerRadius="10" Margin="0,0,0,10">
                    <Grid>
                        <TextBox x:Name="TxtPrompt"
                                 Background="Transparent"
                                 Foreground="#FAFAFA"
                                 CaretBrush="#8B7CFF"
                                 SelectionBrush="#6D5EF0"
                                 BorderThickness="0"
                                 FontSize="14"
                                 Padding="12,10"
                                 MinHeight="72"
                                 MaxHeight="150"
                                 AcceptsReturn="True"
                                 TextWrapping="Wrap"
                                 VerticalScrollBarVisibility="Auto"
                                 VerticalContentAlignment="Top"/>
                        <TextBlock x:Name="LblPromptPlaceholder"
                                   Text="Describe what you want DeskPilot AI to do..."
                                   Foreground="#52525B"
                                   FontSize="14"
                                   Padding="14,10"
                                   IsHitTestVisible="False"/>
                    </Grid>
                </Border>

                <Border x:Name="BdrRunProgress" Grid.Row="2" Background="#17151F" BorderBrush="#2E2A55" BorderThickness="1"
                        CornerRadius="10" Padding="12,8" Margin="0,0,0,10" Visibility="Collapsed">
                    <StackPanel>
                        <Grid>
                            <Grid.ColumnDefinitions>
                                <ColumnDefinition Width="Auto"/>
                                <ColumnDefinition Width="*"/>
                                <ColumnDefinition Width="Auto"/>
                            </Grid.ColumnDefinitions>
                            <TextBlock x:Name="LblRunHeading" Grid.Column="0" Text="NOW RUNNING" FontSize="10.5" FontWeight="Bold"
                                       Foreground="#8B7CFF" VerticalAlignment="Center" Margin="0,0,10,0"/>
                            <TextBlock x:Name="LblRunPrompt" Grid.Column="1" Text="" FontSize="13" Foreground="#FAFAFA"
                                       TextTrimming="CharacterEllipsis" VerticalAlignment="Center"/>
                            <TextBlock x:Name="LblRunMeta" Grid.Column="2" Text="" FontSize="11.5" Foreground="#A1A1AA"
                                       VerticalAlignment="Center" Margin="10,0,0,0"/>
                        </Grid>
                        <TextBlock x:Name="LblRunProgress" Text="" FontSize="12" Foreground="#D4D4D8"
                                   TextTrimming="CharacterEllipsis" Margin="0,3,0,0"/>
                        <ProgressBar x:Name="PrgRun" Height="2" Margin="0,5,0,0" IsIndeterminate="True"
                                     Background="#1A1A1F" Foreground="#8B7CFF" BorderThickness="0"/>
                    </StackPanel>
                </Border>

                <Grid Grid.Row="3" Margin="0,0,0,8">
                    <Grid.ColumnDefinitions>
                        <ColumnDefinition Width="Auto"/>
                        <ColumnDefinition Width="*"/>
                        <ColumnDefinition Width="Auto"/>
                    </Grid.ColumnDefinitions>
                    <TextBlock Grid.Column="0" Text="PRESETS" FontSize="10.5" FontWeight="Bold" Foreground="#71717A"
                               VerticalAlignment="Top" Margin="0,6,12,0"/>
                    <WrapPanel x:Name="PnlPresets" Grid.Column="1" Orientation="Horizontal"/>
                    <StackPanel Grid.Column="2" Orientation="Horizontal" VerticalAlignment="Top">
                        <Button x:Name="BtnAddPreset" Content="+ Save Prompt" Style="{StaticResource GhostButtonStyle}"
                                Margin="8,0,6,0" ToolTip="Save the current prompt as a new preset chip"/>
                        <Button x:Name="BtnEditPresets" Content="Edit Presets" Style="{StaticResource GhostButtonStyle}"
                                ToolTip="Rename, reorder or delete preset chips"/>
                    </StackPanel>
                </Grid>

                <Grid Grid.Row="4">
                    <Grid.ColumnDefinitions>
                        <ColumnDefinition Width="*"/>
                        <ColumnDefinition Width="Auto"/>
                    </Grid.ColumnDefinitions>

                    <StackPanel Grid.Column="0" Orientation="Horizontal" VerticalAlignment="Center">
                        <Border Background="#111114" BorderBrush="#2C2C34" BorderThickness="1" CornerRadius="10"
                                Padding="3" Margin="0,0,18,0">
                            <StackPanel Orientation="Horizontal">
                                <RadioButton x:Name="RdoTextOnly" Content="Text Only" GroupName="RunMode" IsChecked="True"
                                             Style="{StaticResource SegmentedToggleStyle}" ToolTip="Passes --text-only (default)"/>
                                <RadioButton x:Name="RdoVoiceMode" Content="Voice Mode" GroupName="RunMode" IsChecked="False"
                                             Style="{StaticResource SegmentedToggleStyle}" ToolTip="Omits --text-only for interactive voice mode"/>
                            </StackPanel>
                        </Border>
                        <CheckBox x:Name="ChkShowHud" Content="Show HUD Pill" IsChecked="True"
                                  Style="{StaticResource ModernCheckBoxStyle}" ToolTip="When unchecked, passes --headless"/>
                        <Border x:Name="BdrMicLevel" Visibility="Collapsed" Background="#111114" BorderBrush="#2C2C34" BorderThickness="1"
                                CornerRadius="10" Padding="10,4" Margin="18,0,0,0" VerticalAlignment="Center"
                                ToolTip="Live microphone level while a Voice Mode run is listening. Nothing is recorded.">
                            <StackPanel Orientation="Horizontal">
                                <TextBlock Text="MIC" Foreground="#8B7CFF" FontSize="10.5" FontWeight="SemiBold" VerticalAlignment="Center" Margin="0,0,8,0"/>
                                <Canvas x:Name="CnvMicLevel" Width="158" Height="24" ClipToBounds="True"/>
                            </StackPanel>
                        </Border>
                    </StackPanel>

                    <StackPanel Grid.Column="1" Orientation="Horizontal" VerticalAlignment="Center">
                        <Button x:Name="BtnResume" Content="&#x25B6;&#x25B6;  Resume" Style="{StaticResource PrimaryButtonStyle}" Margin="0,0,10,0"
                                Visibility="Collapsed" ToolTip="The engine reported a pause. Tells the same session to carry on with its task."/>
                        <Button x:Name="BtnRunTask" Content="&#x25B6;  Run Task" Style="{StaticResource PrimaryButtonStyle}" Margin="0,0,10,0"/>
                        <Button x:Name="BtnEmergencyStop" Style="{StaticResource EmergencyButtonStyle}"
                                ToolTip="Immediately kills the active run and every DeskPilot engine process. Works globally through the hotkey shown.">
                            <StackPanel Orientation="Horizontal">
                                <TextBlock Text="&#x25A0;  EMERGENCY STOP" VerticalAlignment="Center"/>
                                <Border Background="#7F1D1D" BorderBrush="#FCA5A5" BorderThickness="1" CornerRadius="4"
                                        Padding="6,1" Margin="10,0,0,0" VerticalAlignment="Center">
                                    <TextBlock x:Name="LblEmergencyHotkey" Text="Ctrl+Alt+Shift+Esc" FontSize="11"
                                               FontWeight="SemiBold" Foreground="#FEE2E2"/>
                                </Border>
                            </StackPanel>
                        </Button>
                    </StackPanel>
                </Grid>
            </Grid>
        </Border>

        <!-- ============================================================ -->
        <!-- ROW 3: Screen recording + utilities                          -->
        <!-- ============================================================ -->
        <Grid Grid.Row="3" Margin="0,0,0,12">
            <Grid.ColumnDefinitions>
                <ColumnDefinition Width="*"/>
                <ColumnDefinition Width="12"/>
                <ColumnDefinition Width="*"/>
            </Grid.ColumnDefinitions>

            <Border Grid.Column="0" Style="{StaticResource CardStyle}" Padding="14,12">
                <StackPanel>
                    <Grid Margin="0,0,0,9">
                        <TextBlock Text="SCREEN RECORDING" Style="{StaticResource SectionTitleStyle}"/>
                        <TextBlock x:Name="LblRecInlineState" Text="IDLE" FontSize="11" FontWeight="Bold" Foreground="#A1A1AA"
                                   HorizontalAlignment="Right" VerticalAlignment="Center"/>
                    </Grid>
                    <WrapPanel Orientation="Horizontal">
                        <Button x:Name="BtnRecStart" Content="&#x25CF;  Start Recording" Style="{StaticResource RecordStartButtonStyle}" Margin="0,0,8,6"/>
                        <Button x:Name="BtnRecStop" Content="&#x25A0;  Stop Recording" Style="{StaticResource DangerSmallButtonStyle}" Margin="0,0,8,6"/>
                        <Button x:Name="BtnOpenRecordings" Content="Recordings Folder" Style="{StaticResource SecondaryButtonStyle}" Margin="0,0,0,6"
                                ToolTip="Open the recordings folder (the latest file is pre-selected)"/>
                    </WrapPanel>
                    <Border Background="#0C0C0F" BorderBrush="#26262D" BorderThickness="1" CornerRadius="9" Padding="10,6" Margin="0,2,0,0">
                        <Grid>
                            <Grid.ColumnDefinitions>
                                <ColumnDefinition Width="*"/>
                                <ColumnDefinition Width="Auto"/>
                            </Grid.ColumnDefinitions>
                            <StackPanel Grid.Column="0" VerticalAlignment="Center" Margin="0,0,10,0">
                                <TextBlock Text="LATEST RECORDING" FontSize="10" FontWeight="Bold" Foreground="#71717A"/>
                                <TextBlock x:Name="LblLatestRecording" Text="Scanning..." FontSize="12" Foreground="#D4D4D8"
                                           TextTrimming="CharacterEllipsis" Margin="0,2,0,0"/>
                            </StackPanel>
                            <StackPanel Grid.Column="1" Orientation="Horizontal" VerticalAlignment="Center">
                                <Button x:Name="BtnOpenLatest" Content="Open Latest" Style="{StaticResource GhostButtonStyle}"
                                        Margin="0,0,6,0" IsEnabled="False" ToolTip="Open the newest recording with its default app"/>
                                <Button x:Name="BtnRecycleLatest" Content="Recycle Latest" Style="{StaticResource GhostButtonStyle}"
                                        IsEnabled="False" ToolTip="Send the newest recording to the Windows Recycle Bin (never a permanent delete)"/>
                            </StackPanel>
                        </Grid>
                    </Border>
                </StackPanel>
            </Border>

            <Border Grid.Column="2" Style="{StaticResource CardStyle}" Padding="14,12">
                <StackPanel>
                    <TextBlock Text="UTILITIES &amp; DIAGNOSTICS" Style="{StaticResource SectionTitleStyle}" Margin="0,0,0,9"/>
                    <WrapPanel Orientation="Horizontal">
                        <Button x:Name="BtnDoctor" Content="Doctor Check" Style="{StaticResource SecondaryButtonStyle}" Margin="0,0,8,8"
                                ToolTip="Runs DeskPilot doctor and streams the output"/>
                        <Button x:Name="BtnUsage" Content="Usage / Cost" Style="{StaticResource SecondaryButtonStyle}" Margin="0,0,8,8"
                                ToolTip="Runs DeskPilot usage"/>
                        <Button x:Name="BtnHistory" Content="Agent History" Style="{StaticResource SecondaryButtonStyle}" Margin="0,0,8,8"
                                ToolTip="Runs DeskPilot history"/>
                        <Button x:Name="BtnOpenConfig" Content="Open Config" Style="{StaticResource SecondaryButtonStyle}" Margin="0,0,8,8"
                                ToolTip="Open the config file in Notepad (the GUI reloads it automatically after you save)"/>
                        <Button x:Name="BtnOpenTui" Content="Terminal UI" Style="{StaticResource SecondaryButtonStyle}" Margin="0,0,8,8"
                                ToolTip="Runs DeskPilot ui in a new PowerShell window"/>
                        <Button x:Name="BtnKillStuck" Content="Kill Stuck DeskPilot AI" Style="{StaticResource DangerSmallButtonStyle}" Margin="0,0,8,8"
                                ToolTip="Find DeskPilot engine processes the GUI does not manage and terminate them after confirmation"/>
                    </WrapPanel>
                </StackPanel>
            </Border>
        </Grid>

        <!-- ============================================================ -->
        <!-- ROW 4: Live output console                                   -->
        <!-- ============================================================ -->
        <Border Grid.Row="4" Style="{StaticResource CardStyle}" Padding="14,12">
            <Grid>
                <Grid.RowDefinitions>
                    <RowDefinition Height="Auto"/>
                    <RowDefinition Height="*"/>
                </Grid.RowDefinitions>

                <Grid Grid.Row="0" Margin="0,0,0,8">
                    <StackPanel Orientation="Horizontal" VerticalAlignment="Center">
                        <TextBlock Text="LIVE OUTPUT CONSOLE" Style="{StaticResource SectionTitleStyle}"/>
                        <TextBlock x:Name="LblConsoleMeta" Text="" FontSize="11.5" Foreground="#71717A" Margin="12,0,0,0" VerticalAlignment="Center"/>
                    </StackPanel>
                    <StackPanel Orientation="Horizontal" HorizontalAlignment="Right" VerticalAlignment="Center">
                        <CheckBox x:Name="ChkAutoScroll" Content="Auto-scroll" IsChecked="True"
                                  Style="{StaticResource ModernCheckBoxStyle}" FontSize="12" Margin="0,0,12,0"/>
                        <Button x:Name="BtnCopyLog" Content="Copy Log" Style="{StaticResource GhostButtonStyle}" Margin="0,0,8,0"/>
                        <Button x:Name="BtnSaveLog" Content="Save Log..." Style="{StaticResource GhostButtonStyle}" Margin="0,0,8,0"/>
                        <Button x:Name="BtnClearLog" Content="Clear Log" Style="{StaticResource GhostButtonStyle}"/>
                    </StackPanel>
                </Grid>

                <Border Grid.Row="1" Background="#0C0C0F" BorderBrush="#26262D" BorderThickness="1" CornerRadius="10" Height="520">
                    <RichTextBox x:Name="RtbConsole"
                                 Background="Transparent"
                                 Foreground="#E4E4E7"
                                 BorderThickness="0"
                                 IsReadOnly="True"
                                 IsDocumentEnabled="False"
                                 FontFamily="Cascadia Mono, Consolas, Courier New"
                                 FontSize="12.5"
                                 VerticalScrollBarVisibility="Auto"
                                 HorizontalScrollBarVisibility="Disabled"
                                 Padding="6"/>
                </Border>
            </Grid>
        </Border>

        <!-- ============================================================ -->
        <!-- ROW 5: Footer status bar                                     -->
        <!-- ============================================================ -->
        <Grid Grid.Row="5" Margin="2,10,2,0">
            <Grid.ColumnDefinitions>
                <ColumnDefinition Width="*"/>
                <ColumnDefinition Width="Auto"/>
            </Grid.ColumnDefinitions>
            <TextBlock x:Name="LblFooterLeft" Grid.Column="0" FontSize="11.5" Foreground="#71717A" TextTrimming="CharacterEllipsis"/>
            <TextBlock x:Name="LblFooterRight" Grid.Column="1" FontSize="11.5" Foreground="#71717A" Margin="16,0,0,0"/>
        </Grid>
    </Grid>
    </ScrollViewer>
</Window>
'@

# ============================================================================
# DeskPilot pill: small always-on-top status bar (status, Stop; in Voice Mode mic bars + Mute)
# ============================================================================
$script:PillXaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="DeskPilot AI Pill"
        WindowStyle="None" AllowsTransparency="True" Background="Transparent"
        Topmost="True" ShowInTaskbar="False" ShowActivated="False" ResizeMode="NoResize"
        SizeToContent="WidthAndHeight" FontFamily="Segoe UI Variable Text, Segoe UI">
    <Window.Resources>
<!--@SHARED_RESOURCES@-->
        <Style x:Key="PillIconButton" TargetType="Button">
            <Setter Property="Foreground" Value="#D4D4D8"/>
            <Setter Property="Cursor" Value="Hand"/>
            <Setter Property="Focusable" Value="False"/>
            <Setter Property="Template">
                <Setter.Value>
                    <ControlTemplate TargetType="Button">
                        <Border x:Name="Bd" Width="24" Height="24" CornerRadius="12" Background="Transparent">
                            <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
                        </Border>
                        <ControlTemplate.Triggers>
                            <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="Bd" Property="Background" Value="#2EFFFFFF"/></Trigger>
                            <Trigger Property="IsPressed" Value="True"><Setter TargetName="Bd" Property="Background" Value="#44FFFFFF"/></Trigger>
                        </ControlTemplate.Triggers>
                    </ControlTemplate>
                </Setter.Value>
            </Setter>
        </Style>
    </Window.Resources>
    <Border x:Name="BdrPill" Background="#F2141418" BorderBrush="#3A3460" BorderThickness="1" CornerRadius="16" Padding="10,3,4,3"
            ToolTip="DeskPilot AI. Drag to move.">
        <StackPanel Orientation="Horizontal" VerticalAlignment="Center">
            <Ellipse x:Name="ElpPillDot" Width="8" Height="8" Fill="#34D399" Margin="0,0,7,0" VerticalAlignment="Center"/>
            <TextBlock x:Name="TxtPillStatus" Text="Ready" Foreground="#E4E4E7" FontSize="12" MaxWidth="220"
                       TextTrimming="CharacterEllipsis" VerticalAlignment="Center" Margin="0,0,4,0"/>
            <Grid x:Name="GrdPillPrompt" Width="250" Visibility="Collapsed" VerticalAlignment="Center" Margin="0,0,2,0">
                <TextBox x:Name="TxtPillPrompt" Background="#0C0C0F" Foreground="#F4F4F5" BorderBrush="#2C2C34" BorderThickness="1"
                         CaretBrush="#F4F4F5" FontSize="12" Padding="5,2" Height="24" VerticalContentAlignment="Center"
                         ToolTip="Type a task and press Enter. Escape clears or closes the box."/>
                <TextBlock x:Name="TxtPillHint" Text="Type a task, press Enter" Foreground="#71717A" FontSize="12"
                           Margin="8,0,6,0" VerticalAlignment="Center" IsHitTestVisible="False" TextTrimming="CharacterEllipsis"/>
            </Grid>
            <Button x:Name="BtnPillRun" Style="{StaticResource PillIconButton}" Visibility="Collapsed" ToolTip="Run this task">
                <TextBlock FontFamily="Segoe MDL2 Assets" Text="&#xE724;" FontSize="12"/>
            </Button>
            <Canvas x:Name="CnvPillMic" Width="47" Height="16" ClipToBounds="True" VerticalAlignment="Center" Margin="4,0,4,0" Visibility="Collapsed"/>
            <Button x:Name="BtnPillEdit" Style="{StaticResource PillIconButton}" ToolTip="Type a task">
                <TextBlock FontFamily="Segoe MDL2 Assets" Text="&#xE70F;" FontSize="12"/>
            </Button>
            <Button x:Name="BtnPillSpeak" Style="{StaticResource PillIconButton}" Visibility="Collapsed" ToolTip="Speak a task (voice hotkey: Ctrl+Alt+Space)">
                <TextBlock FontFamily="Segoe MDL2 Assets" Text="&#xE720;" FontSize="12"/>
            </Button>
            <Border x:Name="BdrPillMuted" Background="#3B2B0A" BorderBrush="#FBBF24" BorderThickness="1" CornerRadius="8"
                    Padding="5,1" Margin="2,0,3,0" VerticalAlignment="Center" Visibility="Collapsed"
                    ToolTip="Microphone is muted. Click the mute icon to unmute.">
                <TextBlock Text="MUTED" Foreground="#FDE68A" FontSize="9.5" FontWeight="Bold"/>
            </Border>
            <Button x:Name="BtnPillMute" Style="{StaticResource PillIconButton}" Visibility="Collapsed" ToolTip="Mute the microphone">
                <Grid Width="18" Height="18">
                    <TextBlock x:Name="TxtPillMuteIcon" FontFamily="Segoe MDL2 Assets" Text="&#xE720;" FontSize="12" HorizontalAlignment="Center" VerticalAlignment="Center"/>
                    <Path x:Name="PthPillMuted" Data="M 9,1 A 8,8 0 1 1 8.99,1 Z M 3.3,3.3 L 14.7,14.7" Stroke="#FBBF24" StrokeThickness="1.6" Visibility="Collapsed"/>
                </Grid>
            </Button>
            <Button x:Name="BtnPillMode" Style="{StaticResource PillIconButton}" ToolTip="Switch to Voice Mode">
                <TextBlock x:Name="TxtPillModeIcon" FontFamily="Segoe MDL2 Assets" Text="&#xE720;" FontSize="12"/>
            </Button>
            <Button x:Name="BtnPillStop" Style="{StaticResource PillIconButton}" Foreground="#F87171" Visibility="Collapsed"
                    ToolTip="Emergency Stop: ends the run now">
                <TextBlock FontFamily="Segoe MDL2 Assets" Text="&#xE71A;" FontSize="12"/>
            </Button>
        </StackPanel>
    </Border>
</Window>
'@

# ============================================================================
# Preset editor dialog XAML
# ============================================================================
$script:PresetDialogXaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="Edit Quick Presets"
        Width="700"
        Height="480"
        MinWidth="520"
        MinHeight="360"
        WindowStartupLocation="CenterOwner"
        Background="#111114"
        Foreground="#F4F4F5"
        FontFamily="Segoe UI Variable Text, Segoe UI"
        ShowInTaskbar="False"
        ResizeMode="CanResizeWithGrip"
        UseLayoutRounding="True">

    <Window.Resources>
<!--@SHARED_RESOURCES@-->
    </Window.Resources>

    <Grid Margin="16">
        <Grid.RowDefinitions>
            <RowDefinition Height="Auto"/>
            <RowDefinition Height="Auto"/>
            <RowDefinition Height="*"/>
            <RowDefinition Height="Auto"/>
        </Grid.RowDefinitions>

        <TextBlock Grid.Row="0" Text="QUICK PRESETS" Style="{StaticResource SectionTitleStyle}" Margin="0,0,0,6"/>
        <TextBlock Grid.Row="1" TextWrapping="Wrap" Foreground="#A1A1AA" FontSize="12" Margin="0,0,0,10"
                   Text="One preset per line, written as:  Label | Prompt text.  Lines starting with # are ignored. The order here is the chip order (24 at most)."/>

        <Border Grid.Row="2" Background="#0C0C0F" BorderBrush="#2C2C34" BorderThickness="1" CornerRadius="10">
            <TextBox x:Name="TxtPresetEditor"
                     Background="Transparent"
                     Foreground="#FAFAFA"
                     CaretBrush="#8B7CFF"
                     SelectionBrush="#6D5EF0"
                     BorderThickness="0"
                     FontFamily="Cascadia Mono, Consolas, Courier New"
                     FontSize="12.5"
                     Padding="10,8"
                     AcceptsReturn="True"
                     TextWrapping="NoWrap"
                     VerticalScrollBarVisibility="Auto"
                     HorizontalScrollBarVisibility="Auto"/>
        </Border>

        <Grid Grid.Row="3" Margin="0,12,0,0">
            <Grid.ColumnDefinitions>
                <ColumnDefinition Width="Auto"/>
                <ColumnDefinition Width="*"/>
                <ColumnDefinition Width="Auto"/>
            </Grid.ColumnDefinitions>
            <Button x:Name="BtnPresetDefaults" Grid.Column="0" Content="Restore Defaults" Style="{StaticResource GhostButtonStyle}"/>
            <TextBlock x:Name="LblPresetStatus" Grid.Column="1" Foreground="#FBBF24" FontSize="12"
                       VerticalAlignment="Center" Margin="12,0" TextTrimming="CharacterEllipsis"/>
            <StackPanel Grid.Column="2" Orientation="Horizontal">
                <Button x:Name="BtnPresetCancel" Content="Cancel" Style="{StaticResource SecondaryButtonStyle}" Margin="0,0,8,0" IsCancel="True"/>
                <Button x:Name="BtnPresetSave" Content="Save Presets" Style="{StaticResource PrimaryButtonStyle}" FontSize="12.5" Padding="16,7"/>
            </StackPanel>
        </Grid>
    </Grid>
</Window>
'@

# ============================================================================
# Load window & bind controls
# ============================================================================
function New-XamlWindow {
    param([Parameter(Mandatory = $true)][string]$Xaml)

    $text = Convert-ThemeText ($Xaml.Replace('<!--@SHARED_RESOURCES@-->', $script:SharedResourcesXaml))
    [xml]$doc = $text
    $reader = New-Object System.Xml.XmlNodeReader $doc
    try {
        return [System.Windows.Markup.XamlReader]::Load($reader)
    }
    finally {
        $reader.Close()
    }
}

function Get-UiElement {
    param(
        [Parameter(Mandatory = $true)]$Root,
        [Parameter(Mandatory = $true)][string]$Name
    )
    $element = $Root.FindName($Name)
    if ($null -eq $element) { throw "XAML element '$Name' was not found." }
    return $element
}

$window = New-XamlWindow -Xaml $script:MainWindowXaml
$window.Title = $script:AppTitle

# Dark standard title bar (Windows 10 20H1+ / Windows 11). The title bar stays the normal Windows
# one with its minimize/maximize/close buttons; only its colours follow the dark theme.
if (-not ('DeskPilotDarkTitleBar' -as [type])) {
    try {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DeskPilotDarkTitleBar {
    [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);
    public static void Apply(IntPtr hwnd, bool dark) {
        int on = dark ? 1 : 0;
        if (DwmSetWindowAttribute(hwnd, 20, ref on, 4) != 0) DwmSetWindowAttribute(hwnd, 19, ref on, 4);
        int caption = dark ? 0x00141111 : 0x00F8F6F5;   // COLORREF (BGR): #111114 dark, #F5F6F8 light
        DwmSetWindowAttribute(hwnd, 35, ref caption, 4);
    }
}
'@ -ErrorAction Stop
    }
    catch { Write-Verbose 'Dark title bar unavailable.' }
}
function Set-DarkTitleBar {
    param([System.Windows.Window]$Target)
    if (-not ('DeskPilotDarkTitleBar' -as [type])) { return }
    $Target.Add_SourceInitialized({
            param($s, $e)
            try { [DeskPilotDarkTitleBar]::Apply((New-Object System.Windows.Interop.WindowInteropHelper $s).Handle, ($script:Theme -ne 'light')) } catch { Write-Verbose 'Dark title bar failed.' }
        })
}
Set-DarkTitleBar -Target $window

# Custom window icon (if present)
foreach ($iconCandidate in @($script:DeskDiveIcon, $script:DeskDiveIconFallback)) {
    if ([string]::IsNullOrEmpty($iconCandidate)) { continue }
    if (-not (Test-Path -LiteralPath $iconCandidate)) { continue }
    try {
        $iconUri = New-Object System.Uri($iconCandidate, [System.UriKind]::Absolute)
        $window.Icon = [System.Windows.Media.Imaging.BitmapFrame]::Create($iconUri)
        break
    }
    catch {
        Write-Verbose 'Icon could not be decoded; trying the next icon or the default window icon.'
    }
}

# Header pills
$bdrHealthStatus      = Get-UiElement $window 'BdrHealthStatus'
$dotHealthStatus      = Get-UiElement $window 'DotHealthStatus'
$lblHealthStatus      = Get-UiElement $window 'LblHealthStatus'
$bdrModelStatus       = Get-UiElement $window 'BdrModelStatus'
$dotModelStatus       = Get-UiElement $window 'DotModelStatus'
$lblModelStatus       = Get-UiElement $window 'LblModelStatus'
$bdrTaskStatus        = Get-UiElement $window 'BdrTaskStatus'
$dotTaskStatus        = Get-UiElement $window 'DotTaskStatus'
$lblTaskStatus        = Get-UiElement $window 'LblTaskStatus'
$bdrRecStatus         = Get-UiElement $window 'BdrRecStatus'
$dotRecStatus         = Get-UiElement $window 'DotRecStatus'
$lblRecStatus         = Get-UiElement $window 'LblRecStatus'

# Provider / model switcher + quick config
$lblModelSource       = Get-UiElement $window 'LblModelSource'
$cmbProvider          = Get-UiElement $window 'CmbProvider'
$cmbModel             = Get-UiElement $window 'CmbModel'
$btnApplyModel        = Get-UiElement $window 'BtnApplyModel'
$btnReloadConfig      = Get-UiElement $window 'BtnReloadConfig'
$btnQuickKimi         = Get-UiElement $window 'BtnQuickKimi'
$btnQuickDeepSeek     = Get-UiElement $window 'BtnQuickDeepSeek'
$btnQuickGemini       = Get-UiElement $window 'BtnQuickGemini'
$lblLastRunQuick      = Get-UiElement $window 'LblLastRunQuick'
$lblQuickConfigState  = Get-UiElement $window 'LblQuickConfigState'
$cmbTimeout           = Get-UiElement $window 'CmbTimeout'
$chkActionBlock       = Get-UiElement $window 'ChkActionBlock'
$btnSaveQuickConfig   = Get-UiElement $window 'BtnSaveQuickConfig'

# Prompt card
$btnPromptHistory     = Get-UiElement $window 'BtnPromptHistory'
$btnRunHistory        = Get-UiElement $window 'BtnRunHistory'
$btnThemeToggle       = Get-UiElement $window 'BtnThemeToggle'
$btnTour              = Get-UiElement $window 'BtnTour'
$btnApiKeys           = Get-UiElement $window 'BtnApiKeys'
if ($script:Theme -eq 'light') { $btnThemeToggle.Content = 'Dark mode' } else { $btnThemeToggle.Content = 'Light mode' }
$bdrRunProgress       = Get-UiElement $window 'BdrRunProgress'
$lblRunHeading        = Get-UiElement $window 'LblRunHeading'
$lblRunMeta           = Get-UiElement $window 'LblRunMeta'
$lblRunPrompt         = Get-UiElement $window 'LblRunPrompt'
$lblRunProgress       = Get-UiElement $window 'LblRunProgress'
$prgRun               = Get-UiElement $window 'PrgRun'
$txtPrompt            = Get-UiElement $window 'TxtPrompt'
$lblPromptPlaceholder = Get-UiElement $window 'LblPromptPlaceholder'
$pnlPresets           = Get-UiElement $window 'PnlPresets'
$btnAddPreset         = Get-UiElement $window 'BtnAddPreset'
$btnEditPresets       = Get-UiElement $window 'BtnEditPresets'
$rdoTextOnly          = Get-UiElement $window 'RdoTextOnly'
$rdoVoiceMode         = Get-UiElement $window 'RdoVoiceMode'
$bdrMicLevel          = Get-UiElement $window 'BdrMicLevel'
$cnvMicLevel          = Get-UiElement $window 'CnvMicLevel'
$chkShowHud           = Get-UiElement $window 'ChkShowHud'
$chkSpeakReplies      = Get-UiElement $window 'ChkSpeakReplies'
$chkRecordReplay      = Get-UiElement $window 'ChkRecordReplay'
$btnScoreboard        = Get-UiElement $window 'BtnScoreboard'
$btnRunTask           = Get-UiElement $window 'BtnRunTask'
$btnResume            = Get-UiElement $window 'BtnResume'
$btnEmergencyStop     = Get-UiElement $window 'BtnEmergencyStop'
$lblEmergencyHotkey   = Get-UiElement $window 'LblEmergencyHotkey'

# Recording card
$lblRecInlineState    = Get-UiElement $window 'LblRecInlineState'
$btnRecStart          = Get-UiElement $window 'BtnRecStart'
$btnRecStop           = Get-UiElement $window 'BtnRecStop'
$btnOpenRecordings    = Get-UiElement $window 'BtnOpenRecordings'
$lblLatestRecording   = Get-UiElement $window 'LblLatestRecording'
$btnOpenLatest        = Get-UiElement $window 'BtnOpenLatest'
$btnRecycleLatest     = Get-UiElement $window 'BtnRecycleLatest'

# Utilities card
$btnDoctor            = Get-UiElement $window 'BtnDoctor'
$btnUsage             = Get-UiElement $window 'BtnUsage'
$btnHistory           = Get-UiElement $window 'BtnHistory'
$btnOpenConfig        = Get-UiElement $window 'BtnOpenConfig'
$btnOpenTui           = Get-UiElement $window 'BtnOpenTui'
$btnKillStuck         = Get-UiElement $window 'BtnKillStuck'

# Console + footer
$lblConsoleMeta       = Get-UiElement $window 'LblConsoleMeta'
$chkAutoScroll        = Get-UiElement $window 'ChkAutoScroll'
$btnCopyLog           = Get-UiElement $window 'BtnCopyLog'
$btnSaveLog           = Get-UiElement $window 'BtnSaveLog'
$btnClearLog          = Get-UiElement $window 'BtnClearLog'

$rtbConsole           = Get-UiElement $window 'RtbConsole'
$lblFooterLeft        = Get-UiElement $window 'LblFooterLeft'
$lblFooterRight       = Get-UiElement $window 'LblFooterRight'

# Configure the console FlowDocument
$rtbConsole.Document.Blocks.Clear()
$rtbConsole.Document.PagePadding = New-Object System.Windows.Thickness(6, 4, 6, 4)

# ============================================================================
# Shared runtime state & thread-safe queues
# ============================================================================
$script:LogQueue         = New-Object 'System.Collections.Concurrent.ConcurrentQueue[DeskDiveGuiHost2.ConsoleEntry]'
$script:ExitQueue        = New-Object 'System.Collections.Concurrent.ConcurrentQueue[DeskDiveGuiHost2.ProcessExitEvent]'
$script:QuickQueue       = New-Object 'System.Collections.Concurrent.ConcurrentQueue[DeskDiveGuiHost2.QuickResult]'
$script:ScanQueue        = New-Object 'System.Collections.Concurrent.ConcurrentQueue[DeskDiveGuiHost2.FileScanResult]'
# ::new() instead of New-Object: a collection passed as the only constructor argument must not be unrolled.
$script:QuickRunner      = [DeskDiveGuiHost2.AsyncQuickRunner]::new($script:QuickQueue)
$script:RecordingScanner = [DeskDiveGuiHost2.LatestFileScanner]::new($script:ScanQueue)

$script:ActiveTaskProcess   = $null
$script:BackgroundProcs     = New-Object 'System.Collections.Generic.List[DeskDiveGuiHost2.ManagedProcess]'
$script:LastRecState        = 'UNKNOWN'
$script:LatestRecording     = $null
$script:PollTick            = 0
$script:LastElapsedSecond   = -1
$script:EmergencyInProgress = $false
$script:SuppressUiEvents    = $false
$script:IsClosing           = $false
$script:HealthLevel         = 'NEUTRAL'

$script:Hotkey           = $null
$script:HotkeySource     = $null
$script:HotkeyHook       = $null
$script:ActiveHotkeyText = ''
$script:LoggedUiErrors   = @{}

$script:Config             = $null
$script:ConfigLastWriteUtc = [DateTime]::MinValue
$script:QuickConfig        = @{
    TimeoutPath   = $null
    TimeoutValue  = $null
    ActionPath    = $null
    ActionValue   = $null
    ActionTouched = $false
}

$script:PromptHistory = New-Object 'System.Collections.Generic.List[string]'
$script:Presets       = New-Object 'System.Collections.Generic.List[object]'
$script:CustomModels  = New-Object 'System.Collections.Generic.List[string]'
$script:GuiPrefs      = @{
    RunMode         = 'text'
    ShowHud         = $true
    AutoScroll      = $true
    LastModel       = ''
    EmergencyHotkey = $script:DefaultHotkey
    Window          = $null
    TutorialSeen    = $false
    SpeakReplies    = $true
    RecordReplays   = $true

    VoiceHotkey     = 'Ctrl+Alt+Space'
}

# ============================================================================
# Brushes (frozen, shareable)
# ============================================================================
function New-FrozenBrush {
    param([Parameter(Mandatory = $true)][string]$Hex)
    $color = [System.Windows.Media.Color]([System.Windows.Media.ColorConverter]::ConvertFromString((Convert-ThemeColor $Hex)))
    $brush = New-Object System.Windows.Media.SolidColorBrush($color)
    $brush.Freeze()
    return $brush
}

$script:Brushes = @{
    Time        = New-FrozenBrush '#71717A'
    Tag         = New-FrozenBrush '#8B7CFF'
    Out         = New-FrozenBrush '#E4E4E7'
    Err         = New-FrozenBrush '#FCA5A5'
    Cmd         = New-FrozenBrush '#C4B5FD'
    Ok          = New-FrozenBrush '#34D399'
    Warn        = New-FrozenBrush '#FBBF24'
    Danger      = New-FrozenBrush '#F87171'
    Sys         = New-FrozenBrush '#A1A1AA'
    Muted       = New-FrozenBrush '#71717A'

    SlateBg     = New-FrozenBrush '#1A1A1F'
    SlateBorder = New-FrozenBrush '#2C2C34'
    SlateText   = New-FrozenBrush '#D4D4D8'
    CyanBg      = New-FrozenBrush '#1F1B3D'
    CyanBorder  = New-FrozenBrush '#8B7CFF'
    GreenBg     = New-FrozenBrush '#062A1E'
    GreenBorder = New-FrozenBrush '#10B981'
    GreenDot    = New-FrozenBrush '#10B981'
    GreenText   = New-FrozenBrush '#A7F3D0'
    RedBg       = New-FrozenBrush '#450A0A'
    RedBorder   = New-FrozenBrush '#EF4444'
    RedDot      = New-FrozenBrush '#FF3B3B'
    RedText     = New-FrozenBrush '#FECACA'
    AmberBg     = New-FrozenBrush '#422006'
    AmberBorder = New-FrozenBrush '#F59E0B'
    AmberText   = New-FrozenBrush '#FDE68A'
}

# ============================================================================
# Console & generic UI helpers
# ============================================================================
function Write-ConsoleLine {
    param(
        [string]$Tag,
        [string]$Stream,
        [string]$Message,
        [DateTime]$Timestamp = [DateTime]::Now,
        [switch]$NoScroll
    )

    $para = New-Object System.Windows.Documents.Paragraph
    $para.Margin = New-Object System.Windows.Thickness(0, 1, 0, 1)
    $para.LineHeight = 18

    $runTime = New-Object System.Windows.Documents.Run("[$($Timestamp.ToString('HH:mm:ss'))] ")
    $runTime.Foreground = $script:Brushes.Time
    $para.Inlines.Add($runTime)

    if (-not [string]::IsNullOrEmpty($Tag)) {
        $runTag = New-Object System.Windows.Documents.Run("[$Tag] ")
        switch ($Stream) {
            'DANGER' { $runTag.Foreground = $script:Brushes.Danger; $runTag.FontWeight = [System.Windows.FontWeights]::Bold }
            'WARN'   { $runTag.Foreground = $script:Brushes.Warn }
            'OK'     { $runTag.Foreground = $script:Brushes.Ok }
            default  { $runTag.Foreground = $script:Brushes.Tag }
        }
        $para.Inlines.Add($runTag)
    }

    $runBody = New-Object System.Windows.Documents.Run($Message)
    switch ($Stream) {
        'ERR'    { $runBody.Foreground = $script:Brushes.Err }
        'CMD'    { $runBody.Foreground = $script:Brushes.Cmd; $runBody.FontWeight = [System.Windows.FontWeights]::SemiBold }
        'OK'     { $runBody.Foreground = $script:Brushes.Ok }
        'WARN'   { $runBody.Foreground = $script:Brushes.Warn }
        'DANGER' { $runBody.Foreground = $script:Brushes.Danger; $runBody.FontWeight = [System.Windows.FontWeights]::Bold }
        'SYS'    { $runBody.Foreground = $script:Brushes.Sys }
        default  { $runBody.Foreground = $script:Brushes.Out }
    }
    $para.Inlines.Add($runBody)

    $doc = $rtbConsole.Document
    $doc.Blocks.Add($para)
    while ($doc.Blocks.Count -gt $script:MaxLogLines) {
        [void]$doc.Blocks.Remove($doc.Blocks.FirstBlock)
    }

    if (-not $NoScroll -and $chkAutoScroll.IsChecked -eq $true) {
        $rtbConsole.ScrollToEnd()
    }
}

function Invoke-Safely {
    param(
        [Parameter(Mandatory = $true)][string]$Context,
        [Parameter(Mandatory = $true)][scriptblock]$Action
    )
    try {
        $null = & $Action
    }
    catch {
        $message = $_.Exception.Message
        try {
            Write-ConsoleLine -Tag 'ERROR' -Stream 'DANGER' -Message ('{0} failed: {1}' -f $Context, $message)
        }
        catch {
            Write-Verbose $message
        }
    }
}

function Show-Dialog {
    param(
        [Parameter(Mandatory = $true)][string]$Text,
        [string]$Caption = 'DeskPilot AI',
        [System.Windows.MessageBoxButton]$Buttons = [System.Windows.MessageBoxButton]::OK,
        [System.Windows.MessageBoxImage]$Icon = [System.Windows.MessageBoxImage]::Information
    )
    if ($null -ne $window -and $window.IsVisible) {
        return [System.Windows.MessageBox]::Show($window, $Text, $Caption, $Buttons, $Icon)
    }
    return [System.Windows.MessageBox]::Show($Text, $Caption, $Buttons, $Icon)
}

function Show-MainWindowFront {
    try {
        if ($window.WindowState -eq [System.Windows.WindowState]::Minimized) {
            $window.WindowState = [System.Windows.WindowState]::Normal
        }
        [void]$window.Activate()
        $window.Topmost = $true
        $window.Topmost = $false
    }
    catch {
        Write-Verbose 'Could not bring the window to the front.'
    }
}

function Format-ByteSize {
    param([long]$Bytes)
    if ($Bytes -lt 0) { return '?' }
    if ($Bytes -lt 1KB) { return ('{0} B' -f $Bytes) }
    if ($Bytes -lt 1MB) { return ('{0:N1} KB' -f ($Bytes / 1KB)) }
    if ($Bytes -lt 1GB) { return ('{0:N1} MB' -f ($Bytes / 1MB)) }
    return ('{0:N2} GB' -f ($Bytes / 1GB))
}

function Get-PromptPreview {
    param(
        [string]$Text,
        [int]$MaxLength = 90
    )
    if ([string]::IsNullOrEmpty($Text)) { return '' }
    $flat = ($Text -replace '\r?\n', (' ' + $script:G.Return + ' ')).Trim()
    if ($flat.Length -gt $MaxLength) {
        $flat = $flat.Substring(0, $MaxLength - 1) + $script:G.Ellip
    }
    return $flat
}

function Set-PillVisual {
    param(
        [Parameter(Mandatory = $true)]$Border,
        [Parameter(Mandatory = $true)]$Dot,
        [Parameter(Mandatory = $true)]$Label,
        [ValidateSet('OK', 'WARN', 'ERROR', 'ACTIVE', 'NEUTRAL')]
        [string]$Level,
        [string]$Text,
        [string]$ToolTip
    )
    switch ($Level) {
        'OK' {
            $Border.Background  = $script:Brushes.GreenBg
            $Border.BorderBrush = $script:Brushes.GreenBorder
            $Dot.Fill           = $script:Brushes.GreenDot
            $Label.Foreground   = $script:Brushes.GreenText
        }
        'WARN' {
            $Border.Background  = $script:Brushes.AmberBg
            $Border.BorderBrush = $script:Brushes.AmberBorder
            $Dot.Fill           = $script:Brushes.Warn
            $Label.Foreground   = $script:Brushes.AmberText
        }
        'ERROR' {
            $Border.Background  = $script:Brushes.RedBg
            $Border.BorderBrush = $script:Brushes.RedBorder
            $Dot.Fill           = $script:Brushes.RedDot
            $Label.Foreground   = $script:Brushes.RedText
        }
        'ACTIVE' {
            $Border.Background  = $script:Brushes.CyanBg
            $Border.BorderBrush = $script:Brushes.CyanBorder
            $Dot.Fill           = $script:Brushes.Tag
            $Label.Foreground   = $script:Brushes.Tag
        }
        default {
            $Border.Background  = $script:Brushes.SlateBg
            $Border.BorderBrush = $script:Brushes.SlateBorder
            $Dot.Fill           = $script:Brushes.Muted
            $Label.Foreground   = $script:Brushes.SlateText
        }
    }
    $Label.Text = $Text
    if ($PSBoundParameters.ContainsKey('ToolTip')) {
        $Border.ToolTip = $ToolTip
    }
}

function Set-TaskUiState {
    param(
        [ValidateSet('READY', 'RUNNING', 'STOPPED')]
        [string]$State,
        [int]$ProcessId = 0
    )

    $runLabel = $script:G.Play + '  Run Task'
    # Resume only applies to a run that is paused right now; every state change starts hidden.
    $btnResume.Visibility = [System.Windows.Visibility]::Collapsed
    $script:ResumeContinuePending = $false
    $script:LastConfirmAt = $null
    switch ($State) {
        'RUNNING' {
            $bdrTaskStatus.Background  = $script:Brushes.CyanBg
            $bdrTaskStatus.BorderBrush = $script:Brushes.CyanBorder
            $dotTaskStatus.Fill        = $script:Brushes.Tag
            $lblTaskStatus.Foreground  = $script:Brushes.Tag
            $lblTaskStatus.Text        = if ($ProcessId -gt 0) { "RUNNING 00:00 (PID $ProcessId)" } else { 'RUNNING...' }
            $btnRunTask.IsEnabled      = $false
            $btnRunTask.Content        = 'Running' + $script:G.Ellip
            $lblConsoleMeta.Text       = 'Active task streaming'
        }
        'STOPPED' {
            $bdrTaskStatus.Background  = $script:Brushes.AmberBg
            $bdrTaskStatus.BorderBrush = $script:Brushes.AmberBorder
            $dotTaskStatus.Fill        = $script:Brushes.Warn
            $lblTaskStatus.Foreground  = $script:Brushes.AmberText
            $lblTaskStatus.Text        = 'STOPPED'
            $btnRunTask.IsEnabled      = $true
            $btnRunTask.Content        = $runLabel
            $lblConsoleMeta.Text       = 'Stopped by user'
        }
        default {
            $bdrTaskStatus.Background  = $script:Brushes.SlateBg
            $bdrTaskStatus.BorderBrush = $script:Brushes.SlateBorder
            $dotTaskStatus.Fill        = $script:Brushes.GreenDot
            $lblTaskStatus.Foreground  = $script:Brushes.SlateText
            $lblTaskStatus.Text        = 'AGENT READY'
            $btnRunTask.IsEnabled      = $true
            $btnRunTask.Content        = $runLabel
            $lblConsoleMeta.Text       = ''
        }
    }
}

function Update-TaskElapsed {
    $proc = $script:ActiveTaskProcess
    if ($null -eq $proc -or -not $proc.IsRunning) { return }
    $elapsed = [DateTime]::UtcNow - $proc.StartedAt
    if ($elapsed -lt [TimeSpan]::Zero) { $elapsed = [TimeSpan]::Zero }
    $second = [int][Math]::Floor($elapsed.TotalSeconds)
    if ($second -eq $script:LastElapsedSecond) { return }
    $script:LastElapsedSecond = $second
    if ($elapsed.TotalHours -ge 1) {
        $clock = '{0}:{1:00}:{2:00}' -f [int][Math]::Floor($elapsed.TotalHours), $elapsed.Minutes, $elapsed.Seconds
    }
    else {
        $clock = '{0:00}:{1:00}' -f $elapsed.Minutes, $elapsed.Seconds
    }
    $lblTaskStatus.Text = 'RUNNING {0} (PID {1})' -f $clock, $proc.ProcessId
    Update-RunMeta
}

# ============================================================================
# GUI state persistence (%LOCALAPPDATA%\DeskDive\gui-state.json)
# ============================================================================
function Get-JsonProperty {
    param(
        $Object,
        [string]$Name,
        $Default = $null
    )
    if ($null -eq $Object) { return $Default }
    $prop = $Object.PSObject.Properties[$Name]
    if ($null -eq $prop -or $null -eq $prop.Value) { return $Default }
    return $prop.Value
}

function New-PresetObject {
    param(
        [string]$Label,
        [string]$Prompt
    )
    return [pscustomobject]@{
        Id     = [guid]::NewGuid().ToString('N')
        Label  = $Label.Trim()
        Prompt = $Prompt.Trim()
    }
}

function New-PresetLabel {
    param([string]$Prompt)
    $flat = ($Prompt -replace '\s+', ' ').Trim()
    $words = @($flat -split ' ' | Select-Object -First 4)
    $label = ($words -join ' ')
    if ($label.Length -gt 24) { $label = $label.Substring(0, 23) + $script:G.Ellip }
    if ([string]::IsNullOrWhiteSpace($label)) { $label = 'Preset' }
    return $label
}

function Test-ModelSlugFormat {
    param([string]$Slug)
    if ([string]::IsNullOrWhiteSpace($Slug)) { return $false }
    if ($Slug.Length -gt 200) { return $false }
    return ($Slug -match '^[A-Za-z0-9][A-Za-z0-9._:@+~\-]*(?:/[A-Za-z0-9][A-Za-z0-9._:@+~\-]*)*$')
}

function Import-GuiState {
    $script:PromptHistory.Clear()
    $script:Presets.Clear()
    $script:CustomModels.Clear()
    $presetsLoaded = $false
    $obj = $null

    if (Test-Path -LiteralPath $script:GuiStatePath -PathType Leaf) {
        try {
            $raw = [System.IO.File]::ReadAllText($script:GuiStatePath, [System.Text.Encoding]::UTF8)
            if (-not [string]::IsNullOrWhiteSpace($raw)) {
                $obj = $raw | ConvertFrom-Json -ErrorAction Stop
            }
        }
        catch {
            $reason = $_.Exception.Message
            $bad = $script:GuiStatePath + '.corrupt-' + (Get-Date).ToString('yyyyMMdd-HHmmss')
            try { Move-Item -LiteralPath $script:GuiStatePath -Destination $bad -Force } catch { $bad = '(could not rename)' }
            Write-ConsoleLine -Tag 'STATE' -Stream 'WARN' -Message ('gui-state.json could not be read ({0}). Started fresh; old file kept as {1}' -f $reason, $bad)
            $obj = $null
        }
    }

    if ($null -ne $obj) {
        foreach ($p in @(Get-JsonProperty $obj 'promptHistory' @())) {
            $text = [string]$p
            if ([string]::IsNullOrWhiteSpace($text)) { continue }
            if ($script:PromptHistory.Contains($text)) { continue }
            if ($script:PromptHistory.Count -ge $script:MaxPromptHistory) { break }
            $script:PromptHistory.Add($text)
        }

        $presetsProp = $obj.PSObject.Properties['presets']
        if ($null -ne $presetsProp -and $null -ne $presetsProp.Value) {
            $presetsLoaded = $true
            foreach ($item in @($presetsProp.Value)) {
                if ($script:Presets.Count -ge $script:MaxPresets) { break }
                $label  = [string](Get-JsonProperty $item 'label' '')
                $prompt = [string](Get-JsonProperty $item 'prompt' '')
                if ([string]::IsNullOrWhiteSpace($prompt)) { continue }
                if ([string]::IsNullOrWhiteSpace($label)) { $label = New-PresetLabel $prompt }
                $script:Presets.Add((New-PresetObject -Label $label -Prompt $prompt))
            }
        }

        foreach ($r in @(Get-JsonProperty $obj 'runHistory' @())) {
            if ($null -eq $r -or $script:RunHistory.Count -ge $script:MaxRunHistory) { continue }
            $rp = [string](Get-JsonProperty $r 'prompt' '')
            if ([string]::IsNullOrWhiteSpace($rp)) { continue }
            $script:RunHistory.Add([pscustomobject]@{
                    at       = [string](Get-JsonProperty $r 'at' '')
                    prompt   = $rp
                    result   = [string](Get-JsonProperty $r 'result' '')
                    duration = [string](Get-JsonProperty $r 'duration' '')
                    summary  = [string](Get-JsonProperty $r 'summary' '')
                    last     = [string](Get-JsonProperty $r 'last' '')
                    steps    = @(@(Get-JsonProperty $r 'steps' @()) | ForEach-Object { [string]$_ })
                    model    = [string](Get-JsonProperty $r 'model' '')
                    voice    = ((Get-JsonProperty $r 'voice' $false) -eq $true)
                    clicks   = Get-JsonProperty $r 'clicks' $null
                    landed   = Get-JsonProperty $r 'landed' $null
                    cost     = Get-JsonProperty $r 'cost' $null
                    replay   = [string](Get-JsonProperty $r 'replay' '')
                    frames   = Get-JsonProperty $r 'frames' 0
                })
        }

        foreach ($m in @(Get-JsonProperty $obj 'customModels' @())) {
            $slug = ([string]$m).Trim()
            if ((Test-ModelSlugFormat $slug) -and -not $script:CustomModels.Contains($slug) -and $script:CustomModels.Count -lt $script:MaxCustomModels) {
                $script:CustomModels.Add($slug)
            }
        }

        $runMode = [string](Get-JsonProperty $obj 'runMode' 'text')
        if ($runMode -eq 'voice') { $script:GuiPrefs.RunMode = 'voice' } else { $script:GuiPrefs.RunMode = 'text' }
        $script:GuiPrefs.ShowHud    = ((Get-JsonProperty $obj 'showHud' $true) -eq $true)
        $script:GuiPrefs.AutoScroll = ((Get-JsonProperty $obj 'autoScroll' $true) -eq $true)
        $script:GuiPrefs.LastModel  = [string](Get-JsonProperty $obj 'lastModel' '')
        $script:GuiPrefs.TutorialSeen = ((Get-JsonProperty $obj 'tutorialSeen' $false) -eq $true)
        $script:GuiPrefs.SpeakReplies = ((Get-JsonProperty $obj 'speakReplies' $true) -eq $true)
        $script:GuiPrefs.RecordReplays = ((Get-JsonProperty $obj 'recordReplays' $true) -eq $true)

        $vh = [string](Get-JsonProperty $obj 'voiceHotkey' '')
        if (-not [string]::IsNullOrWhiteSpace($vh)) { $script:GuiPrefs.VoiceHotkey = $vh.Trim() }
        $eh = [string](Get-JsonProperty $obj 'emergencyHotkey' '')
        # Ctrl+Shift+Escape was the old default; Windows keeps it for Task Manager, so move it to the new default.
        if ($eh.Trim() -ieq 'Ctrl+Shift+Escape' -or $eh.Trim() -ieq 'Ctrl+Shift+Esc') { $eh = $script:DefaultHotkey }
        if (-not [string]::IsNullOrWhiteSpace($eh)) { $script:GuiPrefs.EmergencyHotkey = $eh.Trim() }


        $script:GuiPrefs.Window = Get-JsonProperty $obj 'window' $null
    }

    if (-not $presetsLoaded) {
        foreach ($d in $script:DefaultPresets) {
            $script:Presets.Add((New-PresetObject -Label $d.Label -Prompt $d.Prompt))
        }
    }
}

function Save-GuiState {
    try {
        # Keep the previously saved geometry unless a valid current geometry is available
        # (RestoreBounds is empty when the window was restored directly as Maximized).
        $windowInfo = $null
        $prevWindow = $script:GuiPrefs.Window
        if ($null -ne $prevWindow) {
            $pl = Get-JsonProperty $prevWindow 'left' $null
            $pt = Get-JsonProperty $prevWindow 'top' $null
            $pw = Get-JsonProperty $prevWindow 'width' $null
            $ph = Get-JsonProperty $prevWindow 'height' $null
            if ($null -ne $pl -and $null -ne $pt -and $null -ne $pw -and $null -ne $ph) {
                $windowInfo = [ordered]@{
                    left      = $pl
                    top       = $pt
                    width     = $pw
                    height    = $ph
                    maximized = ((Get-JsonProperty $prevWindow 'maximized' $false) -eq $true)
                }
            }
        }
        if ($null -ne $window -and $window.IsLoaded) {
            $isMax = ($window.WindowState -eq [System.Windows.WindowState]::Maximized)
            if ($window.WindowState -eq [System.Windows.WindowState]::Normal) {
                $bounds = New-Object System.Windows.Rect($window.Left, $window.Top, $window.ActualWidth, $window.ActualHeight)
            }
            else {
                $bounds = $window.RestoreBounds
            }
            if (-not $bounds.IsEmpty -and $bounds.Width -gt 0 -and $bounds.Height -gt 0 -and
                -not [double]::IsInfinity($bounds.Left) -and -not [double]::IsNaN($bounds.Left)) {
                $windowInfo = [ordered]@{
                    left      = [Math]::Round($bounds.Left)
                    top       = [Math]::Round($bounds.Top)
                    width     = [Math]::Round($bounds.Width)
                    height    = [Math]::Round($bounds.Height)
                    maximized = $isMax
                }
            }
            if ($null -ne $windowInfo) { $windowInfo.maximized = $isMax }
            $script:GuiPrefs.Window = $windowInfo
        }

        $presetList = @(foreach ($p in $script:Presets) { [ordered]@{ label = $p.Label; prompt = $p.Prompt } })
        $runMode = 'text'
        if ($rdoVoiceMode.IsChecked -eq $true) { $runMode = 'voice' }

        $data = [ordered]@{
            version         = 1
            savedAt         = (Get-Date).ToString('o')
            promptHistory   = @($script:PromptHistory.ToArray())
            presets         = $presetList
            customModels    = @($script:CustomModels.ToArray())
            runHistory      = @($script:RunHistory.ToArray())
            theme           = $script:Theme
            tutorialSeen    = ($script:GuiPrefs.TutorialSeen -eq $true)
            speakReplies    = ($chkSpeakReplies.IsChecked -eq $true)
            recordReplays   = ($chkRecordReplay.IsChecked -eq $true)

            voiceHotkey     = $script:GuiPrefs.VoiceHotkey
            lastModel       = $script:GuiPrefs.LastModel
            runMode         = $runMode
            showHud         = ($chkShowHud.IsChecked -eq $true)
            autoScroll      = ($chkAutoScroll.IsChecked -eq $true)
            emergencyHotkey = $script:GuiPrefs.EmergencyHotkey
            window          = $windowInfo
        }
        $json = ConvertTo-Json -InputObject $data -Depth 6
        $bytes = (New-Object System.Text.UTF8Encoding($false)).GetBytes($json)
        [DeskDiveGuiHost2.AtomicFile]::WriteAllBytes($script:GuiStatePath, $bytes)
        return $true
    }
    catch {
        Write-ConsoleLine -Tag 'STATE' -Stream 'WARN' -Message ('Could not save gui-state.json: ' + $_.Exception.Message)
        return $false
    }
}

function Restore-WindowGeometry {
    $work = [System.Windows.SystemParameters]::WorkArea
    if ($window.MinHeight -gt $work.Height - 8) { $window.MinHeight = [Math]::Max(480, $work.Height - 8) }
    if ($window.MinWidth -gt $work.Width - 8) { $window.MinWidth = [Math]::Max(640, $work.Width - 8) }
    if ($window.Height -gt $work.Height - 16) { $window.Height = [Math]::Max($window.MinHeight, $work.Height - 16) }
    if ($window.Width -gt $work.Width - 16) { $window.Width = [Math]::Max($window.MinWidth, $work.Width - 16) }

    $info = $script:GuiPrefs.Window
    if ($null -eq $info) { return }
    try {
        $left   = [double](Get-JsonProperty $info 'left' ([double]::NaN))
        $top    = [double](Get-JsonProperty $info 'top' ([double]::NaN))
        $width  = [double](Get-JsonProperty $info 'width' ([double]::NaN))
        $height = [double](Get-JsonProperty $info 'height' ([double]::NaN))
        $isMax  = ((Get-JsonProperty $info 'maximized' $false) -eq $true)
        foreach ($v in @($left, $top, $width, $height)) {
            if ([double]::IsNaN($v) -or [double]::IsInfinity($v)) { return }
        }

        $vsLeft   = [System.Windows.SystemParameters]::VirtualScreenLeft
        $vsTop    = [System.Windows.SystemParameters]::VirtualScreenTop
        $vsRight  = $vsLeft + [System.Windows.SystemParameters]::VirtualScreenWidth
        $vsBottom = $vsTop + [System.Windows.SystemParameters]::VirtualScreenHeight
        $width  = [Math]::Max($window.MinWidth, [Math]::Min($width, $vsRight - $vsLeft))
        $height = [Math]::Max($window.MinHeight, [Math]::Min($height, $vsBottom - $vsTop))

        # Require at least a 120 x 80 px overlap with the visible desktop (monitor may be gone).
        $overlapX = [Math]::Min($left + $width, $vsRight) - [Math]::Max($left, $vsLeft)
        $overlapY = [Math]::Min($top + $height, $vsBottom) - [Math]::Max($top, $vsTop)
        if ($overlapX -lt 120 -or $overlapY -lt 80) { return }
        if ($top -lt $vsTop) { $top = $vsTop }

        $window.WindowStartupLocation = [System.Windows.WindowStartupLocation]::Manual
        $window.Left   = $left
        $window.Top    = $top
        $window.Width  = $width
        $window.Height = $height
        if ($isMax) { $window.WindowState = [System.Windows.WindowState]::Maximized }
    }
    catch {
        Write-Verbose 'Saved window geometry ignored.'
    }
}

function Add-PromptToHistory {
    param([string]$Prompt)
    if ([string]::IsNullOrWhiteSpace($Prompt)) { return }
    [void]$script:PromptHistory.Remove($Prompt)
    $script:PromptHistory.Insert(0, $Prompt)
    while ($script:PromptHistory.Count -gt $script:MaxPromptHistory) {
        $script:PromptHistory.RemoveAt($script:PromptHistory.Count - 1)
    }
    [void](Save-GuiState)
}

# ============================================================================
# deskdive.toml: reading, safe updating (backup + atomic write + verification)
# ============================================================================
function ConvertTo-TomlKeySegment {
    param([string]$Name)
    if ($Name -match '^[A-Za-z0-9_-]+$') { return $Name }
    return [DeskDiveGuiHost2.TomlEditor]::FormatBasicString($Name)
}

function ConvertFrom-TomlInteger {
    param([string]$Raw)
    if ([string]::IsNullOrWhiteSpace($Raw)) { return $null }
    $clean = $Raw.Trim() -replace '_', ''
    $n = [long]0
    if ([long]::TryParse($clean, [System.Globalization.NumberStyles]::AllowLeadingSign,
            [System.Globalization.CultureInfo]::InvariantCulture, [ref]$n)) {
        return $n
    }
    return $null
}

function ConvertFrom-TomlBoolean {
    param([string]$Raw)
    if ($null -eq $Raw) { return $null }
    switch ($Raw.Trim()) {
        'true'  { return $true }
        'false' { return $false }
    }
    return $null
}

function Format-TomlEntryLocation {
    param($Entry)
    if ($null -eq $Entry) { return '(not set)' }
    $where = 'top level'
    if (-not [string]::IsNullOrEmpty($Entry.TablePath)) { $where = '[' + $Entry.TablePath + ']' }
    if ($Entry.InsideInline) { return ('{0} (inline table) {1}' -f $where, $Entry.FullPath) }
    return ('{0} {1}' -f $where, $Entry.RelKey)
}

function Read-DeskDiveConfigState {
    $state = @{
        Exists            = $false
        Error             = $null
        Warnings          = @()
        Providers         = @('openrouter')
        BrainProvider     = $null
        BrainProviderSet  = $false
        BrainModel        = $null
        ProviderModel     = $null
        OpenRouterModel   = $null
        EffectiveProvider = 'openrouter'
        EffectiveModel    = $null
        Mismatch          = $false
        TimeoutPath       = $null
        TimeoutRaw        = $null
        TimeoutLocation   = '(not set)'
        ActionPath        = $null
        ActionRaw         = $null
        ActionLocation    = '(not set)'
        LastWriteUtc      = [DateTime]::MinValue
        LoadedAt          = [DateTime]::Now
    }

    if (-not (Test-Path -LiteralPath $script:ConfigPath -PathType Leaf)) { return $state }
    $state.Exists = $true

    try {
        $state.LastWriteUtc = [System.IO.File]::GetLastWriteTimeUtc($script:ConfigPath)
        $content = [DeskDiveGuiHost2.TextFileCodec]::Read($script:ConfigPath)
        $ed = [DeskDiveGuiHost2.TomlEditor]::Parse($content.Text)
        $state.Warnings = @($ed.Warnings)

        $fileProviders = @($ed.GetProviderNames())
        $providers = New-Object 'System.Collections.Generic.List[string]'
        $providers.Add('openrouter')
        foreach ($p in $fileProviders) {
            $pKind = [string]$ed.GetString(('providers.{0}.kind' -f (ConvertTo-TomlKeySegment $p)))
            if ($pKind -match 'transcribe|realtime|live') { continue }
            if (-not $providers.Contains($p)) { $providers.Add($p) }
        }

        $state.BrainProvider   = $ed.GetString('routing.brain.provider')
        $state.BrainModel      = $ed.GetString('routing.brain.model')
        $state.OpenRouterModel = $ed.GetString('providers.openrouter.model')

        if (-not [string]::IsNullOrWhiteSpace($state.BrainProvider)) {
            $state.EffectiveProvider = $state.BrainProvider.Trim()
            $state.BrainProviderSet  = $true
        }
        elseif ($fileProviders -contains 'openrouter' -or $fileProviders.Count -eq 0) {
            $state.EffectiveProvider = 'openrouter'
        }
        else {
            $state.EffectiveProvider = $fileProviders[0]
        }
        if (-not $providers.Contains($state.EffectiveProvider)) { $providers.Add($state.EffectiveProvider) }
        $state.Providers = $providers.ToArray()

        $state.ProviderModel = $ed.GetString(('providers.{0}.model' -f (ConvertTo-TomlKeySegment $state.EffectiveProvider)))
        if (-not [string]::IsNullOrWhiteSpace($state.BrainModel)) {
            $state.EffectiveModel = $state.BrainModel.Trim()
        }
        elseif (-not [string]::IsNullOrWhiteSpace($state.ProviderModel)) {
            $state.EffectiveModel = $state.ProviderModel.Trim()
        }

        if (-not [string]::IsNullOrWhiteSpace($state.BrainModel) -and
            -not [string]::IsNullOrWhiteSpace($state.ProviderModel) -and
            $state.BrainModel.Trim() -ne $state.ProviderModel.Trim()) {
            $state.Mismatch = $true
        }

        $timeoutPath = $ed.FindKeyByName('model_timeout_secs')
        if (-not [string]::IsNullOrEmpty($timeoutPath)) {
            $entry = $ed.FindEntry($timeoutPath)
            $state.TimeoutPath     = $timeoutPath
            $state.TimeoutRaw      = $entry.Raw
            $state.TimeoutLocation = Format-TomlEntryLocation $entry
        }
        $actionPath = $ed.FindKeyByName('action_block_enabled')
        if (-not [string]::IsNullOrEmpty($actionPath)) {
            $entry = $ed.FindEntry($actionPath)
            $state.ActionPath     = $actionPath
            $state.ActionRaw      = $entry.Raw
            $state.ActionLocation = Format-TomlEntryLocation $entry
        }
    }
    catch {
        $state.Error = $_.Exception.Message
    }
    return $state
}

function Get-ProtectedSnapshot {
    # Every env / API-key style entry as "path=raw", sorted. Must be identical before and after an edit.
    param([Parameter(Mandatory = $true)]$Editor)
    $items = foreach ($e in $Editor.Entries) {
        if ([DeskDiveGuiHost2.TomlEditor]::IsProtectedPath($e.FullPath)) { '{0}={1}' -f $e.FullPath, $e.Raw }
    }
    return ((@($items) | Sort-Object) -join "`n")
}

function New-ConfigBackup {
    if (-not (Test-Path -LiteralPath $script:ConfigBackupDir)) {
        [void](New-Item -ItemType Directory -Path $script:ConfigBackupDir -Force)
    }
    $stamp = (Get-Date).ToString('yyyyMMdd-HHmmss-fff')
    $dest = Join-Path $script:ConfigBackupDir ('deskdive.toml.{0}.bak' -f $stamp)
    [System.IO.File]::Copy($script:ConfigPath, $dest, $true)

    # Keep only the newest N backups (names sort chronologically).
    $all = @(Get-ChildItem -LiteralPath $script:ConfigBackupDir -Filter 'deskdive.toml.*.bak' -File -ErrorAction SilentlyContinue |
        Sort-Object -Property Name -Descending)
    if ($all.Count -gt $script:MaxConfigBackups) {
        foreach ($old in @($all | Select-Object -Skip $script:MaxConfigBackups)) {
            try { Remove-Item -LiteralPath $old.FullName -Force -ErrorAction Stop } catch { Write-Verbose ('Could not prune ' + $old.Name) }
        }
    }
    return $dest
}

function Invoke-DeskDiveConfigUpdate {
    <#
        Read-modify-write of deskdive.toml:
          1. read bytes and refuse files that cannot be re-encoded byte-for-byte
          2. run the mutator against a line-preserving TomlEditor (any failed edit aborts)
          3. re-parse the new text and run the verifier
          4. timestamped backup (pruned to the newest N), then atomic temp-file + File.Replace
          5. read the file back and compare with what was meant to be written
    #>
    param(
        [Parameter(Mandatory = $true)][string]$Description,
        [Parameter(Mandatory = $true)][scriptblock]$Mutator,
        [hashtable]$Context = @{},
        [scriptblock]$Verifier,
        [switch]$AllowCreate
    )

    $path = $script:ConfigPath
    $exists = Test-Path -LiteralPath $path -PathType Leaf
    $originalText = ''
    $encodingKind = 'utf8'

    if ($exists) {
        $content = [DeskDiveGuiHost2.TextFileCodec]::Read($path)
        if (-not [DeskDiveGuiHost2.TextFileCodec]::RoundTrips($content)) {
            throw 'the config file contains bytes that cannot be rewritten byte-for-byte; nothing was changed. Edit it manually.'
        }
        $originalText = $content.Text
        $encodingKind = $content.EncodingKind
    }
    elseif (-not $AllowCreate) {
        throw ('the config file not found: ' + $path)
    }

    $protectedBefore = Get-ProtectedSnapshot -Editor ([DeskDiveGuiHost2.TomlEditor]::Parse($originalText))
    $editor = [DeskDiveGuiHost2.TomlEditor]::Parse($originalText)
    $results = @(& $Mutator $editor $Context | Where-Object { $null -ne $_ })
    $failed = @($results | Where-Object { -not $_.Success })
    if ($failed.Count -gt 0) {
        throw ('No changes written ({0}): {1}' -f $Description, (($failed | ForEach-Object { $_.Message }) -join '; '))
    }

    $newText = $editor.ToText()
    $outcome = @{
        Changed  = $false
        Created  = (-not $exists)
        Messages = @($results | ForEach-Object { $_.Message })
        Backup   = $null
    }
    if ([string]::Equals($newText, $originalText, [System.StringComparison]::Ordinal)) {
        return $outcome
    }

    $check = [DeskDiveGuiHost2.TomlEditor]::Parse($newText)
    if ((Get-ProtectedSnapshot -Editor $check) -cne $protectedBefore) {
        throw ('Refusing to write ({0}): an environment or API-key setting would have changed.' -f $Description)
    }
    if ($null -ne $Verifier) {
        $verdict = & $Verifier $check $Context
        if ($verdict -ne $true) {
            throw ('Verification failed ({0}), nothing written: {1}' -f $Description, [string]$verdict)
        }
    }

    if ($exists) {
        $outcome.Backup = New-ConfigBackup
    }

    $bytes = [DeskDiveGuiHost2.TextFileCodec]::Encode($newText, $encodingKind)
    [DeskDiveGuiHost2.AtomicFile]::WriteAllBytes($path, $bytes)

    $reread = [DeskDiveGuiHost2.TextFileCodec]::Read($path)
    if (-not [string]::Equals($reread.Text, $newText, [System.StringComparison]::Ordinal)) {
        throw ('Post-write check failed: the config file differs from what was written. Backup: ' + [string]$outcome.Backup)
    }

    $outcome.Changed = $true
    return $outcome
}

# ============================================================================
# Provider / model switcher UI
# ============================================================================
function Add-ModelComboItem {
    param(
        [string]$Slug,
        [string]$Note
    )
    $item = New-Object System.Windows.Controls.ComboBoxItem
    $text = New-Object System.Windows.Controls.TextBlock
    $text.Inlines.Add((New-Object System.Windows.Documents.Run($Slug)))
    if (-not [string]::IsNullOrEmpty($Note)) {
        $noteRun = New-Object System.Windows.Documents.Run(('    ' + $Note))
        $noteRun.Foreground = $script:Brushes.Muted
        $noteRun.FontSize = 11.5
        $text.Inlines.Add($noteRun)
    }
    $item.Content = $text
    $item.Tag = $Slug
    $item.ToolTip = $Slug
    # The editable ComboBox copies TextSearch.Text (the bare slug) into its text box on selection.
    [System.Windows.Controls.TextSearch]::SetText($item, $Slug)
    [void]$cmbModel.Items.Add($item)
}

function Test-CustomModelForProvider {
    # Saved custom models are plain strings in gui-state.json. Show each one only where it can be used:
    #   OpenRouter      -> slugs with a vendor prefix (vendor/model) only.
    #   Direct provider -> plain names (no slash), or vendor/model whose prefix is that provider's vendor.
    # So an OpenRouter 'org/model' custom never appears under a direct provider it does not belong to.
    param([string]$Slug, $ProviderInfo)
    if ([string]::IsNullOrWhiteSpace($Slug)) { return $false }
    $slash = $Slug.IndexOf('/')
    $isOpenRouter = ($null -eq $ProviderInfo) -or ($ProviderInfo.Id -eq 'openrouter') -or [string]::IsNullOrEmpty($ProviderInfo.Vendor)
    if ($script:NativeCore) {
        $direct = ''
        if (-not $isOpenRouter) { $direct = [string]$ProviderInfo.Vendor }
        $decision = [DeskPilotNative050]::Rule(1,$Slug,$direct,0)
        if ($decision -ge 0) { return ($decision -eq 1) }
    }
    if ($isOpenRouter) { return ($slash -ge 0) }
    if ($slash -lt 0) { return $true }
    $vendor = $Slug.Substring(0, $slash).ToLowerInvariant()
    return ($vendor -eq ([string]$ProviderInfo.Vendor).ToLowerInvariant())
}

function Update-ModelComboItems {
    $script:SuppressUiEvents = $true
    try {
        $currentText = [string]$cmbModel.Text
        $cmbModel.Items.Clear()
        $seen = @{}
        # Direct providers only list their own models; OpenRouter lists everything.
        $provInfo = $null
        if ($null -ne $cmbProvider -and $null -ne $cmbProvider.SelectedItem) { $provInfo = Get-ProviderInfo ([string]$cmbProvider.SelectedItem) }
        $vendorPrefix = $null
        if ($null -ne $provInfo -and -not [string]::IsNullOrEmpty($provInfo.Vendor)) { $vendorPrefix = $provInfo.Vendor + '/' }
        if ($null -ne $provInfo) {
            foreach ($extra in @($provInfo.Models)) {
                Add-ModelComboItem -Slug $extra.Slug -Note $extra.Note
                $seen[$extra.Slug] = $true
            }
        }
        foreach ($preset in $script:ModelPresets) {
            if ($null -ne $vendorPrefix -and -not $preset.Slug.StartsWith($vendorPrefix)) { continue }
            if ($seen.ContainsKey($preset.Slug)) { continue }
            Add-ModelComboItem -Slug $preset.Slug -Note $preset.Note
            $seen[$preset.Slug] = $true
        }
        foreach ($slug in $script:CustomModels) {
            if (-not (Test-CustomModelForProvider -Slug $slug -ProviderInfo $provInfo)) { continue }
            if (-not $seen.ContainsKey($slug)) {
                Add-ModelComboItem -Slug $slug -Note 'custom'
                $seen[$slug] = $true
            }
        }
        $cmbModel.Text = $currentText
    }
    finally {
        $script:SuppressUiEvents = $false
    }
}

function Update-ProviderComboItems {
    param(
        [string[]]$Providers,
        [string]$Selected
    )
    $script:SuppressUiEvents = $true
    try {
        $cmbProvider.Items.Clear()
        foreach ($p in $Providers) { [void]$cmbProvider.Items.Add($p) }
        if (-not [string]::IsNullOrEmpty($Selected) -and $cmbProvider.Items.Contains($Selected)) {
            $cmbProvider.SelectedItem = $Selected
        }
        elseif ($cmbProvider.Items.Count -gt 0) {
            $cmbProvider.SelectedIndex = 0
        }
    }
    finally {
        $script:SuppressUiEvents = $false
    }
}

function Update-ModelPill {
    $c = $script:Config
    if ($null -eq $c) { return }

    if (-not $c.Exists) {
        Set-PillVisual -Border $bdrModelStatus -Dot $dotModelStatus -Label $lblModelStatus -Level 'ERROR' -Text 'MODEL: NO CONFIG' `
            -ToolTip ("the config file was not found:`n" + $script:ConfigPath)
        $lblModelSource.Text = 'the config file not found'
        return
    }
    if (-not [string]::IsNullOrEmpty($c.Error)) {
        Set-PillVisual -Border $bdrModelStatus -Dot $dotModelStatus -Label $lblModelStatus -Level 'ERROR' -Text 'MODEL: CONFIG ERROR' `
            -ToolTip ("the config file could not be read:`n" + $c.Error)
        $lblModelSource.Text = 'Config could not be read'
        return
    }

    $model = $c.EffectiveModel
    if ([string]::IsNullOrWhiteSpace($model)) { $model = '(model not set)' }
    $text = '{0} {1} {2}' -f $c.EffectiveProvider, $script:G.Mid, $model

    $providerSource = '[routing].brain.provider'
    if (-not $c.BrainProviderSet) { $providerSource = 'default (no [routing].brain.provider)' }
    $lines = @(
        ('Brain provider: {0}   ({1})' -f $c.EffectiveProvider, $providerSource),
        ('[routing].brain.model: {0}' -f $(if ($c.BrainModel) { $c.BrainModel } else { '(not set)' })),
        ('[providers.{0}].model: {1}' -f $c.EffectiveProvider, $(if ($c.ProviderModel) { $c.ProviderModel } else { '(not set)' }))
    )
    if ($c.EffectiveProvider -ne 'openrouter') {
        $lines += ('[providers.openrouter].model: {0}' -f $(if ($c.OpenRouterModel) { $c.OpenRouterModel } else { '(not set)' }))
    }
    $level = 'ACTIVE'
    if ($c.Mismatch) {
        $level = 'WARN'
        $lines += ($script:G.Warn + ' [routing].brain.model and the provider model differ. Apply Model sets both.')
    }
    if ([string]::IsNullOrWhiteSpace($c.EffectiveModel)) { $level = 'WARN' }
    $lines += ('Config: ' + $script:ConfigPath)
    $lines += ('Loaded: ' + $c.LoadedAt.ToString('HH:mm:ss'))

    Set-PillVisual -Border $bdrModelStatus -Dot $dotModelStatus -Label $lblModelStatus -Level $level -Text $text -ToolTip ($lines -join "`n")
    $lblModelSource.Text = 'Active: ' + $text
}

# ============================================================================
# Quick config (model_timeout_secs, action_block_enabled)
# ============================================================================
function Get-QuickConfigPending {
    $qc = $script:QuickConfig
    $result = @{
        TimeoutChanged = $false
        TimeoutValue   = $null
        TimeoutValid   = $true
        ActionChanged  = $false
        ActionValue    = ($chkActionBlock.IsChecked -eq $true)
    }

    $text = ([string]$cmbTimeout.Text).Trim()
    if ($text.Length -gt 0) {
        $n = 0
        if ([int]::TryParse($text, [ref]$n) -and $n -ge $script:TimeoutMinSecs -and $n -le $script:TimeoutMaxSecs) {
            $result.TimeoutValue = $n
            if ($null -eq $qc.TimeoutValue -or [long]$qc.TimeoutValue -ne [long]$n) { $result.TimeoutChanged = $true }
        }
        else {
            $result.TimeoutValid = $false
        }
    }
    elseif ($null -ne $qc.TimeoutValue) {
        # Box cleared while deskdive.toml still holds a timeout: not in sync.
        $result.TimeoutValid = $false
    }

    if ($null -eq $qc.ActionValue) {
        $result.ActionChanged = ($qc.ActionTouched -eq $true)
    }
    else {
        $result.ActionChanged = ($result.ActionValue -ne $qc.ActionValue)
    }
    return $result
}

function Update-QuickConfigDirtyState {
    $p = Get-QuickConfigPending
    $dirty = ($p.TimeoutChanged -or $p.ActionChanged)
    $btnSaveQuickConfig.IsEnabled = ($dirty -and $p.TimeoutValid)
    if (-not $p.TimeoutValid) {
        $lblQuickConfigState.Text = ('TIMEOUT {0}-{1}' -f $script:TimeoutMinSecs, $script:TimeoutMaxSecs)
        $lblQuickConfigState.Foreground = $script:Brushes.Danger
    }
    elseif ($dirty) {
        $lblQuickConfigState.Text = 'UNSAVED'
        $lblQuickConfigState.Foreground = $script:Brushes.Warn
    }
    elseif ($null -eq $script:Config -or -not $script:Config.Exists) {
        $lblQuickConfigState.Text = 'NO CONFIG'
        $lblQuickConfigState.Foreground = $script:Brushes.Danger
    }
    else {
        $lblQuickConfigState.Text = 'SYNCED'
        $lblQuickConfigState.Foreground = $script:Brushes.Ok
    }
}

function Update-QuickConfigUi {
    param(
        [Parameter(Mandatory = $true)]$State,
        [switch]$Force
    )
    $qc = $script:QuickConfig
    $pending = Get-QuickConfigPending
    $hadEdits = ($pending.TimeoutChanged -or $pending.ActionChanged -or -not $pending.TimeoutValid)

    $qc.TimeoutPath  = $State.TimeoutPath
    $qc.ActionPath   = $State.ActionPath
    $qc.TimeoutValue = ConvertFrom-TomlInteger $State.TimeoutRaw
    $qc.ActionValue  = ConvertFrom-TomlBoolean $State.ActionRaw

    if ($State.TimeoutPath) {
        $cmbTimeout.ToolTip = ('model_timeout_secs, synced with {0} in config file' -f $State.TimeoutLocation)
    }
    else {
        $cmbTimeout.ToolTip = 'model_timeout_secs is not set in config file (DeskPilot AI default applies). Saving offers to add it as a top-level key.'
    }
    if ($State.ActionPath) {
        $chkActionBlock.ToolTip = ('action_block_enabled, synced with {0} in config file' -f $State.ActionLocation)
    }
    else {
        $chkActionBlock.ToolTip = 'action_block_enabled is not set in config file (DeskPilot AI default applies). Saving offers to add it as a top-level key.'
    }

    if ($hadEdits -and -not $Force) {
        # Keep the user's unsaved edits; only the baseline values change.
        Update-QuickConfigDirtyState
        return
    }

    $script:SuppressUiEvents = $true
    try {
        $choices = New-Object 'System.Collections.Generic.List[long]'
        foreach ($c in $script:TimeoutChoices) { $choices.Add([long]$c) }
        if ($null -ne $qc.TimeoutValue -and -not $choices.Contains([long]$qc.TimeoutValue)) { $choices.Add([long]$qc.TimeoutValue) }
        $choices.Sort()
        $cmbTimeout.Items.Clear()
        foreach ($c in $choices) { [void]$cmbTimeout.Items.Add([string]$c) }
        if ($null -ne $qc.TimeoutValue) { $cmbTimeout.Text = [string]$qc.TimeoutValue } else { $cmbTimeout.Text = '' }
        $chkActionBlock.IsChecked = ($qc.ActionValue -eq $true)
        $qc.ActionTouched = $false
    }
    finally {
        $script:SuppressUiEvents = $false
    }
    Update-QuickConfigDirtyState
}

function Write-UiErrorOnce {
    param([string]$Key, [string]$Message)
    $sig = $Key + '|' + $Message
    if ($script:LoggedUiErrors.ContainsKey($sig)) { return }
    $script:LoggedUiErrors[$sig] = $true
    try { Write-ConsoleLine -Tag 'UI' -Stream 'WARN' -Message ($Key + ': ' + $Message) } catch { Write-Verbose $Message }
}

function Invoke-AttentionAlert {
    try { [System.Media.SystemSounds]::Exclamation.Play() } catch { Write-Verbose 'Alert sound unavailable.' }
    try {
        if ($null -ne $window) {
            $hwnd = (New-Object System.Windows.Interop.WindowInteropHelper($window)).Handle
            if ($hwnd -ne [IntPtr]::Zero) { [DeskDiveGuiHost2.WindowAlert]::FlashTaskbar($hwnd, 5) }
        }
    }
    catch { Write-Verbose 'Taskbar flash unavailable.' }
}

function Update-QuickModelChips {
    $activeProv = ''
    $activeModel = ''
    if ($null -ne $script:Config) {
        $activeProv = ([string]$script:Config.EffectiveProvider).ToLowerInvariant()
        $activeModel = ([string]$script:Config.EffectiveModel).Trim().ToLowerInvariant()
    }
    $chips = @(
        @{ Btn = $btnQuickKimi;     Slug = 'moonshotai/kimi-k3.1-pro' },
        @{ Btn = $btnQuickDeepSeek; Slug = 'deepseek/deepseek-v4.1-flash-1214' },
        @{ Btn = $btnQuickGemini;   Slug = 'google/gemini-3.8-flash' }
    )
    foreach ($c in $chips) {
        $isMatch = ($activeProv -eq 'openrouter' -and $activeModel -eq $c.Slug)
        if ($isMatch) {
            $c.Btn.Foreground = New-FrozenBrush '#8B7CFF'
            $c.Btn.FontWeight = [System.Windows.FontWeights]::Bold
        }
        else {
            $c.Btn.ClearValue([System.Windows.Controls.Control]::ForegroundProperty)
            $c.Btn.ClearValue([System.Windows.Controls.Control]::FontWeightProperty)
        }
    }
}

function Invoke-QuickModelSwitch {
    param([Parameter(Mandatory = $true)][string]$Slug)
    $hasOpenRouter = $false
    foreach ($item in @($cmbProvider.Items)) {
        if (([string]$item).Trim().ToLowerInvariant() -eq 'openrouter') {
            $cmbProvider.SelectedItem = $item
            $hasOpenRouter = $true
            break
        }
    }
    if (-not $hasOpenRouter) {
        Write-ConsoleLine -Tag 'MODEL' -Stream 'WARN' -Message 'Quick model chips require a [providers.openrouter] section in deskdive.toml.'
        return
    }
    $cmbModel.Text = $Slug
    Invoke-ApplyModel
}

function Update-LastRunQuickSummary {
    $hist = @($script:RunHistory.ToArray())
    if ($hist.Count -eq 0) {
        $lblLastRunQuick.Text = 'Last run: none yet'
        $lblLastRunQuick.ToolTip = 'No runs recorded yet.'
        return
    }
    $r = $hist[0]
    $m = ([string]$r.model).Trim()
    if ([string]::IsNullOrWhiteSpace($m)) { $m = 'unknown model' }
    $shortModel = $m
    $slash = $shortModel.IndexOf('/')
    if ($slash -ge 0 -and $slash -lt ($shortModel.Length - 1)) { $shortModel = $shortModel.Substring($slash + 1) }
    $res = ([string]$r.result).Trim()
    if ([string]::IsNullOrWhiteSpace($res)) { $res = 'Ended' }
    $parts = New-Object 'System.Collections.Generic.List[string]'
    $parts.Add($shortModel)
    $parts.Add($res)
    if ($null -ne $r.cost) {
        try {
            $cval = [double]$r.cost
            $parts.Add(('$' + $cval.ToString('0.000', [System.Globalization.CultureInfo]::InvariantCulture)))
        }
        catch { Write-Verbose 'cost format' }
    }
    $lblLastRunQuick.Text = 'Last: ' + ($parts.ToArray() -join ' | ')
    $tip = 'Last run: {0} | {1}' -f $m, $res
    if (-not [string]::IsNullOrWhiteSpace([string]$r.duration)) { $tip += (' | ' + [string]$r.duration) }
    if ($null -ne $r.cost) {
        try {
            $cval = [double]$r.cost
            $tip += (' | $' + $cval.ToString('0.0000', [System.Globalization.CultureInfo]::InvariantCulture))
        }
        catch { Write-Verbose 'cost tip' }
    }
    $lblLastRunQuick.ToolTip = $tip
}

function Update-ConfigUi {
    param(
        [switch]$Initial,
        [switch]$KeepModelText
    )
    $state = Read-DeskDiveConfigState
    $script:Config = $state
    $script:ConfigLastWriteUtc = $state.LastWriteUtc

    Update-ModelPill
    Update-QuickModelChips
    Update-ProviderComboItems -Providers $state.Providers -Selected $state.EffectiveProvider
    Update-ModelComboItems

    if (-not $KeepModelText) {
        $script:SuppressUiEvents = $true
        try {
            if (-not [string]::IsNullOrWhiteSpace($state.EffectiveModel)) {
                $cmbModel.Text = $state.EffectiveModel
            }
            elseif ($Initial -and -not [string]::IsNullOrWhiteSpace($script:GuiPrefs.LastModel)) {
                $cmbModel.Text = $script:GuiPrefs.LastModel
            }
            elseif ($Initial) {
                $cmbModel.Text = $script:ModelPresets[0].Slug
            }
        }
        finally {
            $script:SuppressUiEvents = $false
        }
    }

    Update-QuickConfigUi -State $state

    if (-not [string]::IsNullOrEmpty($state.Error)) {
        Write-ConsoleLine -Tag 'CONFIG' -Stream 'DANGER' -Message ('Could not read the config file: ' + $state.Error)
    }
    foreach ($w in @($state.Warnings)) {
        Write-ConsoleLine -Tag 'CONFIG' -Stream 'WARN' -Message ('the config file ' + $w)
    }
}

function Test-ConfigChangedOnDisk {
    $exists = Test-Path -LiteralPath $script:ConfigPath -PathType Leaf
    $stamp = [DateTime]::MinValue
    if ($exists) {
        try { $stamp = [System.IO.File]::GetLastWriteTimeUtc($script:ConfigPath) } catch { return }
    }
    $wasExisting = ($null -ne $script:Config -and $script:Config.Exists)
    if ($exists -ne $wasExisting -or $stamp -ne $script:ConfigLastWriteUtc) {
        Write-ConsoleLine -Tag 'CONFIG' -Stream 'SYS' -Message 'the config file changed on disk; reloaded.'
        Update-ConfigUi -KeepModelText:($cmbModel.IsKeyboardFocusWithin)
    }
}

function Invoke-ApplyModel {
    $slug = ([string]$cmbModel.Text).Trim()
    if ($slug.Length -eq 0) {
        Write-ConsoleLine -Tag 'MODEL' -Stream 'WARN' -Message 'Pick a model from the list or type an OpenRouter slug first.'
        return
    }
    if (-not (Test-ModelSlugFormat $slug)) {
        Write-ConsoleLine -Tag 'MODEL' -Stream 'WARN' -Message ("'{0}' is not a valid model slug (no spaces or quotes; e.g. vendor/model-name)." -f $slug)
        return
    }

    $provider = [string]$cmbProvider.SelectedItem
    if ([string]::IsNullOrWhiteSpace($provider)) { $provider = 'openrouter' }
    $provider = $provider.Trim()
    $modelId = $slug
    $slashIdx = $slug.IndexOf('/')

    if ($provider -ne 'openrouter') {
        if ($slashIdx -gt 0) {
            $vendor = $slug.Substring(0, $slashIdx).ToLowerInvariant()
            $expected = $script:ProviderVendorMap[$provider.ToLowerInvariant()]
            if ($null -ne $expected -and @($expected) -notcontains $vendor) {
                $answer = Show-Dialog -Text ("'{0}' is a {1} model, but the selected brain provider is '{2}'.`n`nApply it to [providers.{2}] anyway?" -f $slug, $vendor, $provider) `
                    -Buttons ([System.Windows.MessageBoxButton]::YesNo) -Icon ([System.Windows.MessageBoxImage]::Warning)
                if ($answer -ne [System.Windows.MessageBoxResult]::Yes) {
                    Write-ConsoleLine -Tag 'MODEL' -Stream 'SYS' -Message 'Apply Model cancelled.'
                    return
                }
            }
            $modelId = $slug.Substring($slashIdx + 1)
            if ($provider -eq 'anthropic') { $modelId = $modelId.Replace('.', '-') }
            if ([string]::IsNullOrWhiteSpace($modelId)) {
                Write-ConsoleLine -Tag 'MODEL' -Stream 'WARN' -Message ("'{0}' has no model name after the vendor prefix." -f $slug)
                return
            }
            Write-ConsoleLine -Tag 'MODEL' -Stream 'SYS' -Message ("Direct provider '{0}': using model id '{1}' (OpenRouter vendor prefix removed)." -f $provider, $modelId)
        }
    }
    elseif ($slashIdx -lt 0) {
        $answer = Show-Dialog -Text ("'{0}' has no vendor prefix. OpenRouter slugs look like vendor/model.`n`nApply it anyway?" -f $slug) `
            -Buttons ([System.Windows.MessageBoxButton]::YesNo) -Icon ([System.Windows.MessageBoxImage]::Question)
        if ($answer -ne [System.Windows.MessageBoxResult]::Yes) {
            Write-ConsoleLine -Tag 'MODEL' -Stream 'SYS' -Message 'Apply Model cancelled.'
            return
        }
    }

    $allowCreate = $false
    if (-not (Test-Path -LiteralPath $script:ConfigPath -PathType Leaf)) {
        $answer = Show-Dialog -Text ("the config file was not found at:`n{0}`n`nCreate it containing only the model settings?" -f $script:ConfigPath) `
            -Buttons ([System.Windows.MessageBoxButton]::YesNo) -Icon ([System.Windows.MessageBoxImage]::Question)
        if ($answer -ne [System.Windows.MessageBoxResult]::Yes) {
            Write-ConsoleLine -Tag 'MODEL' -Stream 'SYS' -Message 'Apply Model cancelled.'
            return
        }
        $allowCreate = $true
    }

    $context = @{
        Provider        = $provider
        ProviderSegment = (ConvertTo-TomlKeySegment $provider)
        Model           = $modelId
    }

    $mutator = {
        param($ed, $ctx)
        $ed.SetString(('providers.' + $ctx.ProviderSegment), 'model', $ctx.Model)
        # Switch brain.provider when going to a direct provider, or keep an existing key in sync.
        if ($ctx.Provider -ne 'openrouter' -or $null -ne $ed.FindEntry('routing.brain.provider')) {
            $ed.SetString('routing', 'brain.provider', $ctx.Provider)
        }
        $ed.SetString('routing', 'brain.model', $ctx.Model)
    }

    $verifier = {
        param($ed, $ctx)
        $providerModel = $ed.GetString(('providers.{0}.model' -f $ctx.ProviderSegment))
        if ($providerModel -cne $ctx.Model) { return ('providers.{0}.model reads back as "{1}"' -f $ctx.Provider, $providerModel) }
        $brainModel = $ed.GetString('routing.brain.model')
        if ($brainModel -cne $ctx.Model) { return ('routing.brain.model reads back as "{0}"' -f $brainModel) }
        if ($ctx.Provider -ne 'openrouter' -or $null -ne $ed.FindEntry('routing.brain.provider')) {
            $brainProvider = $ed.GetString('routing.brain.provider')
            if ($brainProvider -cne $ctx.Provider) { return ('routing.brain.provider reads back as "{0}"' -f $brainProvider) }
        }
        return $true
    }

    try {
        $outcome = Invoke-DeskDiveConfigUpdate -Description ('model ' + $slug) -Mutator $mutator -Context $context `
            -Verifier $verifier -AllowCreate:$allowCreate
    }
    catch {
        Write-ConsoleLine -Tag 'MODEL' -Stream 'DANGER' -Message ('Apply Model failed: ' + $_.Exception.Message)
        [void](Show-Dialog -Text ("The model was not changed.`n`n" + $_.Exception.Message) -Icon ([System.Windows.MessageBoxImage]::Error))
        return
    }

    if (-not $outcome.Changed) {
        Write-ConsoleLine -Tag 'MODEL' -Stream 'SYS' -Message ("the config file already uses {0} {1} {2}; nothing to change." -f $provider, $script:G.Mid, $modelId)
    }
    else {
        foreach ($m in $outcome.Messages) { Write-ConsoleLine -Tag 'MODEL' -Stream 'OK' -Message $m }
        if ($outcome.Backup) {
            Write-ConsoleLine -Tag 'MODEL' -Stream 'SYS' -Message ('Backup: ' + $outcome.Backup)
        }
        elseif ($outcome.Created) {
            Write-ConsoleLine -Tag 'MODEL' -Stream 'SYS' -Message ('Created ' + $script:ConfigPath)
        }
        if ($null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.IsRunning) {
            Write-ConsoleLine -Tag 'MODEL' -Stream 'WARN' -Message 'A task is running; the new model applies to the next run.'
        }
    }

    $isPreset = @($script:ModelPresets | Where-Object { $_.Slug -eq $slug }).Count -gt 0
    if (-not $isPreset) {
        [void]$script:CustomModels.Remove($slug)
        $script:CustomModels.Insert(0, $slug)
        while ($script:CustomModels.Count -gt $script:MaxCustomModels) {
            $script:CustomModels.RemoveAt($script:CustomModels.Count - 1)
        }
        Update-ModelComboItems
    }
    $script:GuiPrefs.LastModel = $slug
    [void](Save-GuiState)

    Update-ConfigUi
    if ($outcome.Changed) { Start-HealthCheck -Reason 'model change' }
}

function Invoke-SaveQuickConfig {
    $p = Get-QuickConfigPending
    if (-not $p.TimeoutValid) {
        Write-ConsoleLine -Tag 'CONFIG' -Stream 'WARN' -Message ('Timeout must be a whole number of seconds between {0} and {1}.' -f $script:TimeoutMinSecs, $script:TimeoutMaxSecs)
        return
    }
    if (-not ($p.TimeoutChanged -or $p.ActionChanged)) {
        Write-ConsoleLine -Tag 'CONFIG' -Stream 'SYS' -Message 'Quick config: nothing to save.'
        Update-QuickConfigDirtyState
        return
    }
    if (-not (Test-Path -LiteralPath $script:ConfigPath -PathType Leaf)) {
        Write-ConsoleLine -Tag 'CONFIG' -Stream 'DANGER' -Message ('the config file not found: ' + $script:ConfigPath)
        return
    }

    $qc = $script:QuickConfig
    $missing = New-Object 'System.Collections.Generic.List[string]'
    if ($p.TimeoutChanged -and [string]::IsNullOrEmpty($qc.TimeoutPath)) { $missing.Add('model_timeout_secs') }
    if ($p.ActionChanged -and [string]::IsNullOrEmpty($qc.ActionPath)) { $missing.Add('action_block_enabled') }
    if ($missing.Count -gt 0) {
        $answer = Show-Dialog -Text ("{0} is not in config file.`n`nAdd it as a top-level key? DeskPilot AI may expect it inside a specific [table]; the health check runs again afterwards so you can verify." -f ($missing -join ' / ')) `
            -Buttons ([System.Windows.MessageBoxButton]::YesNo) -Icon ([System.Windows.MessageBoxImage]::Question)
        if ($answer -ne [System.Windows.MessageBoxResult]::Yes) {
            Write-ConsoleLine -Tag 'CONFIG' -Stream 'SYS' -Message 'Quick config save cancelled.'
            return
        }
    }

    $context = @{
        TimeoutChanged = $p.TimeoutChanged
        TimeoutValue   = $p.TimeoutValue
        TimeoutPath    = $qc.TimeoutPath
        ActionChanged  = $p.ActionChanged
        ActionValue    = $p.ActionValue
        ActionPath     = $qc.ActionPath
    }

    $mutator = {
        param($ed, $ctx)
        if ($ctx.TimeoutChanged) {
            $key = 'model_timeout_secs'
            if (-not [string]::IsNullOrEmpty($ctx.TimeoutPath)) { $key = $ctx.TimeoutPath }
            $ed.SetInteger('', $key, [long]$ctx.TimeoutValue)
        }
        if ($ctx.ActionChanged) {
            $key = 'action_block_enabled'
            if (-not [string]::IsNullOrEmpty($ctx.ActionPath)) { $key = $ctx.ActionPath }
            $ed.SetBoolean('', $key, [bool]$ctx.ActionValue)
        }
    }

    $verifier = {
        param($ed, $ctx)
        if ($ctx.TimeoutChanged) {
            $key = 'model_timeout_secs'
            if (-not [string]::IsNullOrEmpty($ctx.TimeoutPath)) { $key = $ctx.TimeoutPath }
            $raw = $ed.GetRaw($key)
            if ($raw -ne [string]$ctx.TimeoutValue) { return ('{0} reads back as {1}' -f $key, $raw) }
        }
        if ($ctx.ActionChanged) {
            $key = 'action_block_enabled'
            if (-not [string]::IsNullOrEmpty($ctx.ActionPath)) { $key = $ctx.ActionPath }
            $expected = 'false'
            if ($ctx.ActionValue) { $expected = 'true' }
            $raw = $ed.GetRaw($key)
            if ($raw -ne $expected) { return ('{0} reads back as {1}' -f $key, $raw) }
        }
        return $true
    }

    try {
        $outcome = Invoke-DeskDiveConfigUpdate -Description 'quick config' -Mutator $mutator -Context $context -Verifier $verifier
    }
    catch {
        Write-ConsoleLine -Tag 'CONFIG' -Stream 'DANGER' -Message ('Quick config save failed: ' + $_.Exception.Message)
        [void](Show-Dialog -Text ("Nothing was saved.`n`n" + $_.Exception.Message) -Icon ([System.Windows.MessageBoxImage]::Error))
        return
    }

    foreach ($m in $outcome.Messages) { Write-ConsoleLine -Tag 'CONFIG' -Stream 'OK' -Message $m }
    if ($outcome.Backup) { Write-ConsoleLine -Tag 'CONFIG' -Stream 'SYS' -Message ('Backup: ' + $outcome.Backup) }

    Update-ConfigUi -KeepModelText
    $fresh = $script:Config
    if ($null -ne $fresh) { Update-QuickConfigUi -State $fresh -Force }
    if ($outcome.Changed) { Start-HealthCheck -Reason 'config change' }
}

# ============================================================================
# Process management: task runs, utilities, Emergency Stop, Kill Stuck
# ============================================================================
function Test-DeskDiveBinary {
    if (-not (Test-Path -LiteralPath $script:DeskDiveExe -PathType Leaf)) {
        Write-ConsoleLine -Tag 'ERROR' -Stream 'DANGER' -Message "DeskPilot AI executable not found at: $script:DeskDiveExe"
        return $false
    }
    return $true
}

function Start-ShellOpen {
    param(
        [Parameter(Mandatory = $true)][string]$Target,
        [string]$Arguments = ''
    )
    # UseShellExecute is set explicitly: its default differs between .NET Framework and .NET (pwsh 7).
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $Target
    $psi.Arguments = $Arguments
    $psi.UseShellExecute = $true
    [void][System.Diagnostics.Process]::Start($psi)
}

function Get-ManagedProcessIds {
    $ids = New-Object 'System.Collections.Generic.List[int]'
    if ($null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.ProcessId -gt 0) {
        $ids.Add($script:ActiveTaskProcess.ProcessId)
    }
    foreach ($bg in $script:BackgroundProcs) {
        if ($bg.IsRunning -and $bg.ProcessId -gt 0) { $ids.Add($bg.ProcessId) }
    }
    # Short-lived probes started by this window (doctor, record status) are never orphans,
    # even when the CIM fallback cannot report their parent PID.
    try {
        foreach ($qid in @([DeskDiveGuiHost2.AsyncQuickRunner]::GetActiveProcessIds())) {
            if ($qid -gt 0) { $ids.Add([int]$qid) }
        }
    }
    catch { Write-Verbose 'Quick-runner PID list unavailable.' }
    return $ids.ToArray()
}

function Start-DeskDiveAsync {
    param(
        [string[]]$Arguments,
        [string]$Tag,
        [switch]$IsMainTask
    )

    if (-not (Test-DeskDiveBinary)) { return }

    # Runs and checks must use the settings file this window edits. Without --config the engine reads
    # its own default (%USERPROFILE%\.config\deskpilot\deskpilot.toml) and ignores model changes made here.
    if ($Arguments.Count -gt 0 -and @('run', 'doctor') -contains $Arguments[0] -and $Arguments -notcontains '--config' -and
        (Test-Path -LiteralPath $script:ConfigPath -PathType Leaf)) {
        $Arguments = @($Arguments[0], '--config', $script:ConfigPath) + @($Arguments | Select-Object -Skip 1)
    }

    if ($IsMainTask -and $null -ne $script:ActiveTaskProcess) {
        Write-ConsoleLine -Tag 'SYS' -Stream 'WARN' -Message 'A DeskPilot AI task is already running. Use Emergency Stop to cancel it first.'
        return
    }

    $argString = Join-Win32Args -Arguments $Arguments
    $workDir = Split-Path -Parent $script:DeskDiveExe
    $display = $argString
    if ($display.Length -gt 400) { $display = $display.Substring(0, 400) + $script:G.Ellip }
    Write-ConsoleLine -Tag $Tag -Stream 'CMD' -Message ((Split-Path -Leaf $script:DeskDiveExe) + ' ' + $display)

    $proc = $null
    try {
        $proc = New-Object DeskDiveGuiHost2.ManagedProcess(
            $script:DeskDiveExe,
            $argString,
            $workDir,
            $Tag,
            $script:LogQueue,
            $script:ExitQueue
        )
        $proc.Start()

        if ($IsMainTask) {
            Cancel-PendingQuit
            $script:ActiveTaskProcess = $proc
            $script:LastElapsedSecond = -1
            $script:TaskCompleteSeen = $false
            $script:TurnRunning = $false
            $script:TurnFinished = $false
            $script:ResumeContinuePending = $false
            $script:LastConfirmAt = $null
            $script:UsageSession = ''
            $script:RunStartedAt = Get-Date
            try { Start-RunProgress -Prompt $script:PendingRunPrompt } catch { Write-UiErrorOnce -Key 'Run card' -Message $_.Exception.Message }
            $script:PendingRunPrompt = ''
            Set-TaskUiState -State 'RUNNING' -ProcessId $proc.ProcessId
            $lblFooterRight.Text = "Active PID: $($proc.ProcessId)"
        }
        else {
            $script:BackgroundProcs.Add($proc)
        }
    }
    catch {
        Write-ConsoleLine -Tag $Tag -Stream 'DANGER' -Message ('Failed to launch DeskPilot AI: ' + $_.Exception.Message)
        if ($null -ne $proc) { try { $proc.Dispose() } catch { Write-Verbose 'Dispose failed.' } }
        if ($IsMainTask) { Set-TaskUiState -State 'READY' }
    }
}

# ============================================================================
# Live microphone level graph (Voice Mode runs only)
# ============================================================================
$script:MicMeter      = $null
$script:MicBars       = New-Object 'System.Collections.Generic.List[System.Windows.Shapes.Rectangle]'
$script:MicHistory    = New-Object 'System.Collections.Generic.List[double]'
$script:MicBarCount   = 32
$script:MicTimer      = $null

function Initialize-MicGraph {
    if ($script:MicBars.Count -gt 0) { return }
    $canvas = $cnvMicLevel
    $barBrush = New-FrozenBrush '#8B7CFF'
    for ($i = 0; $i -lt $script:MicBarCount; $i++) {
        $r = New-Object System.Windows.Shapes.Rectangle
        $r.Width = 3
        $r.Height = 2
        $r.RadiusX = 1.5
        $r.RadiusY = 1.5
        $r.Fill = $barBrush
        [System.Windows.Controls.Canvas]::SetLeft($r, $i * 5)
        [System.Windows.Controls.Canvas]::SetTop($r, 11)
        [void]$canvas.Children.Add($r)
        [void]$script:MicBars.Add($r)
        [void]$script:MicHistory.Add(0.0)
    }
    $script:MicTimer = New-Object System.Windows.Threading.DispatcherTimer
    $script:MicTimer.Interval = [TimeSpan]::FromMilliseconds(60)
    $script:MicTimer.Add_Tick({
            try {
                $running = ($null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.IsRunning)
                if (-not $running -or $null -eq $script:MicMeter) { Stop-MicGraph; return }
                $script:MicHistory.RemoveAt(0)
                $script:MicHistory.Add($script:MicMeter.Level)
                $h = $cnvMicLevel.Height
                for ($i = 0; $i -lt $script:MicBars.Count; $i++) {
                    $bh = [Math]::Max(2.0, $script:MicHistory[$i] * $h)
                    $script:MicBars[$i].Height = $bh
                    [System.Windows.Controls.Canvas]::SetTop($script:MicBars[$i], ($h - $bh) / 2)
                }
            }
            catch { Write-Verbose 'mic graph tick' }
        })
}

function Start-MicGraph {
    try {
        if ($null -eq $script:MicMeter) {
            if (-not ('DeskPilotSpeech.MicMeter' -as [type])) {
                Add-Type -TypeDefinition ([System.IO.File]::ReadAllText((Join-Path $script:WhisperDir 'MicMeter.cs'))) -IgnoreWarnings
            }
            $script:MicMeter = New-Object DeskPilotSpeech.MicMeter
        }
        Initialize-MicGraph
        if ($script:MicMeter.Start()) {
            $bdrMicLevel.Visibility = [System.Windows.Visibility]::Visible
            $script:MicTimer.Start()
        }
        else {
            Write-ConsoleLine -Tag 'VOICE' -Stream 'WARN' -Message ('Voice level graph unavailable: ' + $script:MicMeter.LastError)
        }
    }
    catch { Write-ConsoleLine -Tag 'VOICE' -Stream 'WARN' -Message ('Voice level graph unavailable: ' + $_.Exception.GetBaseException().Message) }
}

function Stop-MicGraph {
    try { if ($null -ne $script:MicTimer) { $script:MicTimer.Stop() } } catch { Write-Verbose 'mic timer' }
    try { if ($null -ne $script:MicMeter) { $script:MicMeter.Stop() } } catch { Write-Verbose 'mic meter' }
    try { $bdrMicLevel.Visibility = [System.Windows.Visibility]::Collapsed } catch { Write-Verbose 'mic graph hide' }
    for ($i = 0; $i -lt $script:MicHistory.Count; $i++) { $script:MicHistory[$i] = 0.0 }
}

# ============================================================================
# DeskPilot pill (always-on-top status bar)
# ============================================================================
if (-not ('DeskPilotPillWin' -as [type])) {
    try {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DeskPilotPillWin {
    [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int i);
    [DllImport("user32.dll")] static extern int SetWindowLong(IntPtr h, int i, int v);
    // Clicking the pill must not take focus away from the app DeskPilot is working in.
    public static void NoActivate(IntPtr h) { int ex = GetWindowLong(h, -20); SetWindowLong(h, -20, ex | 0x08000000 | 0x00000080); }
    // Text Only and idle: allow focus so a task can be typed into the pill.
    public static void SetNoActivate(IntPtr h, bool on) { int ex = GetWindowLong(h, -20); if (on) ex |= 0x08000000; else ex &= ~0x08000000; SetWindowLong(h, -20, ex | 0x00000080); }
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr GetProp(IntPtr h, string name);
    // True while any engine shows its own pill. The engine marks that window with the property DeskDive.Pill.
    public static bool EnginePillVisible() {
        bool found = false;
        EnumWindows((h, l) => { if (IsWindowVisible(h) && GetProp(h, "DeskDive.Pill") != IntPtr.Zero) { found = true; return false; } return true; }, IntPtr.Zero);
        return found;
    }
}
'@ -ErrorAction Stop
    }
    catch { Write-Verbose 'Pill no-activate helper unavailable.' }
}
$script:Pill = $null
$script:PillBars = New-Object 'System.Collections.Generic.List[System.Windows.Shapes.Rectangle]'
$script:PillMoved = $false
$script:PillHwnd = [IntPtr]::Zero
$script:PillNoActivate = $true
$script:PillPrompt = $null
$script:PillSpeak = $null   # set by Initialize-Pill; voice hotkey registers before the pill exists
$script:PillPromptOpen = $true   # Text Only opens with the task box showing
$script:PillWasRunning = $false
$script:PillTimer = $null

function Update-PillHint {
    if ($null -eq $script:PillPrompt) { return }
    if ([string]::IsNullOrEmpty($script:PillPrompt.Text)) { $script:PillHint.Visibility = [System.Windows.Visibility]::Visible }
    else { $script:PillHint.Visibility = [System.Windows.Visibility]::Collapsed }
}

function Start-PillTask {
    $text = ([string]$script:PillPrompt.Text).Trim()
    if ($text.Length -eq 0) { return }
    Invoke-RunTask -PromptOverride $text
    $started = (($null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.IsRunning) -or $null -ne $script:VoiceStartup)
    if ($started) { $script:PillPrompt.Clear() }
}

function Open-PillPrompt {
    param([bool]$Open)
    $script:PillPromptOpen = $Open
    Update-Pill
    if ($Open) {
        try { [void]$script:Pill.Activate(); [void]$script:PillPrompt.Focus(); [void][System.Windows.Input.Keyboard]::Focus($script:PillPrompt) } catch { Write-Verbose 'pill focus' }
    }
}

function Initialize-Pill {
    if ($null -ne $script:Pill) { return }
    $p = New-XamlWindow -Xaml $script:PillXaml
    $script:Pill = $p
    $script:PillDot = Get-UiElement $p 'ElpPillDot'
    $script:PillStatus = Get-UiElement $p 'TxtPillStatus'
    $script:PillCanvas = Get-UiElement $p 'CnvPillMic'
    $script:PillMutedBadge = Get-UiElement $p 'BdrPillMuted'
    $script:PillMuteBtn = Get-UiElement $p 'BtnPillMute'
    $script:PillMuteIcon = Get-UiElement $p 'TxtPillMuteIcon'
    $script:PillMutedMark = Get-UiElement $p 'PthPillMuted'
    $script:PillStop = Get-UiElement $p 'BtnPillStop'
    $script:PillPromptPanel = Get-UiElement $p 'GrdPillPrompt'
    $script:PillPrompt = Get-UiElement $p 'TxtPillPrompt'
    $script:PillHint = Get-UiElement $p 'TxtPillHint'
    $script:PillRun = Get-UiElement $p 'BtnPillRun'
    $script:PillEdit = Get-UiElement $p 'BtnPillEdit'
    $script:PillMode = Get-UiElement $p 'BtnPillMode'
    $script:PillModeIcon = Get-UiElement $p 'TxtPillModeIcon'
    $script:PillSpeak = Get-UiElement $p 'BtnPillSpeak'
    if (-not [string]::IsNullOrWhiteSpace($script:ActiveVoiceHotkeyText)) {
        $script:PillSpeak.ToolTip = ('Speak a task (voice hotkey: {0})' -f $script:ActiveVoiceHotkeyText)
    }
    $script:PillPrompt.Add_TextChanged({ Update-PillHint })
    $script:PillPrompt.Add_PreviewKeyDown({
            param($src, $evt)
            if ($evt.Key -eq [System.Windows.Input.Key]::Return) { $evt.Handled = $true; Invoke-Safely 'Pill run' { Start-PillTask } }
            elseif ($evt.Key -eq [System.Windows.Input.Key]::Escape) {
                $evt.Handled = $true
                if ([string]::IsNullOrEmpty($script:PillPrompt.Text)) { Open-PillPrompt -Open $false } else { $script:PillPrompt.Clear() }
            }
        })
    $script:PillRun.Add_Click({ Invoke-Safely 'Pill run' { Start-PillTask } })
    $script:PillEdit.Add_Click({ Invoke-Safely 'Pill edit' { Open-PillPrompt -Open (-not $script:PillPromptOpen) } })
    $script:PillSpeak.Add_Click({ Invoke-Safely 'Pill speak' { Invoke-VoiceHotkey } })
    $script:PillMode.Add_Click({
            Invoke-Safely 'Pill mode' {
                if ($null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.IsRunning) { return }
                if ($rdoVoiceMode.IsChecked -eq $true) { $rdoTextOnly.IsChecked = $true; Open-PillPrompt -Open $true }
                else { Invoke-VoiceHotkey }
            }
        })
    $bar = New-FrozenBrush '#8B7CFF'
    for ($i = 0; $i -lt 12; $i++) {
        $r = New-Object System.Windows.Shapes.Rectangle
        $r.Width = 2.5; $r.Height = 2; $r.RadiusX = 1.25; $r.RadiusY = 1.25; $r.Fill = $bar
        [System.Windows.Controls.Canvas]::SetLeft($r, $i * 4)
        [System.Windows.Controls.Canvas]::SetTop($r, 7)
        [void]$script:PillCanvas.Children.Add($r)
        [void]$script:PillBars.Add($r)
    }
    $p.Add_SourceInitialized({
            param($s, $e)
            try {
                $script:PillHwnd = (New-Object System.Windows.Interop.WindowInteropHelper $s).Handle
                [DeskPilotPillWin]::NoActivate($script:PillHwnd)
                $script:PillNoActivate = $true
            } catch { Write-Verbose 'pill style' }
        })
    $p.Add_SizeChanged({ param($s, $e) if (-not $script:PillMoved) { Set-PillPosition } })
    $p.Add_MouseLeftButtonDown({
            param($s, $e)
            try { $s.DragMove(); $script:PillMoved = $true } catch { Write-Verbose 'pill drag' }
        })
    $script:PillStop.Add_Click({ Invoke-Safely 'Pill stop' { Invoke-EmergencyStop -Source 'pill' } })
    $script:PillMuteBtn.Add_Click({ Invoke-Safely 'Mute' { Set-VoiceMute -Muted (-not ($script:VoiceMuted -eq $true)) } })
    $script:PillTimer = New-Object System.Windows.Threading.DispatcherTimer
    $script:PillTimer.Interval = [TimeSpan]::FromMilliseconds(120)
    $script:PillTimer.Add_Tick({ try { Update-Pill } catch { Write-UiErrorOnce -Key 'Pill update' -Message $_.Exception.Message } })
}

function Set-PillPosition {
    if ($null -eq $script:Pill) { return }
    $wa = [System.Windows.SystemParameters]::WorkArea
    $w = $script:Pill.ActualWidth
    if ($w -le 0) { return }
    $script:Pill.Left = $wa.Left + ($wa.Width - $w) / 2
    $script:Pill.Top = $wa.Top + 8
}

function Set-PillVisible {
    param([bool]$Visible)
    if ($Visible) {
        Initialize-Pill
        if (-not $script:Pill.IsVisible) { $script:Pill.Show(); Set-PillPosition }
        $script:PillTimer.Start()
        Update-Pill
    }
    elseif ($null -ne $script:Pill) {
        $script:PillTimer.Stop()
        $script:Pill.Hide()
    }
}

function Set-VoiceMute {
    param([bool]$Muted)
    $script:VoiceMuted = $Muted
    if ($null -ne $script:SpeechHost) { try { $script:SpeechHost.Muted = $Muted } catch { Write-Verbose 'mute flag' } }
    if ($Muted) { Write-ConsoleLine -Tag 'VOICE' -Stream 'WARN' -Message 'Microphone muted: DeskPilot ignores what it hears until you unmute on the pill.' }
    else { Write-ConsoleLine -Tag 'VOICE' -Stream 'OK' -Message 'Microphone unmuted: DeskPilot is listening again.' }
    Update-Pill
}

function Set-PillShown {
    param($Element, [bool]$Shown)
    if ($Shown) { $Element.Visibility = [System.Windows.Visibility]::Visible } else { $Element.Visibility = [System.Windows.Visibility]::Collapsed }
}

function Update-Pill {
    if ($null -eq $script:Pill) { return }
    $running = ($null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.IsRunning)
    $wasRunning = $script:PillWasRunning
    if ($running -and -not $wasRunning) { $script:PillPromptOpen = $false }
    if (-not $running -and $wasRunning -and $rdoVoiceMode.IsChecked -ne $true) { $script:PillPromptOpen = $true }
    $script:PillWasRunning = $running
    # One pill: ours hides during a run, and whenever any engine pill is on screen (for example Terminal UI,
    # or an engine that is still closing), and comes back when that pill is gone.
    $enginePill = $false
    try { $enginePill = [DeskPilotPillWin]::EnginePillVisible() } catch { Write-UiErrorOnce -Key 'Pill check' -Message $_.Exception.Message }
    if ($chkShowHud.IsChecked -eq $true -and ($running -or $enginePill)) {
        if ($script:Pill.IsVisible) { $script:Pill.Hide() }
        return
    }
    if (-not $script:Pill.IsVisible -and $chkShowHud.IsChecked -eq $true) { $script:Pill.Show() }
    $text = 'Ready'
    $dot = '#34D399'
    if ($running) {
        $dot = '#8B7CFF'
        $text = 'Working...'
        if ($null -ne $script:CurrentRun -and -not [string]::IsNullOrWhiteSpace([string]$script:CurrentRun.Last)) {
            $text = ([string]$script:CurrentRun.Last) -replace '^\s*DeskPilot AI:\s*', '' -replace '\s+', ' '
        }
        if ($text -match '^Paused') { $dot = '#FBBF24' }
        if ($text -match '^Working on it') { $text = 'Working...' }
    }
    elseif ($lblRunHeading.Text -match '^LAST RUN: (.+)$') {
        $last = $Matches[1]
        if ($last -match 'NEEDS YOU') { $dot = '#FBBF24'; $text = 'Needs you' }
        elseif ($last -match 'STOP') { $text = 'Stopped' }
        elseif ($last -match 'FAIL') { $dot = '#F87171'; $text = 'Failed' }
        elseif ($last -match 'COMPLETE') { $text = 'Done' }
        $text = $text + '  (last run)'
        if ($text -eq 'Ready  (last run)') { $text = 'Ready' }
    }
    $voiceMode = ($rdoVoiceMode.IsChecked -eq $true)
    $idle = (-not $running -and $null -eq $script:VoiceStartup)
    $typing = ($idle -and -not $voiceMode -and $script:PillPromptOpen)
    Set-PillShown $script:PillStatus (-not $typing)
    Set-PillShown $script:PillPromptPanel $typing
    Set-PillShown $script:PillRun $typing
    if ($typing) { Update-PillHint }
    Set-PillShown $script:PillEdit ($idle -and -not $voiceMode)
    if ($script:PillPromptOpen) { $script:PillEdit.ToolTip = 'Hide the task box' } else { $script:PillEdit.ToolTip = 'Type a task' }
    # Only an open task box may take keyboard focus; otherwise clicks never steal it.
    $wantNoActivate = (-not $typing)
    if ($script:PillHwnd -ne [IntPtr]::Zero -and $wantNoActivate -ne $script:PillNoActivate) {
        try { [DeskPilotPillWin]::SetNoActivate($script:PillHwnd, $wantNoActivate); $script:PillNoActivate = $wantNoActivate } catch { Write-Verbose 'pill focus style' }
    }
    Set-PillShown $script:PillMode $idle
    if ($voiceMode) { $script:PillModeIcon.Text = [string][char]0xE765; $script:PillMode.ToolTip = 'Switch to Text Only' }
    else { $script:PillModeIcon.Text = [string][char]0xE720; $script:PillMode.ToolTip = 'Speak a task: DeskPilot listens right away' }
    Set-PillShown $script:PillSpeak ($idle -and $voiceMode)
    if ($voiceMode -and $null -ne $script:VoiceStartup) { $text = 'Getting ready to listen...' }
    elseif ($voiceMode -and $idle -and $text -eq 'Ready') { $text = 'Click the mic to talk' }
    $script:PillStatus.Text = $text
    $script:PillStatus.ToolTip = $text
    $script:PillDot.Fill = New-FrozenBrush $dot
    Set-PillShown $script:PillStop $running
    Set-PillShown $script:PillCanvas ($voiceMode -and $running)
    # Mute exists only during a run. While idle, the one microphone icon always means "listen now".
    Set-PillShown $script:PillMuteBtn ($voiceMode -and $running)
    Set-PillShown $script:PillMutedBadge ($voiceMode -and $running -and ($script:VoiceMuted -eq $true))
    if (-not $voiceMode) { return }
    Set-PillShown $script:PillMutedMark ($script:VoiceMuted -eq $true)
    if ($script:VoiceMuted) {
        # Always a microphone; muted adds the circle with a slash.
        $script:PillMuteBtn.Foreground = New-FrozenBrush '#FBBF24'
        $script:PillMuteBtn.ToolTip = 'Muted. Click to unmute'
    }
    else {
        # Listening: the plain microphone.
        $script:PillMuteBtn.ClearValue([System.Windows.Controls.Control]::ForegroundProperty)
        $script:PillMuteBtn.ToolTip = 'Mute the microphone'
    }
    $meterOn = ($null -ne $script:MicMeter -and $script:MicMeter.IsRunning)
    $color = '#8B7CFF'
    if ($script:VoiceMuted -or -not $meterOn) { $color = '#52525B' }
    $brush = New-FrozenBrush $color
    $h = $script:PillCanvas.Height
    $n = $script:PillBars.Count
    $hist = $script:MicHistory
    for ($i = 0; $i -lt $n; $i++) {
        $v = 0.0
        $k = $hist.Count - $n + $i
        if ($meterOn -and $k -ge 0 -and $k -lt $hist.Count) { $v = [double]$hist[$k] }
        $bh = [Math]::Max(2.0, [Math]::Min($h, $v * $h))
        $script:PillBars[$i].Height = $bh
        $script:PillBars[$i].Fill = $brush
        [System.Windows.Controls.Canvas]::SetTop($script:PillBars[$i], ($h - $bh) / 2)
    }
}

# ============================================================================
# First-run setup on a new PC: default config + an API key for any provider
# ============================================================================
$script:ApiKeyXaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="DeskPilot AI - Connect your AI account"
        Width="580" Height="440" ResizeMode="NoResize"
        WindowStartupLocation="CenterOwner"
        Background="#111114" Foreground="#F4F4F5"
        FontFamily="Segoe UI Variable Text, Segoe UI"
        ShowInTaskbar="False" UseLayoutRounding="True">
    <Window.Resources>
<!--@SHARED_RESOURCES@-->
    </Window.Resources>
    <Border Background="#1A1A1F" BorderBrush="#2C2C34" BorderThickness="1" CornerRadius="16" Margin="16" Padding="24,20">
        <StackPanel>
            <TextBlock x:Name="LblKeyStep" Text="ONE-TIME SETUP" Foreground="#8B7CFF" FontSize="12" FontWeight="SemiBold" Margin="0,0,0,6"/>
            <TextBlock x:Name="LblKeyTitle" Text="Connect your AI account" Foreground="#F4F4F5" FontSize="20" FontWeight="SemiBold" Margin="0,0,0,10"/>
            <StackPanel x:Name="PnlKeyProvider" Orientation="Horizontal" Margin="0,0,0,10">
                <TextBlock Text="AI service" Foreground="#A1A1AA" FontSize="13" VerticalAlignment="Center" Margin="0,0,10,0"/>
                <ComboBox x:Name="CmbKeyProvider" Width="300" Style="{StaticResource DarkComboBoxStyle}"/>
            </StackPanel>
            <TextBlock x:Name="LblKeyHelp" Foreground="#D4D4D8" FontSize="13" TextWrapping="Wrap" Margin="0,0,0,12" Text=""/>
            <PasswordBox x:Name="PwdApiKey" Height="38" FontSize="14" Padding="10,8" Background="#0C0C0F" Foreground="#F4F4F5" BorderBrush="#2C2C34"/>
            <TextBlock x:Name="LblApiKeyStatus" Text="" Foreground="#F87171" FontSize="12" Margin="0,8,0,0" TextWrapping="Wrap"/>
            <Grid Margin="0,14,0,0">
                <Grid.ColumnDefinitions>
                    <ColumnDefinition Width="*"/>
                    <ColumnDefinition Width="Auto"/>
                </Grid.ColumnDefinitions>
                <StackPanel Grid.Column="0" Orientation="Horizontal">
                    <Button x:Name="BtnApiKeyLater" Content="Later" Style="{StaticResource GhostButtonStyle}" IsCancel="True" Margin="0,0,8,0"/>
                    <Button x:Name="BtnApiKeyGet" Content="Get a key" Style="{StaticResource GhostButtonStyle}"/>
                </StackPanel>
                <Button x:Name="BtnApiKeySave" Grid.Column="1" Content="Save key" Style="{StaticResource PrimaryButtonStyle}" MinWidth="110" IsDefault="True"/>
            </Grid>
        </StackPanel>
    </Border>
</Window>
'@

function Test-ApiKeyPresent {
    # True when the provider DeskPilot AI currently uses already has a key (or needs none we know of).
    if (-not (Test-Path -LiteralPath $script:DeskDiveExe -PathType Leaf)) { return $true }
    $id = 'openrouter'
    if ($null -ne $script:Config -and -not [string]::IsNullOrWhiteSpace($script:Config.EffectiveProvider)) { $id = $script:Config.EffectiveProvider }
    if ($null -eq (Get-ProviderInfo $id)) { return $true }
    return (Test-ProviderHasKey -Id $id -SavedNames (Get-SavedCredentialNames))
}

function Save-ApiKey {
    # Hands the key to the engine on standard input, so it never appears in a command line or log.
    param([string]$Name, [string]$Key)
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $script:DeskDiveExe
    $psi.Arguments = 'credential set --stdin ' + $Name + ' --json'
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $p = [System.Diagnostics.Process]::Start($psi)
    $p.StandardInput.WriteLine($Key)
    $p.StandardInput.Close()
    $out = $p.StandardOutput.ReadToEnd()
    [void]$p.WaitForExit(10000)
    return ($p.ExitCode -eq 0 -and $out -match '"stored"\s*:\s*true')
}

function Show-ApiKeyWindow {
    # -ProviderId: add/replace the key for one provider (from the API Keys window).
    # -FirstRun: pick any provider; after saving, DeskPilot AI switches to it.
    param([string]$ProviderId, [switch]$FirstRun)
    $dialog = New-XamlWindow -Xaml $script:ApiKeyXaml
    $dialog.Owner = $window
    if ($null -ne $window.Icon) { $dialog.Icon = $window.Icon }
    Set-DarkTitleBar -Target $dialog
    $keyBox  = Get-UiElement $dialog 'PwdApiKey'
    $status  = Get-UiElement $dialog 'LblApiKeyStatus'
    $help    = Get-UiElement $dialog 'LblKeyHelp'
    $title   = Get-UiElement $dialog 'LblKeyTitle'
    $step    = Get-UiElement $dialog 'LblKeyStep'
    $combo   = Get-UiElement $dialog 'CmbKeyProvider'
    $pnlProv = Get-UiElement $dialog 'PnlKeyProvider'
    $save    = Get-UiElement $dialog 'BtnApiKeySave'
    $later   = Get-UiElement $dialog 'BtnApiKeyLater'
    $getKey  = Get-UiElement $dialog 'BtnApiKeyGet'

    foreach ($p in $script:ProviderCatalog) { [void]$combo.Items.Add($p.Label) }
    $state = @{ Info = $null }
    $pick = {
        $state.Info = $script:ProviderCatalog[[Math]::Max(0, $combo.SelectedIndex)]
        $help.Text = ('Create a key at {0} and paste it below. It is stored privately on this PC by the engine and never shown again.' -f $state.Info.KeyUrl)
        $status.Text = ''
    }
    $combo.Add_SelectionChanged({ & $pick })

    $startIndex = 0
    if (-not [string]::IsNullOrEmpty($ProviderId)) {
        for ($i = 0; $i -lt $script:ProviderCatalog.Count; $i++) { if ($script:ProviderCatalog[$i].Id -eq $ProviderId) { $startIndex = $i } }
    }
    $combo.SelectedIndex = $startIndex
    & $pick
    if (-not $FirstRun) {
        $pnlProv.Visibility = [System.Windows.Visibility]::Collapsed
        $step.Text = 'API KEY'
        $title.Text = ('{0} key' -f $state.Info.Label)
        $later.Content = 'Cancel'
    }

    $getKey.Add_Click({ try { Start-Process $state.Info.KeyUrl } catch { Write-Verbose 'open url' } })
    $save.Add_Click({
            $info = $state.Info
            $key = $keyBox.Password.Trim()
            if ($key.Length -lt 10) { $status.Text = 'That does not look like an API key. Paste the whole key.'; return }
            $ok = $false
            try { $ok = Save-ApiKey -Name $info.Id -Key $key } catch { $ok = $false }
            $keyBox.Clear()
            $key = $null
            if (-not $ok) { $status.Text = 'The key could not be saved. Try again.'; return }
            Write-ConsoleLine -Tag 'KEYS' -Stream 'OK' -Message ('{0} key saved privately on this PC.' -f $info.Label)
            [void](Add-ProviderSection -Id $info.Id)
            if ($FirstRun -and $info.Id -ne $script:Config.EffectiveProvider) { Set-BrainProvider -Id $info.Id }
            $dialog.Close()
        })
    $later.Add_Click({
            if ($FirstRun) { Write-ConsoleLine -Tag 'KEYS' -Stream 'WARN' -Message 'No API key yet. Runs will fail until you add one with the API Keys button.' }
            $dialog.Close()
        })
    $dialog.Add_ContentRendered({ [void]$keyBox.Focus() })
    [void]$dialog.ShowDialog()
}

# ============================================================================
# API keys for several providers (stored by the engine, never shown or logged)
# ============================================================================
function Remove-VerifiedCredential {
    param([string]$Id)
    try {
        $null = & $script:DeskDiveExe credential remove $Id --json 2>$null
        if ($LASTEXITCODE -ne 0) { return $false }
        $json = & $script:DeskDiveExe credential list --json 2>$null | Out-String
        if ($LASTEXITCODE -ne 0) { return $false }
        $parsed = $json | ConvertFrom-Json -ErrorAction Stop
        if ($null -eq $parsed -or @($parsed.PSObject.Properties.Name) -notcontains 'credentials') { return $false }
        # @() keeps a single remaining name as an array; PowerShell 5.1 would otherwise unwrap it to a string.
        $names = @($parsed.credentials)
        foreach ($name in $names) {
            if ($name -isnot [string] -or $name -eq $Id) { return $false }
        }
        return $true
    } catch { return $false }
}

function Get-SavedCredentialNames {
    if (-not (Test-Path -LiteralPath $script:DeskDiveExe -PathType Leaf)) { return @() }
    try {
        $json = & $script:DeskDiveExe credential list --json 2>$null | Out-String
        return @(($json | ConvertFrom-Json).credentials)
    }
    catch { return @() }
}

function Test-ProviderHasKey {
    param([string]$Id, [string[]]$SavedNames)
    $info = Get-ProviderInfo $Id
    if ($null -ne $info -and -not [string]::IsNullOrEmpty([Environment]::GetEnvironmentVariable($info.KeyEnv))) { return $true }
    return (@($SavedNames) -contains $Id)
}

function Add-ProviderSection {
    # Adds [providers.<id>] through the engine (it appends a clean section and never touches keys).
    param([string]$Id)
    $info = Get-ProviderInfo $Id
    if ($null -eq $info) { return $false }
    $state = Read-DeskDiveConfigState
    if (@($state.Providers) -contains $Id -and $Id -ne 'openrouter') { return $true }
    if ($Id -eq 'openrouter') {
        try {
            $ed = [DeskDiveGuiHost2.TomlEditor]::Parse(([DeskDiveGuiHost2.TextFileCodec]::Read($script:ConfigPath)).Text)
            if (@($ed.GetProviderNames()) -contains 'openrouter') { return $true }
        }
        catch { Write-Verbose 'config read' }
    }
    try {
        [void](New-Item -ItemType Directory -Force -Path $script:ConfigBackupDir)
        Copy-Item -LiteralPath $script:ConfigPath -Destination (Join-Path $script:ConfigBackupDir ('deskdive.toml.{0}.pre-add-{1}.bak' -f (Get-Date -Format 'yyyyMMdd-HHmmss'), $Id))
    }
    catch { Write-Verbose 'config backup' }
    $out = & $script:DeskDiveExe provider add $Id --kind $info.Kind --endpoint $info.Endpoint --model $info.DefaultModel `
        --api-key-env $info.KeyEnv --credential-name $Id --json --config $script:ConfigPath 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0) {
        Write-ConsoleLine -Tag 'KEYS' -Stream 'WARN' -Message ('Could not add the {0} provider to the config: {1}' -f $info.Label, $out.Trim())
        return $false
    }
    Write-ConsoleLine -Tag 'KEYS' -Stream 'OK' -Message ('Added the {0} provider to the config.' -f $info.Label)
    return $true
}

function Set-BrainProvider {
    # Points [routing].brain at a provider and its default model (used by first-run setup).
    param([string]$Id)
    $info = Get-ProviderInfo $Id
    if ($null -eq $info) { return }
    $ctx = @{ Provider = $Id; ProviderSegment = (ConvertTo-TomlKeySegment $Id); Model = $info.DefaultModel }
    $mutator = {
        param($ed, $c)
        $ed.SetString(('providers.' + $c.ProviderSegment), 'model', $c.Model)
        $ed.SetString('routing', 'brain.provider', $c.Provider)
        $ed.SetString('routing', 'brain.model', $c.Model)
    }
    try {
        [void](Invoke-DeskDiveConfigUpdate -Description ('provider ' + $Id) -Mutator $mutator -Context $ctx)
        Write-ConsoleLine -Tag 'KEYS' -Stream 'OK' -Message ('DeskPilot AI now uses {0} ({1}).' -f $info.Label, $info.DefaultModel)
    }
    catch { Write-ConsoleLine -Tag 'KEYS' -Stream 'WARN' -Message ('Could not switch provider: ' + $_.Exception.Message) }
    Update-ConfigUi
}

$script:ApiKeysXaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="DeskPilot AI - API Keys"
        Width="720" Height="560" ResizeMode="NoResize"
        WindowStartupLocation="CenterOwner"
        Background="#111114" Foreground="#F4F4F5"
        FontFamily="Segoe UI Variable Text, Segoe UI"
        ShowInTaskbar="False" UseLayoutRounding="True">
    <Window.Resources>
<!--@SHARED_RESOURCES@-->
    </Window.Resources>
    <Border Background="#1A1A1F" BorderBrush="#2C2C34" BorderThickness="1" CornerRadius="16" Margin="16" Padding="22,18">
        <Grid>
            <Grid.RowDefinitions>
                <RowDefinition Height="Auto"/>
                <RowDefinition Height="*"/>
                <RowDefinition Height="Auto"/>
            </Grid.RowDefinitions>
            <StackPanel Grid.Row="0" Margin="0,0,0,12">
                <TextBlock Text="API KEYS" Style="{StaticResource SectionTitleStyle}"/>
                <TextBlock Foreground="#A1A1AA" FontSize="12.5" TextWrapping="Wrap" Margin="0,6,0,0"
                           Text="Add a key for each AI service you want to use. Keys are stored privately by the engine and are never shown again. After adding one, pick the provider in the AI PROVIDER &amp; MODEL box."/>
            </StackPanel>
            <ScrollViewer Grid.Row="1" VerticalScrollBarVisibility="Auto">
                <StackPanel x:Name="PnlKeyRows"/>
            </ScrollViewer>
            <Button x:Name="BtnKeysClose" Grid.Row="2" Content="Close" Style="{StaticResource GhostButtonStyle}" HorizontalAlignment="Right" Margin="0,12,0,0" IsCancel="True"/>
        </Grid>
    </Border>
</Window>
'@

function Show-ApiKeysWindow {
    $dialog = New-XamlWindow -Xaml $script:ApiKeysXaml
    $dialog.Owner = $window
    if ($null -ne $window.Icon) { $dialog.Icon = $window.Icon }
    Set-DarkTitleBar -Target $dialog
    $rows = Get-UiElement $dialog 'PnlKeyRows'
    $closeBtn = Get-UiElement $dialog 'BtnKeysClose'
    $closeBtn.Add_Click({ $dialog.Close() })
    $ghost = $dialog.FindResource('GhostButtonStyle')

    $fill = {
        $rows.Children.Clear()
        $saved = Get-SavedCredentialNames
        foreach ($info in $script:ProviderCatalog) {
            $has = Test-ProviderHasKey -Id $info.Id -SavedNames $saved
            $g = New-Object System.Windows.Controls.Grid
            $g.Margin = '0,0,0,8'
            foreach ($w in '*', 'Auto', 'Auto', 'Auto') {
                $cd = New-Object System.Windows.Controls.ColumnDefinition
                $cd.Width = [System.Windows.GridLength](New-Object System.Windows.GridLengthConverter).ConvertFromString($w)
                [void]$g.ColumnDefinitions.Add($cd)
            }
            $txt = New-Object System.Windows.Controls.StackPanel
            [void]$txt.Children.Add((New-DetailText -Text $info.Label -Color '#F4F4F5' -Size 13.5 -Weight 'SemiBold'))
            if ($has) { [void]$txt.Children.Add((New-DetailText -Text 'Key saved' -Color '#34D399' -Size 11.5)) }
            else { [void]$txt.Children.Add((New-DetailText -Text 'No key' -Color '#71717A' -Size 11.5)) }
            [System.Windows.Controls.Grid]::SetColumn($txt, 0)
            [void]$g.Children.Add($txt)

            $id = $info.Id
            $url = $info.KeyUrl
            $get = New-Object System.Windows.Controls.Button
            $get.Content = 'Get a key'; $get.Style = $ghost; $get.Margin = '0,0,8,0'; $get.ToolTip = $url
            $get.Tag = $url
            $get.Add_Click({ param($s, $e) try { Start-Process ([string]$s.Tag) } catch { Write-Verbose 'open url' } })
            [System.Windows.Controls.Grid]::SetColumn($get, 1); [void]$g.Children.Add($get)

            $set = New-Object System.Windows.Controls.Button
            $set.Content = $(if ($has) { 'Replace key' } else { 'Add key' }); $set.Style = $ghost; $set.Margin = '0,0,8,0'
            $set.Tag = $id
            $set.Add_Click({ param($s, $e) Show-ApiKeyWindow -ProviderId ([string]$s.Tag); & $fill })
            [System.Windows.Controls.Grid]::SetColumn($set, 2); [void]$g.Children.Add($set)

            $rm = New-Object System.Windows.Controls.Button
            $rm.Content = 'Remove'; $rm.Style = $ghost; $rm.IsEnabled = (@($saved) -contains $id)
            $rm.Tag = $info
            $rm.Add_Click({
                    param($s, $e)
                    $label = $s.Tag.Label; $rid = $s.Tag.Id
                    $answer = Show-Dialog -Text ("Delete the saved {0} key from this PC?`n`nThis cannot be undone; you would need to paste the key again." -f $label) `
                        -Buttons ([System.Windows.MessageBoxButton]::YesNo) -Icon ([System.Windows.MessageBoxImage]::Warning)
                    if ($answer -eq [System.Windows.MessageBoxResult]::Yes) {
                        if (-not (Remove-VerifiedCredential $rid)) {
                            Write-ConsoleLine -Tag 'KEYS' -Stream 'WARN' -Message 'Removal could not be verified. Refresh the saved provider list.'
                            return
                        }
                        Write-ConsoleLine -Tag 'KEYS' -Stream 'OK' -Message ('Removed the saved {0} key.' -f $label)
                        & $fill
                    }
                })
            [System.Windows.Controls.Grid]::SetColumn($rm, 3); [void]$g.Children.Add($rm)
            [void]$rows.Children.Add($g)
        }
    }
    & $fill
    [void]$dialog.ShowDialog()
    Update-ConfigUi
}

# ============================================================================
# Spoken replies (text and voice runs): Windows' built-in offline voice reads the result aloud
# ============================================================================
$script:Synth = $null
function Get-ReplySynth {
    if ($null -eq $script:Synth) {
        Add-Type -AssemblyName System.Speech
        $s = New-Object System.Speech.Synthesis.SpeechSynthesizer
        $s.SetOutputToDefaultAudioDevice()
        $script:Synth = $s
    }
    return $script:Synth
}

function Stop-SpokenReply {
    if ($null -ne $script:Synth) { try { $script:Synth.SpeakAsyncCancelAll() } catch { Write-Verbose 'speech cancel' } }
}

function Invoke-SpokenReply {
    param([string]$Text)
    if ([string]::IsNullOrWhiteSpace($Text)) { return }
    try {
        $s = Get-ReplySynth
        $s.SpeakAsyncCancelAll()
        [void]$s.SpeakAsync($Text)
    }
    catch { Write-ConsoleLine -Tag 'VOICE' -Stream 'WARN' -Message ('Could not read the reply aloud: ' + $_.Exception.Message) }
}

function ConvertTo-SpokenText {
    # Joins the answer's lines into plain sentences: no markdown marks, code fences or web addresses.
    param([string[]]$Lines)
    $parts = New-Object 'System.Collections.Generic.List[string]'
    foreach ($line in $Lines) {
        $t = ([string]$line) -replace '^\s*DeskPilot AI:\s*', '' -replace '\b(TASK_COMPLETE|CONTINUE_TASK)\b', ''
        $t = $t -replace '^\s*(```.*|[-=_*|\s:]+)$', '' -replace '^\s*(#{1,6}|>|[-*+])\s+', ''
        $t = $t -replace '\[([^\]]+)\]\([^)]*\)', '$1' -replace 'https?://\S+', 'link' -replace '\*\*|__|`', ''
        $t = ($t -replace '\s*\|\s*', ', ' -replace '\s+', ' ').Trim(' ', ',')
        if ($t.Length -eq 0) { continue }
        if ($t -notmatch '[.!?:;,]["'')\]]?$') { $t += '.' }
        $parts.Add($t)
    }
    return ($parts.ToArray() -join ' ')
}

function Get-SpokenReplyText {
    param($Run, [string]$Result)
    if ($Run['ModeSwitched'] -eq $true) { return '' }
    if ($Result -eq 'Stopped' -or $Run.UserEnded -eq $true) {
        # A typed run you stopped yourself needs no announcement.
        if ($Run.IsVoice -eq $true) { return 'Stopped.' }
        return ''
    }
    $t = ''
    if ($Result -eq 'Completed' -and $Run.Answer.Count -gt 0) { $t = ConvertTo-SpokenText -Lines $Run.Answer.ToArray() }
    elseif ($Run.Updates -gt 0 -and [string]$Run.Last -notmatch '^(Working on it|The engine sent no progress)') { $t = ConvertTo-SpokenText -Lines @([string]$Run.Last) }
    if ($Result -eq 'Completed') {
        if ($t.Length -eq 0) { return 'The model finished without giving an answer.' }
    }
    elseif ($Result -ne 'Needs you') { $t = ('The task did not finish. ' + $t).Trim() }
    # About half a minute of speech; longer answers stop at a sentence end.
    $max = 400
    if ($t.Length -gt $max) {
        $cut = $t.Substring(0, $max).LastIndexOf('. ')
        if ($cut -lt 120) { $cut = $t.Substring(0, $max).LastIndexOf(' ') }
        if ($cut -lt 1) { $cut = $max - 1 }
        if ([char]::IsHighSurrogate($t[$cut])) { $cut-- }
        $t = $t.Substring(0, $cut + 1).TrimEnd() + ' The rest is in the console.'
    }
    return $t
}

# ============================================================================
# Voice hotkey: start a spoken task from any window
# ============================================================================
$script:VoiceHotkey = $null
$script:VoiceHotkeySource = $null
$script:VoiceHotkeyHook = $null
$script:ActiveVoiceHotkeyText = ''
$script:VoiceHotkeyFallbacks = @('Ctrl+Alt+Space', 'Ctrl+Alt+V')

function Register-VoiceHotkey {
    try {
        $hwnd = (New-Object System.Windows.Interop.WindowInteropHelper($window)).EnsureHandle()
        if ($null -eq $script:VoiceHotkey) {
            $script:VoiceHotkey = New-Object DeskDiveGuiHost2.GlobalHotkey(($script:HotkeyId + 1))
            $source = [System.Windows.Interop.HwndSource]::FromHwnd($hwnd)
            if ($null -eq $source) { throw 'No HwndSource for the main window.' }
            $hook = [System.Delegate]::CreateDelegate([System.Windows.Interop.HwndSourceHook], $script:VoiceHotkey, 'WndProc')
            $source.AddHook($hook)
            $script:VoiceHotkeySource = $source
            $script:VoiceHotkeyHook = $hook
        }
        $candidates = New-Object 'System.Collections.Generic.List[string]'
        foreach ($c in (@($script:GuiPrefs.VoiceHotkey) + $script:VoiceHotkeyFallbacks)) {
            if (-not [string]::IsNullOrWhiteSpace($c) -and -not $candidates.Contains($c)) { $candidates.Add($c) }
        }
        foreach ($combo in $candidates) {
            $parsed = ConvertFrom-HotkeyString $combo
            if ($null -eq $parsed) { continue }
            if ($script:VoiceHotkey.TryRegister($hwnd, $parsed.Modifiers, $parsed.VirtualKey)) {
                $script:ActiveVoiceHotkeyText = $parsed.Display
                $rdoVoiceMode.ToolTip = ('Speak your task instead of typing it.' + [Environment]::NewLine + 'Hotkey from any window: {0} starts a spoken task.' -f $parsed.Display)
                if ($null -ne $script:PillSpeak) { $script:PillSpeak.ToolTip = ('Speak a task (voice hotkey: {0})' -f $parsed.Display) }
                Write-ConsoleLine -Tag 'HOTKEY' -Stream 'OK' -Message ('Voice hotkey: {0} (from any window: press to speak a task).' -f $parsed.Display)
                return
            }
        }
        Write-ConsoleLine -Tag 'HOTKEY' -Stream 'WARN' -Message 'No voice hotkey could be registered (the key combinations are taken by other apps). Use Voice Mode + Run Task instead.'
    }
    catch { Write-ConsoleLine -Tag 'HOTKEY' -Stream 'WARN' -Message ('Voice hotkey setup failed: ' + $_.Exception.Message) }
}

function Unregister-VoiceHotkey {
    if ($null -ne $script:VoiceHotkeySource -and $null -ne $script:VoiceHotkeyHook) {
        try { $script:VoiceHotkeySource.RemoveHook($script:VoiceHotkeyHook) } catch { Write-Verbose 'RemoveHook failed.' }
    }
    $script:VoiceHotkeySource = $null
    $script:VoiceHotkeyHook = $null
    if ($null -ne $script:VoiceHotkey) {
        try { $script:VoiceHotkey.Dispose() } catch { Write-Verbose 'Hotkey dispose failed.' }
        $script:VoiceHotkey = $null
    }
}

function Invoke-VoiceHotkey {
    $proc = $script:ActiveTaskProcess
    if ($null -ne $proc -and $proc.IsRunning) {
        Write-ConsoleLine -Tag 'VOICE' -Stream 'SYS' -Message ('Task active. Use Stop, Escape or ' + $script:ActiveHotkeyText + '.')
        return
    }
    Stop-SpokenReply
    $rdoVoiceMode.IsChecked = $true
    try { [System.Media.SystemSounds]::Asterisk.Play() } catch { Write-Verbose 'sound' }
    Invoke-RunTask -SpokenOnly
}

# ============================================================================
# Run replays: about one screenshot a second while a task runs (lib\RunRecorder.cs)
# ============================================================================
function Start-RunReplay {
    if ($null -eq $script:CurrentRun -or $chkRecordReplay.IsChecked -ne $true) { return }
    if ($null -eq $script:ReplayRecorder) {
        Write-ConsoleLine -Tag 'REPLAY' -Stream 'WARN' -Message ('Replays are unavailable: ' + $script:ReplayError)
        return
    }
    $root = [IO.Directory]::CreateDirectory($script:ReplaysDir)
    if ($root.Attributes -band [IO.FileAttributes]::ReparsePoint) { return }
    $name = (Get-Date).ToString('yyyyMMdd-HHmmss-fffffff') + '-' + [guid]::NewGuid().ToString('N')
    $folder = Join-Path $root.FullName $name
    $null = New-Item -Path $folder -ItemType Directory -ErrorAction Stop
    if ($script:ReplayRecorder.Start($folder)) { $script:CurrentRun.Replay = $folder }
    else { Write-ConsoleLine -Tag 'REPLAY' -Stream 'WARN' -Message ('Replay recording could not start: ' + $script:ReplayRecorder.LastError) }
}

function Stop-RunReplay {
    if ($null -eq $script:ReplayRecorder -or -not $script:ReplayRecorder.IsRunning) { return 0 }
    return [int]$script:ReplayRecorder.Stop()
}

function Set-ReplayComplete {
    # Only completed recordings get a marker. Interrupted recordings are preserved.
    param([string]$Folder,[int]$ExpectedCount)
    if ($ExpectedCount -le 0) { return }
    $dir = Get-Item -LiteralPath $Folder -ErrorAction Stop
    if ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint) { return }
    if ($dir.Parent.FullName -ne $script:ReplaysDir -or $dir.Name -cnotmatch '^\d{8}-\d{6}-\d{7}-[a-f0-9]{32}$') { return }
    $items = @(Get-ChildItem -LiteralPath $Folder -Force -ErrorAction Stop)
    if (@($items | Where-Object { $_.PSIsContainer -or ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) }).Count) { return }
    $frames = @($items | Sort-Object Name | ForEach-Object { $_.Name })
    if (-not (Test-RecordedFrames -Names $frames -Count $ExpectedCount)) { return }
    $marker = Join-Path $Folder '.deskpilot-complete'
    $file = [IO.File]::Open($marker,[IO.FileMode]::CreateNew)
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes((@($dir.Name) + $frames) -join [char]10)
        $file.Write($bytes,0,$bytes.Length)
    } finally { $file.Dispose() }
}

function Remove-OldReplays {
    if (-not (Test-Path -LiteralPath $script:ReplaysDir -PathType Container)) { return }
    $root = Get-Item -LiteralPath $script:ReplaysDir -ErrorAction Stop
    if ($root.Attributes -band [IO.FileAttributes]::ReparsePoint) { return }
    $keep = @{}
    foreach ($r in $script:RunHistory) {
        if ($r.replay -and $keep.Count -lt $script:MaxReplays) { $keep[$r.replay.TrimEnd('\')] = $true }
    }
    foreach ($d in @(Get-ChildItem -LiteralPath $root.FullName -Directory)) {
        if ($keep.ContainsKey($d.FullName) -or ($d.Attributes -band [IO.FileAttributes]::ReparsePoint)) { continue }
        if ($d.Name -cnotmatch '^\d{8}-\d{6}-\d{7}-[a-f0-9]{32}$') { continue }
        if ($null -ne $script:ReplayRecorder -and $script:ReplayRecorder.IsRunning -and $d.FullName -eq $script:ReplayRecorder.Folder) { continue }
        try {
            $marker = Join-Path $d.FullName '.deskpilot-complete'
            $files = @(Get-ChildItem -LiteralPath $d.FullName -Force -ErrorAction Stop)
            if (@($files | Where-Object { $_.PSIsContainer -or ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $_.Name -notmatch '^(\.deskpilot-complete|[^\\/]+\.jpg)$' }).Count) { continue }
            $frames = @($files | Where-Object { $_.Extension -eq '.jpg' } | Sort-Object Name | ForEach-Object { $_.Name })
            if (-not (Test-RecordedFrames -Names $frames -Count $frames.Count)) { continue }
            $expected = (@($d.Name) + $frames) -join [char]10
            if (-not [IO.File]::Exists($marker) -or [IO.File]::ReadAllText($marker) -cne $expected) { continue }
            foreach ($f in $files) { if ($f.Extension -eq '.jpg') { [IO.File]::Delete($f.FullName) } }
            [IO.File]::Delete($marker)
            [IO.Directory]::Delete($d.FullName,$false)
        } catch { Write-Verbose 'Replay retained due to cleanup error.' }
    }
}

$script:PriceCachePath = Join-Path $script:UserHome '.config\deskdive\model-prices.json'
$script:ModelPrices = $null
$script:PriceWorker = $null
$script:PriceRequest = $null
function Receive-PriceRefresh {
    if ($null -eq $script:PriceRequest -or -not $script:PriceRequest.IsCompleted) { return }
    try {
        $null = $script:PriceWorker.EndInvoke($script:PriceRequest)
        $script:ModelPrices = $null
    } catch { Write-Verbose 'Price refresh failed.' }
    finally {
        $script:PriceWorker.Dispose()
        $script:PriceWorker = $null
        $script:PriceRequest = $null
    }
}
function Get-ModelPrices {
    # OpenRouter's public model list (no key needed), cached for a week. Prices are USD per token.
    Receive-PriceRefresh
    if ($null -ne $script:ModelPrices) { return $script:ModelPrices }
    $prices = @{}
    $fresh = (Test-Path -LiteralPath $script:PriceCachePath) -and ((Get-Item -LiteralPath $script:PriceCachePath).LastWriteTime -gt (Get-Date).AddDays(-7))
    if (-not $fresh -and $null -eq $script:PriceWorker) {
        try {
            $script:PriceWorker = [PowerShell]::Create()
            [void]$script:PriceWorker.AddScript({
                param($path)
                $ErrorActionPreference = 'Stop'
                $r = Invoke-RestMethod -Uri 'https://openrouter.ai/api/v1/models' -TimeoutSec 8
                $slim = @($r.data | ForEach-Object { [pscustomobject]@{ id = $_.id; p = [double]$_.pricing.prompt; c = [double]$_.pricing.completion } })
                if ($slim.Count -gt 0) {
                    $tmp = $path + [guid]::NewGuid().ToString('N')
                    [IO.File]::WriteAllText($tmp,(ConvertTo-Json -InputObject $slim -Compress),(New-Object Text.UTF8Encoding($false)))
                    if ([IO.File]::Exists($path)) { [IO.File]::Replace($tmp,$path,[System.Management.Automation.Language.NullString]::Value) }
                    else { [IO.File]::Move($tmp,$path) }
                }
            }.ToString()).AddArgument($script:PriceCachePath)
            $script:PriceRequest = $script:PriceWorker.BeginInvoke()
        } catch {
            if ($null -ne $script:PriceWorker) { $script:PriceWorker.Dispose() }
            $script:PriceWorker = $null
        }
    }
    try {
        # PowerShell 5.1 returns a JSON array as one object; assign it first so foreach walks the items.
        $list = [System.IO.File]::ReadAllText($script:PriceCachePath) | ConvertFrom-Json
        foreach ($m in $list) { $prices[[string]$m.id] = $m }
    }
    catch { Write-Verbose 'price cache read failed' }
    $script:ModelPrices = $prices
    return $prices
}

function Get-PriceSlug {
    # OpenRouter slug for the model in use (direct providers map through the catalog's vendor prefix).
    if ($null -eq $script:Config -or [string]::IsNullOrWhiteSpace($script:Config.EffectiveModel)) { return '' }
    $m = [string]$script:Config.EffectiveModel
    if ($script:Config.EffectiveProvider -eq 'openrouter') { return $m }
    $info = Get-ProviderInfo $script:Config.EffectiveProvider
    if ($null -eq $info -or [string]::IsNullOrEmpty($info.Vendor)) { return '' }
    if ($info.Id -eq 'anthropic') { $m = [regex]::Replace($m, '(\d)-(\d)$', '$1.$2') }
    # Direct DeepSeek names that OpenRouter lists under a different slug (used only for cost estimates).
    if ($info.Id -eq 'deepseek' -and $script:DeepSeekPriceAlias.ContainsKey($m.ToLowerInvariant())) {
        return [string]$script:DeepSeekPriceAlias[$m.ToLowerInvariant()]
    }
    return ($info.Vendor + '/' + $m)
}

$script:DeepSeekPriceAlias = @{
    'deepseek-flash'               = 'deepseek/deepseek-v4.1-flash-1214'
    'deepseek-v4-flash'            = 'deepseek/deepseek-v4.1-flash-1214'
    'deepseek-v4-flash-vision-exp' = 'deepseek/deepseek-v4.1-flash-1214'
}

function Get-RunCostUsd {
    # The engine's own cost log (micro-dollars) when it has a price; otherwise tokens x OpenRouter list price.
    param([DateTime]$Since, [string]$PriceSlug, [datetime]$Until = (Get-Date))
    $inTok = 0.0
    $outTok = 0.0
    $sinceMs = ([DateTimeOffset]$Since.ToUniversalTime()).ToUnixTimeMilliseconds()
    $untilMs = ([DateTimeOffset]$Until.ToUniversalTime()).ToUnixTimeMilliseconds()
    if ($script:NativeCore) { return Get-NativeRunCost $Since $sinceMs $untilMs $PriceSlug }
    $session = ''
    $sourceDir = '' 
    $total = 0.0
    $found = $false
    foreach ($dir in @((Join-Path $script:UserHome '.config\deskpilot\telemetry'), (Join-Path $script:UserHome '.config\deskdive\telemetry'))) {
        if (-not (Test-Path -LiteralPath $dir)) { continue }
        foreach ($f in @(Get-ChildItem -LiteralPath $dir -Filter 'usage-*.jsonl' -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -ge $Since.AddMinutes(-1) })) {
            foreach ($raw in [System.IO.File]::ReadLines($f.FullName)) {
                if ([string]::IsNullOrWhiteSpace($raw)) { continue }
                try { $u = $raw | ConvertFrom-Json } catch { continue }
                $stamp = Get-JsonProperty $u 'timestamp_ms'
                if ($null -eq $stamp -or [long]$stamp -lt $sinceMs -or [long]$stamp -gt $untilMs) { continue }
                $id = [string](Get-JsonProperty $u 'session_id' '')
                if ($sourceDir -and ($sourceDir -ne $dir -or $session -cne $id)) { return $null }
                $session = $id
                $sourceDir = $dir
                $amount = Get-JsonProperty $u 'micro_usd'
                if ($null -ne $amount -and [string]$amount -ne '') { $total += [double]$amount / 1000000.0; $found = $true; continue }
                $inTok += [double](Get-JsonProperty $u 'input_tokens' 0)
                $outTok += [double](Get-JsonProperty $u 'output_tokens' 0)
            }
        }
    }
    if (($inTok + $outTok) -gt 0) {
        if (-not $PriceSlug) { return $null }
        $p = (Get-ModelPrices)[$PriceSlug]
        if ($null -ne $p) { $total += $inTok * [double]$p.p + $outTok * [double]$p.c; $found = $true } else { return $null }
    }
    if (-not $found) { return $null }
    return [Math]::Round($total, 5)
}

$script:ReplayXaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="DeskPilot AI - Replay"
        Width="1180" Height="780" MinWidth="700" MinHeight="460"
        WindowStartupLocation="CenterOwner"
        Background="#111114" Foreground="#F4F4F5"
        FontFamily="Segoe UI Variable Text, Segoe UI"
        ShowInTaskbar="False" ResizeMode="CanResizeWithGrip" UseLayoutRounding="True">
    <Window.Resources>
<!--@SHARED_RESOURCES@-->
    </Window.Resources>
    <Grid Margin="16">
        <Grid.RowDefinitions>
            <RowDefinition Height="Auto"/>
            <RowDefinition Height="*"/>
            <RowDefinition Height="Auto"/>
        </Grid.RowDefinitions>
        <TextBlock x:Name="LblReplayTitle" Grid.Row="0" Foreground="#D4D4D8" FontSize="13" TextTrimming="CharacterEllipsis" Margin="2,0,0,10"/>
        <Border Grid.Row="1" Background="#0C0C0F" BorderBrush="#2C2C34" BorderThickness="1" CornerRadius="12" Padding="6">
            <Image x:Name="ImgReplay" Stretch="Uniform" RenderOptions.BitmapScalingMode="HighQuality"/>
        </Border>
        <Grid Grid.Row="2" Margin="0,12,0,0">
            <Grid.ColumnDefinitions>
                <ColumnDefinition Width="Auto"/>
                <ColumnDefinition Width="*"/>
                <ColumnDefinition Width="Auto"/>
            </Grid.ColumnDefinitions>
            <StackPanel Grid.Column="0" Orientation="Horizontal">
                <Button x:Name="BtnReplayPlay" Content="&#x25B6;  Play" Style="{StaticResource PrimaryButtonStyle}" MinWidth="96" Margin="0,0,10,0"/>
                <ComboBox x:Name="CmbReplaySpeed" Width="76" Style="{StaticResource DarkComboBoxStyle}" Margin="0,0,12,0" ToolTip="Playback speed (1x = real time)"/>
            </StackPanel>
            <Slider x:Name="SldReplay" Grid.Column="1" VerticalAlignment="Center" Minimum="0" IsSnapToTickEnabled="True" TickFrequency="1" Margin="0,0,12,0"/>
            <StackPanel Grid.Column="2" Orientation="Horizontal">
                <TextBlock x:Name="LblReplayPos" Foreground="#A1A1AA" FontSize="12" VerticalAlignment="Center" MinWidth="120" Margin="0,0,10,0"/>
                <Button x:Name="BtnReplayFolder" Content="Open Folder" Style="{StaticResource GhostButtonStyle}" Margin="0,0,8,0"/>
                <Button x:Name="BtnReplayClose" Content="Close" Style="{StaticResource GhostButtonStyle}" IsCancel="True"/>
            </StackPanel>
        </Grid>
    </Grid>
</Window>
'@

function Show-ReplayWindow {
    param([string]$Folder, [string]$Title)
    $frames = @()
    if (-not [string]::IsNullOrEmpty($Folder) -and (Test-Path -LiteralPath $Folder -PathType Container)) {
        $frames = @(Get-ChildItem -LiteralPath $Folder -Filter '*.jpg' | Sort-Object Name | ForEach-Object { $_.FullName })
    }
    if ($frames.Count -eq 0) {
        [void](Show-Dialog -Text 'This run has no replay (it was not recorded, or its replay was cleaned up).' -Icon ([System.Windows.MessageBoxImage]::Information))
        return
    }
    $dialog = New-XamlWindow -Xaml $script:ReplayXaml
    $dialog.Owner = $window
    if ($null -ne $window.Icon) { $dialog.Icon = $window.Icon }
    Set-DarkTitleBar -Target $dialog
    $img    = Get-UiElement $dialog 'ImgReplay'
    $slider = Get-UiElement $dialog 'SldReplay'
    $play   = Get-UiElement $dialog 'BtnReplayPlay'
    $speed  = Get-UiElement $dialog 'CmbReplaySpeed'
    $pos    = Get-UiElement $dialog 'LblReplayPos'
    $lblHead = Get-UiElement $dialog 'LblReplayTitle'
    $open   = Get-UiElement $dialog 'BtnReplayFolder'
    $close  = Get-UiElement $dialog 'BtnReplayClose'
    $lblHead.Text = $Title
    $lblHead.ToolTip = $Title

    $state = @{ Frames = $frames; Playing = $false }
    $slider.Maximum = $frames.Count - 1
    foreach ($s in '1x', '2x', '4x', '8x') { [void]$speed.Items.Add($s) }
    $speed.SelectedIndex = 1

    $timer = New-Object System.Windows.Threading.DispatcherTimer
    $timer.Interval = [TimeSpan]::FromMilliseconds(500)
    $showFrame = {
        param([int]$i)
        try {
            $bmp = New-Object System.Windows.Media.Imaging.BitmapImage
            $bmp.BeginInit()
            $bmp.CacheOption = [System.Windows.Media.Imaging.BitmapCacheOption]::OnLoad
            $bmp.UriSource = New-Object System.Uri($state.Frames[$i])
            $bmp.EndInit()
            $bmp.Freeze()
            $img.Source = $bmp
        }
        catch { Write-Verbose 'frame load' }
        $pos.Text = '{0} / {1}   ({2})' -f ($i + 1), $state.Frames.Count, (Format-RunDuration ([TimeSpan]::FromSeconds($i)))
    }
    $setPlaying = {
        param([bool]$on)
        $state.Playing = $on
        if ($on) { $play.Content = [string][char]0x275A + [char]0x275A + '  Pause'; $timer.Start() }
        else { $play.Content = [string][char]0x25B6 + '  Play'; $timer.Stop() }
    }
    $slider.Add_ValueChanged({ & $showFrame ([int]$slider.Value) })
    $timer.Add_Tick({
            if ($slider.Value -ge $slider.Maximum) { & $setPlaying $false; return }
            $slider.Value = $slider.Value + 1
        })
    $play.Add_Click({
            if ($state.Playing) { & $setPlaying $false; return }
            if ($slider.Value -ge $slider.Maximum) { $slider.Value = 0 }
            & $setPlaying $true
        })
    $speed.Add_SelectionChanged({
            $factor = [int](([string]$speed.SelectedItem).TrimEnd('x'))
            if ($factor -lt 1) { $factor = 1 }
            $timer.Interval = [TimeSpan]::FromMilliseconds([Math]::Max(40, 1000 / $factor))
        })
    $open.Add_Click({ try { Start-Process explorer.exe -ArgumentList ('"{0}"' -f $Folder) } catch { Write-Verbose 'open folder' } })
    $close.Add_Click({ $dialog.Close() })
    $dialog.Add_Closed({ $timer.Stop() })
    & $showFrame 0
    $timer.Interval = [TimeSpan]::FromMilliseconds(500)
    [void]$dialog.ShowDialog()
}

# ============================================================================
# Model scoreboard (built from Run History)
# ============================================================================
function ConvertFrom-RunDuration {
    param([string]$Text)
    $parts = @(([string]$Text).Split(':') | ForEach-Object { $n = 0; [void][int]::TryParse($_, [ref]$n); $n })
    if ($parts.Count -eq 3) { return $parts[0] * 3600 + $parts[1] * 60 + $parts[2] }
    if ($parts.Count -eq 2) { return $parts[0] * 60 + $parts[1] }
    return 0
}

function Get-ModelScores {
    $groups = @{}
    foreach ($r in $script:RunHistory) {
        $m = [string]$r.model
        if ([string]::IsNullOrWhiteSpace($m)) { $m = 'Earlier runs (model not recorded)' }
        if (-not $groups.ContainsKey($m)) {
            $groups[$m] = [pscustomobject]@{ Model = $m; Runs = 0; Completed = 0; Clicks = 0; Landed = 0; Secs = 0; Cost = 0.0; CostRuns = 0 }
        }
        $g = $groups[$m]
        $g.Runs++
        if ($r.result -eq 'Completed') { $g.Completed++ }
        $c = $r.clicks
        $l = $r.landed
        if ($null -eq $c -or [string]$c -eq '') {
            $c = 0; $l = 0
            if ([string]$r.summary -match '(\d+)/(\d+) clicks landed') { $l = [int]$Matches[1]; $c = [int]$Matches[2] }
        }
        $g.Clicks += [int]$c
        $g.Landed += [int]$l
        $g.Secs += (ConvertFrom-RunDuration ([string]$r.duration))
        if ($null -ne $r.cost -and [string]$r.cost -ne '') { $g.Cost += [double]$r.cost; $g.CostRuns++ }
    }
    return @($groups.Values | Sort-Object @{ Expression = { $_.Model -notlike 'Earlier runs*' }; Descending = $true }, @{ Expression = { if ($_.Clicks -gt 0) { $_.Landed / $_.Clicks } else { -1 } }; Descending = $true }, @{ Expression = 'Runs'; Descending = $true })
}

$script:ScoreboardXaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="DeskPilot AI - Model Scoreboard"
        Width="900" Height="560" MinWidth="700" MinHeight="380"
        WindowStartupLocation="CenterOwner"
        Background="#111114" Foreground="#F4F4F5"
        FontFamily="Segoe UI Variable Text, Segoe UI"
        ShowInTaskbar="False" ResizeMode="CanResizeWithGrip" UseLayoutRounding="True">
    <Window.Resources>
<!--@SHARED_RESOURCES@-->
    </Window.Resources>
    <Border Background="#1A1A1F" BorderBrush="#2C2C34" BorderThickness="1" CornerRadius="16" Margin="16" Padding="22,18">
        <Grid>
            <Grid.RowDefinitions>
                <RowDefinition Height="Auto"/>
                <RowDefinition Height="*"/>
                <RowDefinition Height="Auto"/>
            </Grid.RowDefinitions>
            <StackPanel Grid.Row="0" Margin="0,0,0,14">
                <TextBlock Text="MODEL SCOREBOARD" Style="{StaticResource SectionTitleStyle}"/>
                <TextBlock x:Name="LblScoreNote" Foreground="#A1A1AA" FontSize="12.5" TextWrapping="Wrap" Margin="0,6,0,0"/>
            </StackPanel>
            <ScrollViewer Grid.Row="1" VerticalScrollBarVisibility="Auto">
                <Grid x:Name="GrdScores"/>
            </ScrollViewer>
            <Button x:Name="BtnScoreClose" Grid.Row="2" Content="Close" Style="{StaticResource GhostButtonStyle}" HorizontalAlignment="Right" Margin="0,12,0,0" IsCancel="True"/>
        </Grid>
    </Border>
</Window>
'@

function Show-ScoreboardWindow {
    $dialog = New-XamlWindow -Xaml $script:ScoreboardXaml
    $dialog.Owner = $window
    if ($null -ne $window.Icon) { $dialog.Icon = $window.Icon }
    Set-DarkTitleBar -Target $dialog
    $grid  = Get-UiElement $dialog 'GrdScores'
    $note  = Get-UiElement $dialog 'LblScoreNote'
    $close = Get-UiElement $dialog 'BtnScoreClose'
    $close.Add_Click({ $dialog.Close() })

    $scores = Get-ModelScores
    $note.Text = ('How each model has done on this PC, from the last {0} runs in Run History. "Clicks landed" counts clicks the engine confirmed hit their target; it is the best sign of a model that can drive the desktop. Best first.' -f $script:RunHistory.Count)
    foreach ($w in '*', '60', '80', '140', '80', '90') {
        $cd = New-Object System.Windows.Controls.ColumnDefinition
        $cd.Width = [System.Windows.GridLength](New-Object System.Windows.GridLengthConverter).ConvertFromString($w)
        [void]$grid.ColumnDefinitions.Add($cd)
    }
    $row = 0
    $addCell = {
        param([int]$r, [int]$c, [string]$text, [string]$color, [string]$weight)
        $tb = New-DetailText -Text $text -Color $color -Size 12.5 -Weight $weight -Margin '0,0,10,10'
        [System.Windows.Controls.Grid]::SetRow($tb, $r)
        [System.Windows.Controls.Grid]::SetColumn($tb, $c)
        [void]$grid.Children.Add($tb)
    }
    $addRow = {
        $rd = New-Object System.Windows.Controls.RowDefinition
        $rd.Height = [System.Windows.GridLength]::Auto
        [void]$grid.RowDefinitions.Add($rd)
    }
    & $addRow
    $i = 0
    foreach ($h in 'MODEL', 'RUNS', 'FINISHED', 'CLICKS LANDED', 'AVG TIME', 'AVG COST') { & $addCell 0 $i $h '#8B7CFF' 'Bold'; $i++ }
    if ($scores.Count -eq 0) {
        & $addRow
        & $addCell 1 0 'No runs yet. Run a few tasks and come back.' '#71717A' 'Normal'
    }
    foreach ($s in $scores) {
        $row++
        & $addRow
        $landedText = '-'
        $landedColor = '#71717A'
        if ($s.Clicks -gt 0) {
            $pct = [int][Math]::Round(100.0 * $s.Landed / $s.Clicks)
            $landedText = '{0}%  ({1}/{2})' -f $pct, $s.Landed, $s.Clicks
            $landedColor = $(if ($pct -ge 80) { '#34D399' } elseif ($pct -ge 50) { '#FBBF24' } else { '#F87171' })
        }
        $cost = '-'
        if ($s.CostRuns -gt 0) { $cost = '${0:0.000}' -f ($s.Cost / $s.CostRuns) }
        & $addCell $row 0 $s.Model '#F4F4F5' 'SemiBold'
        & $addCell $row 1 ([string]$s.Runs) '#D4D4D8' 'Normal'
        & $addCell $row 2 ('{0}/{1}' -f $s.Completed, $s.Runs) '#D4D4D8' 'Normal'
        & $addCell $row 3 $landedText $landedColor 'SemiBold'
        & $addCell $row 4 (Format-RunDuration ([TimeSpan]::FromSeconds([int]($s.Secs / [Math]::Max(1, $s.Runs))))) '#D4D4D8' 'Normal'
        & $addCell $row 5 $cost '#D4D4D8' 'Normal'
    }
    [void]$dialog.ShowDialog()
}

# ============================================================================
# Manual screen recording (Start/Stop Recording buttons)
# The engine's recorder lives in its background service, which cannot run at the same time as a
# task, and the service listens to the microphone. It is started with speech turned off.
# ============================================================================
$script:ManualRecording = $false

function Start-ManualRecording {
    Cancel-VoiceStartup
    if ($null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.IsRunning) {
        Write-ConsoleLine -Tag 'RECORD' -Stream 'WARN' -Message 'Screen recording cannot start while a task runs. Each run is saved as a replay automatically (Run History > Watch Replay).'
        return
    }
    $rc = Join-Path (Split-Path -Parent $script:ConfigPath) 'recorder.toml'
    $text = [System.IO.File]::ReadAllText($script:ConfigPath) -replace '(?m)^speech\s*=.*$', 'speech = "disabled"'
    [System.IO.File]::WriteAllText($rc, $text, (New-Object System.Text.UTF8Encoding($false)))
    $script:ManualRecording = $true
    Start-DeskDiveAsync -Arguments @('daemon', 'start', '--config', $rc) -Tag 'RECORD'
    $t = New-Object System.Windows.Threading.DispatcherTimer
    $t.Interval = [TimeSpan]::FromMilliseconds(3000)
    $t.Add_Tick({
            param($sender, $e)
            $sender.Stop()
            Invoke-Safely 'Start recording' {
                Start-DeskDiveAsync -Arguments @('record', 'start') -Tag 'RECORD'
                Write-ConsoleLine -Tag 'RECORD' -Stream 'SYS' -Message ('Recording the screen. Movies are saved in ' + $script:RecordingsDir)
            }
        })
    $t.Start()
}

function Stop-ManualRecording {
    param([switch]$Blocking)
    if ($Blocking) {
        if (-not $script:ManualRecording) { return }
        try {
            $wd = Split-Path -Parent $script:DeskDiveExe
            [void][DeskDiveGuiHost2.AsyncQuickRunner]::RunBlocking('RECORD', $script:DeskDiveExe, 'record stop', $wd, 15000)
            [void][DeskDiveGuiHost2.AsyncQuickRunner]::RunBlocking('RECORD', $script:DeskDiveExe, 'daemon stop', $wd, 10000)
        }
        finally {
            $script:ManualRecording = $false
        }
        return
    }
    Start-DeskDiveAsync -Arguments @('record', 'stop') -Tag 'RECORD'
    if ($script:ManualRecording) {
        $t = New-Object System.Windows.Threading.DispatcherTimer
        $t.Interval = [TimeSpan]::FromMilliseconds(4000)
        $t.Add_Tick({
                param($sender, $e)
                $sender.Stop()
                Invoke-Safely 'Stop recording' { Start-DeskDiveAsync -Arguments @('daemon', 'stop') -Tag 'RECORD'; Request-LatestRecordingScan }
            })
        $t.Start()
        $script:ManualRecording = $false
    }
}

$script:VoiceStartup = $null
function Cancel-VoiceStartup {
    if ($null -eq $script:VoiceStartup) { return }
    $script:VoiceStartup = $null
    if ($null -eq $script:ActiveTaskProcess) { Set-TaskUiState -State 'READY' }
}

function Receive-VoiceStartup {
    $pending = $script:VoiceStartup
    if ($null -eq $pending) { return }
    if ($script:EmergencyInProgress -or $null -ne $script:ActiveTaskProcess -or
        $rdoVoiceMode.IsChecked -ne $true -or (-not $pending.SpokenOnly -and $pending.Text -cne $txtPrompt.Text)) {
        Cancel-VoiceStartup
        Write-ConsoleLine -Tag 'VOICE' -Stream 'SYS' -Message 'Voice request cancelled before launch because the task changed.'
        return
    }
    if (-not $pending.Work.IsCompleted) { return }
    Cancel-VoiceStartup
    if ($pending.Work.IsFaulted -or $pending.Work.IsCanceled -or -not $pending.Work.Result) {
        Write-ConsoleLine -Tag 'VOICE' -Stream 'WARN' -Message 'Speech recognition unavailable. Voice task not started. Retry or select Text Only.'
        return
    }
    Invoke-RunTask -SpokenOnly:([bool]$pending.SpokenOnly) -SpeechReady
}

function Invoke-RunTask {
    param([string]$PromptOverride, [switch]$SpokenOnly, [switch]$SpeechReady)
    if ($null -ne $script:VoiceStartup) { return }
    if ($script:EmergencyInProgress) { return }
    if ($null -ne $script:ActiveTaskProcess -and -not $script:ActiveTaskProcess.IsRunning) {
        Write-ConsoleLine -Tag 'TASK' -Stream 'SYS' -Message 'The previous run is finishing. Wait for Ready before starting another.'
        return
    }
    if ($null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.IsRunning) {
        Write-ConsoleLine -Tag 'SYS' -Stream 'WARN' -Message 'A task is already running. Click EMERGENCY STOP (or press the hotkey) to abort it.'
        return
    }

    Stop-SpokenReply
    if ($script:ManualRecording) {
        Write-ConsoleLine -Tag 'RECORD' -Stream 'WARN' -Message 'Stopping the screen recording first: the engine cannot record and run a task at the same time. This run is saved as a replay instead.'
        Stop-ManualRecording -Blocking
    }
    $promptText = $txtPrompt.Text
    if (-not $SpokenOnly -and -not $SpeechReady -and -not $PSBoundParameters.ContainsKey('PromptOverride') -and
        $rdoVoiceMode.IsChecked -eq $true -and $script:PromptHistory.Count -gt 0 -and
        ([string]$promptText).Trim() -ceq $script:PromptHistory[0]) {
        # The box still holds the last task that ran. In Voice Mode, listen instead of repeating it.
        $SpokenOnly = $true
        Write-ConsoleLine -Tag 'VOICE' -Stream 'SYS' -Message 'Listening for a spoken task. The old text in the task box is ignored.'
    }
    if ($SpokenOnly) { $promptText = '' }
    elseif ($PSBoundParameters.ContainsKey('PromptOverride')) {
        $promptText = $PromptOverride
        $txtPrompt.Text = $PromptOverride
    }
    $isVoice = ($rdoVoiceMode.IsChecked -eq $true)
    if ([string]::IsNullOrWhiteSpace($promptText) -and -not $isVoice) {
        Write-ConsoleLine -Tag 'SYS' -Stream 'WARN' -Message 'Enter a task prompt before running DeskPilot AI (or switch to Voice Mode and speak it).'
        [void]$txtPrompt.Focus()
        return
    }

    $trimmedPrompt = ([string]$promptText).Trim()
    if ($trimmedPrompt.Length -gt $script:MaxPromptChars) {
        Write-ConsoleLine -Tag 'SYS' -Stream 'WARN' -Message ('The prompt is {0} characters; the limit is {1}. Shorten it and try again.' -f $trimmedPrompt.Length, $script:MaxPromptChars)
        return
    }

    $argsList = New-Object 'System.Collections.Generic.List[string]'
    $argsList.Add('run')
    if ($rdoTextOnly.IsChecked -eq $true) { $argsList.Add('--text-only') }
    else {
        # Voice Mode: the engine sends what it hears to the built-in Whisper server (see .\whisper).
        if (-not $SpeechReady) {
            if ($null -eq $script:SpeechHost) {
                Write-ConsoleLine -Tag 'VOICE' -Stream 'WARN' -Message 'Speech host unavailable. Retry or select Text Only.'
                return
            }
            $work = $script:SpeechHost.BeginStartup(20000)
            $script:VoiceStartup = @{ Work = $work; Text = $txtPrompt.Text; SpokenOnly = [bool]$SpokenOnly }
            $btnRunTask.IsEnabled = $false
            $btnRunTask.Content = 'Preparing voice...'
            Write-ConsoleLine -Tag 'VOICE' -Stream 'SYS' -Message 'Starting local speech recognition. Press Escape in this window to cancel startup.'
            return
        }
        Write-ConsoleLine -Tag 'VOICE' -Stream 'OK' -Message 'Speech recognition ready. Speak after Listening appears.'
    }
    # With the HUD on, the engine draws the one combined pill during runs (Stop, pencil, Resume,
    # voice bars, click-to-mute); the DeskPilot pill hides until the run ends. DESKPILOT_HUD
    # turns those controls on in engine 0.6.x; older engines ignore it.
    $hudMode = ''
    if ($chkShowHud.IsChecked -ne $true) { $argsList.Add('--headless'); if ($isVoice) { $hudMode = 'voice' } }
    elseif ($rdoVoiceMode.IsChecked -eq $true) { $hudMode = 'voice' }
    else { $hudMode = 'text' }
    if ($trimmedPrompt.Length -gt 0) {
        $argsList.Add('--prompt')
        $argsList.Add($trimmedPrompt)
    }

    if ($null -ne $script:Config -and $script:Config.Exists -and -not [string]::IsNullOrWhiteSpace($script:Config.EffectiveModel)) {
        Write-ConsoleLine -Tag 'TASK' -Stream 'SYS' -Message ('Model: {0} {1} {2}' -f $script:Config.EffectiveProvider, $script:G.Mid, $script:Config.EffectiveModel)
    }

    if ($trimmedPrompt.Length -gt 0) {
        Add-PromptToHistory -Prompt $trimmedPrompt
        $script:PendingRunPrompt = $trimmedPrompt
    }
    else { $script:PendingRunPrompt = '(spoken task - listening for your voice)' }
    # A run always starts listening. Mute is only for the run in progress.
    if ($isVoice) {
        $script:VoiceMuted = $false
        if ($null -ne $script:SpeechHost) {
            $script:SpeechHost.Muted = $false
            $old = $null
            while ($script:SpeechHost.Heard.TryDequeue([ref]$old)) { }
        }
        $script:LastHeard = ''
    }
    # The engine shows its pill before this window is free again, so hide ours first.
    if ($chkShowHud.IsChecked -eq $true -and $null -ne $script:Pill -and $script:Pill.IsVisible) { $script:Pill.Hide() }
    [Environment]::SetEnvironmentVariable('DESKPILOT_HUD', $hudMode, 'Process')
    [Environment]::SetEnvironmentVariable('DESKPILOT_START_MUTED', $null, 'Process')
    try { Start-DeskDiveAsync -Arguments $argsList.ToArray() -Tag 'TASK' -IsMainTask }
    finally {
        [Environment]::SetEnvironmentVariable('DESKPILOT_HUD', $null, 'Process')
        [Environment]::SetEnvironmentVariable('DESKPILOT_START_MUTED', $null, 'Process')
    }
    if ($null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.IsRunning -and $null -ne $script:CurrentRun) {
        $modelLabel = ''
        if ($null -ne $script:Config -and -not [string]::IsNullOrWhiteSpace($script:Config.EffectiveModel)) {
            $modelLabel = [string]$script:Config.EffectiveModel
            if ($script:Config.EffectiveProvider -ne 'openrouter') { $modelLabel = '{0} (direct {1})' -f $modelLabel, $script:Config.EffectiveProvider }
        }
        $script:CurrentRun.Model = $modelLabel
        $script:CurrentRun.PriceSlug = Get-PriceSlug
        $script:CurrentRun.IsVoice = $isVoice
        try { Start-RunReplay } catch { Write-ConsoleLine -Tag 'REPLAY' -Stream 'WARN' -Message ('Replay recording failed: ' + $_.Exception.Message) }
    }
    if ($rdoVoiceMode.IsChecked -eq $true -and $null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.IsRunning) { Start-MicGraph }
}

$script:ResumeCommand = 'Continue the task you were working on before the pause, from where you left off.'
$script:ResumeContinuePending = $false
$script:LastConfirmAt = $null
$script:AutoResumeAfterConfirmSecs = 15
$script:TaskCompleteSeen = $false
$script:RunStartedAt = $null

function Format-RunStep {
    # One readable line per engine step, e.g. "click at 57%, 67% of the screen | landed (checked)".
    param($Step)
    $action = [string]$Step.action
    $where = ''
    $d = $Step.descriptor
    if ($null -ne $d -and $d -isnot [string] -and $null -ne $d.point) {
        $pt = @($d.point)
        if ($pt.Count -ge 2) { $where = ' at {0:0}%, {1:0}% of the screen' -f ([double]$pt[0] * 100), ([double]$pt[1] * 100) }
    }
    elseif ($action -eq 'click' -or $action -eq 'focus') { $where = ' on a named element' }
    $result = switch ([string]$Step.disposition) {
        'verified'           { 'done (checked)' }
        'executed'           { 'done' }
        'applied_unverified' { 'done (not checked)' }
        'failed'             { 'missed' }
        default              { [string]$Step.disposition }
    }
    return '{0}{1} | {2}' -f $action, $where, $result
}

function Get-RunSummaryLines {
    # Reads the engine's per-step telemetry for runs since $Since and reports how the clicks went.
    # Clicks aimed at a screen position work; clicks aimed at a named element ("non_spatial") miss in
    # browsers, so a run full of those gets a hint instead of silently looking "busy".
    param([DateTime]$Since)
    $lines = New-Object 'System.Collections.Generic.List[object]'
    $sinceMs = ([DateTimeOffset]$Since.ToUniversalTime()).ToUnixTimeMilliseconds()
    $untilMs = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    $script:UsageSession = ''
    if ($script:NativeCore) {
        $historyFiles = New-Object 'System.Collections.Generic.List[string]'
        foreach ($app in 'deskpilot','deskdive') {
            $dir = Join-Path $script:UserHome ('.config/' + $app + '/telemetry')
            if (-not (Test-Path -LiteralPath $dir -PathType Container)) { continue }
            foreach ($f in @(Get-ChildItem -LiteralPath $dir -Filter 'history-*.jsonl' -File -ErrorAction Stop)) {
                if ($f.LastWriteTime -ge $Since.AddMinutes(-1)) { $historyFiles.Add($f.FullName) }
            }
        }
        $query = @{start=$sinceMs;end=$untilMs;files=$historyFiles.ToArray()}
        $response = [DeskPilotNative050]::History((ConvertTo-Json -InputObject $query -Depth 3 -Compress))
        if (-not $response) { return ,$lines }
        $stats = $response | ConvertFrom-Json -ErrorAction Stop
        $script:UsageSession = [string]$stats.session
        $script:LastRunSteps = @($stats.lines)
        $script:LastRunStats = @{Steps=$stats.steps;Clicks=$stats.clicks;Landed=$stats.landed;Failed=$stats.failed}
        $script:LastRunShort = '{0} steps, {1}/{2} clicks landed' -f $stats.steps,$stats.landed,$stats.clicks
        $lines.Add(@('SYS',('Run summary: {0}, {1} key/typing steps, {2} failed steps.' -f $script:LastRunShort,$stats.keys,$stats.failed)))
        if ($stats.namedMisses -ge 3 -and $stats.namedMisses -ge $stats.spatial) {
            $lines.Add(@('WARN','Repeated named-element clicks missed. Check that uia_enabled remains false and use a model that clicks by position.'))
        }
        return ,$lines
    }
    $dirs = @(
        (Join-Path $env:USERPROFILE '.config\deskpilot\telemetry'),
        (Join-Path $env:USERPROFILE '.config\deskdive\telemetry')
    ) | Where-Object { Test-Path -LiteralPath $_ }
    $bySession = @{}
    foreach ($dir in $dirs) {
        $files = Get-ChildItem -LiteralPath $dir -Filter 'history-*.jsonl' -ErrorAction SilentlyContinue |
            Where-Object { $_.LastWriteTime -ge $Since.AddMinutes(-1) }
        foreach ($f in $files) {
            foreach ($raw in [System.IO.File]::ReadAllLines($f.FullName)) {
                if ([string]::IsNullOrWhiteSpace($raw)) { continue }
                try { $row = $raw | ConvertFrom-Json } catch { continue }
                if ($null -eq $row.timestamp_ms -or [int64]$row.timestamp_ms -lt $sinceMs -or [int64]$row.timestamp_ms -gt $untilMs) { continue }
                $id = [string]$row.session_id
                $count = @($row.steps).Count
                if (-not $bySession.ContainsKey($id) -or @($bySession[$id].steps).Count -le $count) { $bySession[$id] = $row }
            }
        }
    }
    if ($bySession.Count -ne 1) { return ,$lines }
    $steps = @($bySession.Values | ForEach-Object { @($_.steps) })
    if ($steps.Count -eq 0) { return ,$lines }
    $clicks   = @($steps | Where-Object { $_.action -eq 'click' })
    $spatial  = @($clicks | Where-Object { $_.descriptor -isnot [string] })
    $named    = @($clicks | Where-Object { $_.descriptor -is [string] })
    $landed   = @($clicks | Where-Object { $_.disposition -eq 'verified' -or $_.disposition -eq 'executed' }).Count
    $namedMissed = @($named | Where-Object { $_.disposition -eq 'failed' }).Count
    $keys     = @($steps | Where-Object { $_.action -eq 'key' -or $_.action -eq 'text' }).Count
    $failed   = @($steps | Where-Object { $_.disposition -eq 'failed' }).Count
    $text = 'Run summary: {0} steps; clicks {1} landed of {2}; {3} key/typing steps; {4} failed steps.' -f $steps.Count, $landed, $clicks.Count, $keys, $failed
    $lines.Add(@('SYS', $text))
    $script:LastRunShort = '{0} steps, {1}/{2} clicks landed' -f $steps.Count, $landed, $clicks.Count
    $script:LastRunStats = @{ Steps = $steps.Count; Clicks = $clicks.Count; Landed = $landed; Failed = $failed }
    $script:LastRunSteps = @($steps | Select-Object -First 150 | ForEach-Object { Format-RunStep -Step $_ })
    if ($namedMissed -ge 3 -and $namedMissed -ge $spatial.Count) {
        $lines.Add(@('WARN', ('{0} clicks were aimed at named page elements instead of screen positions and missed. Keep uia_enabled = false in the config, or switch to a model that clicks by position (gemini-3.8-flash does).' -f $namedMissed)))
    }
    return ,$lines
}

$script:RunHistory     = New-Object 'System.Collections.Generic.List[object]'
$script:MaxRunHistory  = 60
$script:PendingRunPrompt = ''
$script:CurrentRun     = $null
$script:LastRunShort   = ''
$script:TurnRunning    = $false
$script:TurnFinished   = $false
$script:PendingQuitTimer = $null
$script:LastStopSource = ''
$script:LastTaskExitCode = 0

function Cancel-PendingQuit {
    $old = $script:PendingQuitTimer
    $script:PendingQuitTimer = $null
    if ($null -ne $old) { $old.Stop(); $old.Tag = $null }
}

function Complete-IdleSession {
    param($Timer)
    $Timer.Stop()
    if (-not [object]::ReferenceEquals($Timer,$script:PendingQuitTimer)) { return }
    $target = $Timer.Tag
    Cancel-PendingQuit
    if ($null -eq $target -or -not [object]::ReferenceEquals($target,$script:ActiveTaskProcess)) { return }
    if (-not $target.IsRunning -or -not $script:TurnFinished -or $script:TurnRunning -or $script:ResumeContinuePending) { return }
    Write-ConsoleLine -Tag 'TASK' -Stream 'OK' -Message 'Task complete; closing the engine session.' -NoScroll
    if (-not $target.SendLine('quit')) { try { $target.StopGracefully(3000) } catch { Write-Verbose 'Stop failed.' } }
}
$script:LastRunSteps   = @()
$script:LastRunStats   = $null

$script:RunHistoryXaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="DeskPilot AI - Run History"
        Width="1000" Height="660" MinWidth="760" MinHeight="460"
        WindowStartupLocation="CenterOwner"
        Background="#111114" Foreground="#F4F4F5"
        FontFamily="Segoe UI Variable Text, Segoe UI"
        ShowInTaskbar="False" ResizeMode="CanResizeWithGrip" UseLayoutRounding="True">
    <Window.Resources>
<!--@SHARED_RESOURCES@-->
    </Window.Resources>
    <Grid Margin="18">
        <Grid.ColumnDefinitions>
            <ColumnDefinition Width="330"/>
            <ColumnDefinition Width="*"/>
        </Grid.ColumnDefinitions>
        <Grid.RowDefinitions>
            <RowDefinition Height="Auto"/>
            <RowDefinition Height="*"/>
            <RowDefinition Height="Auto"/>
        </Grid.RowDefinitions>
        <StackPanel Grid.Row="0" Grid.ColumnSpan="2" Orientation="Horizontal" Margin="0,0,0,12">
            <TextBlock Text="RUN HISTORY" Style="{StaticResource SectionTitleStyle}" VerticalAlignment="Center"/>
            <TextBlock x:Name="LblRunCount" Text="" Foreground="#71717A" FontSize="12" Margin="12,0,0,0" VerticalAlignment="Center"/>
        </StackPanel>
        <Border Grid.Row="1" Grid.Column="0" Background="#0C0C0F" BorderBrush="#2C2C34" BorderThickness="1" CornerRadius="14" Margin="0,0,14,0" Padding="4">
            <ListBox x:Name="LstRuns" Background="Transparent" BorderThickness="0" Foreground="#E4E4E7"
                     ScrollViewer.HorizontalScrollBarVisibility="Disabled">
                <ListBox.ItemContainerStyle>
                    <Style TargetType="ListBoxItem">
                        <Setter Property="Template">
                            <Setter.Value>
                                <ControlTemplate TargetType="ListBoxItem">
                                    <Border x:Name="Bd" Background="Transparent" CornerRadius="10" Padding="12,9" Margin="2,2">
                                        <ContentPresenter/>
                                    </Border>
                                    <ControlTemplate.Triggers>
                                        <Trigger Property="IsMouseOver" Value="True">
                                            <Setter TargetName="Bd" Property="Background" Value="#1C1C22"/>
                                        </Trigger>
                                        <Trigger Property="IsSelected" Value="True">
                                            <Setter TargetName="Bd" Property="Background" Value="#25213F"/>
                                        </Trigger>
                                    </ControlTemplate.Triggers>
                                </ControlTemplate>
                            </Setter.Value>
                        </Setter>
                    </Style>
                </ListBox.ItemContainerStyle>
            </ListBox>
        </Border>
        <Border Grid.Row="1" Grid.Column="1" Background="#0C0C0F" BorderBrush="#2C2C34" BorderThickness="1" CornerRadius="14">
            <ScrollViewer x:Name="ScrRunDetail" VerticalScrollBarVisibility="Auto" Padding="18,16">
                <StackPanel x:Name="PnlRunDetail"/>
            </ScrollViewer>
        </Border>
        <Grid Grid.Row="2" Grid.ColumnSpan="2" Margin="0,14,0,0">
            <StackPanel Orientation="Horizontal" HorizontalAlignment="Left">
                <Button x:Name="BtnRunClear" Content="Clear History" Style="{StaticResource GhostButtonStyle}" Margin="0,0,8,0" ToolTip="Clears the list of runs and their replays."/>
                <Button x:Name="BtnRunScores" Content="Scoreboard" Style="{StaticResource GhostButtonStyle}"/>
            </StackPanel>
            <StackPanel Orientation="Horizontal" HorizontalAlignment="Right">
                <Button x:Name="BtnRunReplay" Content="&#x25B6;  Watch Replay" Style="{StaticResource SecondaryButtonStyle}" Margin="0,0,8,0" IsEnabled="False"/>
                <Button x:Name="BtnRunLoad" Content="Load Prompt" Style="{StaticResource SecondaryButtonStyle}" Margin="0,0,8,0"/>
                <Button x:Name="BtnRunAgain" Content="&#x25B6;  Run Again" Style="{StaticResource PrimaryButtonStyle}" FontSize="12.5" Padding="16,7" Margin="0,0,8,0"/>
                <Button x:Name="BtnRunClose" Content="Close" Style="{StaticResource GhostButtonStyle}" IsCancel="True"/>
            </StackPanel>
        </Grid>
    </Grid>
</Window>
'@

function New-DetailText {
    param([string]$Text, [string]$Color = '#E4E4E7', [double]$Size = 13, [string]$Weight = 'Normal', [string]$Margin = '0,0,0,0')
    $tb = New-Object System.Windows.Controls.TextBlock
    $tb.Text = $Text
    $tb.TextWrapping = [System.Windows.TextWrapping]::Wrap
    $tb.Foreground = New-FrozenBrush $Color
    $tb.FontSize = $Size
    $tb.FontWeight = [System.Windows.FontWeight](New-Object System.Windows.FontWeightConverter).ConvertFromString($Weight)
    $tb.Margin = [System.Windows.Thickness](New-Object System.Windows.ThicknessConverter).ConvertFromString($Margin)
    return $tb
}

function New-DetailBubble {
    # Chat-style bubble: the prompt sits on the right in the accent colour, results on the left.
    param([string]$Title, [string]$Body, [string]$Background, [string]$Align = 'Left')
    $b = New-Object System.Windows.Controls.Border
    $b.Background = New-FrozenBrush $Background
    $b.CornerRadius = New-Object System.Windows.CornerRadius 14
    $b.Padding = New-Object System.Windows.Thickness 14, 10, 14, 11
    $b.Margin = New-Object System.Windows.Thickness 0, 0, 0, 14
    $b.MaxWidth = 560
    $b.HorizontalAlignment = [System.Windows.HorizontalAlignment]$Align
    $sp = New-Object System.Windows.Controls.StackPanel
    [void]$sp.Children.Add((New-DetailText -Text $Title -Color '#A1A1AA' -Size 11 -Weight 'SemiBold' -Margin '0,0,0,4'))
    [void]$sp.Children.Add((New-DetailText -Text $Body -Color '#FAFAFA' -Size 13.5))
    $b.Child = $sp
    return $b
}

function Show-RunDetail {
    param($Panel, $Run)
    $Panel.Children.Clear()
    if ($null -eq $Run) {
        [void]$Panel.Children.Add((New-DetailText -Text 'Select a run on the left.' -Color '#71717A'))
        return
    }
    $when = ''
    try { $when = ([DateTime]::Parse([string]$Run.at)).ToString('dddd MMM d, h:mm tt') } catch { $when = '' }
    [void]$Panel.Children.Add((New-DetailText -Text $when -Color '#71717A' -Size 11.5 -Margin '0,0,0,8'))
    $facts = New-Object 'System.Collections.Generic.List[string]'
    if (-not [string]::IsNullOrWhiteSpace([string]$Run.model)) { $facts.Add('Model: ' + $Run.model) }
    if ($Run.voice -eq $true) { $facts.Add('spoken task') }
    if ($null -ne $Run.cost -and [string]$Run.cost -ne '') { $facts.Add(('cost about ${0:0.0000}' -f [double]$Run.cost)) }
    if ([int]$Run.frames -gt 0) { $facts.Add(('replay: {0} frames' -f $Run.frames)) }
    if ($facts.Count -gt 0) { [void]$Panel.Children.Add((New-DetailText -Text ($facts -join '   |   ') -Color '#A1A1AA' -Size 11.5 -Margin '0,0,0,8')) }
    [void]$Panel.Children.Add((New-DetailBubble -Title 'YOU ASKED' -Body ([string]$Run.prompt) -Background '#2B2752' -Align 'Right'))

    $steps = @($Run.steps | Where-Object { -not [string]::IsNullOrWhiteSpace([string]$_) })
    [void]$Panel.Children.Add((New-DetailText -Text ('STEPS ({0})' -f $steps.Count) -Color '#8B7CFF' -Size 11 -Weight 'Bold' -Margin '0,0,0,8'))
    if ($steps.Count -eq 0) {
        [void]$Panel.Children.Add((New-DetailText -Text 'No step log was recorded for this run.' -Color '#71717A' -Margin '0,0,0,14'))
    }
    else {
        $n = 0
        foreach ($s in $steps) {
            $n++
            $row = New-Object System.Windows.Controls.DockPanel
            $row.Margin = New-Object System.Windows.Thickness 0, 0, 0, 6
            $dotColor = '#34D399'
            if ($s -match '\| missed$') { $dotColor = '#F87171' }
            elseif ($s -match 'not checked') { $dotColor = '#FBBF24' }
            $dot = New-Object System.Windows.Shapes.Ellipse
            $dot.Width = 8; $dot.Height = 8
            $dot.Fill = New-FrozenBrush $dotColor
            $dot.Margin = New-Object System.Windows.Thickness 2, 6, 10, 0
            $dot.VerticalAlignment = [System.Windows.VerticalAlignment]::Top
            [System.Windows.Controls.DockPanel]::SetDock($dot, [System.Windows.Controls.Dock]::Left)
            [void]$row.Children.Add($dot)
            $parts = $s -split ' \| ', 2
            $label = '{0}.  {1}' -f $n, $parts[0]
            if ($parts.Count -gt 1) { $label = '{0}   -   {1}' -f $label, $parts[1] }
            [void]$row.Children.Add((New-DetailText -Text $label -Color '#D4D4D8' -Size 12.5))
            [void]$Panel.Children.Add($row)
        }
        [void]$Panel.Children.Add((New-DetailText -Text '' -Margin '0,0,0,8'))
    }

    $body = '{0} in {1}' -f $Run.result, $Run.duration
    if (-not [string]::IsNullOrWhiteSpace([string]$Run.summary)) { $body += ' | ' + $Run.summary }
    if (-not [string]::IsNullOrWhiteSpace([string]$Run.last)) { $body += [Environment]::NewLine + [Environment]::NewLine + [string]$Run.last }
    $bg = '#16261F'
    if ($Run.result -eq 'Stopped' -or $Run.result -eq 'Needs you') { $bg = '#2A2212' } elseif ($Run.result -ne 'Completed') { $bg = '#2A1616' }
    [void]$Panel.Children.Add((New-DetailBubble -Title 'DESKPILOT AI' -Body $body -Background $bg -Align 'Left'))
}

function Switch-Theme {
    # Every colour is applied when a window is built, so switching saves the choice and reopens
    # the Control Center. Not allowed mid-run: closing would stop the active task.
    if ($null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.IsRunning) {
        Write-ConsoleLine -Tag 'SYS' -Stream 'WARN' -Message 'Finish or stop the current run before switching themes.'
        return
    }
    if ($script:Theme -eq 'light') { $script:Theme = 'dark' } else { $script:Theme = 'light' }
    [void](Save-GuiState)
    $scriptPath = $PSCommandPath
    if ([string]::IsNullOrEmpty($scriptPath)) { $scriptPath = $MyInvocation.ScriptName }
    $env:DESKPILOT_THEME_RESTART = '1'
    try {
        Start-Process -FilePath 'powershell.exe' -ArgumentList @('-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-WindowStyle', 'Hidden', '-File', ('"{0}"' -f $scriptPath)) -WindowStyle Hidden
    }
    finally { Remove-Item Env:\DESKPILOT_THEME_RESTART -ErrorAction SilentlyContinue }
    $window.Close()
}

$script:TutorialSteps = @(
    @{ Title = 'Welcome to DeskPilot AI'
       Body  = "DeskPilot AI controls your mouse and keyboard to carry out tasks you describe in plain English, in any app on your PC.`n`nThis quick tour takes about a minute. It opens each time DeskPilot AI starts until you click Don't show on startup, and the Tour button at the top brings it back any time." },
    @{ Title = '1. Describe a task'
       Body  = "Type what you want done in the Task Prompt box, for example: open Notepad and type a shopping list.`n`nOr click one of the preset chips under the box to fill it in. Then click Run Task (or press Ctrl+Enter)." },
    @{ Title = '2. Pick a model'
       Body  = "The model dropdown chooses which AI does the work. google/gemini-3.8-flash is the default and the best tested.`n`nEach entry shows its price per million tokens. The run summary afterwards tells you how many clicks landed, so you can compare models." },
    @{ Title = '3. Text or Voice'
       Body  = "Text Only runs the prompt you typed.`n`nVoice Mode lets you speak instead. Speech recognition (Whisper) is built in and runs on this PC, so your voice never leaves it. Wait for the engine to say Listening, then talk.`n`nWith Speak replies ticked, the answer is read aloud after typed and spoken tasks.`n`nShortcut: press the voice hotkey (Ctrl+Alt+Space, or Ctrl+Alt+V if another app uses that; the console says which) in any window to start a spoken task." },
    @{ Title = '4. While it runs'
       Body  = "The progress card under the prompt shows what DeskPilot is doing, and the console shows details.`n`nBefore some risky clicks a Confirm card appears with a sound. Click Confirm within 10 seconds and the run carries on by itself.`n`nMouse movement and clicks do not interrupt a run. Use Resume if the engine reports a pause." },
    @{ Title = '5. Stopping a run'
       Body  = "Click Stop or press Escape to end the current run.`n`nFrom any window, Ctrl+Alt+Shift+Escape is the emergency stop (shown on the red button). Mouse movement and clicks do not interrupt a run." },
    @{ Title = '6. History and looks'
       Body  = "Run History lists every past run with its steps and results. You can load a prompt again or rerun it.`n`nThe Light mode / Dark mode button switches themes.`n`nThat's it. Close this tour and try a preset like Open Notepad." }
)

$script:TutorialXaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="DeskPilot AI - Quick Tour"
        Width="560" Height="400" ResizeMode="NoResize"
        WindowStartupLocation="CenterOwner"
        Background="#111114" Foreground="#F4F4F5"
        FontFamily="Segoe UI Variable Text, Segoe UI"
        ShowInTaskbar="False" UseLayoutRounding="True">
    <Window.Resources>
<!--@SHARED_RESOURCES@-->
    </Window.Resources>
    <Border Background="#1A1A1F" BorderBrush="#2C2C34" BorderThickness="1" CornerRadius="16" Margin="16" Padding="24,20">
        <Grid>
            <Grid.RowDefinitions>
                <RowDefinition Height="Auto"/>
                <RowDefinition Height="Auto"/>
                <RowDefinition Height="*"/>
                <RowDefinition Height="Auto"/>
            </Grid.RowDefinitions>
            <TextBlock x:Name="LblTourStep" Grid.Row="0" Text="" Foreground="#8B7CFF" FontSize="12" FontWeight="SemiBold" Margin="0,0,0,6"/>
            <TextBlock x:Name="LblTourTitle" Grid.Row="1" Text="" Foreground="#F4F4F5" FontSize="20" FontWeight="SemiBold" TextWrapping="Wrap" Margin="0,0,0,12"/>
            <TextBlock x:Name="LblTourBody" Grid.Row="2" Text="" Foreground="#D4D4D8" FontSize="13.5" LineHeight="20" TextWrapping="Wrap"/>
            <Grid Grid.Row="3" Margin="0,14,0,0">
                <Grid.ColumnDefinitions>
                    <ColumnDefinition Width="*"/>
                    <ColumnDefinition Width="Auto"/>
                </Grid.ColumnDefinitions>
                <StackPanel Grid.Column="0" Orientation="Horizontal" HorizontalAlignment="Left">
                    <Button x:Name="BtnTourSkip" Content="Close" Style="{StaticResource GhostButtonStyle}" IsCancel="True" Margin="0,0,8,0"/>
                    <Button x:Name="BtnTourStartup" Content="Don't show on startup" Style="{StaticResource GhostButtonStyle}"
                            ToolTip="Stop opening this tour every time DeskPilot AI starts. You can still open it with the Tour button."/>
                </StackPanel>
                <StackPanel Grid.Column="1" Orientation="Horizontal">
                    <Button x:Name="BtnTourBack" Content="Back" Style="{StaticResource SecondaryButtonStyle}" Margin="0,0,8,0" MinWidth="80"/>
                    <Button x:Name="BtnTourNext" Content="Next" Style="{StaticResource PrimaryButtonStyle}" MinWidth="90" IsDefault="True"/>
                </StackPanel>
            </Grid>
        </Grid>
    </Border>
</Window>
'@

function Show-TutorialWindow {
    $dialog = New-XamlWindow -Xaml $script:TutorialXaml
    $dialog.Owner = $window
    if ($null -ne $window.Icon) { $dialog.Icon = $window.Icon }
    Set-DarkTitleBar -Target $dialog
    $lblStep  = Get-UiElement $dialog 'LblTourStep'
    $lblTitle = Get-UiElement $dialog 'LblTourTitle'
    $lblBody  = Get-UiElement $dialog 'LblTourBody'
    $back     = Get-UiElement $dialog 'BtnTourBack'
    $next     = Get-UiElement $dialog 'BtnTourNext'
    $skip     = Get-UiElement $dialog 'BtnTourSkip'
    $startup  = Get-UiElement $dialog 'BtnTourStartup'
    $state = @{ Index = 0 }

    $show = {
        $i = $state.Index
        $step = $script:TutorialSteps[$i]
        $lblStep.Text  = 'STEP {0} OF {1}' -f ($i + 1), $script:TutorialSteps.Count
        $lblTitle.Text = $step.Title
        $lblBody.Text  = $step.Body
        $back.IsEnabled = ($i -gt 0)
        if ($i -ge $script:TutorialSteps.Count - 1) { $next.Content = 'Finish' } else { $next.Content = 'Next' }
    }
    $back.Add_Click({ if ($state.Index -gt 0) { $state.Index--; & $show } })
    $next.Add_Click({
            if ($state.Index -ge $script:TutorialSteps.Count - 1) { $dialog.Close(); return }
            $state.Index++
            & $show
        })
    $skip.Add_Click({ $dialog.Close() })
    $setStartupLabel = {
        if ($script:GuiPrefs.TutorialSeen -eq $true) { $startup.Content = 'Show on startup' } else { $startup.Content = "Don't show on startup" }
    }
    $startup.Add_Click({
            # The tour opens on every start until this is clicked; clicking again turns it back on.
            $script:GuiPrefs.TutorialSeen = ($script:GuiPrefs.TutorialSeen -ne $true)
            try { [void](Save-GuiState) } catch { Write-Verbose 'Could not save the tour setting.' }
            if ($script:GuiPrefs.TutorialSeen -eq $true) { $dialog.Close() } else { & $setStartupLabel }
        })
    & $setStartupLabel
    & $show
    [void]$dialog.ShowDialog()
}

function Save-EmptyRunHistory {
    $before = $script:RunHistory.ToArray()
    $script:RunHistory.Clear()
    $saved = $false
    try { $saved = Save-GuiState }
    finally {
        if (-not $saved) { $script:RunHistory.AddRange($before) }
    }
    return $saved
}

function Clear-ManagedHistory {
    $question = 'Clear history and delete managed replays? Older unmarked folders will be kept.'
    if ((Show-Dialog -Text $question -Buttons ([System.Windows.MessageBoxButton]::YesNo) -Icon ([System.Windows.MessageBoxImage]::Warning)) -ne [System.Windows.MessageBoxResult]::Yes) { return }
    if (-not (Save-EmptyRunHistory)) { return }
    try { Remove-OldReplays } catch { Write-Verbose 'replay cleanup' }
    Write-ConsoleLine -Tag 'SYS' -Stream 'SYS' -Message 'Run history cleared.'
}

function Show-RunHistoryWindow {
    $dialog = New-XamlWindow -Xaml $script:RunHistoryXaml
    $dialog.Owner = $window
    if ($null -ne $window.Icon) { $dialog.Icon = $window.Icon }
    Set-DarkTitleBar -Target $dialog
    $list   = Get-UiElement $dialog 'LstRuns'
    $panel  = Get-UiElement $dialog 'PnlRunDetail'
    $count  = Get-UiElement $dialog 'LblRunCount'
    $load   = Get-UiElement $dialog 'BtnRunLoad'
    $again  = Get-UiElement $dialog 'BtnRunAgain'
    $clear  = Get-UiElement $dialog 'BtnRunClear'
    $close  = Get-UiElement $dialog 'BtnRunClose'
    $replay = Get-UiElement $dialog 'BtnRunReplay'
    $scores = Get-UiElement $dialog 'BtnRunScores'

    $fill = {
        $list.Items.Clear()
        foreach ($r in $script:RunHistory) {
            $sp = New-Object System.Windows.Controls.StackPanel
            $sp.Tag = $r
            $when = ''
            try { $when = ([DateTime]::Parse([string]$r.at)).ToString('MMM d  h:mm tt') } catch { $when = '' }
            $color = '#34D399'
            if ($r.result -eq 'Stopped' -or $r.result -eq 'Needs you') { $color = '#FBBF24' } elseif ($r.result -ne 'Completed') { $color = '#F87171' }
            [void]$sp.Children.Add((New-DetailText -Text ('{0}   {1}   {2}' -f $r.result, $r.duration, $when) -Color $color -Size 11 -Weight 'SemiBold' -Margin '0,0,0,3'))
            [void]$sp.Children.Add((New-DetailText -Text (Get-PromptPreview -Text ([string]$r.prompt) -MaxLength 90) -Color '#E4E4E7' -Size 12.5))
            [void]$list.Items.Add($sp)
        }
        $count.Text = '{0} runs' -f $script:RunHistory.Count
        if ($list.Items.Count -gt 0) { $list.SelectedIndex = 0 } else { Show-RunDetail -Panel $panel -Run $null }
    }
    $selected = { if ($null -ne $list.SelectedItem) { return $list.SelectedItem.Tag } return $null }

    $list.Add_SelectionChanged({
            $r = & $selected
            Show-RunDetail -Panel $panel -Run $r
            $has = ($null -ne $r -and -not [string]::IsNullOrEmpty([string]$r.replay) -and (Test-Path -LiteralPath ([string]$r.replay) -PathType Container))
            $replay.IsEnabled = $has
            if ($has) { $replay.ToolTip = ('{0} frames, about one a second' -f $r.frames) } else { $replay.ToolTip = 'No replay was saved for this run.' }
        })
    $replay.Add_Click({
            $r = & $selected
            if ($null -ne $r) { Show-ReplayWindow -Folder ([string]$r.replay) -Title ([string]$r.prompt) }
        })
    $scores.Add_Click({ Show-ScoreboardWindow })
    $load.Add_Click({
            $r = & $selected
            if ($null -ne $r) { Set-PromptText -Text ([string]$r.prompt); $dialog.Close() }
        })
    $again.Add_Click({
            $r = & $selected
            if ($null -eq $r) { return }
            $p = [string]$r.prompt
            $dialog.Close()
            Invoke-Safely 'Run again' { Invoke-RunTask -PromptOverride $p }
        })
    $clear.Add_Click({
            Clear-ManagedHistory
            & $fill
        })
    $close.Add_Click({ $dialog.Close() })
    & $fill
    [void]$dialog.ShowDialog()
}

function Format-RunDuration {
    param([TimeSpan]$Span)
    if ($Span -lt [TimeSpan]::Zero) { $Span = [TimeSpan]::Zero }
    if ($Span.TotalHours -ge 1) { return '{0}:{1:00}:{2:00}' -f [int][Math]::Floor($Span.TotalHours), $Span.Minutes, $Span.Seconds }
    return '{0}:{1:00}' -f [int][Math]::Floor($Span.TotalMinutes), $Span.Seconds
}

function Start-RunProgress {
    # Shows the prompt being worked on, a live progress line and the elapsed time under the prompt box.
    param([string]$Prompt)
    $script:CurrentRun = @{ Answer = (New-Object 'System.Collections.Generic.List[string]'); AnswerAt = [datetime]::MinValue; LastError = ''; WasPaused = $false; Replay = ''; UserEnded = $false; ModeSwitched = $false; EngineState = ''; IsVoice = $false; Model = ''; PriceSlug = ''; Prompt = $Prompt; Started = Get-Date; Updates = 0; Last = 'Working on it... (details appear as the engine reports them)' }
    $lblRunHeading.Text = 'NOW RUNNING'
    $lblRunHeading.Foreground = New-FrozenBrush '#8B7CFF'
    $lblRunPrompt.Text = $Prompt
    $lblRunPrompt.ToolTip = $Prompt
    $lblRunProgress.Text = $script:CurrentRun.Last
    $lblRunMeta.Text = '0:00'
    $prgRun.Visibility = [System.Windows.Visibility]::Visible
    $bdrRunProgress.Visibility = [System.Windows.Visibility]::Visible
}

function Update-RunProgress {
    # Called for every console line of the active run; keeps the newest meaningful line on screen.
    param([string]$Stream, [string]$Text, [datetime]$At = (Get-Date))
    if ($null -eq $script:CurrentRun -or [string]::IsNullOrWhiteSpace($Text)) { return }
    $t = $Text.Trim()
    # Remember the newest engine error so the end-of-run reason can name it.
    if ($Stream -ne 'OUT' -and $t -match '(?i)\b(error|failed|failure|timed out|timeout|refused|denied|unauthori[sz]ed|forbidden|rate.?limit|quota|insufficient|credits|unavailable|panic|HTTP [45]\d\d)\b') {
        $script:CurrentRun.LastError = $t
    }
    if ($t -match '^Paused\b') { $script:CurrentRun.WasPaused = $true }
    # The model may put the marker on the same line as its answer: drop the marker, keep the answer.
    if ($t -match '\bTASK_COMPLETE\b') { $t = ($t -replace '\bTASK_COMPLETE\b[.!]?', '').Trim(); if ($t.Length -eq 0) { return } }
    if ($t -match '^(Ready|Running)$' -or $t -match '^(Type a command|Emergency stop from any window)') { return }
    if ($t -match '^Paused\b') {
        if ($t -match '^Paused after') { $t = 'Paused (click Resume to continue): ' + $t } else { $t = 'Paused: waiting for Resume' }
    }
    elseif ($t -match '^Confirm action\b') { $t = 'Waiting for you to click Confirm on the on-screen card' }
    elseif ($Stream -ne 'OUT' -and $t -notmatch '^(Confirmation expired|DeskPilot AI:)') { return }
    $script:CurrentRun.Updates++
    if ($Stream -eq 'OUT') {
        # Lines of one model message arrive together; a pause means a new message, so only the last one is kept.
        if (($At - $script:CurrentRun.AnswerAt).TotalSeconds -gt 3) { $script:CurrentRun.Answer.Clear() }
        $script:CurrentRun.AnswerAt = $At
        # The engine can break one sentence over two lines; the second then starts with a space or lower case.
        $answer = $script:CurrentRun.Answer
        $isMarker = ($t -match '^([-*+]|\d+[.)])\s')
        $joins = ($answer.Count -gt 0 -and -not $isMarker -and ($Text -match '^ \S' -or ($t -cmatch '^[a-z]' -and $answer[$answer.Count - 1] -notmatch '[.!?:]["'')\]*]*$')))
        if ($joins) { $answer[$answer.Count - 1] = $answer[$answer.Count - 1] + ' ' + $t; $t = $answer[$answer.Count - 1] }
        elseif ($answer.Count -lt 200) { $answer.Add($t) }
    }
    $script:CurrentRun.Last = $t
    $lblRunProgress.Text = $t
    $lblRunProgress.ToolTip = $t
    Update-RunMeta
}

function Update-RunMeta {
    if ($null -eq $script:CurrentRun) { return }
    $lblRunMeta.Text = '{0}  |  {1} updates' -f (Format-RunDuration ((Get-Date) - $script:CurrentRun.Started)), $script:CurrentRun.Updates
}

function Write-RunEndReason {
    # One plain-English line in the console saying why the run ended.
    param($Run, [string]$Result)
    $last = ([string]$Run.Last) -replace '^\s*DeskPilot AI:\s*', '' -replace '\bTASK_COMPLETE\b', '' -replace '\s+', ' '
    $last = $last.Trim()
    if ($Run.Updates -eq 0 -or $last -match '^(Working on it|The engine sent no progress)') { $last = '' }
    if ($last.Length -gt 300) { $last = $last.Substring(0, 300) + '...' }
    $err = [string]$Run['LastError']
    $why = ''; $stream = 'WARN'
    switch ($Result) {
        'Completed' {
            $stream = 'OK'
            $why = 'The model decided the task was finished.'
            if ($last) { $why += ' Its last message: "' + $last + '"' }
            else { $stream = 'WARN'; $why = 'The model finished without writing an answer. Run it again, or try another model.' }
            $why += ' If it stopped too early, say exactly what "done" means in the prompt (for example: "answer every question until the results page").'
        }
        'Needs you' { $why = $last + ' Answer it, or change the prompt, then run again.' }
        'Stopped' {
            $src = [string]$script:LastStopSource
            if ([string]::IsNullOrWhiteSpace($src)) { $src = 'button' }
            $why = 'You stopped it with Emergency Stop (' + $src + ').'
        }
        'Failed' {
            $stream = 'DANGER'
            $why = 'The engine quit with an error (exit code ' + [string]$script:LastTaskExitCode + ').'
            if ($err) { $why += ' Last error: ' + $err } else { $why += ' Use Save Log... or Doctor Check for details.' }
        }
        default {
            $stream = 'DANGER'
            $why = 'The engine closed before the model said it was finished.'
            if ($Run['ModeSwitched'] -eq $true) { $stream = 'OK'; $why = 'You switched to Text Only, so the voice session closed.'; break }
            if ($Run['WasPaused'] -eq $true) { $why += ' It was paused, waiting for Resume.' }
            if ($err) { $why += ' Last error: ' + $err }
            elseif ($last) { $why += ' Last message: "' + $last + '"' }
        }
    }
    Write-ConsoleLine -Tag 'WHY' -Stream $stream -Message ('Run ended (' + $Result + '): ' + $why)
}

function Complete-RunProgress {
    # Turns the live panel into a "last run" card and records the run in the history menu.
    param([string]$Result, [string]$Summary)
    if ($null -eq $script:CurrentRun) { return }
    $run = $script:CurrentRun
    $script:CurrentRun = $null
    # The model ends with NEEDS_INPUT when it stops on purpose (it needs an answer, a login, or will not do
    # a step). Show that as its own result with the reason, not as a green "Completed".
    # Keep the whole final answer, not only its last line.
    if ($Result -eq 'Completed' -and $run.Answer.Count -gt 1) { $run.Last = $run.Answer.ToArray() -join [Environment]::NewLine }
    $lastText = ([string]$run.Last) -replace '^\s*DeskPilot AI:\s*', ''
    if ($Result -eq 'Completed' -and $lastText -match '(?m)^\s*NEEDS_INPUT\b') {
        $Result = 'Needs you'
        $run.Last = ('The model stopped and needs you: ' + ($lastText -replace '(?m)^\s*NEEDS_INPUT\b[: \t]*', '').Trim()).Trim()
        Invoke-AttentionAlert
    }
    try { Write-RunEndReason -Run $run -Result $Result } catch { Write-Verbose ('End reason unavailable: ' + $_.Exception.Message) }
    $ended = Get-Date
    $duration = Format-RunDuration ((Get-Date) - $run.Started)
    $frames = 0
    try { $frames = Stop-RunReplay } catch { Write-Verbose 'replay stop' }
    if ($run.Replay -and $null -ne $script:ReplayRecorder -and -not $script:ReplayRecorder.IsRunning) {
        try { Set-ReplayComplete $run.Replay $frames } catch { Write-Verbose 'Replay left unmanaged.' }
    }
    $cost = $null
    try { $cost = Get-RunCostUsd -Until $ended -Since $run.Started -PriceSlug ([string]$run.PriceSlug) } catch { Write-Verbose 'cost' }
    $stats = $script:LastRunStats
    $color = switch ($Result) {
        'Completed' { '#34D399' }
        'Stopped'   { '#FBBF24' }
        'Needs you' { '#FBBF24' }
        default     { '#F87171' }
    }
    $lblRunHeading.Text = 'LAST RUN: ' + $Result.ToUpperInvariant()
    $lblRunHeading.Foreground = New-FrozenBrush $color
    $detail = $duration
    if (-not [string]::IsNullOrWhiteSpace($Summary)) { $detail = '{0}  |  {1}' -f $duration, $Summary }
    $lblRunMeta.Text = $detail
    if ($run.Updates -eq 0) {
        if ($Result -eq 'Completed') { $run.Last = 'The model finished without writing an answer. Run it again, or try another model.' }
        else { $run.Last = 'The engine sent no progress messages for this run.' }
    }
    $lblRunProgress.Text = (([string]$run.Last) -replace '\s+', ' ')
    $lblRunProgress.ToolTip = $run.Last
    $prgRun.Visibility = [System.Windows.Visibility]::Collapsed

    $entry = [pscustomobject]@{
        at       = $run.Started.ToString('o')
        prompt   = $run.Prompt
        result   = $Result
        duration = $duration
        summary  = $Summary
        last     = $run.Last
        steps    = @($script:LastRunSteps)
        model    = [string]$run.Model
        voice    = ($run.IsVoice -eq $true)
        clicks   = $(if ($null -ne $stats) { $stats.Clicks } else { $null })
        landed   = $(if ($null -ne $stats) { $stats.Landed } else { $null })
        cost     = $cost
        replay   = $(if ($frames -gt 0) { [string]$run.Replay } else { '' })
        frames   = $frames
    }
    $script:RunHistory.Insert(0, $entry)
    while ($script:RunHistory.Count -gt $script:MaxRunHistory) { $script:RunHistory.RemoveAt($script:RunHistory.Count - 1) }
    try { if (Save-GuiState) { Remove-OldReplays } } catch { Write-Verbose 'history cleanup' }
    if ($frames -gt 0) { Write-ConsoleLine -Tag 'REPLAY' -Stream 'SYS' -Message ('Replay saved ({0} frames). Watch it from Run History.' -f $frames) -NoScroll }
    if ($chkSpeakReplies.IsChecked -eq $true) { Invoke-SpokenReply -Text (Get-SpokenReplyText -Run $run -Result $Result) }
    Update-LastRunQuickSummary
}

function Show-RunHistoryMenu {
    $menu = New-DarkContextMenu
    if ($script:RunHistory.Count -eq 0) {
        [void]$menu.Items.Add((New-DarkMenuItem -Header 'No runs yet' -Disabled))
    }
    else {
        foreach ($r in $script:RunHistory) {
            $when = ''
            try { $when = ([DateTime]::Parse([string]$r.at)).ToString('MMM d HH:mm') } catch { $when = '' }
            $header = '{0}  {1,-9}  {2,6}  {3}' -f $when, $r.result, $r.duration, (Get-PromptPreview -Text ([string]$r.prompt) -MaxLength 70)
            $tip = 'Prompt: {0}{1}Result: {2} in {3}' -f $r.prompt, [Environment]::NewLine, $r.result, $r.duration
            if (-not [string]::IsNullOrWhiteSpace([string]$r.summary)) { $tip += [Environment]::NewLine + 'Steps: ' + $r.summary }
            if (-not [string]::IsNullOrWhiteSpace([string]$r.last)) { $tip += [Environment]::NewLine + 'Last update: ' + $r.last }
            $item = New-DarkMenuItem -Header $header -Tag ([string]$r.prompt) -ToolTip $tip -OnClick {
                param($src, $evt)
                $pickedPrompt = [string]$src.Tag
                Invoke-Safely 'Run history' {
                    if (Test-CtrlPressed) { Invoke-RunTask -PromptOverride $pickedPrompt }
                    else { Set-PromptText -Text $pickedPrompt }
                }
            }
            [void]$menu.Items.Add($item)
        }
        [void]$menu.Items.Add((New-DarkSeparator))
        [void]$menu.Items.Add((New-DarkMenuItem -Header 'Clear run history' -OnClick {
                    param($src, $evt)
                    Invoke-Safely 'Clear run history' {
                        Clear-ManagedHistory
                    }
                }))
    }
    $menu.PlacementTarget = $btnRunHistory
    $menu.Placement = [System.Windows.Controls.Primitives.PlacementMode]::Bottom
    $menu.IsOpen = $true
}

function Write-RunSummary {
    param([string]$Result = 'Ended')
    if ($null -eq $script:RunStartedAt) { return }
    $since = $script:RunStartedAt
    $script:RunStartedAt = $null
    $script:LastRunShort = ''
    $script:LastRunSteps = @()
    $script:LastRunStats = $null
    try {
        $elapsed = (Get-Date) - $since
        foreach ($l in (Get-RunSummaryLines -Since $since)) {
            $msg = $l[1]
            if ($l[0] -eq 'SYS') { $msg = '{0} Took {1:0}m{2:00}s.' -f $msg, [math]::Floor($elapsed.TotalMinutes), $elapsed.Seconds }
            Write-ConsoleLine -Tag 'TASK' -Stream $l[0] -Message $msg
        }
    }
    catch { Write-Verbose ('Run summary unavailable: ' + $_.Exception.Message) }
    try { Complete-RunProgress -Result $Result -Summary $script:LastRunShort } catch { Write-UiErrorOnce -Key 'End-of-run card' -Message $_.Exception.Message }
    # Let the user know a long run is over when they have switched to another window.
    if (-not $window.IsActive) {
        try { [System.Media.SystemSounds]::Asterisk.Play() } catch { Write-Verbose 'Alert sound unavailable.' }
    }
}

function Update-RunForMode {
    # Text Only turns the microphone off at once and closes an open voice session. A task that is
    # still working may finish first. Choosing Voice Mode again before that cancels the close.
    param([bool]$Voice)
    $proc = $script:ActiveTaskProcess
    $run = $script:CurrentRun
    if ($null -eq $proc -or -not $proc.IsRunning -or $null -eq $run -or $run.IsVoice -ne $true) { return }
    if ($null -ne $script:SpeechHost) { $script:SpeechHost.Muted = (-not $Voice) }
    if ($Voice) {
        if ($run.ModeSwitched) { Write-ConsoleLine -Tag 'VOICE' -Stream 'OK' -Message 'Listening again.' }
        $run.ModeSwitched = $false
        return
    }
    $run.ModeSwitched = $true
    if (@('Running', 'Reviewing', 'Editing') -contains $run.EngineState) {
        Write-ConsoleLine -Tag 'VOICE' -Stream 'OK' -Message 'Text Only: the microphone is off. The current task finishes, then the voice session closes.'
    }
    else { Close-VoiceSession }
}

function Close-VoiceSession {
    $proc = $script:ActiveTaskProcess
    if ($null -eq $proc -or -not $proc.IsRunning) { return }
    Write-ConsoleLine -Tag 'VOICE' -Stream 'OK' -Message 'Text Only: the microphone is off and the voice session is closing.' -NoScroll
    if (-not $proc.SendLine('quit')) { try { $proc.StopGracefully(3000) } catch { Write-Verbose 'Stop failed.' } }
}
function Update-ResumeFromTaskLine {
    # Respond to engine pause events without inferring physical input.
    param([string]$Text)
    if ([string]::IsNullOrEmpty($Text)) { return }
    $proc = $script:ActiveTaskProcess
    if ($null -eq $proc -or -not $proc.IsRunning) { return }
    $t = $Text.Trim()
    if ($null -ne $script:CurrentRun -and $t -cmatch '^(Listening|Ready|Running|Editing|Reviewing|Paused)\b' -and ($t -ceq $Matches[1] -or $Matches[1] -ceq 'Paused')) {
        $script:CurrentRun.EngineState = $Matches[1]
        if ($script:CurrentRun.ModeSwitched -and @('Listening', 'Ready') -contains $Matches[1]) { Close-VoiceSession; return }
    }
    $eventCode = Get-SessionEvent $t $script:TurnRunning $script:TaskCompleteSeen $script:ResumeContinuePending
    if ($eventCode -eq 6) {
        $script:TaskCompleteSeen = $true
        return
    }
    if ($eventCode -in 1,2,3) {
        Cancel-PendingQuit
        $script:TurnFinished = $false
    }
    if ($eventCode -eq 1) { $script:TurnRunning = $true }
    if ($eventCode -eq 5) {
        # "Ready" after "Running" means the engine finished the task's turn. It keeps the session open
        # for more commands while its stdin is open, so end the session; the exit handler then
        # returns the GUI to Ready. (The startup "Ready" comes before "Running" and is skipped.)
        $script:TaskCompleteSeen = $false
        $script:TurnRunning = $false
        $script:TurnFinished = $true
        # Wait a moment before closing: the engine's final message on stdout can arrive just after
        # "Ready" on stderr, and quitting at once cuts it off.
        Cancel-PendingQuit
        $timer = New-Object System.Windows.Threading.DispatcherTimer
        $timer.Interval = [TimeSpan]::FromMilliseconds(2500)
        $timer.Tag = $proc
        $script:PendingQuitTimer = $timer
        $timer.Add_Tick({
                param($sender, $e)
                Complete-IdleSession $sender
            })
        $timer.Start()
        return
    }
    if ($eventCode -eq 3) {
        # The engine shows a Confirm card for risky steps and cancels the run if it is not
        # clicked within about 10 s. Only a real click approves it, so make sure it is noticed.
        $script:LastConfirmAt = [DateTime]::UtcNow
        try { [System.Media.SystemSounds]::Exclamation.Play() } catch { Write-Verbose 'Alert sound unavailable.' }
        Write-ConsoleLine -Tag 'TASK' -Stream 'WARN' -Message 'DeskPilot is asking to confirm a step. Click Confirm on its on-screen card within 10 seconds; the run continues on its own afterwards.' -NoScroll
        return
    }
    if ($eventCode -eq 4) {
        $script:ResumeContinuePending = $false
        if ($proc.SendLine($script:ResumeCommand)) {
            Write-ConsoleLine -Tag 'TASK' -Stream 'CMD' -Message $script:ResumeCommand -NoScroll
        }
        else {
            Write-ConsoleLine -Tag 'TASK' -Stream 'DANGER' -Message 'Pause lifted, but the continue command could not be sent.' -NoScroll
        }
        return
    }
    if ($eventCode -eq 2) {
        $script:TurnRunning = $false
        $script:TaskCompleteSeen = $false
        $script:ResumeContinuePending = $false
        # A pause right after a Confirm card comes from the user's own click on Confirm:
        # Other engine pauses wait for Resume.
        if ($null -ne $script:LastConfirmAt -and ([DateTime]::UtcNow - $script:LastConfirmAt).TotalSeconds -le $script:AutoResumeAfterConfirmSecs) {
            $script:LastConfirmAt = $null
            Write-ConsoleLine -Tag 'TASK' -Stream 'SYS' -Message 'Step confirmed; resuming the run.' -NoScroll
            Invoke-ResumeTask
            return
        }
        if ($null -ne $script:CurrentRun) { $script:CurrentRun.WasPaused = $true }
        if ($btnResume.Visibility -ne [System.Windows.Visibility]::Visible) {
            $btnResume.Visibility = [System.Windows.Visibility]::Visible
            Invoke-AttentionAlert
            Write-ConsoleLine -Tag 'TASK' -Stream 'WARN' -Message 'Run paused. Click Resume to continue the same task (Emergency Stop still ends it).' -NoScroll
        }
    }
    elseif ($eventCode -eq 1) {
        $btnResume.Visibility = [System.Windows.Visibility]::Collapsed
    }
}

function Invoke-ResumeTask {
    $proc = $script:ActiveTaskProcess
    if ($null -eq $proc -or -not $proc.IsRunning) {
        $btnResume.Visibility = [System.Windows.Visibility]::Collapsed
        Write-ConsoleLine -Tag 'TASK' -Stream 'WARN' -Message 'No run is active to resume.'
        return
    }
    # Two steps: "/resume" lifts the pause (the engine answers "Ready"; while paused it rejects other
    # commands with "Action blocked by session state"), then Update-ResumeFromTaskLine sends a
    # follow-up into the same live session, which still holds the task's context.
    if ($proc.SendLine('/resume')) {
        $btnResume.Visibility = [System.Windows.Visibility]::Collapsed
        $script:ResumeContinuePending = $true
        Write-ConsoleLine -Tag 'TASK' -Stream 'CMD' -Message '/resume'
    }
    else {
        Write-ConsoleLine -Tag 'TASK' -Stream 'DANGER' -Message 'Could not send /resume to the engine.'
    }
}

function Invoke-EmergencyStop {
    param([string]$Source = 'button')

    if ($script:EmergencyInProgress) { return }
    $script:EmergencyInProgress = $true
    try {
        $script:VoiceStartup = $null
        Cancel-PendingQuit
        $script:LastStopSource = $Source
        Write-ConsoleLine -Tag 'EMERGENCY' -Stream 'DANGER' -Message ('EMERGENCY STOP ({0}): killing the active task and every DeskPilot engine process...' -f $Source)
        $killedPids = @{}

        # 1. Active task first, hard kill with no grace period (the agent may be driving the mouse).
        $active = $script:ActiveTaskProcess
        $script:ActiveTaskProcess = $null
        if ($null -ne $active) {
            try {
                if ($active.KillNow()) { $killedPids[$active.ProcessId] = $true }
            }
            catch { Write-Verbose 'Active task kill failed.' }
            try { $active.Dispose() } catch { Write-Verbose 'Dispose failed.' }
        }

        # 2. Utility processes started by this window.
        foreach ($bg in @($script:BackgroundProcs.ToArray())) {
            try {
                if ($bg.KillNow()) { $killedPids[$bg.ProcessId] = $true }
                $bg.Dispose()
            }
            catch { Write-Verbose 'Utility kill failed.' }
        }
        $script:BackgroundProcs.Clear()

        # 3. Sweep every other deskpilot.exe / deskdive.exe (TUI, recorder, runs started elsewhere).
        foreach ($p in @(Get-Process -Name $script:EngineProcessNames -ErrorAction SilentlyContinue)) {
            try {
                $p.Kill()
                $killedPids[$p.Id] = $true
            }
            catch { Write-Verbose ('Kill failed for PID ' + $p.Id) }
        }

        # 4. Verify for up to 1.5 s, then escalate with taskkill /F.
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $remaining = @()
        do {
            $remaining = @(Get-Process -Name $script:EngineProcessNames -ErrorAction SilentlyContinue)
            if ($remaining.Count -eq 0) { break }
            Start-Sleep -Milliseconds 100
        } while ($sw.ElapsedMilliseconds -lt 1500)

        if ($remaining.Count -gt 0) {
            try {
                # /T also ends child processes spawned by deskdive.exe (e.g. ffmpeg); bounded 3 s wait.
                foreach ($img in $script:EngineProcessExeNames) {
                    [void][DeskDiveGuiHost2.AsyncQuickRunner]::RunBlocking('TASKKILL', 'taskkill.exe', ('/F /T /IM ' + $img), $null, 3000)
                }
            }
            catch { Write-Verbose 'taskkill failed.' }
            $remaining = @(Get-Process -Name $script:EngineProcessNames -ErrorAction SilentlyContinue)
        }

        if ($remaining.Count -gt 0) {
            $pids = ($remaining | ForEach-Object { $_.Id }) -join ', '
            Write-ConsoleLine -Tag 'EMERGENCY' -Stream 'DANGER' -Message ('{0} DeskPilot engine process(es) survived (PID {1}). They may be elevated; run the GUI as administrator or end them in Task Manager.' -f $remaining.Count, $pids)
        }
        elseif ($killedPids.Count -gt 0) {
            Write-ConsoleLine -Tag 'EMERGENCY' -Stream 'OK' -Message ('Terminated {0} DeskPilot engine process(es).' -f $killedPids.Count)
        }
        else {
            Write-ConsoleLine -Tag 'EMERGENCY' -Stream 'SYS' -Message 'No DeskPilot engine processes were running.'
        }

        # Close out the run card and history entry (the killed process may never report its exit).
        try { Write-RunSummary -Result 'Stopped' } catch { Write-Verbose 'run summary' }
        try { Complete-RunProgress -Result 'Stopped' -Summary '' } catch { Write-Verbose 'run card' }
        try { Stop-MicGraph } catch { Write-Verbose 'mic graph' }
        Set-TaskUiState -State 'STOPPED'
        $lblFooterRight.Text = 'Stopped at ' + (Get-Date).ToString('HH:mm:ss')
        Request-RecordingStatusPoll
    }
    finally {
        $script:EmergencyInProgress = $false
        if ($null -ne $script:VoiceHotkey) { [void]$script:VoiceHotkey.ConsumePendingPresses() }
    }
}

function Get-DeskDiveProcessSnapshot {
    $items = New-Object 'System.Collections.Generic.List[object]'
    $cimOk = $false
    try {
        foreach ($p in @(Get-CimInstance -ClassName Win32_Process -Filter "Name = 'deskpilot.exe' OR Name = 'deskdive.exe'" -ErrorAction Stop)) {
            $items.Add([pscustomobject]@{
                    Id          = [int]$p.ProcessId
                    ParentId    = [int]$p.ParentProcessId
                    CommandLine = [string]$p.CommandLine
                    StartTime   = $p.CreationDate
                })
        }
        $cimOk = $true
    }
    catch {
        $cimOk = $false
    }

    if (-not $cimOk) {
        $items.Clear()
        foreach ($p in @(Get-Process -Name $script:EngineProcessNames -ErrorAction SilentlyContinue)) {
            $start = $null
            try { $start = $p.StartTime } catch { $start = $null }
            $items.Add([pscustomobject]@{
                    Id          = $p.Id
                    ParentId    = 0
                    CommandLine = ''
                    StartTime   = $start
                })
        }
    }
    return $items.ToArray()
}

function Invoke-KillStuck {
    $managed = @(Get-ManagedProcessIds)
    $all = @(Get-DeskDiveProcessSnapshot)
    # Children of this window (task, utilities, status polls) are never orphans.
    $orphans = @($all | Where-Object { $managed -notcontains $_.Id -and $_.ParentId -ne $PID })

    if ($orphans.Count -eq 0) {
        if ($all.Count -gt 0) {
            Write-ConsoleLine -Tag 'KILL' -Stream 'SYS' -Message ('No orphaned DeskPilot engine processes. {0} running process(es) belong to this window; use Emergency Stop to end them.' -f $all.Count)
        }
        else {
            Write-ConsoleLine -Tag 'KILL' -Stream 'SYS' -Message 'No DeskPilot engine processes are running.'
        }
        return
    }

    $lines = New-Object 'System.Collections.Generic.List[string]'
    $recorderLikely = $false
    foreach ($o in @($orphans | Select-Object -First 10)) {
        $started = '?'
        if ($null -ne $o.StartTime) {
            try { $started = ([DateTime]$o.StartTime).ToString('HH:mm:ss') } catch { $started = '?' }
        }
        $cmd = [string]$o.CommandLine
        $argPart = ($cmd -replace '^\s*("[^"]*"|\S+)\s*', '')
        if ($cmd -match '(?i)\brecord\b') { $recorderLikely = $true }
        if ([string]::IsNullOrWhiteSpace($argPart)) { $argPart = '(no arguments visible)' }
        $lines.Add(('PID {0}   started {1}   {2}' -f $o.Id, $started, (Get-PromptPreview -Text $argPart -MaxLength 70)))
    }
    if ($orphans.Count -gt 10) { $lines.Add(('...and {0} more' -f ($orphans.Count - 10))) }

    $message = "Terminate these deskdive.exe processes that this window does not manage?`n`n" + ($lines -join "`n")
    if ($recorderLikely) {
        $message += "`n`n" + $script:G.Warn + ' One of them looks like a screen recorder; killing it can leave an unfinished recording file.'
    }
    $answer = Show-Dialog -Text $message -Caption 'Kill Stuck DeskPilot AI' `
        -Buttons ([System.Windows.MessageBoxButton]::YesNo) -Icon ([System.Windows.MessageBoxImage]::Warning)
    if ($answer -ne [System.Windows.MessageBoxResult]::Yes) {
        Write-ConsoleLine -Tag 'KILL' -Stream 'SYS' -Message 'Kill Stuck cancelled.'
        return
    }

    $done = 0
    $skipped = New-Object 'System.Collections.Generic.List[string]'
    foreach ($o in $orphans) {
        try {
            $p = Get-Process -Id $o.Id -ErrorAction Stop
            if ($script:EngineProcessNames -notcontains $p.ProcessName) {
                $skipped.Add(('{0} (PID reused by {1})' -f $o.Id, $p.ProcessName))
                continue
            }
            if ($null -ne $o.StartTime) {
                $sameProcess = $true
                try { $sameProcess = ([Math]::Abs(($p.StartTime - [DateTime]$o.StartTime).TotalSeconds) -le 2) } catch { $sameProcess = $true }
                if (-not $sameProcess) {
                    $skipped.Add(('{0} (PID reused)' -f $o.Id))
                    continue
                }
            }
            $p.Kill()
            $done++
        }
        catch {
            $skipped.Add(('{0} ({1})' -f $o.Id, $_.Exception.Message))
        }
    }

    Start-Sleep -Milliseconds 300
    $orphanIds = @($orphans | ForEach-Object { $_.Id })
    $still = @(Get-Process -Name $script:EngineProcessNames -ErrorAction SilentlyContinue | Where-Object { $orphanIds -contains $_.Id })
    if ($done -gt 0) { Write-ConsoleLine -Tag 'KILL' -Stream 'OK' -Message ('Terminated {0} orphaned DeskPilot engine process(es).' -f $done) }
    if ($skipped.Count -gt 0) { Write-ConsoleLine -Tag 'KILL' -Stream 'WARN' -Message ('Skipped: ' + ($skipped -join '; ')) }
    if ($still.Count -gt 0) {
        Write-ConsoleLine -Tag 'KILL' -Stream 'DANGER' -Message ('Still running: PID ' + (($still | ForEach-Object { $_.Id }) -join ', ') + '. They may need administrator rights.')
    }
    Request-RecordingStatusPoll
}

# ============================================================================
# Health check (non-blocking "DeskPilot doctor")
# ============================================================================
function Start-HealthCheck {
    param([string]$Reason = 'startup')

    if (-not (Test-Path -LiteralPath $script:DeskDiveExe -PathType Leaf)) {
        $script:HealthLevel = 'ERROR'
        Set-PillVisual -Border $bdrHealthStatus -Dot $dotHealthStatus -Label $lblHealthStatus -Level 'ERROR' -Text 'HEALTH: NO BINARY' `
            -ToolTip ("The DeskPilot engine (deskpilot.exe) was not found:`n" + $script:DeskDiveExe)
        return
    }

    $doctorArgs = 'doctor'
    if (Test-Path -LiteralPath $script:ConfigPath -PathType Leaf) { $doctorArgs = Join-Win32Args -Arguments @('doctor', '--config', $script:ConfigPath) }
    $started = $script:QuickRunner.RunIfIdle('HEALTH', $script:DeskDiveExe, $doctorArgs, (Split-Path -Parent $script:DeskDiveExe), $script:DoctorTimeoutMs)
    if ($started) {
        Set-PillVisual -Border $bdrHealthStatus -Dot $dotHealthStatus -Label $lblHealthStatus -Level 'NEUTRAL' `
            -Text ('HEALTH: CHECKING' + $script:G.Ellip) -ToolTip ('Running DeskPilot doctor ({0})...' -f $Reason)
        Write-ConsoleLine -Tag 'HEALTH' -Stream 'SYS' -Message ('Running DeskPilot doctor in the background ({0})...' -f $Reason)
    }
    else {
        Write-ConsoleLine -Tag 'HEALTH' -Stream 'SYS' -Message 'A health check is already running.'
    }
}

function Resolve-HealthResult {
    param([DeskDiveGuiHost2.QuickResult]$Result)

    $stamp = (Get-Date).ToString('HH:mm:ss')
    $seconds = [Math]::Round($Result.DurationMs / 1000.0, 1)

    if ($Result.TimedOut) {
        $script:HealthLevel = 'WARN'
        Set-PillVisual -Border $bdrHealthStatus -Dot $dotHealthStatus -Label $lblHealthStatus -Level 'WARN' -Text 'HEALTH: TIMEOUT' `
            -ToolTip ('DeskPilot doctor did not finish within {0} s ({1}). Click to retry.' -f ($script:DoctorTimeoutMs / 1000), $stamp)
        Write-ConsoleLine -Tag 'HEALTH' -Stream 'WARN' -Message 'DeskPilot doctor timed out.'
        return
    }
    if (-not [string]::IsNullOrEmpty($Result.ErrorMessage)) {
        $script:HealthLevel = 'ERROR'
        Set-PillVisual -Border $bdrHealthStatus -Dot $dotHealthStatus -Label $lblHealthStatus -Level 'ERROR' -Text 'HEALTH: ERROR' `
            -ToolTip ('DeskPilot doctor could not run: {0} ({1}). Click to retry.' -f $Result.ErrorMessage, $stamp)
        Write-ConsoleLine -Tag 'HEALTH' -Stream 'DANGER' -Message ('DeskPilot doctor could not run: ' + $Result.ErrorMessage)
        return
    }

    $allText = [string]$Result.StdOut + "`n" + [string]$Result.StdErr
    $lines = @($allText -split '\r?\n' | ForEach-Object { $_.Trim() } | Where-Object { $_.Length -gt 0 })
    # Upper-case ERROR/WARN or "error:"/"warning:" markers only, so progress text such as
    # "checking for errors" does not turn the pill amber.
    $errorPattern = '(\bERRORS?\b|(?i:\berror\s*:)|(?i:\bfail(ed|ure|ures|ing|s)?\b)|(?i:\bnot found\b)|(?i:\bmissing\b)|(?i:\binvalid\b)|(?i:\bunreachable\b)|(?i:\bdenied\b)|\[[xX]\]|\u2717|\u2718|\u274C)'
    $warnPattern  = '(\bWARN(ING)?S?\b|(?i:\bwarn(ing)?\s*:)|(?i:\bdeprecated\b)|(?i:\bdegraded\b)|\u26A0)'
    $negation     = '(?i)\b(no|0|zero|without)\s+(errors?|failures?|issues?|problems?|warnings?)\b'
    # -cmatch: the patterns carry their own (?i:) groups; bare ERROR/WARN must stay case-sensitive.
    $errLines  = @($lines | Where-Object { $_ -cmatch $errorPattern -and $_ -notmatch $negation })
    $warnLines = @($lines | Where-Object { $_ -cmatch $warnPattern -and $_ -notmatch $negation -and $_ -cnotmatch $errorPattern })

    if ($Result.ExitCode -ne 0) {
        $level = 'ERROR'
        $label = 'HEALTH: ISSUES'
        $summary = 'DeskPilot doctor exited with code {0}.' -f $Result.ExitCode
    }
    elseif ($errLines.Count -gt 0) {
        $level = 'WARN'
        $label = 'HEALTH: CHECK'
        $summary = 'DeskPilot doctor passed (exit 0) but reported {0} problem line(s).' -f $errLines.Count
    }
    elseif ($warnLines.Count -gt 0) {
        $level = 'WARN'
        $label = 'HEALTH: WARNINGS'
        $summary = 'DeskPilot doctor passed with {0} warning line(s).' -f $warnLines.Count
    }
    else {
        $level = 'OK'
        $label = 'HEALTH: OK'
        $summary = 'DeskPilot doctor passed.'
    }

    $notable = @($errLines + $warnLines | Select-Object -First 12)
    $tip = New-Object 'System.Collections.Generic.List[string]'
    $tip.Add($summary)
    foreach ($n in $notable) { $tip.Add(($script:G.Bullet + ' ' + (Get-PromptPreview -Text $n -MaxLength 110))) }
    $tip.Add(('Checked at {0} ({1} s). Click to run again; Doctor Check shows the full output.' -f $stamp, $seconds))

    $script:HealthLevel = $level
    Set-PillVisual -Border $bdrHealthStatus -Dot $dotHealthStatus -Label $lblHealthStatus -Level $level -Text $label -ToolTip ($tip -join "`n")

    $logStream = 'OK'
    if ($level -eq 'WARN') { $logStream = 'WARN' }
    if ($level -eq 'ERROR') { $logStream = 'DANGER' }
    Write-ConsoleLine -Tag 'HEALTH' -Stream $logStream -Message ('{0} ({1} s)' -f $summary, $seconds)
    foreach ($n in @($notable | Select-Object -First 8)) {
        $s = 'WARN'
        if ($errLines -contains $n) { $s = 'ERR' }
        Write-ConsoleLine -Tag 'HEALTH' -Stream $s -Message $n
    }
}

# ============================================================================
# Screen recording status (polled) & latest recording
# ============================================================================
function Set-RecordingBadgeState {
    param(
        [ValidateSet('IDLE', 'RECORDING', 'UNKNOWN')]
        [string]$State,
        [string]$Detail = ''
    )

    $previous = $script:LastRecState
    $script:LastRecState = $State

    switch ($State) {
        'RECORDING' {
            $bdrRecStatus.Background      = $script:Brushes.RedBg
            $bdrRecStatus.BorderBrush     = $script:Brushes.RedBorder
            $dotRecStatus.Fill            = $script:Brushes.RedDot
            $lblRecStatus.Foreground      = $script:Brushes.RedText
            $lblRecStatus.Text            = if ($Detail) { "RECORDING ($Detail)" } else { 'RECORDING' }
            $lblRecInlineState.Text       = $script:G.Dot + ' RECORDING'
            $lblRecInlineState.Foreground = $script:Brushes.RedDot
        }
        'IDLE' {
            $bdrRecStatus.Background      = $script:Brushes.SlateBg
            $bdrRecStatus.BorderBrush     = $script:Brushes.SlateBorder
            $dotRecStatus.Fill            = $script:Brushes.GreenDot
            $lblRecStatus.Foreground      = $script:Brushes.SlateText
            $lblRecStatus.Text            = 'REC: IDLE'
            $lblRecInlineState.Text       = 'IDLE'
            $lblRecInlineState.Foreground = $script:Brushes.Sys
        }
        default {
            $bdrRecStatus.Background      = $script:Brushes.AmberBg
            $bdrRecStatus.BorderBrush     = $script:Brushes.AmberBorder
            $dotRecStatus.Fill            = $script:Brushes.Warn
            $lblRecStatus.Foreground      = $script:Brushes.AmberText
            $lblRecStatus.Text            = 'REC: UNKNOWN'
            $lblRecInlineState.Text       = 'UNKNOWN'
            $lblRecInlineState.Foreground = $script:Brushes.Warn
        }
    }

    # Only allow recycling when the recorder is confirmed idle (UNKNOWN keeps it disabled).
    $btnRecycleLatest.IsEnabled = ($null -ne $script:LatestRecording -and $State -eq 'IDLE')
    if ($previous -ne $State) {
        if ($previous -eq 'RECORDING' -or $State -eq 'RECORDING') { Request-LatestRecordingScan }
    }
}

function Request-RecordingStatusPoll {
    if (-not (Test-Path -LiteralPath $script:DeskDiveExe -PathType Leaf)) {
        Set-RecordingBadgeState -State 'UNKNOWN'
        return
    }
    [void]$script:QuickRunner.RunIfIdle('STATUS', $script:DeskDiveExe, 'record status --json', (Split-Path -Parent $script:DeskDiveExe), $script:StatusTimeoutMs)
}

function Resolve-RecordingStatusFromOutput {
    param([DeskDiveGuiHost2.QuickResult]$Result)

    if ($Result.TimedOut -or -not [string]::IsNullOrEmpty($Result.ErrorMessage)) {
        Set-RecordingBadgeState -State 'UNKNOWN'
        return
    }

    $raw = $Result.StdOut
    if ([string]::IsNullOrWhiteSpace($raw)) { $raw = $Result.StdErr }
    if ([string]::IsNullOrWhiteSpace($raw)) {
        # A failed status check is not proof that nothing is recording.
        if ($Result.ExitCode -ne 0) { Set-RecordingBadgeState -State 'UNKNOWN' }
        else { Set-RecordingBadgeState -State 'IDLE' }
        return
    }

    $isRecording = $false
    $detail = ''
    $parsed = $false

    # Structured JSON first (extract the object if log lines surround it).
    $jsonCandidate = $raw
    $firstBrace = $raw.IndexOf('{')
    $lastBrace = $raw.LastIndexOf('}')
    if ($firstBrace -ge 0 -and $lastBrace -gt $firstBrace) {
        $jsonCandidate = $raw.Substring($firstBrace, $lastBrace - $firstBrace + 1)
    }

    try {
        $obj = $jsonCandidate | ConvertFrom-Json -ErrorAction Stop
        if ($null -eq $obj -or $obj -isnot [System.Management.Automation.PSCustomObject]) { throw 'Not a JSON object.' }
        $propNames = @($obj.PSObject.Properties | ForEach-Object { $_.Name })
        # Only trust JSON that actually reports a recording state (error payloads stay UNKNOWN).
        foreach ($knownKey in @('recording', 'is_recording', 'isRecording', 'active', 'running', 'status', 'state')) {
            if ($propNames -contains $knownKey) { $parsed = $true; break }
        }

        foreach ($boolKey in @('recording', 'is_recording', 'isRecording', 'active', 'running')) {
            if ($propNames -contains $boolKey) {
                $val = $obj.$boolKey
                if ($val -is [bool]) {
                    $isRecording = $val
                    break
                }
                elseif ("$val" -match '^(?i:true|1|yes|recording|active)$') {
                    $isRecording = $true
                    break
                }
            }
        }

        if (-not $isRecording) {
            foreach ($strKey in @('status', 'state')) {
                if ($propNames -contains $strKey) {
                    $sVal = "$($obj.$strKey)"
                    if ($sVal -match '(?i)(record|active|running)' -and $sVal -notmatch '(?i)(idle|stop|not|inactive|off)') {
                        $isRecording = $true
                        break
                    }
                }
            }
        }

        foreach ($durKey in @('duration', 'elapsed', 'duration_secs', 'elapsed_secs', 'seconds')) {
            if ($propNames -contains $durKey -and $null -ne $obj.$durKey) {
                $dVal = $obj.$durKey
                if ($dVal -is [int] -or $dVal -is [long] -or $dVal -is [double] -or $dVal -is [decimal]) {
                    $ts = [TimeSpan]::FromSeconds([Math]::Floor([double]$dVal))
                    if ($ts.TotalHours -ge 1) { $detail = $ts.ToString('hh\:mm\:ss') } else { $detail = $ts.ToString('mm\:ss') }
                }
                elseif (-not [string]::IsNullOrWhiteSpace("$dVal")) {
                    $detail = "$dVal"
                }
                break
            }
        }
    }
    catch {
        # Plain-text fallback heuristics.
        if ($raw -match '(?i)"recording"\s*:\s*true' -or
            ($raw -match '(?i)\brecording\b' -and $raw -notmatch '(?i)(not\s+recording|idle|stopped|"recording"\s*:\s*false)')) {
            $isRecording = $true
            $parsed = $true
        }
        elseif ($raw -match '(?i)(idle|not\s+recording|stopped|"recording"\s*:\s*false)') {
            $isRecording = $false
            $parsed = $true
        }
    }

    # The recorder lives in the background service. When that service is not running,
    # record status answers {"error":"unavailable"}: nothing can be recording, so show IDLE.
    if (-not $parsed -and ([string]$Result.StdOut + ' ' + [string]$Result.StdErr) -match '(?i)"error"\s*:\s*"unavailable"' -and -not $script:ManualRecording) {
        $parsed = $true
        $isRecording = $false
    }

    if (-not $parsed) {
        Set-RecordingBadgeState -State 'UNKNOWN'
    }
    elseif ($isRecording) {
        Set-RecordingBadgeState -State 'RECORDING' -Detail $detail
    }
    else {
        Set-RecordingBadgeState -State 'IDLE'
    }
}

function Request-LatestRecordingScan {
    [void]$script:RecordingScanner.ScanIfIdle($script:RecordingsDir, [string[]]$script:RecordingExtensions, $script:RecordingScanDepth)
}

function Update-LatestRecordingUi {
    param([DeskDiveGuiHost2.FileScanResult]$Result)

    $script:LatestRecording = $null
    $btnOpenLatest.IsEnabled = $false
    $btnRecycleLatest.IsEnabled = $false
    $lblLatestRecording.Foreground = $script:Brushes.Sys

    if ($Result.DirectoryMissing) {
        $lblLatestRecording.Text = 'Recordings folder does not exist yet'
        $lblLatestRecording.ToolTip = $script:RecordingsDir
        return
    }
    if (-not [string]::IsNullOrEmpty($Result.ErrorMessage)) {
        $lblLatestRecording.Text = 'Scan failed: ' + $Result.ErrorMessage
        $lblLatestRecording.ToolTip = $script:RecordingsDir
        return
    }
    if (-not $Result.Found) {
        $lblLatestRecording.Text = 'No recordings yet'
        $lblLatestRecording.ToolTip = $script:RecordingsDir
        return
    }

    $script:LatestRecording = $Result
    $when = $Result.LastWriteTime.ToString('MMM d HH:mm')
    $lblLatestRecording.Text = '{0}   {1}   {2}   {1}   {3}' -f $Result.Name, $script:G.Mid, (Format-ByteSize $Result.Length), $when
    $lblLatestRecording.ToolTip = ("{0}`n{1} recording file(s) found" -f $Result.FullPath, $Result.FileCount)
    $lblLatestRecording.Foreground = $script:Brushes.SlateText
    $btnOpenLatest.IsEnabled = $true
    $btnRecycleLatest.IsEnabled = ($script:LastRecState -eq 'IDLE')
}

function Open-LatestRecording {
    $r = $script:LatestRecording
    if ($null -eq $r -or -not (Test-Path -LiteralPath $r.FullPath -PathType Leaf)) {
        Write-ConsoleLine -Tag 'FILES' -Stream 'WARN' -Message 'The latest recording is no longer there; rescanning.'
        Request-LatestRecordingScan
        return
    }
    Start-ShellOpen -Target $r.FullPath
    Write-ConsoleLine -Tag 'FILES' -Stream 'OK' -Message ('Opened ' + $r.FullPath)
}

function Open-RecordingsFolder {
    if (-not (Test-Path -LiteralPath $script:RecordingsDir)) {
        [void](New-Item -ItemType Directory -Path $script:RecordingsDir -Force)
        Write-ConsoleLine -Tag 'FILES' -Stream 'SYS' -Message ('Created recordings folder: ' + $script:RecordingsDir)
    }
    $r = $script:LatestRecording
    if ($null -ne $r -and (Test-Path -LiteralPath $r.FullPath -PathType Leaf)) {
        Start-ShellOpen -Target 'explorer.exe' -Arguments ('/select,"{0}"' -f $r.FullPath)
    }
    else {
        Start-ShellOpen -Target 'explorer.exe' -Arguments ('"{0}"' -f $script:RecordingsDir)
    }
    Write-ConsoleLine -Tag 'FILES' -Stream 'OK' -Message ('Opened recordings folder: ' + $script:RecordingsDir)
}

function Invoke-RecycleLatestRecording {
    $r = $script:LatestRecording
    if ($null -eq $r) { return }
    if ($script:LastRecState -ne 'IDLE') {
        Write-ConsoleLine -Tag 'FILES' -Stream 'WARN' -Message 'Stop the recording before recycling the latest file (recording status must be IDLE).'
        return
    }
    if (-not (Test-Path -LiteralPath $r.FullPath -PathType Leaf)) {
        Write-ConsoleLine -Tag 'FILES' -Stream 'WARN' -Message 'The latest recording is no longer there; rescanning.'
        Request-LatestRecordingScan
        return
    }
    if ($null -eq ('Microsoft.VisualBasic.FileIO.FileSystem' -as [type])) {
        Write-ConsoleLine -Tag 'FILES' -Stream 'DANGER' -Message 'Microsoft.VisualBasic is not available, so nothing was deleted.'
        return
    }

    $size = Format-ByteSize ([System.IO.FileInfo]::new($r.FullPath).Length)
    $answer = Show-Dialog -Text ("Send this recording to the Recycle Bin?`n`n{0}`n{1}" -f $r.FullPath, $size) -Caption 'Recycle Latest' `
        -Buttons ([System.Windows.MessageBoxButton]::YesNo) -Icon ([System.Windows.MessageBoxImage]::Question)
    if ($answer -ne [System.Windows.MessageBoxResult]::Yes) {
        Write-ConsoleLine -Tag 'FILES' -Stream 'SYS' -Message 'Recycle cancelled.'
        return
    }

    try {
        # AllDialogs (not OnlyErrorDialogs): if Windows cannot recycle the file (e.g. too large for the
        # bin, network drive) the shell asks before any permanent delete instead of silently deleting.
        [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile(
            $r.FullPath,
            [Microsoft.VisualBasic.FileIO.UIOption]::AllDialogs,
            [Microsoft.VisualBasic.FileIO.RecycleOption]::SendToRecycleBin,
            [Microsoft.VisualBasic.FileIO.UICancelOption]::ThrowException)
        Write-ConsoleLine -Tag 'FILES' -Stream 'OK' -Message ('Sent to the Recycle Bin: ' + $r.Name)
    }
    catch {
        if ($_.Exception.GetBaseException() -is [System.OperationCanceledException]) {
            Write-ConsoleLine -Tag 'FILES' -Stream 'SYS' -Message 'Recycle cancelled in the Windows dialog.'
        }
        else {
            Write-ConsoleLine -Tag 'FILES' -Stream 'DANGER' -Message ('Could not recycle the file: ' + $_.Exception.Message)
        }
    }
    Request-LatestRecordingScan
}

# ============================================================================
# Global Emergency Stop hotkey (RegisterHotKey + HwndSource.AddHook)
# ============================================================================
function ConvertFrom-HotkeyString {
    param([string]$Text)

    if ([string]::IsNullOrWhiteSpace($Text)) { return $null }
    $mods = 0
    $keyName = $null
    foreach ($partRaw in ($Text -split '\+')) {
        $part = $partRaw.Trim()
        if ($part.Length -eq 0) { continue }
        if ($part -match '^(?i)(ctrl|control)$') { $mods = $mods -bor 0x0002; continue }
        if ($part -match '^(?i)alt$') { $mods = $mods -bor 0x0001; continue }
        if ($part -match '^(?i)shift$') { $mods = $mods -bor 0x0004; continue }
        if ($part -match '^(?i)(win|windows)$') { $mods = $mods -bor 0x0008; continue }
        if ($null -ne $keyName) { return $null }
        $keyName = $part
    }
    if ($null -eq $keyName -or $mods -eq 0) { return $null }

    $aliases = @{ 'esc' = 'Escape'; 'del' = 'Delete'; 'ins' = 'Insert'; 'pgup' = 'PageUp'; 'pgdn' = 'PageDown'; 'break' = 'Pause'; 'return' = 'Enter' }
    $lookup = $keyName.ToLowerInvariant()
    if ($aliases.ContainsKey($lookup)) { $keyName = $aliases[$lookup] }
    if ($keyName -match '^[0-9]$') { $keyName = 'D' + $keyName }

    try {
        $key = [System.Windows.Input.Key]([Enum]::Parse([System.Windows.Input.Key], $keyName, $true))
    }
    catch {
        return $null
    }
    if (-not [Enum]::IsDefined([System.Windows.Input.Key], $key) -or $key -eq [System.Windows.Input.Key]::None) { return $null }
    $vk = [System.Windows.Input.KeyInterop]::VirtualKeyFromKey($key)
    if ($vk -le 0) { return $null }

    $parts = New-Object 'System.Collections.Generic.List[string]'
    if ($mods -band 0x0002) { $parts.Add('Ctrl') }
    if ($mods -band 0x0001) { $parts.Add('Alt') }
    if ($mods -band 0x0004) { $parts.Add('Shift') }
    if ($mods -band 0x0008) { $parts.Add('Win') }
    $keyDisplay = $key.ToString()
    if ($keyDisplay -eq 'Escape') { $keyDisplay = 'Esc' }
    if ($keyDisplay -match '^D([0-9])$') { $keyDisplay = $Matches[1] }
    $parts.Add($keyDisplay)

    return [pscustomobject]@{
        Modifiers  = [uint32]$mods
        VirtualKey = [uint32]$vk
        Display    = ($parts -join '+')
        Source     = $Text
    }
}

function Register-EmergencyHotkey {
    try {
        if ($null -eq $script:Hotkey) {
            $script:Hotkey = New-Object DeskDiveGuiHost2.GlobalHotkey($script:HotkeyId)
            # Presses are drained by $script:UiPumpTimer (see ConsumePendingPresses), never inside WndProc.
        }

        $helper = New-Object System.Windows.Interop.WindowInteropHelper($window)
        $hwnd = $helper.EnsureHandle()

        if ($null -eq $script:HotkeySource) {
            $source = [System.Windows.Interop.HwndSource]::FromHwnd($hwnd)
            if ($null -eq $source) { throw 'No HwndSource for the main window.' }
            # Compiled WndProc bound as an HwndSourceHook; no PowerShell runs inside the window procedure.
            $hook = [System.Delegate]::CreateDelegate([System.Windows.Interop.HwndSourceHook], $script:Hotkey, 'WndProc')
            $source.AddHook($hook)
            $script:HotkeySource = $source
            $script:HotkeyHook = $hook
        }

        $candidates = New-Object 'System.Collections.Generic.List[string]'
        foreach ($c in (@($script:GuiPrefs.EmergencyHotkey) + $script:FallbackHotkeys)) {
            if (-not [string]::IsNullOrWhiteSpace($c) -and -not $candidates.Contains($c)) { $candidates.Add($c) }
        }

        $isFirst = $true
        foreach ($combo in $candidates) {
            $parsed = ConvertFrom-HotkeyString $combo
            if ($null -eq $parsed) {
                Write-ConsoleLine -Tag 'HOTKEY' -Stream 'WARN' -Message ("'{0}' is not a valid hotkey (example: Ctrl+Alt+Shift+Escape)." -f $combo)
                $isFirst = $false
                continue
            }
            if ($script:Hotkey.TryRegister($hwnd, $parsed.Modifiers, $parsed.VirtualKey)) {
                $script:ActiveHotkeyText = $parsed.Display
                $lblEmergencyHotkey.Text = $parsed.Display
                $btnEmergencyStop.ToolTip = ("Immediately kills the active run and every DeskPilot engine process.`nGlobal hotkey: {0} (works while other windows have focus)." -f $parsed.Display)
                if ($isFirst) {
                    Write-ConsoleLine -Tag 'HOTKEY' -Stream 'OK' -Message ('Global Emergency Stop hotkey registered: {0}' -f $parsed.Display)
                }
                else {
                    Write-ConsoleLine -Tag 'HOTKEY' -Stream 'WARN' -Message ('Using fallback Emergency Stop hotkey {0}.' -f $parsed.Display)
                }
                return
            }

            $err = $script:Hotkey.LastError
            $why = 'Win32 error {0}' -f $err
            if ($err -eq 1409) { $why = 'already taken by Windows or another application (Windows normally reserves Ctrl+Shift+Esc for Task Manager)' }
            Write-ConsoleLine -Tag 'HOTKEY' -Stream 'WARN' -Message ('Could not register {0}: {1}.' -f $parsed.Display, $why)
            $isFirst = $false
        }

        $lblEmergencyHotkey.Text = 'no hotkey'
        Write-ConsoleLine -Tag 'HOTKEY' -Stream 'DANGER' -Message ('No global Emergency Stop hotkey could be registered (tried {0}). Use the Emergency Stop button, or set "emergencyHotkey" in gui-state.json.' -f ($candidates -join ', '))
    }
    catch {
        $lblEmergencyHotkey.Text = 'no hotkey'
        Write-ConsoleLine -Tag 'HOTKEY' -Stream 'DANGER' -Message ('Global hotkey setup failed: ' + $_.Exception.Message)
    }
}

function Unregister-EmergencyHotkey {
    if ($null -ne $script:HotkeySource -and $null -ne $script:HotkeyHook) {
        try { $script:HotkeySource.RemoveHook($script:HotkeyHook) } catch { Write-Verbose 'RemoveHook failed.' }
    }
    $script:HotkeySource = $null
    $script:HotkeyHook = $null
    if ($null -ne $script:Hotkey) {
        try { $script:Hotkey.Dispose() } catch { Write-Verbose 'Hotkey dispose failed.' }
        $script:Hotkey = $null
    }
}

# ============================================================================
# Console log: copy / save
# ============================================================================
function Get-ConsoleText {
    $range = New-Object System.Windows.Documents.TextRange($rtbConsole.Document.ContentStart, $rtbConsole.Document.ContentEnd)
    return [string]$range.Text
}

function Copy-ConsoleLog {
    $text = Get-ConsoleText
    if ([string]::IsNullOrWhiteSpace($text)) {
        Write-ConsoleLine -Tag 'SYS' -Stream 'SYS' -Message 'The console is empty.'
        return
    }
    $copied = $false
    $lastError = ''
    for ($attempt = 0; $attempt -lt 3 -and -not $copied; $attempt++) {
        try {
            [System.Windows.Clipboard]::SetText($text)
            $copied = $true
        }
        catch {
            # The clipboard can be briefly locked by another application.
            $lastError = $_.Exception.Message
            Start-Sleep -Milliseconds 80
        }
    }
    if ($copied) {
        Write-ConsoleLine -Tag 'SYS' -Stream 'OK' -Message 'Console log copied to the clipboard.'
    }
    else {
        Write-ConsoleLine -Tag 'SYS' -Stream 'WARN' -Message ('Clipboard copy failed: ' + $lastError)
    }
}

function Save-ConsoleLog {
    $text = Get-ConsoleText
    $dialog = New-Object Microsoft.Win32.SaveFileDialog
    $dialog.Title = 'Save DeskPilot AI console log'
    $dialog.FileName = 'deskpilot-log-{0}.txt' -f (Get-Date).ToString('yyyyMMdd-HHmmss')
    $dialog.DefaultExt = '.txt'
    $dialog.Filter = 'Text files (*.txt)|*.txt|Log files (*.log)|*.log|All files (*.*)|*.*'
    $dialog.AddExtension = $true
    $dialog.OverwritePrompt = $true
    $docs = [Environment]::GetFolderPath([Environment+SpecialFolder]::MyDocuments)
    if (-not [string]::IsNullOrEmpty($docs) -and (Test-Path -LiteralPath $docs)) { $dialog.InitialDirectory = $docs }

    if ($dialog.ShowDialog($window) -eq $true) {
        [System.IO.File]::WriteAllText($dialog.FileName, $text, (New-Object System.Text.UTF8Encoding($true)))
        Write-ConsoleLine -Tag 'SYS' -Stream 'OK' -Message ('Console log saved to ' + $dialog.FileName)
    }
}

# ============================================================================
# Dark context-menu helpers
# ============================================================================
function New-DarkContextMenu {
    $menu = New-Object System.Windows.Controls.ContextMenu
    $menu.Style = $window.FindResource('DarkContextMenuStyle')
    return $menu
}

function New-DarkSeparator {
    $sep = New-Object System.Windows.Controls.Separator
    $sep.Style = $window.FindResource('DarkMenuSeparatorStyle')
    return $sep
}

function New-DarkMenuItem {
    param(
        [string]$Header,
        $Tag = $null,
        [scriptblock]$OnClick,
        [string]$ToolTip,
        [switch]$Disabled
    )
    $item = New-Object System.Windows.Controls.MenuItem
    $item.Style = $window.FindResource('DarkMenuItemStyle')
    $text = New-Object System.Windows.Controls.TextBlock
    $text.Text = $Header
    $text.TextTrimming = [System.Windows.TextTrimming]::CharacterEllipsis
    $text.MaxWidth = 580
    $item.Header = $text
    $item.Tag = $Tag
    if (-not [string]::IsNullOrEmpty($ToolTip)) { $item.ToolTip = $ToolTip }
    if ($Disabled) { $item.IsEnabled = $false }
    if ($null -ne $OnClick) { $item.Add_Click($OnClick) }
    return $item
}

function Test-CtrlPressed {
    $mods = [System.Windows.Input.Keyboard]::Modifiers
    return (([int]($mods -band [System.Windows.Input.ModifierKeys]::Control)) -ne 0)
}

function Set-PromptText {
    param([string]$Text)
    $txtPrompt.Text = $Text
    $txtPrompt.CaretIndex = $txtPrompt.Text.Length
    [void]$txtPrompt.Focus()
}

# ============================================================================
# Prompt history dropdown
# ============================================================================
function Show-PromptHistoryMenu {
    $menu = New-DarkContextMenu
    if ($script:PromptHistory.Count -eq 0) {
        [void]$menu.Items.Add((New-DarkMenuItem -Header 'No prompts yet' -Disabled))
    }
    else {
        foreach ($p in $script:PromptHistory) {
            $item = New-DarkMenuItem -Header (Get-PromptPreview -Text $p -MaxLength 96) -Tag $p -ToolTip $p -OnClick {
                param($src, $evt)
                $pickedPrompt = [string]$src.Tag
                Invoke-Safely 'Prompt history' {
                    if (Test-CtrlPressed) {
                        Invoke-RunTask -PromptOverride $pickedPrompt
                    }
                    else {
                        Set-PromptText -Text $pickedPrompt
                    }
                }
            }
            [void]$menu.Items.Add($item)
        }
        [void]$menu.Items.Add((New-DarkSeparator))
        [void]$menu.Items.Add((New-DarkMenuItem -Header 'Clear history' -OnClick {
                    param($src, $evt)
                    Invoke-Safely 'Clear history' {
                        $script:PromptHistory.Clear()
                        [void](Save-GuiState)
                        Write-ConsoleLine -Tag 'SYS' -Stream 'SYS' -Message 'Prompt history cleared.'
                    }
                }))
    }
    $menu.PlacementTarget = $btnPromptHistory
    $menu.Placement = [System.Windows.Controls.Primitives.PlacementMode]::Bottom
    $menu.IsOpen = $true
}

# ============================================================================
# Quick preset chips
# ============================================================================
function Find-PresetIndex {
    param([string]$Id)
    for ($i = 0; $i -lt $script:Presets.Count; $i++) {
        if ($script:Presets[$i].Id -eq $Id) { return $i }
    }
    return -1
}

function Invoke-PresetChip {
    param($Preset)
    if ($null -eq $Preset) { return }
    if (Test-CtrlPressed) {
        Invoke-RunTask -PromptOverride $Preset.Prompt
    }
    else {
        Set-PromptText -Text $Preset.Prompt
        Write-ConsoleLine -Tag 'PRESET' -Stream 'SYS' -Message ("Loaded preset '{0}'. Press Enter to run it." -f $Preset.Label)
    }
}

function Remove-Preset {
    param($Preset)
    if ($null -eq $Preset) { return }
    $idx = Find-PresetIndex -Id $Preset.Id
    if ($idx -lt 0) { return }
    $script:Presets.RemoveAt($idx)
    Update-PresetChips
    [void](Save-GuiState)
    Write-ConsoleLine -Tag 'PRESET' -Stream 'SYS' -Message ("Removed preset '{0}'." -f $Preset.Label)
}

function Update-PresetChips {
    $pnlPresets.Children.Clear()
    if ($script:Presets.Count -eq 0) {
        $hint = New-Object System.Windows.Controls.TextBlock
        $hint.Text = 'No presets yet. Type a prompt and click "+ Save Prompt".'
        $hint.Foreground = $script:Brushes.Muted
        $hint.FontSize = 12
        $hint.Margin = New-Object System.Windows.Thickness(0, 5, 0, 0)
        [void]$pnlPresets.Children.Add($hint)
        return
    }

    $chipStyle = $window.FindResource('PresetChipStyle')
    foreach ($preset in $script:Presets) {
        $chip = New-Object System.Windows.Controls.Button
        $chip.Style = $chipStyle
        $chip.Content = $preset.Label
        $chip.Tag = $preset
        $chip.ToolTip = ("{0}`n`nClick: load into the prompt   {1}   Ctrl+Click: run now   {1}   Right-click: more" -f $preset.Prompt, $script:G.Bullet)
        $chip.Add_Click({
                param($src, $evt)
                $chipPreset = $src.Tag
                Invoke-Safely 'Preset' { Invoke-PresetChip -Preset $chipPreset }
            })

        $menu = New-DarkContextMenu
        [void]$menu.Items.Add((New-DarkMenuItem -Header 'Run now' -Tag $preset -OnClick {
                    param($src, $evt)
                    $menuPreset = $src.Tag
                    Invoke-Safely 'Preset' { Invoke-RunTask -PromptOverride $menuPreset.Prompt }
                }))
        [void]$menu.Items.Add((New-DarkMenuItem -Header 'Load into prompt' -Tag $preset -OnClick {
                    param($src, $evt)
                    $menuPreset = $src.Tag
                    Invoke-Safely 'Preset' { Set-PromptText -Text $menuPreset.Prompt }
                }))
        [void]$menu.Items.Add((New-DarkSeparator))
        [void]$menu.Items.Add((New-DarkMenuItem -Header 'Remove preset' -Tag $preset -OnClick {
                    param($src, $evt)
                    $menuPreset = $src.Tag
                    Invoke-Safely 'Preset' { Remove-Preset -Preset $menuPreset }
                }))
        $chip.ContextMenu = $menu
        [void]$pnlPresets.Children.Add($chip)
    }
}

function Add-CurrentPromptAsPreset {
    $text = ([string]$txtPrompt.Text).Trim()
    if ($text.Length -eq 0) {
        Write-ConsoleLine -Tag 'PRESET' -Stream 'WARN' -Message 'Type a prompt first, then click "+ Save Prompt".'
        return
    }
    foreach ($p in $script:Presets) {
        if ($p.Prompt -ceq $text) {
            Write-ConsoleLine -Tag 'PRESET' -Stream 'SYS' -Message ("That prompt is already saved as '{0}'." -f $p.Label)
            return
        }
    }
    if ($script:Presets.Count -ge $script:MaxPresets) {
        Write-ConsoleLine -Tag 'PRESET' -Stream 'WARN' -Message ('You already have {0} presets (the maximum). Remove one first.' -f $script:MaxPresets)
        return
    }
    $label = New-PresetLabel $text
    $script:Presets.Add((New-PresetObject -Label $label -Prompt $text))
    Update-PresetChips
    [void](Save-GuiState)
    Write-ConsoleLine -Tag 'PRESET' -Stream 'OK' -Message ("Saved preset '{0}'. Use Edit Presets to rename or reorder it." -f $label)
}

function ConvertTo-PresetEditorText {
    param($Items)
    $sb = New-Object System.Text.StringBuilder
    [void]$sb.AppendLine('# Label | Prompt      (write \n for a line break inside a prompt)')
    # No @() here: Windows PowerShell 5.1 cannot wrap a List[object] ("Argument types do not match").
    foreach ($p in $Items) {
        $label = ([string]$p.Label).Replace('|', '/')
        $prompt = (([string]$p.Prompt).Replace('\', '\\')) -replace '\r?\n', '\n'
        [void]$sb.AppendLine(('{0} | {1}' -f $label, $prompt))
    }
    return $sb.ToString()
}

function ConvertFrom-PresetEditorText {
    param([string]$Text)
    $presets = New-Object 'System.Collections.Generic.List[object]'
    $errors = New-Object 'System.Collections.Generic.List[string]'
    $lineNo = 0
    foreach ($line in ([string]$Text -split '\r?\n')) {
        $lineNo++
        $t = $line.Trim()
        if ($t.Length -eq 0 -or $t.StartsWith('#')) { continue }
        $bar = $t.IndexOf('|')
        if ($bar -lt 0) {
            $label = ''
            $prompt = $t
        }
        else {
            $label = $t.Substring(0, $bar).Trim()
            $prompt = $t.Substring($bar + 1).Trim()
        }
        $prompt = [regex]::Replace($prompt, '\\(\\|n)', [System.Text.RegularExpressions.MatchEvaluator]{
                param($m)
                if ($m.Groups[1].Value -eq 'n') { "`n" } else { '\' }
            }).Trim()
        if ($prompt.Length -eq 0) {
            $errors.Add(('Line {0}: the prompt is empty.' -f $lineNo))
            continue
        }
        if ($prompt.Length -gt $script:MaxPromptChars) {
            $errors.Add(('Line {0}: the prompt is longer than {1} characters.' -f $lineNo, $script:MaxPromptChars))
            continue
        }
        if ($label.Length -eq 0) { $label = New-PresetLabel $prompt }
        if ($label.Length -gt 32) { $label = $label.Substring(0, 31) + $script:G.Ellip }
        if ($presets.Count -ge $script:MaxPresets) {
            $errors.Add(('Only {0} presets are allowed.' -f $script:MaxPresets))
            break
        }
        $presets.Add((New-PresetObject -Label $label -Prompt $prompt))
    }
    return @{
        Presets = $presets.ToArray()
        Errors  = $errors.ToArray()
    }
}

function Show-PresetEditor {
    $dialog = New-XamlWindow -Xaml $script:PresetDialogXaml
    $dialog.Owner = $window
    if ($null -ne $window.Icon) { $dialog.Icon = $window.Icon }
    Set-DarkTitleBar -Target $dialog
    $editorBox    = Get-UiElement $dialog 'TxtPresetEditor'
    $editorStatus = Get-UiElement $dialog 'LblPresetStatus'
    $editorReset  = Get-UiElement $dialog 'BtnPresetDefaults'
    $editorSave   = Get-UiElement $dialog 'BtnPresetSave'

    $editorBox.Text = ConvertTo-PresetEditorText $script:Presets
    $script:PresetEditorResult = $null

    $editorReset.Add_Click({
            $editorBox.Text = ConvertTo-PresetEditorText $script:DefaultPresets
            $editorStatus.Text = 'Default presets loaded. Click Save Presets to keep them.'
        })
    $editorSave.Add_Click({
            try {
                $parsed = ConvertFrom-PresetEditorText -Text $editorBox.Text
                if (@($parsed.Errors).Count -gt 0) {
                    $editorStatus.Text = @($parsed.Errors)[0]
                    return
                }
                $script:PresetEditorResult = @($parsed.Presets)
                $dialog.DialogResult = $true
            }
            catch {
                $editorStatus.Text = $_.Exception.Message
            }
        })

    $dialog.Add_ContentRendered({ [void]$editorBox.Focus() })
    $result = $dialog.ShowDialog()
    if ($result -eq $true -and $null -ne $script:PresetEditorResult) {
        $script:Presets.Clear()
        foreach ($p in $script:PresetEditorResult) { $script:Presets.Add($p) }
        Update-PresetChips
        [void](Save-GuiState)
        Write-ConsoleLine -Tag 'PRESET' -Stream 'OK' -Message ('Saved {0} preset(s).' -f $script:Presets.Count)
    }
    $script:PresetEditorResult = $null
}

# ============================================================================
# Process exit handling (called from the UI pump)
# ============================================================================
function Invoke-ProcessExitEvent {
    param([DeskDiveGuiHost2.ProcessExitEvent]$ExitEvent)

    $streamKind = 'ERR'
    if ($ExitEvent.WasKilled) { $streamKind = 'WARN' }
    elseif ($ExitEvent.ExitCode -eq 0) { $streamKind = 'OK' }
    $statusWord = 'exited with code {0}' -f $ExitEvent.ExitCode
    if ($ExitEvent.WasKilled) { $statusWord = 'terminated' }
    Write-ConsoleLine -Tag $ExitEvent.Tag -Stream $streamKind -Message ('Process (PID {0}) {1}.' -f $ExitEvent.ProcessId, $statusWord)
    if (-not $ExitEvent.OutputDrained) {
        Write-ConsoleLine -Tag $ExitEvent.Tag -Stream 'SYS' -Message 'A child process still holds the output pipes open; continuing without waiting for it.'
    }

    if ($ExitEvent.Tag -eq 'TASK') {
        if ($null -eq $script:ActiveTaskProcess -or $ExitEvent.SessionToken -ne $script:ActiveTaskProcess.SessionToken) { return }
        Cancel-PendingQuit
        if ($null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.ProcessId -eq $ExitEvent.ProcessId) {
            try { $script:ActiveTaskProcess.Dispose() } catch { Write-Verbose 'Dispose failed.' }
            $script:ActiveTaskProcess = $null
        }
        if ($null -eq $script:ActiveTaskProcess) {
            $result = 'Ended'
            if ($ExitEvent.WasKilled) { $result = 'Stopped' }
            elseif ($script:TurnFinished) { $result = 'Completed' }
            elseif ($ExitEvent.ExitCode -ne 0) { $result = 'Failed' }
            $script:LastTaskExitCode = $ExitEvent.ExitCode
            $script:TurnFinished = $false
            $script:VoiceMuted = $false
            if ($null -ne $script:SpeechHost) { try { $script:SpeechHost.Muted = $false } catch { Write-Verbose 'mute reset' } }
            Write-RunSummary -Result $result
        }
        if (-not $ExitEvent.WasKilled -and $null -eq $script:ActiveTaskProcess) {
            Set-TaskUiState -State 'READY'
            $lblFooterRight.Text = 'Last exit: {0} at {1}' -f $ExitEvent.ExitCode, (Get-Date).ToString('HH:mm:ss')
        }
        return
    }

    for ($i = $script:BackgroundProcs.Count - 1; $i -ge 0; $i--) {
        $bg = $script:BackgroundProcs[$i]
        if (-not $bg.IsRunning) {
            try { $bg.Dispose() } catch { Write-Verbose 'Dispose failed.' }
            $script:BackgroundProcs.RemoveAt($i)
        }
    }

    if ($ExitEvent.Tag -eq 'RECORD') {
        Request-RecordingStatusPoll
        Request-LatestRecordingScan
    }
}

# ============================================================================
# Wire up control events (every handler is wrapped so one failure never kills the UI)
# ============================================================================

# Prompt placeholder
$txtPrompt.Add_TextChanged({
        if ([string]::IsNullOrEmpty($txtPrompt.Text)) {
            $lblPromptPlaceholder.Visibility = [System.Windows.Visibility]::Visible
        }
        else {
            $lblPromptPlaceholder.Visibility = [System.Windows.Visibility]::Collapsed
        }
    })

# Enter runs the task (Shift+Enter inserts a new line - default TextBox behaviour)
$txtPrompt.Add_PreviewKeyDown({
        param($src, $evt)
        if ($evt.Key -eq [System.Windows.Input.Key]::Return -and
            [System.Windows.Input.Keyboard]::Modifiers -eq [System.Windows.Input.ModifierKeys]::None) {
            $evt.Handled = $true
            Invoke-Safely 'Run task' { Invoke-RunTask }
        }
    })

# Ctrl+Enter runs immediately from anywhere in the window (except other text inputs)
$window.Add_PreviewKeyDown({
        param($src, $evt)
        if ($evt.Key -eq [System.Windows.Input.Key]::Escape -and $null -ne $script:VoiceStartup) {
            $evt.Handled = $true
            Cancel-VoiceStartup
            return
        }
        if ($evt.Key -eq [System.Windows.Input.Key]::Return -and
            [System.Windows.Input.Keyboard]::Modifiers -eq [System.Windows.Input.ModifierKeys]::Control) {
            $focused = [System.Windows.Input.Keyboard]::FocusedElement
            if ($focused -is [System.Windows.Controls.TextBox] -and -not [object]::ReferenceEquals($focused, $txtPrompt)) { return }
            $evt.Handled = $true
            Invoke-Safely 'Run task' { Invoke-RunTask }
        }
    })

$btnRunTask.Add_Click({ Invoke-Safely 'Run task' { Invoke-RunTask } })
$btnResume.Add_Click({ Invoke-Safely 'Resume task' { Invoke-ResumeTask } })
$btnEmergencyStop.Add_Click({ Invoke-Safely 'Emergency stop' { Invoke-EmergencyStop -Source 'button' } })

# Prompt history & presets
$btnPromptHistory.Add_Click({ Invoke-Safely 'Prompt history' { Show-PromptHistoryMenu } })
$btnRunHistory.Add_Click({ Invoke-Safely 'Run history' { Show-RunHistoryWindow } })
$btnThemeToggle.Add_Click({ Invoke-Safely 'Switch theme' { Switch-Theme } })
$btnTour.Add_Click({ Invoke-Safely 'Tour' { Show-TutorialWindow } })
$btnApiKeys.Add_Click({ Invoke-Safely 'API keys' { Show-ApiKeysWindow } })
$cmbProvider.Add_SelectionChanged({
        if ($script:SuppressUiEvents) { return }
        Invoke-Safely 'Provider change' {
            $sel = [string]$cmbProvider.SelectedItem
            Update-ModelComboItems
            $info = Get-ProviderInfo $sel
            $script:SuppressUiEvents = $true
            try {
                if ($sel -eq $script:Config.EffectiveProvider) { $cmbModel.Text = $script:Config.EffectiveModel }
                elseif ($null -ne $info) { $cmbModel.Text = $info.DefaultModel }
            }
            finally { $script:SuppressUiEvents = $false }
            if ($null -ne $info -and -not (Test-ProviderHasKey -Id $sel -SavedNames (Get-SavedCredentialNames))) {
                Write-ConsoleLine -Tag 'KEYS' -Stream 'WARN' -Message ('{0} has no API key yet. Add one with the API Keys button, then Apply Model.' -f $info.Label)
            }
        }
    })
$btnAddPreset.Add_Click({ Invoke-Safely 'Save preset' { Add-CurrentPromptAsPreset } })
$btnEditPresets.Add_Click({ Invoke-Safely 'Edit presets' { Show-PresetEditor } })

# Provider / model switcher
$btnApplyModel.Add_Click({ Invoke-Safely 'Apply Model' { Invoke-ApplyModel } })
$btnQuickKimi.Add_Click({ Invoke-Safely 'Quick Model Kimi' { Invoke-QuickModelSwitch -Slug 'moonshotai/kimi-k3.1-pro' } })
$btnQuickDeepSeek.Add_Click({ Invoke-Safely 'Quick Model DeepSeek' { Invoke-QuickModelSwitch -Slug 'deepseek/deepseek-v4.1-flash-1214' } })
$btnQuickGemini.Add_Click({ Invoke-Safely 'Quick Model Gemini' { Invoke-QuickModelSwitch -Slug 'google/gemini-3.8-flash' } })
$cmbModel.Add_PreviewKeyDown({
        param($src, $evt)
        if ($evt.Key -eq [System.Windows.Input.Key]::Return -and
            [System.Windows.Input.Keyboard]::Modifiers -eq [System.Windows.Input.ModifierKeys]::None -and
            -not $cmbModel.IsDropDownOpen) {
            $evt.Handled = $true
            Invoke-Safely 'Apply Model' { Invoke-ApplyModel }
        }
    })
$btnReloadConfig.Add_Click({
        Invoke-Safely 'Reload config' {
            Update-ConfigUi
            Write-ConsoleLine -Tag 'CONFIG' -Stream 'SYS' -Message ('Reloaded ' + $script:ConfigPath)
        }
    })

# Quick config
$cmbTimeout.AddHandler(
    [System.Windows.Controls.Primitives.TextBoxBase]::TextChangedEvent,
    [System.Windows.Controls.TextChangedEventHandler] {
        param($src, $evt)
        if (-not $script:SuppressUiEvents) { Invoke-Safely 'Quick config' { Update-QuickConfigDirtyState } }
    })
$cmbTimeout.Add_SelectionChanged({
        param($src, $evt)
        if ($script:SuppressUiEvents) { return }
        # Evaluate after the editable text box has picked up the new selection.
        [void]$window.Dispatcher.BeginInvoke(
            [System.Windows.Threading.DispatcherPriority]::Background,
            [System.Action] { Invoke-Safely 'Quick config' { Update-QuickConfigDirtyState } })
    })
$chkActionBlock.Add_Click({
        $script:QuickConfig.ActionTouched = $true
        Invoke-Safely 'Quick config' { Update-QuickConfigDirtyState }
    })
$btnSaveQuickConfig.Add_Click({ Invoke-Safely 'Save quick config' { Invoke-SaveQuickConfig } })

# Recording controls (Start and Stop both stay usable at all times)
$btnRecStart.Add_Click({ Invoke-Safely 'Start recording' { Start-ManualRecording } })
$btnRecStop.Add_Click({ Invoke-Safely 'Stop recording' { Stop-ManualRecording } })
$btnScoreboard.Add_Click({ Invoke-Safely 'Scoreboard' { Show-ScoreboardWindow } })
$chkSpeakReplies.Add_Click({ $script:GuiPrefs.SpeakReplies = ($chkSpeakReplies.IsChecked -eq $true); if ($chkSpeakReplies.IsChecked -ne $true) { Stop-SpokenReply }; try { [void](Save-GuiState) } catch { Write-Verbose 'save' } })
$chkRecordReplay.Add_Click({ $script:GuiPrefs.RecordReplays = ($chkRecordReplay.IsChecked -eq $true); try { [void](Save-GuiState) } catch { Write-Verbose 'save' } })
$bdrRecStatus.Add_MouseLeftButtonUp({
        Invoke-Safely 'Recording status' {
            Write-ConsoleLine -Tag 'RECORD' -Stream 'SYS' -Message 'Refreshing recording status...'
            Request-RecordingStatusPoll
            Request-LatestRecordingScan
        }
    })
$btnOpenRecordings.Add_Click({ Invoke-Safely 'Open recordings folder' { Open-RecordingsFolder } })
$btnOpenLatest.Add_Click({ Invoke-Safely 'Open latest recording' { Open-LatestRecording } })
$btnRecycleLatest.Add_Click({ Invoke-Safely 'Recycle latest recording' { Invoke-RecycleLatestRecording } })

# Health pill
$bdrHealthStatus.Add_MouseLeftButtonUp({ Invoke-Safely 'Health check' { Start-HealthCheck -Reason 'manual' } })

# Utilities & diagnostics
$btnDoctor.Add_Click({ Invoke-Safely 'Doctor' { Start-DeskDiveAsync -Arguments @('doctor') -Tag 'DOCTOR' } })
$btnUsage.Add_Click({ Invoke-Safely 'Usage' { Start-DeskDiveAsync -Arguments @('usage') -Tag 'USAGE' } })
$btnHistory.Add_Click({ Invoke-Safely 'History' { Start-DeskDiveAsync -Arguments @('history') -Tag 'HISTORY' } })
$btnKillStuck.Add_Click({ Invoke-Safely 'Kill stuck' { Invoke-KillStuck } })

$btnOpenConfig.Add_Click({
        Invoke-Safely 'Open config' {
            if (-not (Test-Path -LiteralPath $script:ConfigPath)) {
                Write-ConsoleLine -Tag 'CONFIG' -Stream 'WARN' -Message ('Config file does not exist yet: ' + $script:ConfigPath)
                $parentDir = Split-Path -Parent $script:ConfigPath
                if (-not (Test-Path -LiteralPath $parentDir)) {
                    [void](New-Item -ItemType Directory -Path $parentDir -Force)
                }
            }
            Start-Process -FilePath 'notepad.exe' -ArgumentList (ConvertTo-Win32Arg $script:ConfigPath)
            Write-ConsoleLine -Tag 'CONFIG' -Stream 'OK' -Message ('Opened config in Notepad: ' + $script:ConfigPath + ' (the GUI reloads it after you save).')
        }
    })

$btnOpenTui.Add_Click({
        Invoke-Safely 'Terminal UI' {
            if (-not (Test-DeskDiveBinary)) { return }
            $escapedExe = $script:DeskDiveExe.Replace("'", "''")
            $psCommand = "& '$escapedExe' ui"
            Start-Process -FilePath 'powershell.exe' -ArgumentList @('-NoExit', '-Command', ('"{0}"' -f $psCommand.Replace('"', '\"')))
            Write-ConsoleLine -Tag 'TUI' -Stream 'OK' -Message 'Launched the DeskPilot AI Terminal UI in a new PowerShell window.'
        }
    })

# Console toolbar
$btnClearLog.Add_Click({
        Invoke-Safely 'Clear log' {
            $rtbConsole.Document.Blocks.Clear()
            Write-ConsoleLine -Tag 'SYS' -Stream 'SYS' -Message 'Console cleared.'
        }
    })
$btnCopyLog.Add_Click({ Invoke-Safely 'Copy log' { Copy-ConsoleLog } })

$btnSaveLog.Add_Click({ Invoke-Safely 'Save log' { Save-ConsoleLog } })

# Last-resort guard: an unexpected exception in any handler is logged instead of closing the app.
$script:UiUnhandledHandler = [System.Windows.Threading.DispatcherUnhandledExceptionEventHandler]{
        param($src, $evt)
        try {
            Write-ConsoleLine -Tag 'ERROR' -Stream 'DANGER' -Message ('Unexpected UI error: ' + $evt.Exception.Message)
        }
        catch {
            Write-Verbose 'Could not log the UI error.'
        }
        $evt.Handled = $true
    }
$window.Dispatcher.Add_UnhandledException($script:UiUnhandledHandler)

# ============================================================================
# DispatcherTimers: UI queue pump (60 ms) & status poller (4 s)
# Both tick on the UI thread, so every UI update below is thread-safe.
# ============================================================================
$script:PumpErrorCount = 0
$script:UiPumpTimer = New-Object System.Windows.Threading.DispatcherTimer
$script:UiPumpTimer.Interval = [TimeSpan]::FromMilliseconds(60)
$script:UiPumpTimer.Add_Tick({
        try {
            if ($null -ne $script:Hotkey -and $script:Hotkey.ConsumePendingPresses() -gt 0) {
                Invoke-Safely 'Emergency hotkey' {
                    Invoke-EmergencyStop -Source ('hotkey ' + $script:ActiveHotkeyText)
                    Show-MainWindowFront
                }
                return
            }
            if ($script:EmergencyInProgress) { return }
            $voicePending = $null -ne $script:VoiceHotkey -and $script:VoiceHotkey.ConsumePendingPresses() -gt 0
            # Emergency Stop above remains independent of native code.
            $startVoice = $voicePending -and $null -eq $script:ActiveTaskProcess
            if ($voicePending -and $script:NativeCore) {
                $bits = 2 + 4 * [int]($null -ne $script:ActiveTaskProcess)
                $startVoice = [DeskPilotNative050]::Rule(4,'','',$bits) -eq 2
            }
            if ($startVoice) {
                Invoke-Safely 'Voice hotkey' { Invoke-VoiceHotkey }
            }
            if ($null -ne $script:VoiceStartup) { Invoke-Safely 'Voice startup' { Receive-VoiceStartup } }
            # 1. Console lines (capped per tick so output bursts never freeze the UI)
            $entry = $null
            $processed = 0
            while ($processed -lt 200 -and $script:LogQueue.TryDequeue([ref]$entry)) {
                Write-ConsoleLine -Tag $entry.Tag -Stream $entry.Stream -Message $entry.Text -Timestamp $entry.Timestamp -NoScroll
                if ($entry.Tag -eq 'TASK' -and $null -ne $script:ActiveTaskProcess -and $entry.SessionToken -eq $script:ActiveTaskProcess.SessionToken) {
                    Update-RunProgress -Stream $entry.Stream -Text $entry.Text -At $entry.Timestamp
                    Update-ResumeFromTaskLine -Text $entry.Text
                }
                $processed++
            }
            if ($processed -gt 0 -and $chkAutoScroll.IsChecked -eq $true) {
                $rtbConsole.ScrollToEnd()
            }
            $droppedLines = [System.Threading.Interlocked]::Exchange([ref][DeskDiveGuiHost2.ManagedProcess]::DroppedLogLines, 0)
            if ($droppedLines -gt 0) {
                Write-ConsoleLine -Tag 'SYS' -Stream 'WARN' -Message ('{0} output line(s) skipped because the console queue was full.' -f $droppedLines) -NoScroll
            }

            # What the microphone heard
            if ($null -ne $script:SpeechHost) {
                $heard = $null
                while ($script:SpeechHost.Heard.TryDequeue([ref]$heard)) {
                    if ($heard -ceq $script:LastHeard) { continue }
                    $script:LastHeard = $heard
                    if ($heard.StartsWith('~')) { Write-ConsoleLine -Tag 'VOICE' -Stream 'SYS' -Message ('Ignored background noise: ' + $heard.Substring(1)) }
                    else { Write-ConsoleLine -Tag 'VOICE' -Stream 'OK' -Message ('Heard: "' + $heard + '"') }
                }
            }

            # 2. Process exits
            $exitEvt = $null
            while ($script:ExitQueue.TryDequeue([ref]$exitEvt)) {
                Invoke-ProcessExitEvent -ExitEvent $exitEvt
            }

            # 3. Captured quick runs (recording status, health check)
            $quick = $null
            while ($script:QuickQueue.TryDequeue([ref]$quick)) {
                switch ($quick.Tag) {
                    'STATUS' { Resolve-RecordingStatusFromOutput -Result $quick }
                    'HEALTH' { Resolve-HealthResult -Result $quick }
                }
            }

            # 4. Recording folder scans
            $scan = $null
            while ($script:ScanQueue.TryDequeue([ref]$scan)) {
                Update-LatestRecordingUi -Result $scan
            }

            # 5. Elapsed time of the active task
            Update-TaskElapsed


        }
        catch {
            $script:PumpErrorCount++
            if ($script:PumpErrorCount -le 5) {
                try { Write-ConsoleLine -Tag 'ERROR' -Stream 'DANGER' -Message ('UI pump: ' + $_.Exception.Message) } catch { Write-Verbose 'pump error' }
            }
            elseif (($script:PumpErrorCount % 25) -eq 0) {
                try { Write-ConsoleLine -Tag 'ERROR' -Stream 'DANGER' -Message ('UI pump: {0} errors so far (latest: {1})' -f $script:PumpErrorCount, $_.Exception.Message) } catch { Write-Verbose 'pump error' }
            }
        }
    })

$script:StatusPollTimer = New-Object System.Windows.Threading.DispatcherTimer
$script:StatusPollTimer.Interval = [TimeSpan]::FromSeconds($script:PollIntervalSec)
$script:StatusPollTimer.Add_Tick({
        Invoke-Safely 'Status poll' {
            Request-RecordingStatusPoll
            Test-ConfigChangedOnDisk
            Receive-PriceRefresh
            $script:PollTick++
            if (($script:PollTick % $script:RecordingScanEvery) -eq 0) { Request-LatestRecordingScan }
        }
    })

# ============================================================================
# Window lifecycle (startup & clean shutdown)
# ============================================================================

# The HWND exists from SourceInitialized on: register the global hotkey there.
$window.Add_SourceInitialized({ Invoke-Safely 'Hotkey registration' { Register-EmergencyHotkey }; Invoke-Safely 'Voice hotkey' { Register-VoiceHotkey } })

$window.Add_Loaded({
        Invoke-Safely 'Startup' {
            if (Test-Path -LiteralPath $script:DeskDiveExe -PathType Leaf) {
                $lblFooterLeft.Text = 'Engine: deskpilot.exe'; $lblFooterLeft.ToolTip = $script:DeskDiveExe
                if ($script:NativeCore) {
                    Write-ConsoleLine -Tag 'CORE' -Stream 'OK' -Message 'Rust core v0.5.0 verified and active.'
                } else {
                    Write-ConsoleLine -Tag 'CORE' -Stream 'WARN' -Message 'Rust core unavailable or failed verification. Using PowerShell compatibility mode.'
                }
                Write-ConsoleLine -Tag 'SYS' -Stream 'OK' -Message ('DeskPilot AI Control Center v{0} (bundled engine v0.6.2) initialized.' -f $script:AppVersion)
            }
            else {
                $lblFooterLeft.Text = 'MISSING BINARY: ' + $script:DeskDiveExe
                Write-ConsoleLine -Tag 'SYS' -Stream 'DANGER' -Message ('DeskPilot AI binary not found at ' + $script:DeskDiveExe)
            }
            $lblFooterRight.Text = 'Config: loaded'; $lblFooterRight.ToolTip = $script:ConfigPath

            Set-TaskUiState -State 'READY'
            Set-RecordingBadgeState -State 'IDLE'
            Update-ModelComboItems
            Update-ConfigUi -Initial
            Update-PresetChips

            $script:UiPumpTimer.Start()
            $script:StatusPollTimer.Start()

            Request-RecordingStatusPoll
            Request-LatestRecordingScan
            # Open the local speech port before the health check (Whisper itself loads on first use).
            if ($null -ne $script:SpeechHost) { [void]$script:SpeechHost.StartRelay() }
            Start-HealthCheck -Reason 'startup'

            [void]$txtPrompt.Focus()

            if ($env:DESKPILOT_THEME_RESTART -ne '1') {
                [void]$window.Dispatcher.BeginInvoke([System.Windows.Threading.DispatcherPriority]::ApplicationIdle, [Action]{
                        # New PC: ask for the OpenRouter key once, then show the tour.
                        Invoke-Safely 'API key setup' { if ($env:DESKPILOT_FORCE_SETUP -eq '1' -or -not (Test-ApiKeyPresent)) { Show-ApiKeyWindow -FirstRun } }
                        if ($script:GuiPrefs.TutorialSeen -ne $true) { Invoke-Safely 'Tour' { Show-TutorialWindow } }
                    })
            }
        }
    })

$window.Add_Closing({
        param($src, $evt)
        Cancel-VoiceStartup
        $leaveRecording = $false
        try {
            $taskRunning = ($null -ne $script:ActiveTaskProcess -and $script:ActiveTaskProcess.IsRunning)
            if ($taskRunning) {
                $answer = Show-Dialog -Text ("A DeskPilot AI task is still running (PID {0}).`n`nStop it and exit?" -f $script:ActiveTaskProcess.ProcessId) `
                    -Buttons ([System.Windows.MessageBoxButton]::YesNo) -Icon ([System.Windows.MessageBoxImage]::Warning)
                if ($answer -ne [System.Windows.MessageBoxResult]::Yes) {
                    $evt.Cancel = $true
                    return
                }
            }

            if ($script:LastRecState -eq 'RECORDING') {
                $answer = Show-Dialog -Text "Screen recording appears to be active.`n`nYes: stop the recording, then exit`nNo: exit and leave it recording`nCancel: keep the window open" `
                    -Buttons ([System.Windows.MessageBoxButton]::YesNoCancel) -Icon ([System.Windows.MessageBoxImage]::Question)
                if ($answer -eq [System.Windows.MessageBoxResult]::Cancel) {
                    $evt.Cancel = $true
                    return
                }
                if ($answer -eq [System.Windows.MessageBoxResult]::No) {
                    $leaveRecording = $true
                }
                elseif ($answer -eq [System.Windows.MessageBoxResult]::Yes -and (Test-Path -LiteralPath $script:DeskDiveExe -PathType Leaf)) {
                    $window.Cursor = [System.Windows.Input.Cursors]::Wait
                    $stopRes = $null
                    try {
                        $stopRes = [DeskDiveGuiHost2.AsyncQuickRunner]::RunBlocking('RECSTOP', $script:DeskDiveExe, 'record stop',
                            (Split-Path -Parent $script:DeskDiveExe), $script:RecStopTimeoutMs)
                    }
                    finally { $window.Cursor = $null }
                    $stopOk = ($null -ne $stopRes -and -not $stopRes.TimedOut -and $stopRes.Success)
                    if (-not $stopOk) {
                        $keep = Show-Dialog -Text "Could not confirm that the screen recording stopped.`n`nExit anyway?" `
                            -Buttons ([System.Windows.MessageBoxButton]::YesNo) -Icon ([System.Windows.MessageBoxImage]::Warning)
                        if ($keep -ne [System.Windows.MessageBoxResult]::Yes) {
                            $evt.Cancel = $true
                            return
                        }
                    }
                }
            }

            $script:IsClosing = $true
            try { $script:UiPumpTimer.Stop() } catch { Write-Verbose 'timer' }
            try { $script:StatusPollTimer.Stop() } catch { Write-Verbose 'timer' }

            if ($null -ne $script:ActiveTaskProcess) {
                try {
                    [void]$script:ActiveTaskProcess.KillNow()
                    $script:ActiveTaskProcess.Dispose()
                }
                catch { Write-Verbose 'task cleanup' }
                $script:ActiveTaskProcess = $null
            }
            foreach ($bg in @($script:BackgroundProcs.ToArray())) {
                try {
                    # "No: exit and leave it recording" must not kill the record-start process.
                    if ($bg.IsRunning -and -not ($leaveRecording -and $bg.Tag -eq 'RECORD')) { [void]$bg.KillNow() }
                    $bg.Dispose()
                }
                catch { Write-Verbose 'utility cleanup' }
            }
            $script:BackgroundProcs.Clear()

            if (-not $leaveRecording -and -not [string]::IsNullOrWhiteSpace($script:AppDir)) {
                $appPrefix = $script:AppDir.TrimEnd('') + ''
                $sweepNames = @($script:EngineProcessNames) + @('whisper-server', 'whisper-server-compat')
                foreach ($proc in @(Get-Process -Name $sweepNames -ErrorAction SilentlyContinue)) {
                    try {
                        $exePath = $proc.MainModule.FileName
                        if (-not [string]::IsNullOrWhiteSpace($exePath) -and $exePath.StartsWith($appPrefix, [System.StringComparison]::OrdinalIgnoreCase)) {
                            $proc.Kill()
                        }
                    }
                    catch { Write-Verbose ('Close sweep skipped PID ' + $proc.Id) }
                }
            }

            Unregister-EmergencyHotkey
            [void](Save-GuiState)
        }
        catch {
            Write-Verbose ('Shutdown cleanup: ' + $_.Exception.Message)
        }
    })

$window.Add_Closed({
        if ($null -ne $script:PriceWorker) { $script:PriceWorker.Dispose() }
        try { Unregister-EmergencyHotkey } catch { Write-Verbose 'hotkey' }
        try { Unregister-VoiceHotkey } catch { Write-Verbose 'voice hotkey' }
        try { Stop-SpokenReply; if ($null -ne $script:Synth) { $script:Synth.Dispose() } } catch { Write-Verbose 'speech' }
        try { if ($null -ne $script:ReplayRecorder) { $script:ReplayRecorder.Dispose() } } catch { Write-Verbose 'replay' }
        try { Stop-ManualRecording -Blocking } catch { Write-Verbose 'recording' }
        try { if ($null -ne $script:SpeechHost) { $script:SpeechHost.Dispose() } } catch { Write-Verbose 'speech host' }
        try { if ($null -ne $script:MicMeter) { $script:MicMeter.Dispose() } } catch { Write-Verbose 'mic meter' }
        try { if ($null -ne $script:PillTimer) { $script:PillTimer.Stop() }; if ($null -ne $script:Pill) { $script:Pill.Close() } } catch { Write-Verbose 'pill' }
        try {
            if ($null -ne $script:UiUnhandledHandler) {
                $window.Dispatcher.Remove_UnhandledException($script:UiUnhandledHandler)
                $script:UiUnhandledHandler = $null
            }
        }
        catch { Write-Verbose 'unhandled-exception handler removal' }
        try {
            if ($script:OwnsInstanceMutex -and $null -ne $script:InstanceMutex) { $script:InstanceMutex.ReleaseMutex() }
        }
        catch { Write-Verbose 'mutex release' }
        try {
            if ($null -ne $script:InstanceMutex) { $script:InstanceMutex.Dispose() }
        }
        catch { Write-Verbose 'mutex dispose' }
        $script:OwnsInstanceMutex = $false
        $script:InstanceMutex = $null
    })

# ============================================================================
# Restore saved GUI state, then show the window
# ============================================================================
Import-GuiState
Update-LastRunQuickSummary
$rdoTextOnly.IsChecked   = ($script:GuiPrefs.RunMode -ne 'voice')
$rdoVoiceMode.IsChecked  = ($script:GuiPrefs.RunMode -eq 'voice')
$chkShowHud.IsChecked    = ($script:GuiPrefs.ShowHud -eq $true)
$chkShowHud.Add_Click({ Invoke-Safely 'Pill' { Set-PillVisible -Visible ($chkShowHud.IsChecked -eq $true) } })
# Save Text/Voice as soon as it changes, and refresh the pill straight away.
foreach ($rb in @($rdoTextOnly, $rdoVoiceMode)) {
    $rb.Add_Checked({ Invoke-Safely 'Run mode' { if ($rdoVoiceMode.IsChecked -eq $true) { $script:GuiPrefs.RunMode = 'voice' } else { $script:GuiPrefs.RunMode = 'text' }; try { [void](Save-GuiState) } catch { Write-Verbose 'save' }; Update-RunForMode -Voice ($rdoVoiceMode.IsChecked -eq $true); Update-Pill } })
}
$window.Add_ContentRendered({
        Invoke-Safely 'Pill' {
            if ($chkShowHud.IsChecked -eq $true) {
                Set-PillVisible -Visible $true
                # Text Only: open with the pill's task box ready for typing.
                if ($rdoVoiceMode.IsChecked -ne $true -and $null -ne $script:PillPrompt) {
                    $script:Pill.Dispatcher.BeginInvoke([System.Windows.Threading.DispatcherPriority]::ApplicationIdle, [Action]{
                            try { [void]$script:Pill.Activate(); [void]$script:PillPrompt.Focus(); [void][System.Windows.Input.Keyboard]::Focus($script:PillPrompt) } catch { Write-Verbose 'pill focus' }
                        }) | Out-Null
                }
            }
        }
    })
$chkSpeakReplies.IsChecked = ($script:GuiPrefs.SpeakReplies -eq $true)
$chkRecordReplay.IsChecked = ($script:GuiPrefs.RecordReplays -eq $true)

$chkAutoScroll.IsChecked = ($script:GuiPrefs.AutoScroll -eq $true)
$initialHotkey = ConvertFrom-HotkeyString $script:GuiPrefs.EmergencyHotkey
if ($null -ne $initialHotkey) { $lblEmergencyHotkey.Text = $initialHotkey.Display }
Restore-WindowGeometry

[void]$window.ShowDialog()
}
finally {
    try {
        if ($script:OwnsInstanceMutex -and $null -ne $script:InstanceMutex) { $script:InstanceMutex.ReleaseMutex() }
    }
    catch { Write-Verbose 'mutex release' }
    try {
        if ($null -ne $script:InstanceMutex) { $script:InstanceMutex.Dispose() }
    }
    catch { Write-Verbose 'mutex dispose' }
    $script:OwnsInstanceMutex = $false
    $script:InstanceMutex = $null
}
