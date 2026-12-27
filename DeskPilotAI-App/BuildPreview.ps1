param([switch]$Fixture,[switch]$SkipEngine,[string]$Folder='VoicePreview')
$ErrorActionPreference='Stop'
$src=$PSScriptRoot
$version=(Get-Content "$src\VERSION.txt" -TotalCount 1).Trim()
if($version -notmatch '^\d+\.\d+\.\d+\.\d+$'){throw 'VERSION.txt needs four numbers, like 0.7.0.4'}
$kept="$src\bin\builds\$version"
if(!$Fixture -and (Test-Path $kept)){throw "Build $version already exists. Raise the last number in VERSION.txt and add a line to BUILDS.md."}
New-Item -ItemType Directory -Force -Path "$src\obj"|Out-Null
$stamp="$src\obj\Version.cs"
Set-Content $stamp -Encoding ASCII -Value "[assembly:System.Reflection.AssemblyVersion(`"$version`")][assembly:System.Reflection.AssemblyFileVersion(`"$version`")][assembly:System.Reflection.AssemblyProduct(`"DeskPilot AI`")]namespace DeskPilot{static class Build{internal const string Version=`"$version`";}}"
$dest=Join-Path $src $(if($Fixture){'test'}else{"bin\$Folder"})
if(!$Fixture){
 New-Item -ItemType Directory -Force -Path $dest|Out-Null
 if(!$SkipEngine){& "$src\Build.ps1" -OutputDir $dest}
 elseif(!(Test-Path "$dest\deskpilot_engine.dll")){Copy-Item "$src\bin\deskpilot_engine.dll" $dest}
}
if(!$SkipEngine){
 if($Fixture){
    $repo=Join-Path (Split-Path $src -Parent) 'DeskDive-Source'
    $env:CARGO_TARGET_DIR="$repo\target"
    # Keeps this PC's folder names out of the shared program.
    $env:CARGO_ENCODED_RUSTFLAGS=@("--remap-path-prefix=$env:USERPROFILE=~",'-Clink-arg=/PDBALTPATH:%_PDB%') -join [char]31
    & "$env:USERPROFILE\.cargo\bin\cargo.exe" build --release --locked --manifest-path "$repo\engine-dll\Cargo.toml" --features fixture-hud
    if($LASTEXITCODE){throw 'Simulation build failed'}
    New-Item -ItemType Directory -Force -Path $dest|Out-Null
    Copy-Item "$repo\target\release\deskpilot_engine.dll" $dest -Force
 }
}
$fx="$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319"
$w="$fx\WPF"
$speech=Join-Path $env:WINDIR 'Microsoft.NET\assembly\GAC_MSIL\System.Speech\v4.0_4.0.0.0__31bf3856ad364e35\System.Speech.dll'
if(!$Fixture){
 $assets=Join-Path $env:LOCALAPPDATA 'DeskPilotAI\whisper'
 New-Item -ItemType Directory -Force -Path "$dest\whisper"|Out-Null
 Copy-Item "$env:LOCALAPPDATA\DeskPilotAI\default-config.toml","$src\deskpilot-ai.ico" $dest -Force
 foreach($file in 'whisper-server.exe','whisper-server-compat.exe','ggml-base-q5_1.bin','LICENSE'){
    Copy-Item "$assets\$file" "$dest\whisper" -Force
 }
}
$large="$src\bin\speech-models\ggml-large-v3-turbo-q5_0.bin"
if(!$Fixture -and (Test-Path $large) -and !(Test-Path "$dest\whisper\ggml-large-v3-turbo-q5_0.bin")){
 New-Item -ItemType HardLink -Path "$dest\whisper\ggml-large-v3-turbo-q5_0.bin" -Target $large|Out-Null
}
$parakeet="$src\bin\speech-models\parakeet"
if(!$Fixture -and (Test-Path $parakeet)){
 New-Item -ItemType Directory -Force -Path "$dest\parakeet"|Out-Null
 foreach($file in 'parakeet-server.exe','LICENSE','MODEL-LICENSE.txt'){Copy-Item "$parakeet\$file" "$dest\parakeet" -Force}
 if((Test-Path "$parakeet\tdt-0.6b-v2-q8_0.gguf") -and !(Test-Path "$dest\parakeet\tdt-0.6b-v2-q8_0.gguf")){New-Item -ItemType HardLink -Path "$dest\parakeet\tdt-0.6b-v2-q8_0.gguf" -Target "$parakeet\tdt-0.6b-v2-q8_0.gguf"|Out-Null}
}
Copy-Item "$src\DEBUGGING.md" $dest -Force
$windows=Get-ChildItem "$src\Windows\*.xaml"|ForEach-Object{"/resource:$($_.FullName),$($_.Name)"}
$opts=@('/target:winexe')
if($Fixture){$opts=@('/target:exe','/define:FIXTURE,UI_TEST',"$src\EmergencyTests.cs","$src\Smoke.cs","$src\PreviewTests.cs","$src\MoreTests.cs")}
& "$fx\csc.exe" /nologo /platform:x64 /main:DeskPilot.Program /win32manifest:"$src\app.manifest" /win32icon:"$src\deskpilot-ai.ico" /r:"$w\WindowsBase.dll" /r:"$w\PresentationCore.dll" /r:"$w\PresentationFramework.dll" /r:System.Xaml.dll /r:System.Net.Http.dll /r:"$speech" /r:System.Web.Extensions.dll /resource:"$src\Main.xaml,Main.xaml" /resource:"$src\Pill.xaml,Pill.xaml" @windows /r:System.Drawing.dll /r:System.Management.dll /r:Microsoft.VisualBasic.dll /out:"$dest\DeskPilotAI.exe" @opts "$stamp" "$src\Engine.cs" "$src\Emergency.cs" "$src\Program.cs" "$src\State.cs" "$src\Voice.cs" "$src\Names.cs" "$src\SpeechHost.cs" "$src\Shell.cs" "$src\Settings.cs" "$src\History.cs" "$src\Card.cs" "$src\Debug.cs" "$src\Toggle.cs" "$src\Saber.cs" "$src\Repeat.cs" "$src\Skills.cs" "$src\SkillFiles.cs" "$src\Schedule.cs" "$src\Found.cs" "$src\Teach.cs" "$src\Private.cs" "$src\Tour.cs" "$src\Catalog.cs" "$src\Tools.cs" "$src\Helpers.cs" "$src\RunRecorder.cs"
if($LASTEXITCODE){throw 'Preview compile failed'}
if(!$Fixture){
 New-Item -ItemType Directory -Force -Path $kept|Out-Null
 Copy-Item "$dest\DeskPilotAI.exe","$dest\deskpilot_engine.dll","$dest\DeskPilot.Host.dll" $kept
}
