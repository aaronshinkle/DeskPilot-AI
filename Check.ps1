# Run only after Install.ps1 verifies all payload hashes in CheckOnly mode.
# Parse the packaged script as data. Never launch the engine or read user settings.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$file = Join-Path $PSScriptRoot 'DeskPilotAI.ps1'
$errors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile($file,[ref]$null,[ref]$errors)
if ($errors.Count) { throw 'GUI syntax check failed.' }
if (-not [Environment]::Is64BitProcess) { throw 'Use x64 Windows PowerShell.' }
$text = [IO.File]::ReadAllText($file)
if ($text -match '[^\x00-\x7F]|(?<!\r)\n|\r(?!\n)') { throw 'Unexpected script encoding.' }
$constants = @{}
foreach ($a in $ast.FindAll({param($n) $n -is [Management.Automation.Language.AssignmentStatementAst]},$true)) {
    if ($a.Left.Extent.Text -match '^\$script:(CoreHash|HelperSource|\w+Xaml)$') {
        $key = $Matches[1]
        if ($a.Right -is [Management.Automation.Language.CommandExpressionAst] -and $a.Right.Expression -is [Management.Automation.Language.StringConstantExpressionAst]) {
            $constants[$key] = $a.Right.Expression.Value
        }
    }
}
$fn = $ast.Find({param($n) $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq 'Initialize-DeskPilotCore'},$true)
. ([scriptblock]::Create($fn.Extent.Text))
$library = Join-Path $PSScriptRoot 'lib\deskpilot_core.dll'
if (-not (Initialize-DeskPilotCore $library $constants.CoreHash)) { throw 'Rust verification failed.' }
if ([DeskPilotNative050]::Rule(3,'Ready','',5) -ne 4 -or [DeskPilotNative050]::Rule(1,'demo/model','other',0) -ne 0) { throw 'Rust session checks failed.' }
Write-Host 'PASS  Rust core loaded. Provider and session rules passed.'
Add-Type -TypeDefinition $constants.HelperSource -Language CSharp -IgnoreWarnings
Add-Type -TypeDefinition ([IO.File]::ReadAllText((Join-Path $PSScriptRoot 'lib\RunRecorder.cs'))) -ReferencedAssemblies System.Drawing -IgnoreWarnings
Write-Host 'PASS  Embedded process host and replay recorder compiled.'
try { Add-Type -AssemblyName Microsoft.VisualBasic -ErrorAction Stop }
catch { Write-Warning 'Visual Basic helpers unavailable. Recycle Latest and window activation may be unavailable.' }
Add-Type -TypeDefinition ([IO.File]::ReadAllText((Join-Path $PSScriptRoot 'whisper\SpeechHost.cs'))) -ReferencedAssemblies System.Net.Http -IgnoreWarnings
Add-Type -TypeDefinition ([IO.File]::ReadAllText((Join-Path $PSScriptRoot 'whisper\MicMeter.cs'))) -IgnoreWarnings
Write-Host 'PASS  Local speech helpers compiled without opening the microphone.'
Add-Type -AssemblyName PresentationFramework,PresentationCore,WindowsBase,System.Xaml
$count = 0
foreach ($key in $constants.Keys) {
    if ($key -notlike '*Xaml' -or $key -eq 'SharedResourcesXaml') { continue }
    [xml]$doc = $constants[$key].Replace('<!--@SHARED_RESOURCES@-->',$constants.SharedResourcesXaml)
    $reader = New-Object System.Xml.XmlNodeReader $doc
    try {
        $view = [System.Windows.Markup.XamlReader]::Load($reader)
        if ($key -eq 'MainWindowXaml' -and ($view.WindowStyle -eq 'None' -or $null -eq $view.FindName('BtnEmergencyStop'))) {
            throw 'Main window safety control unavailable.'
        }
        $view.Close()
        $count++
    } finally { $reader.Close() }
}
if ($count -ne 9) { throw 'Expected nine windows.' }
Write-Host 'PASS  Nine WPF windows loaded without showing them.'
Write-Host 'No desktop task or account access was requested. Live controls still need testing.'
