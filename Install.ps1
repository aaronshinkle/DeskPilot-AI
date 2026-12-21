<#
.SYNOPSIS
    Installs DeskPilot AI for the current Windows user (no administrator rights needed).

.DESCRIPTION
    Copies the app to %LOCALAPPDATA%\DeskPilotAI (or -InstallDir), keeps any existing
    settings and history, and adds Start menu and desktop shortcuts plus an uninstaller
    shortcut. Run it from the unzipped DeskPilotAI folder, or double-click Install.cmd.
#>
[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'DeskPilotAI'),
    [switch]$NoShortcuts,
    [switch]$NoLaunch,
    [switch]$CheckOnly
)

$ErrorActionPreference = 'Stop'
$source = $PSScriptRoot
$appName = 'DeskPilot AI'

function Write-Step([string]$Text) { Write-Host ('  ' + $Text) }

Write-Host ''
if ($CheckOnly) { Write-Host "Checking $appName" } else { Write-Host "Installing $appName" -ForegroundColor Cyan }
Write-Host "  From: $source"
Write-Host "  To:   $InstallDir"
Write-Host ''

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

if ($CheckOnly) { $InstallDir = $source }
$installFull = [IO.Path]::GetFullPath($InstallDir).TrimEnd('\')
if ($installFull.Length -le 3) { throw 'Choose a dedicated application folder.' }
$InstallDir = $installFull
$sameDir = [IO.Path]::GetFullPath($source).TrimEnd('\') -ieq $installFull
$marker = Join-Path $InstallDir '.deskpilot-installed'
Assert-PlainPath $marker
if (-not $sameDir -and (Test-Path -LiteralPath $InstallDir) -and
    -not (Test-Path -LiteralPath $marker -PathType Leaf) -and
    @(Get-ChildItem -LiteralPath $InstallDir -Force).Count) {
    throw 'Choose an empty directory or an existing marked DeskPilot installation.'
}
# Check payload integrity and parse the GUI before changing an installed copy.
$expected = @{
    'bin\deskpilot.exe' = 'ee280534a140b6fa7485bd19532168d45aa5f6bdb10e4a6b5ed7cc48c13eeff8'
    'default-config.toml' = 'f367c879823db8dead3e7a19a0fccec36638d41595bb952ec1ae24ba171c77e9'
    'deskdive.ico' = '1f5e71a0358d60320ee44faf8d2181858ed575b233b2e23d45c26b2a9d88e350'
    'deskpilot-ai.ico' = '1f1a67c789d4b95507a268ef153917da2e30cbdaafb5c35d5d677a7a480c1f68'
    'DeskPilotAI.ps1' = '2ef656a934c8fa43bddee3f1d1572efba2c38d556d988b134b995bc3a763b7db'
    'Install.cmd' = '46cc36531bc38c202f77e642cf99b84d80574b3b162dbde0efdc0cd9a7ee58da'
    'lib\RunRecorder.cs' = '4ea8b02db93eed257f70a8a134ccc8b2059e0cf7df6b527e6df7a3243fd8846a'
    'LICENSES\DeskDive-engine-LICENSE-MIT.txt' = '09d6c0c7eb7b64d9699fd3bff37983ff72da418c7209984bd649607b1783cf8e'
    'LICENSES\THIRD-PARTY-NOTICES.txt' = 'fc5e326fc82c34d3d7e347bae8f8ea139841d11a6345bbb43f4ca22d1799d72a'
    'LICENSES\whisper.cpp-LICENSE.txt' = 'bcd8ec749126d45cb06737d0690295d73df4b6e7e194205bcf91190368f27285'
    'README.md' = 'f5297ab787aa21374b63a5ee6d2be60aa6b53cc4bddd75f5fd556d97a8d12c65'
    'Uninstall.ps1' = 'e996b9ce9c972a18d0983e05d82aa27fd0bc5e89023b558e9bfa233bd516e1b0'
    'whisper\ggml-base-q5_1.bin' = '422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898'
    'whisper\LICENSE' = 'bcd8ec749126d45cb06737d0690295d73df4b6e7e194205bcf91190368f27285'
    'whisper\MicMeter.cs' = '20e02bf2f59f664b790a2fdb8285a057752df2dd3309ca1d79d6fab0ca22a41d'
    'whisper\SpeechHost.cs' = '9faf222da438de2f8d13d218778e293441c17296d792baa67f20144ccfafb2da'
    'whisper\whisper-server.exe' = '12c1e13669d6eb29e81bafb04d00006f822e13ae03327d8adda2e63493ffb32a'
    'whisper\whisper-server-compat.exe' = '54c42f4f81cf60ec9aa4b469fba14698b5c981d8ee72d8a8a4a3612af125ef8c'
    'Check.cmd' = '83266c976208d078e16832d4c5a56ac2512ff3fd53b25781d8f56b0b68177a22'
    'Check.ps1' = '4a388899a1ca4df494a878488d3dc01c8be6b9494f8b99ecfd8524b6e99dd371'
    'lib\deskpilot_core.dll' = '0d7203e938fb3b7693ebe0d2c04fb9550d0bcd257f72aa332f4f47bb491b4b38'
    'LICENSES\Rust-notices.txt' = 'a8a1fde1a09fc53ba04f1c7602c9ed2c5aacf6408a43864af521b70ff3b31aa8'
}
foreach ($required in $packageFiles) {
    $file = Join-Path $source $required
    Assert-PlainPath $file
    Assert-PlainPath (Join-Path $InstallDir $required)
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing package file: $required" }
}
foreach ($relative in $expected.Keys) {
    $actual = (Get-FileHash -LiteralPath (Join-Path $source $relative) -Algorithm SHA256).Hash
    if ($actual -ine $expected[$relative]) { throw "Package checksum mismatch: $relative. Extract a fresh copy." }
}
foreach ($scriptName in 'DeskPilotAI.ps1','Uninstall.ps1','Check.ps1') {
    $parseErrors = $null
    $null = [System.Management.Automation.Language.Parser]::ParseFile((Join-Path $source $scriptName),[ref]$null,[ref]$parseErrors)
    if ($parseErrors.Count -gt 0) { throw "PowerShell cannot parse $scriptName. Installation stopped." }
}
Write-Step 'Verified package checksums and PowerShell syntax.'
if ($CheckOnly) {
    & (Join-Path $source 'Check.ps1')
    return
}
$running = @(Get-CimInstance Win32_Process -Filter "Name='powershell.exe'" -ErrorAction SilentlyContinue |
        Where-Object { $_.CommandLine -and $_.CommandLine.IndexOf("$installFull\DeskPilotAI.ps1",[StringComparison]::OrdinalIgnoreCase) -ge 0 })
if ($running.Count -gt 0) {
    throw "$appName is running from $InstallDir. Close it, then run the installer again."
}
foreach ($name in 'deskpilot', 'whisper-server', 'whisper-server-compat') {
    Get-Process -Name $name -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith(($installFull + '\'), [StringComparison]::OrdinalIgnoreCase) } |
        ForEach-Object { throw 'Close running DeskPilot components before installing.' }
}

if ([IO.Path]::GetFullPath($source).TrimEnd('\') -ieq $installFull) {
    Write-Step 'Already in the install folder; only shortcuts will be refreshed.'
}
else {
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    # Stage on the target volume. Keep original files until all replacements succeed.
    $stage = Join-Path $InstallDir ('.deskpilot-update-' + [Guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $stage -ErrorAction Stop
    $staged = New-Object 'System.Collections.Generic.List[object]'
    $done = New-Object 'System.Collections.Generic.List[object]'
    $preserve = $false
    try {
        foreach ($relative in $packageFiles) {
            $file = Join-Path $source $relative
            $target = Join-Path $InstallDir $relative
            $index = $staged.Count
            $item = [pscustomobject]@{
                Relative = $relative
                Target = $target
                NewFile = Join-Path $stage "$index.new"
                Previous = Join-Path $stage "$index.old"
                HadFile = [IO.File]::Exists($target)
            }
            $staged.Add($item)
            if ([IO.Directory]::Exists($target)) { throw "A folder is in the way of $relative." }
            [IO.File]::Copy($file,$item.NewFile,$false)
            $hash = $expected[$relative]
            if ($relative -eq 'Install.ps1') { $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash }
            if (-not $hash -or (Get-FileHash -LiteralPath $item.NewFile -Algorithm SHA256).Hash -ine $hash) {
                throw "Staged file verification failed for $relative."
            }
        }
        foreach ($item in $staged) {
            Assert-PlainPath $item.Target
            [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($item.Target))
            if ($item.HadFile) {
                [IO.File]::Replace($item.NewFile,$item.Target,$item.Previous)
            } else {
                [IO.File]::Move($item.NewFile,$item.Target)
            }
            $done.Add($item)
        }
        if (-not [IO.File]::Exists($marker)) {
            [IO.File]::WriteAllText($marker,('Installed ' + (Get-Date).ToString('o')),[Text.Encoding]::ASCII)
        }
    }
    catch {
        $failure = $_
        for ($i = $done.Count - 1; $i -ge 0; $i--) {
            $item = $done[$i]
            try {
                Assert-PlainPath $item.Target
                if ($item.HadFile) {
                    [IO.File]::Replace($item.Previous,$item.Target,(Join-Path $stage "$i.rejected"))
                } else {
                    [IO.File]::Move($item.Target,$item.NewFile)
                }
            } catch { $preserve = $true }
        }
        if ($preserve) { Write-Warning "Rollback incomplete. Keep the recovery files in $stage." }
        throw $failure
    }
    finally {
        if (-not $preserve) {
            try {
                Assert-PlainPath $stage
                for ($i = 0; $i -lt $staged.Count; $i++) {
                    foreach ($suffix in 'new','old','rejected') {
                        [IO.File]::Delete((Join-Path $stage "$i.$suffix"))
                    }
                }
                [IO.Directory]::Delete($stage,$false)
            } catch { Write-Warning "Update files remain in $stage." }
        }
    }
    Write-Step 'Files copied.'
}
foreach ($relative in $packageFiles) {
    Unblock-File -LiteralPath (Join-Path $InstallDir $relative) -ErrorAction SilentlyContinue
}
# Marks this folder as an installed copy; Uninstall.ps1 removes only folders that carry it.
if (-not [IO.File]::Exists($marker)) {
    [IO.File]::WriteAllText($marker,('Installed ' + (Get-Date).ToString('o')),[Text.Encoding]::ASCII)
}

if (-not $NoShortcuts) {
    $shell = New-Object -ComObject WScript.Shell
    $ps = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $startMenu = Join-Path ([Environment]::GetFolderPath('Programs')) $appName
    New-Item -ItemType Directory -Force -Path $startMenu | Out-Null
    $desktop = [Environment]::GetFolderPath('Desktop')
    $icon = Join-Path $InstallDir 'deskpilot-ai.ico'

    $runArgs = '-NoProfile -STA -ExecutionPolicy Bypass -WindowStyle Hidden -File "{0}"' -f (Join-Path $InstallDir 'DeskPilotAI.ps1')
    foreach ($lnkPath in (Join-Path $startMenu "$appName.lnk"), (Join-Path $desktop "$appName.lnk")) {
        $lnk = $shell.CreateShortcut($lnkPath)
        $lnk.TargetPath = $ps
        $lnk.Arguments = $runArgs
        $lnk.WorkingDirectory = $InstallDir
        $lnk.IconLocation = $icon
        $lnk.Description = 'DeskPilot AI desktop agent control center'
        $lnk.WindowStyle = 7
        $lnk.Save()
    }

    $un = $shell.CreateShortcut((Join-Path $startMenu "Uninstall $appName.lnk"))
    $un.TargetPath = $ps
    $un.Arguments = '-NoProfile -ExecutionPolicy Bypass -File "{0}"' -f (Join-Path $InstallDir 'Uninstall.ps1')
    $un.WorkingDirectory = $InstallDir
    $un.IconLocation = $icon
    $un.Save()
    Write-Step 'Start menu and desktop shortcuts created.'
}

Write-Host ''
Write-Host "$appName is installed." -ForegroundColor Green
Write-Host '  On first launch it asks you to pick an AI service and paste its API key.'
Write-Host ''

if (-not $NoLaunch) {
    Start-Process -FilePath (Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe') `
        -ArgumentList '-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-WindowStyle', 'Hidden', '-File', ('"{0}"' -f (Join-Path $InstallDir 'DeskPilotAI.ps1')) `
        -WorkingDirectory $InstallDir -WindowStyle Hidden
}
