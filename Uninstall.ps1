<#
.SYNOPSIS
    Removes DeskPilot AI for the current user.

.DESCRIPTION
    Removes packaged files and matching shortcuts. User data is preserved.
#>
[CmdletBinding()]
param([switch]$Quiet)

$ErrorActionPreference = 'Stop'
$appName = 'DeskPilot AI'
$appDir = $PSScriptRoot

if (-not (Test-Path -LiteralPath (Join-Path $appDir '.deskpilot-installed'))) {
    Write-Host "This folder ($appDir) is not an installed copy of $appName, so nothing was removed." -ForegroundColor Yellow
    Write-Host 'Run the Uninstall shortcut from the Start menu, or Uninstall.ps1 inside the install folder.'
    return
}

if (-not $Quiet) {
    Write-Host ''
    Write-Host "This removes $appName from $appDir and deletes its shortcuts." -ForegroundColor Cyan
    Write-Host 'Settings, credentials and unrelated files will be kept.'
    $answer = Read-Host 'Continue? (y/n)'
    if ($answer -notmatch '^(y|yes)$') { Write-Host 'Nothing was removed.'; return }
}

$appFull = [IO.Path]::GetFullPath($appDir).TrimEnd('\')
$packageFiles = @(
    'Check.cmd'
    'Check.ps1'
    'DeskPilotAI.ps1'
    'Install.cmd'
    'Install.ps1'
    'LICENSES\DeskDive-engine-LICENSE-MIT.txt'
    'LICENSES\Rust-notices.txt'
    'LICENSES\THIRD-PARTY-NOTICES.txt'
    'LICENSES\whisper.cpp-LICENSE.txt'
    'README.md'
    'bin\deskpilot.exe'
    'default-config.toml'
    'deskdive.ico'
    'deskpilot-ai.ico'
    'lib\RunRecorder.cs'
    'lib\deskpilot_core.dll'
    'whisper\LICENSE'
    'whisper\MicMeter.cs'
    'whisper\SpeechHost.cs'
    'whisper\ggml-base-q5_1.bin'
    'whisper\whisper-server-compat.exe'
    'whisper\whisper-server.exe'
    'Uninstall.ps1'
)
function Assert-PlainPath([string]$Path) {
    while ($Path) {
        if (Test-Path -LiteralPath $Path) {
            $item = Get-Item -Force -LiteralPath $Path
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Refusing linked location: $Path" }
        }
        $Path = [IO.Path]::GetDirectoryName($Path)
    }
}

Assert-PlainPath (Join-Path $appFull '.deskpilot-installed')
foreach ($relative in $packageFiles) { Assert-PlainPath (Join-Path $appFull $relative) }
$gui = Join-Path $appFull 'DeskPilotAI.ps1'
$running = @(Get-CimInstance Win32_Process -Filter "Name='powershell.exe'" |
    Where-Object { $_.CommandLine -and $_.CommandLine.IndexOf($gui,[StringComparison]::OrdinalIgnoreCase) -ge 0 })
if ($running.Count) { throw 'Close DeskPilot AI before uninstalling.' }
foreach ($name in 'deskpilot','whisper-server','whisper-server-compat') {
    foreach ($p in @(Get-Process -Name $name -ErrorAction SilentlyContinue)) {
        if ($p.Path -and $p.Path.StartsWith(($appFull + '\'),[StringComparison]::OrdinalIgnoreCase)) {
            throw 'Close the running DeskPilot components before uninstalling.'
        }
    }
}
$startMenu = Join-Path ([Environment]::GetFolderPath('Programs')) $appName
$desktop = [Environment]::GetFolderPath('Desktop')
$shell = New-Object -ComObject WScript.Shell
foreach ($lnk in (Join-Path $desktop "$appName.lnk"),(Join-Path $startMenu "$appName.lnk"),(Join-Path $startMenu "Uninstall $appName.lnk")) {
    if (Test-Path -LiteralPath $lnk -PathType Leaf) {
        $shortcut = $shell.CreateShortcut($lnk)
        if ($shortcut.WorkingDirectory.TrimEnd('\') -ieq $appFull) { [IO.File]::Delete($lnk) }
    }
}
foreach ($relative in $packageFiles) {
    $target = Join-Path $appFull $relative
    if (Test-Path -LiteralPath $target -PathType Leaf) { [IO.File]::Delete($target) }
}
[IO.File]::Delete((Join-Path $appFull '.deskpilot-installed'))
foreach ($child in 'bin','lib','LICENSES','whisper') {
    try { [IO.Directory]::Delete((Join-Path $appFull $child),$false) } catch [IO.IOException] {}
}
foreach ($dir in $startMenu,$appFull) {
    try { [IO.Directory]::Delete($dir,$false) } catch [IO.IOException] {}
}
Write-Host 'DeskPilot package files removed. Settings and other files were preserved.'
