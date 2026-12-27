# Makes the two zips to share: the ready-to-run program and the source. Usage: Package.ps1 -Out <new folder>
# Only listed files go in. Stops if a private file, a key or this PC's user name is found.
param([Parameter(Mandatory)][string]$Out,[string]$Build='staged')
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.IO.Compression,System.IO.Compression.FileSystem
$app=$PSScriptRoot
$engine=Join-Path (Split-Path $app -Parent) 'DeskDive-Source'
$version=(Get-Content "$app\VERSION.txt" -TotalCount 1).Trim()
if(Test-Path $Out){throw "$Out already exists. Older versions are never overwritten."}
$stage=Join-Path (Get-Item $env:TEMP).FullName ('dp-package-'+[guid]::NewGuid().ToString('N'))
$run="$stage\run\DeskPilotAI"
$source="$stage\source\DeskPilotAI-source"
New-Item -ItemType Directory -Force "$run\whisper",$source|Out-Null

# Ready to run
$bin="$app\bin\$Build"
foreach($f in 'DeskPilotAI.exe','deskpilot_engine.dll','DeskPilot.Host.dll'){
 if((Get-FileHash "$bin\$f").Hash -ne (Get-FileHash "$app\bin\builds\$version\$f").Hash){throw "$f is not build $version"}
 Copy-Item "$bin\$f" $run
}
Copy-Item "$bin\default-config.toml","$bin\deskpilot-ai.ico","$app\README.md","$app\HANDOFF.md","$app\DEBUGGING.md","$app\WHERE-WE-ARE.md","$engine\LICENSE-MIT","$engine\LICENSE-APACHE","$engine\NOTICE" $run
Copy-Item "$engine\THIRD_PARTY_LICENSES" $run -Recurse
foreach($f in 'whisper-server.exe','whisper-server-compat.exe','ggml-base-q5_1.bin','LICENSE'){Copy-Item "$bin\whisper\$f" "$run\whisper"}
New-Item -ItemType Directory -Force "$run\parakeet"|Out-Null
foreach($f in 'parakeet-server.exe','tdt-0.6b-v2-q8_0.gguf','LICENSE','MODEL-LICENSE.txt'){Copy-Item "$bin\parakeet\$f" "$run\parakeet"}

# Source: committed files only, without internal notes
foreach($repo in @($app,'DeskPilotAI-App'),@($engine,'DeskDive-Source')){
 if(git -C $repo[0] status --porcelain){throw "$($repo[1]) has uncommitted changes"}
 foreach($f in git -C $repo[0] -c core.quotepath=off ls-files){
    if($f -in 'PROGRESS.md','CLAUDE-HANDOFF.md'){continue}
    $to=Join-Path "$source\$($repo[1])" $f
    New-Item -ItemType Directory -Force (Split-Path $to)|Out-Null
    Copy-Item -LiteralPath (Join-Path $repo[0] $f) $to
 }
}
Copy-Item "$app\README.md","$app\HANDOFF.md","$app\DEBUGGING.md","$app\WHERE-WE-ARE.md","$engine\LICENSE-MIT","$engine\LICENSE-APACHE","$engine\NOTICE" $source
Set-Content "$source\.gitignore" "target/`r`nbin/`r`nobj/`r`ntest/`r`ngui-state.json`r`nlearned.json`r`nskills/`r`nreplays/`r`nlogs/`r`nenv`r`n*.bak`r`n*.log" -Encoding ASCII

# Nothing private
$latin=[Text.Encoding]::GetEncoding(28591)
$keys='sk-or-v1-[A-Za-z0-9]{20}|sk-ant-[A-Za-z0-9-]{20}|sk-proj-[A-Za-z0-9_-]{20}|AIza[A-Za-z0-9_-]{30}|xai-[A-Za-z0-9]{30}'
$me='(?i)users[\\/]+'+[regex]::Escape($env:USERNAME)+'\b'
$count=0
foreach($f in Get-ChildItem $stage -Recurse -File -Force){
 if($f.Name -in 'gui-state.json','learned.json','env','deskdive.toml','PROGRESS.md' -or $f.FullName -match '\\(replays|logs|DeskPilotAI\\skills)\\' -or $f.Name -like 'debug-report-*'){throw "Private file: $($f.FullName)"}
 if($f.Name -like 'ggml-*' -or $f.Extension -eq '.gguf'){continue}
 $text=$latin.GetString([IO.File]::ReadAllBytes($f.FullName))
 if($text -cmatch $keys){throw "Possible API key in $($f.FullName)"}
 if($text -match $me -or $text.Replace("`0",'') -match $me){throw "User folder name in $($f.FullName)"}
 $count++
}
"$count files checked: no keys, private files or user folder names"

New-Item -ItemType Directory $Out|Out-Null
# Windows PowerShell's own zip call writes backslashes, which unpack badly on Mac and Linux.
function New-Zip([string]$from,[string]$to){
 $zip=[IO.Compression.ZipFile]::Open($to,'Create')
 try{foreach($f in Get-ChildItem $from -Recurse -File -Force){
    [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$f.FullName,$f.FullName.Substring($from.Length+1).Replace('\','/'))
 }}finally{$zip.Dispose()}
}
New-Zip "$stage\run" "$Out\DeskPilotAI-$version-win-x64.zip"
New-Zip "$stage\source" "$Out\DeskPilotAI-$version-source.zip"
Copy-Item "$app\README.md","$app\HANDOFF.md","$app\DEBUGGING.md","$app\WHERE-WE-ARE.md" $Out
Get-ChildItem $Out -File|ForEach-Object{"$((Get-FileHash $_.FullName).Hash.ToLower())  $($_.Name)"}|Set-Content "$Out\SHA256SUMS.txt" -Encoding ASCII
Remove-Item $stage -Recurse -Force
Get-ChildItem $Out|ForEach-Object{"{0,10:n1} MB  {1}" -f ($_.Length/1MB),$_.Name}
