# Runs the same 15 small tasks through a copy of DeskPilot AI and counts what came of them. See README.md here.
# Usage: Score.ps1 -App <folder with DeskPilotAI.exe> -Out <folder for results> [-Model id] [-Rounds 2] [-Only form,codes] [-Limit 240] [-Extra '{"clickList":false}']
# It moves the mouse and uses the AI key of this PC. It stops for good as soon as a person touches mouse or keyboard.
param([Parameter(Mandatory)][string]$App,[Parameter(Mandatory)][string]$Out,[string]$Model='openai/gpt-6-luna',[int]$Rounds=2,[string[]]$Only=@(),[int]$Limit=240,[string]$Extra='',[int]$Idle=120,[int]$First=1)
$ErrorActionPreference='Stop'
$Only=@($Only|%{$_ -split ','}|?{$_})
$stay=' Never leave or close this page, and never use another window.'
$tasks=@(
 @{n='course';t='On the screen is a practice course with 8 sections. Open each section and mark it as done. Stop when all 8 have a check mark.'},
 @{n='form';t='On the screen is a form. Fill in part 1: on each page, choose what each question asks for and go on with Next. Stop when part 1 is finished.'},
 @{n='submit';t='On the screen are 8 questions, one after another. Choose what each question asks for and press Submit. Stop after question 8.'},
 @{n='shop';t='On the screen is a shop. Put the cheapest blue backpack that has at least 4.0 stars into the cart, one piece and nothing else.'},
 @{n='switches';t='On the screen are settings. Dark mode, Low power mode and Backup should be on. Sounds, Share statistics, Guest account and Bluetooth should be off. Leave everything else as it is.'},
 @{n='codes';t='On the screen is a house with 7 rooms. Each room shows a code. Find all codes, enter them at the front door and unlock it.'},
 @{n='date';t='On the screen is a calendar. Book a visit for 17 March 2027 at 14:30.'},
 @{n='table';t='On the screen is a table of towns. Which town in the region North had the most rain, and how much?'},
 @{n='typing';t='On the screen is an empty contact form with a paper card above it. Fill in the form from the card and save the contact.'},
 @{n='inbox';t='On the screen is an inbox. Archive every message from Newsletter, and star the message that says where the key is. Leave all others as they are.'},
 @{n='many';t='On the screen is an order for a sign. It should say "Beware of the cat", be yellow and medium, with holes in the corners and without gift wrapping. I will pick it up, and I do not want news by email. Save it as a draft.'},
 @{n='mixer';t='On the screen is a party planner. Set the music volume to 70, 6 tables and iced tea, then save the plan.'},
 @{n='calc';native=$true;t='Open the Calculator app, work out 4837 x 26 - 1459 with it, and tell me the result.'},
 @{n='files';native=$true;t='In the File Explorer window on the screen, rename draft.txt to final.txt, make a new folder named Archive, and move old.txt into it.'},
 @{n='largest';native=$true;t='Look at the File Explorer window on the screen. Which file in it is the largest, and how big is it?'})
