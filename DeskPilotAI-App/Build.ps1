param([switch]$Fixture,[string]$OutputDir)
$ErrorActionPreference='Stop'
$src=Join-Path (Split-Path $PSScriptRoot -Parent) 'DeskDive-Source'
$dest=Join-Path $PSScriptRoot $(if($Fixture){'test\smoke'}else{'bin'})
if($OutputDir){$dest=$OutputDir}
New-Item -ItemType Directory -Force -Path $dest | Out-Null
$env:CARGO_TARGET_DIR=Join-Path $src 'target'
$opts=@('build','--release','--manifest-path',"$src\engine-dll\Cargo.toml",'--locked')
if($Fixture){$opts+=@('--features','fixture')}
# Keeps this PC's folder names out of the shared program.
$env:CARGO_ENCODED_RUSTFLAGS=@("--remap-path-prefix=$env:USERPROFILE=~",'-Clink-arg=/PDBALTPATH:%_PDB%') -join [char]31
& "$env:USERPROFILE\.cargo\bin\cargo.exe" @opts
if($LASTEXITCODE){throw 'DLL build failed'}
Copy-Item "$env:CARGO_TARGET_DIR\release\deskpilot_engine.dll" $dest -Force
if($Fixture){
 $csc="$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
 & $csc /nologo /platform:x64 /r:System.Web.Extensions.dll /out:"$dest\Smoke.exe" "$PSScriptRoot\Engine.cs" "$PSScriptRoot\Smoke.cs"
 if($LASTEXITCODE){throw 'Smoke build failed'}
 & "$dest\Smoke.exe"
 if($LASTEXITCODE){throw 'Smoke failed'}
}
if($Fixture){
$csc="$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
& $csc /nologo /platform:x64 /define:FIXTURE /main:DeskPilot.EmergencyTests /r:System.Web.Extensions.dll /out:"$dest\EmergencyTests.exe" "$PSScriptRoot\Engine.cs" "$PSScriptRoot\Smoke.cs" "$PSScriptRoot\Emergency.cs" "$PSScriptRoot\EmergencyTests.cs"
if($LASTEXITCODE){throw 'Emergency test build failed'}
& "$dest\EmergencyTests.exe"
if($LASTEXITCODE){throw 'Emergency test failed'}
}else{
 $csc="$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
 & $csc /nologo /platform:x64 /target:library /r:System.Web.Extensions.dll /out:"$dest\DeskPilot.Host.dll" "$PSScriptRoot\Engine.cs" "$PSScriptRoot\Emergency.cs"
 if($LASTEXITCODE){throw 'Host compiler failed'}
}