if($Only){$tasks=@($tasks|?{$_.n -in $Only})}
Add-Type @'
using System;using System.Collections.Generic;using System.Diagnostics;using System.IO;using System.Net;using System.Runtime.InteropServices;using System.Threading;
public static class Sc{
[DllImport("user32")]static extern IntPtr GetForegroundWindow();
[DllImport("user32")]static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
[DllImport("user32")]static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32")]static extern void keybd_event(byte k,byte s,uint f,UIntPtr e);
[StructLayout(LayoutKind.Sequential)]struct L{public uint c;public uint t;}[DllImport("user32")]static extern bool GetLastInputInfo(ref L l);
public static double Idle(){var l=new L();l.c=8;GetLastInputInfo(ref l);return unchecked((uint)Environment.TickCount-l.t)/1000.0;}
public static int Pid(){uint p;GetWindowThreadProcessId(GetForegroundWindow(),out p);return (int)p;}
public static string Name(int p){try{return Process.GetProcessById(p).ProcessName;}catch{return "";}}
public static void Front(IntPtr h){keybd_event(0x12,0,0,UIntPtr.Zero);SetForegroundWindow(h);keybd_event(0x12,0,2,UIntPtr.Zero);}
// A person at the PC: input that no program made.
delegate IntPtr H(int c,IntPtr w,IntPtr l);[DllImport("user32",SetLastError=true)]static extern IntPtr SetWindowsHookEx(int i,H f,IntPtr m,uint t);[DllImport("user32")]static extern IntPtr CallNextHookEx(IntPtr h,int c,IntPtr w,IntPtr l);[DllImport("user32")]static extern int GetMessage(out M m,IntPtr h,uint a,uint b);[DllImport("kernel32",CharSet=CharSet.Unicode)]static extern IntPtr GetModuleHandle(string n);
[StructLayout(LayoutKind.Sequential)]struct M{public IntPtr h;public uint m;public IntPtr w,l;public uint t;public int x,y;}
static H mouse,keys;public static volatile bool Person;static int moved;static Process now;
static void Seen(){Person=true;var p=now;if(p!=null)try{p.Kill();}catch{}}
public static void Watch(){var t=new Thread(()=>{
 mouse=(c,w,l)=>{if(c>=0&&(Marshal.ReadInt32(l,12)&3)==0&&((int)w!=0x200||++moved>12))Seen();return CallNextHookEx(IntPtr.Zero,c,w,l);};
 keys=(c,w,l)=>{if(c>=0&&(Marshal.ReadInt32(l,8)&0x12)==0)Seen();return CallNextHookEx(IntPtr.Zero,c,w,l);};
 if(SetWindowsHookEx(14,mouse,GetModuleHandle(null),0)==IntPtr.Zero||SetWindowsHookEx(13,keys,GetModuleHandle(null),0)==IntPtr.Zero)Person=true;
 M m;while(GetMessage(out m,IntPtr.Zero,0,0)>0){}});t.IsBackground=true;t.Priority=ThreadPriority.Highest;t.Start();}
// The program is ended as soon as a window that has nothing to do with the task comes to the front.
public static volatile string Left="";
public static void Guard(Process d,int page,string[] ok){Left="";now=d;var t=new Thread(()=>{var s=Stopwatch.StartNew();int odd=0;while(!d.HasExited){int f=Pid();
 if(f!=0&&f!=page&&f!=d.Id){string n=Name(f);if(n!=""&&Array.IndexOf(ok,n)<0&&++odd>(s.ElapsedMilliseconds<4000?100:6)){Left=n;try{d.Kill();}catch{}return;}}else odd=0;Thread.Sleep(5);}});t.IsBackground=true;t.Priority=ThreadPriority.Highest;t.Start();}
// The practice pages and what they report.
public static readonly List<string> Log=new List<string>();static HttpListener web;
public static void Serve(string page){web=new HttpListener();web.Prefixes.Add("http://localhost:8377/");web.Start();var t=new Thread(()=>{while(true){try{var c=web.GetContext();
 if(c.Request.HttpMethod=="POST"){using(var r=new StreamReader(c.Request.InputStream))lock(Log)Log.Add(r.ReadToEnd());}
 else if(c.Request.Url.AbsolutePath=="/"){var b=File.ReadAllBytes(page);c.Response.ContentType="text/html; charset=utf-8";c.Response.OutputStream.Write(b,0,b.Length);}else c.Response.StatusCode=404;
 c.Response.Close();}catch(HttpListenerException){return;}catch(ObjectDisposedException){return;}catch{}}});t.IsBackground=true;t.Start();}
public static string[] Said(){lock(Log)return Log.ToArray();}
public static void End(){now=null;if(web!=null)web.Close();}
}
'@
Add-Type -A UIAutomationClient,UIAutomationTypes
$Ui=[Windows.Automation.AutomationElement];$Has=[Windows.Automation.PropertyCondition]
if(Get-Process DeskPilotAI -EA SilentlyContinue){throw 'DeskPilot is still open. Close it first.'}
if([Sc]::Idle() -lt $Idle){"IN USE: someone was at the PC $([int][Sc]::Idle()) s ago.";exit 1}
$App=(gi $App).FullName;$work=Join-Path $env:TEMP 'deskpilot-score';$files="$work\Practice files"
New-Item -ItemType Directory -Force $Out,$work|Out-Null;$Out=(gi $Out).FullName;$version=(gi "$App\DeskPilotAI.exe").VersionInfo.FileVersion
function Mine{Get-CimInstance Win32_Process -Filter "Name='msedge.exe'"|?{$_.CommandLine -like "*$work\edge*"}}
function Close-Pages{Mine|%{Stop-Process -Id $_.ProcessId -Force -EA SilentlyContinue}}
function Close-Folder{(New-Object -ComObject Shell.Application).Windows()|?{$_.LocationURL -like '*deskpilot-score*'}|%{$_.Quit()}}
function Part($id){$w.FindFirst('Descendants',(New-Object $Has($Ui::AutomationIdProperty,$id)))}
function Read-Log{$f=gci "$App\logs\deskpilot-*.log" -EA SilentlyContinue|select -Last 1;if(!$f){return ''};$s=New-Object IO.StreamReader([IO.File]::Open($f.FullName,'Open','Read','ReadWrite'));try{$s.ReadToEnd()}finally{$s.Dispose()}}
function Tokens($from,$to){$in=0;$cached=0;$o=0;foreach($f in gci "$env:USERPROFILE\.config\deskdive\telemetry\usage-*.jsonl"|select -Last 2){foreach($l in [IO.File]::ReadAllLines($f.FullName)){if($l -match '"timestamp_ms":(\d+)' -and [long]$Matches[1] -ge $from -and [long]$Matches[1] -le $to){$j=$l|ConvertFrom-Json;$in+=$j.input_tokens;$cached+=$j.cached_tokens;$o+=$j.output_tokens}}};@($in,$cached,$o)}
$state=@{version=1;theme='dark';tutorialSeen=$true;speakReplies=$false;recordReplays=$false;lastModel=$Model;runMode='text';showHud=$true;autoScroll=$true;tour=2;tourPage=0;pace='fastest';clickSound=$false;readPages=$true;quickClicks=$true;replyCard=$true;shiftSpace=$true;saberSound=$false;speech='small'}
if($Extra){($Extra|ConvertFrom-Json).PSObject.Properties|%{$state[$_.Name]=$_.Value}}
$csv="$Out\results.csv";$had=if(Test-Path $csv){@(Import-Csv $csv)}else{@()}
$blocked=0;[Sc]::Serve("$PSScriptRoot\pages.html");[Sc]::Watch();Start-Sleep -m 300
try{
 foreach($round in $First..($First+$Rounds-1)){foreach($task in $tasks){
  if($had|?{$_.version -eq $version -and $_.model -eq $Model -and $_.task -eq $task.n -and $_.round -eq $round -and $_.extra -eq $Extra}){continue}
  if([Sc]::Person){"A person is at the PC. Stopped.";exit 1}
  $run="$version-$($task.n)-$round-"+[guid]::NewGuid().ToString('N').Substring(0,4);$p=$null;$w=$null;$from=0;$end='';$calc=@(Get-Process CalculatorApp -EA SilentlyContinue|%{$_.Id})
  try{
   [IO.File]::WriteAllText("$App\gui-state.json",($state|ConvertTo-Json -Compress))
   foreach($x in "$App\learned.json","$App\logs"){if(Test-Path $x){Remove-Item $x -Recurse -Force}}
   Close-Pages;Close-Folder
   if($task.n -in 'files','largest'){if(Test-Path $files){Remove-Item $files -Recurse -Force};New-Item -ItemType Directory $files|Out-Null
    $sizes=@{'draft.txt'=3;'old.txt'=5;'letter.txt'=12;'picture list.txt'=214;'recipes.txt'=87;'songs.txt'=391;'trip.txt'=162};foreach($k in $sizes.Keys){[IO.File]::WriteAllText("$files\$k",('x'*1024*$sizes[$k]))}}
   $edge=(gi "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe").FullName
   Start-Process $edge "--user-data-dir=`"$work\edge`" --no-first-run --disable-sync --kiosk `"http://localhost:8377/?run=$run&task=$(if($task.native){'desktop'}else{$task.n})`" --edge-kiosk-type=fullscreen"
   Start-Sleep 5;$page=Mine|%{Get-Process -Id $_.ProcessId -EA SilentlyContinue}|?{$_.MainWindowHandle -ne 0}|select -First 1;if(!$page){throw 'no practice window'}
   $p=Start-Process "$App\DeskPilotAI.exe" -WorkingDirectory $App -PassThru;Start-Sleep 6
   foreach($i in 1..20){$w=$Ui::RootElement.FindAll('Children',(New-Object $Has($Ui::ProcessIdProperty,$p.Id)))|?{$_.Current.Name -match 'Control Center'}|select -First 1;if($w){break};Start-Sleep 1};if(!$w){throw 'no DeskPilot window'}
   $front=$page.MainWindowHandle;foreach($i in 1..6){[Sc]::Front($front);Start-Sleep -m 300;if([Sc]::Pid() -eq $page.Id){break}}
   if([Sc]::Pid() -ne $page.Id){throw 'practice page is not in front'}
   if($task.n -in 'files','largest'){Start-Process explorer.exe "`"$files`"";Start-Sleep 3;$x=(New-Object -ComObject Shell.Application).Windows()|?{$_.LocationURL -like '*deskpilot-score*'}|select -First 1;if(!$x){throw 'no folder window'};[Sc]::Front([IntPtr][long]$x.HWND);Start-Sleep -m 600;if([Sc]::Name([Sc]::Pid()) -ne 'explorer'){throw 'folder is not in front'}}
   $ok=@('WindowsTerminal','OpenConsole');if($task.native){$ok+='explorer','ApplicationFrameHost','CalculatorApp','SearchHost','StartMenuExperienceHost','ShellExperienceHost','OpenWith'}
   [Sc]::Guard($p,$page.Id,[string[]]$ok)
   (Part 'Task').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($task.t+$(if(!$task.native){$stay}))
   $from=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds();(Part 'Run').GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke();$t=[Diagnostics.Stopwatch]::StartNew()
   while(!$end){Start-Sleep -m 400
    if([Sc]::Person){$end='person'}elseif([Sc]::Left){$end="left for $([Sc]::Left)"}elseif($p.HasExited){$end='closed'}
    else{$x=Read-Log;if($x -match 'run ends: ([^\r\n-]*)'){$end=$Matches[1].Trim()}elseif($x -cmatch 'paused, cause (\w+)'){$end="paused $($Matches[1])"}elseif($x -match "ERROR: Model transport failed: HTTP (\d+)"){$end="paused HTTP $($Matches[1])"}elseif($t.Elapsed.TotalSeconds -gt $Limit){$end='time limit'}}}
   $sec=[Math]::Round($t.Elapsed.TotalSeconds,1);Start-Sleep -m 700
   if($end -eq 'person'){"A person is at the PC. Stopped.";exit 1}
   if($end -eq 'paused HTTP 402'){"The AI account has no credit for this model. Stopped.";exit 2}
   $tok=Tokens $from ([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds());$x=Read-Log;$said=(($x -split "`n")|?{$_ -cmatch '^\S+ \S+  AI  '}) -join ' '
   $events=@([Sc]::Said()|?{$_ -like "*`"$run`"*"}|%{$_|ConvertFrom-Json});$last=$events|?{$null -ne $_.of}|select -Last 1;$pts=0;$of=1
   switch($task.n){
    'table'{$right=($events|?{$_.answer}|select -First 1).answer -split '\|';$pts=[int]($said -match $right[0] -and $said -match $right[1])}
    'calc'{$pts=[int](($said -replace '[,. ]','') -match '124303')}
    'largest'{$pts=[int]($said -match 'songs' -and $said -match '391')}
    'files'{$of=3;$pts=[int]((Test-Path "$files\final.txt") -and !(Test-Path "$files\draft.txt"))+[int](Test-Path "$files\Archive" -PathType Container)+[int]((Test-Path "$files\Archive\old.txt") -and !(Test-Path "$files\old.txt"))}
    default{$pts=$last.points;$of=$last.of}}
   $clicks=@($events|?{$_.click});$steps=@([regex]::Matches($x,'STEP .*waited for the AI (\d+) ms'))
   $row=[pscustomobject]@{version=$version;model=$Model;extra=$Extra;task=$task.n;round=$round;points=$pts;of=$of;done=[int]($pts -eq $of);seconds=$sec;end=$end;steps=$steps.Count;answers=[regex]::Matches($x,'AI request: HTTP 200').Count;clicks=$clicks.Count;nothing=@($clicks|?{$_.click -eq 'nothing'}).Count;input=$tok[0];cached=$tok[1];output=$tok[2];stronger=[regex]::Matches($x,'stronger model').Count}
   $row|Export-Csv $csv -Append -NoTypeInformation -Encoding utf8;[IO.File]::WriteAllText("$Out\$version-$($Model -replace '\W+','_')-$($task.n)-$round.log",$x)
   "$version $($task.n) $round`: $pts/$of in $sec s, $end, $($row.answers) answers"
   $blocked=0
  }catch{"$run`: could not run: $($_.Exception.Message)";if(++$blocked -ge 2){"Two runs in a row could not start. Stopped.";exit 4}}
  finally{
   if($p -and !$p.HasExited){try{$s=Part 'Stop';if($s -and $s.Current.IsEnabled){$s.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke();Start-Sleep 2};$w.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).Close()}catch{};if(!$p.WaitForExit(6000)){$p.Kill()}}
   Get-Process CalculatorApp -EA SilentlyContinue|?{$_.Id -notin $calc}|Stop-Process -EA SilentlyContinue;if($from){Get-Process OpenWith -EA SilentlyContinue|?{$_.StartTime -gt [DateTimeOffset]::FromUnixTimeMilliseconds($from).LocalDateTime}|Stop-Process -Force -EA SilentlyContinue};Close-Pages;Close-Folder
   # Task Manager runs with admin rights: it cannot be closed from here, and nothing else gets in front of it.
   if([Sc]::Name([Sc]::Pid()) -in "Taskmgr",""){(New-Object -ComObject Shell.Application).MinimizeAll();Start-Sleep 1}}
 }}
}finally{[Sc]::End();Close-Pages}
