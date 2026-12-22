// Window plumbing carried over from v0.6.7: console, badges, dialogs, health check, recording, tour, theme.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Management;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Shapes;
using System.Windows.Threading;
using Path=System.IO.Path;
namespace DeskPilot {
internal sealed class LogView {
 const int Max=2500;
 readonly RichTextBox box;
 public LogView(RichTextBox b){box=b;b.Document.Blocks.Clear();b.Document.PagePadding=new Thickness(0);}
 public string Text {get{return new TextRange(box.Document.ContentStart,box.Document.ContentEnd).Text;}}
 public void Clear(){box.Document.Blocks.Clear();}
 public void Append(string tag,string text,string kind,bool scroll){
    var p=new Paragraph{Margin=new Thickness(0,1,0,1),LineHeight=18};
    p.Inlines.Add(new Run("["+DateTime.Now.ToString("HH:mm:ss")+"] "){Foreground=Program.Paint("#71717A")});
    p.Inlines.Add(new Run("["+tag+"] "){Foreground=Program.Paint(kind=="DANGER"?"#F87171":kind=="WARN"?"#FBBF24":kind=="OK"?"#34D399":"#8B7CFF"),FontWeight=kind=="DANGER"?FontWeights.Bold:FontWeights.Normal});
    p.Inlines.Add(new Run(text){Foreground=Program.Paint(kind=="ERR"?"#FCA5A5":kind=="CMD"?"#C4B5FD":kind=="OK"?"#34D399":kind=="WARN"?"#FBBF24":kind=="DANGER"?"#F87171":kind=="OUT"?"#E4E4E7":"#A1A1AA"),
        FontWeight=kind=="DANGER"?FontWeights.Bold:kind=="CMD"?FontWeights.SemiBold:FontWeights.Normal});
    var blocks=box.Document.Blocks;blocks.Add(p);while(blocks.Count>Max)blocks.Remove(blocks.FirstBlock);
    if(scroll)box.ScrollToEnd();
 }
}
internal sealed partial class Program {
 [DllImport("dwmapi")] static extern int DwmSetWindowAttribute(IntPtr h,int attribute,ref int value,int size);
 [DllImport("user32")] static extern bool ShowWindow(IntPtr h,int how);
 [DllImport("kernel32")] static extern bool AllocConsole();
 bool recording,manual,restarting,minimised,checking;
 string recState="IDLE";
 FileScanResult latest;
 DateTime touched;
 readonly DispatcherTimer second=new DispatcherTimer{Interval=TimeSpan.FromSeconds(1)};
 int ticks;
 // A copy outside the installed folder never opens its own first-run windows in a test.
#if FIXTURE
 readonly List<string> asked=new List<string>();
 Window opened;
#endif
 // ---- building windows
 static string Resource(string name){
    using(var s=System.Reflection.Assembly.GetExecutingAssembly().GetManifestResourceStream(name+".xaml"))using(var r=new StreamReader(s,Encoding.UTF8))return r.ReadToEnd();
 }
 static Window Load(string name){
    var text=Resource(name);if(text.Contains("<!--@SHARED_RESOURCES@-->"))text=text.Replace("<!--@SHARED_RESOURCES@-->",Resource("Shared"));
    return (Window)System.Windows.Markup.XamlReader.Parse(Theme.Text(text));
 }
 static void TitleBar(Window w){
    w.SourceInitialized+=(s,e)=>{
        var h=new WindowInteropHelper(w).Handle;int dark=Theme.Light?0:1,caption=Theme.Light?0x00F8F6F5:0x00141111;
        if(DwmSetWindowAttribute(h,20,ref dark,4)!=0)DwmSetWindowAttribute(h,19,ref dark,4);
        DwmSetWindowAttribute(h,35,ref caption,4);
    };
 }
 Window Dialog(string name){
    var d=Load(name);d.Icon=main.Icon;if(main.IsVisible)d.Owner=main;TitleBar(d);return d;
 }
 void Open(Window d){
#if FIXTURE
    opened=d;d.ShowActivated=false;d.Show();
#else
    d.ShowDialog();
#endif
 }
 TextBlock Words(string text,string color,double size=13,string weight=null,string margin=null){
    var t=new TextBlock{Text=text,Foreground=Paint(color),FontSize=size,TextWrapping=TextWrapping.Wrap};
    if(weight!=null)t.FontWeight=(FontWeight)new FontWeightConverter().ConvertFromInvariantString(weight);
    if(margin!=null)t.Margin=(Thickness)new ThicknessConverter().ConvertFromInvariantString(margin);
    return t;
 }
 void Safely(string what,Action act){
#if FIXTURE
    act();
#else
    try{act();}catch(Exception ex){Line("ERROR",what+" failed: "+ex.Message,"DANGER");}
#endif
 }
 void On(string id,string what,Action act){Btn(main,id).Click+=(s,e)=>Safely(what,act);}
 void Badge(string id,string level,string text,string tip=null){
    string back="#1A1A1F",edge="#2C2C34",dot="#71717A",fore="#D4D4D8";
    switch(level){
    case "OK":back="#062A1E";edge=dot="#10B981";fore="#A7F3D0";break;
    case "WARN":back="#422006";edge="#F59E0B";dot="#FBBF24";fore="#FDE68A";break;
    case "ERROR":back="#450A0A";edge="#EF4444";dot="#FF3B3B";fore="#FECACA";break;
    case "ACTIVE":back="#1F1B3D";edge=dot=fore="#8B7CFF";break;
    case "READY":dot="#10B981";break;
    }
    var b=(Border)main.FindName("Bdr"+id+"Status");b.Background=Paint(back);b.BorderBrush=Paint(edge);((Shape)main.FindName("Dot"+id+"Status")).Fill=Paint(dot);
    var l=(TextBlock)main.FindName(id=="Task"?"Status":"Lbl"+id+"Status");l.Text=text;l.Foreground=Paint(fore);
    if(tip!=null)b.ToolTip=tip;
 }
 void TaskBadge(){
    if(active){
        var clock=run==null?"":" "+Clock(DateTime.Now-run.Started);
        Badge("Task",paused||state=="reviewing"?"WARN":"ACTIVE",status.ToUpperInvariant()+clock);
        Label("LblConsoleMeta",paused?"Task paused":"Active task streaming");
    }else{
        Badge("Task",status=="Failed"?"ERROR":status=="Stopped"||status=="Needs you"?"WARN":"READY",status=="Ready"?"AGENT READY":status.ToUpperInvariant());
        Label("LblConsoleMeta",status=="Stopped"?"Stopped by user":"");
    }
 }
 // ---- start and finish
 void SetupShell(){
    try{main.Icon=System.Windows.Media.Imaging.BitmapFrame.Create(new Uri(Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"deskpilot-ai.ico")));}
    catch(Exception){try{using(var i=System.Drawing.Icon.ExtractAssociatedIcon(Tool.Exe))main.Icon=Imaging.CreateBitmapSourceFromHIcon(i.Handle,Int32Rect.Empty,System.Windows.Media.Imaging.BitmapSizeOptions.FromEmptyOptions());}catch(Exception){}}
    TitleBar(main);RestoreWindow();
    foreach(var pair in new[]{new[]{"ChkSpeakReplies","speakReplies"},new[]{"ChkRecordReplay","recordReplays"},new[]{"ChkShowHud","showHud"},new[]{"ChkAutoScroll","autoScroll"}}){
        var box=(CheckBox)main.FindName(pair[0]);box.IsChecked=saved.Get(pair[1],true);box.Click+=(s,e)=>SaveState();
    }
    ((CheckBox)main.FindName("ChkShowHud")).Click+=(s,e)=>ShowPill();
    Mode(false).Click+=(s,e)=>SaveState();Mode(true).Click+=(s,e)=>SaveState();
    var hot=saved.Get("emergencyHotkey","Ctrl+Alt+Shift+Escape");
    // Windows keeps Ctrl+Shift+Escape for Task Manager.
    if(Regex.IsMatch(hot,@"^\s*ctrl\+shift\+esc(ape)?\s*$",RegexOptions.IgnoreCase))hot="Ctrl+Alt+Shift+Escape";
    var key=Shortcut.Parse(hot);if(key==null)key=Shortcut.Parse(hot="Ctrl+Alt+Shift+Escape");
    saved.Data["emergencyHotkey"]=hot;Emergency.ExtraKey=key.Key;Emergency.ExtraMods=key.Mods;Label("LblEmergencyHotkey",hot);
    Btn(main,"BtnThemeToggle").Content=Theme.Light?"Dark mode":"Light mode";
    On("BtnThemeToggle","Theme",SwitchTheme);On("BtnTour","Tour",Tour);
    ((UIElement)main.FindName("BdrHealthStatus")).MouseLeftButtonUp+=(s,e)=>Health("manual");
    ((UIElement)main.FindName("BdrRecStatus")).MouseLeftButtonUp+=(s,e)=>{Line("RECORD","Refreshing recording status...");PollRecording();Scan();};
    ((FrameworkElement)main.FindName("BdrRecStatus")).ToolTip="Screen recording status. Click to refresh now.";
    On("BtnRecStart","Start recording",StartRecording);On("BtnRecStop","Stop recording",StopRecording);
    On("BtnOpenRecordings","Open recordings",OpenRecordings);On("BtnOpenLatest","Open latest",()=>{if(latest!=null&&File.Exists(latest.FullPath))Tool.Open(latest.FullPath);else Scan();});
    On("BtnRecycleLatest","Recycle latest",Recycle);
    On("BtnDoctor","Doctor",()=>Command("DOCTOR",45000,"doctor","--config",config));On("BtnUsage","Usage",()=>Command("USAGE",20000,"usage"));On("BtnHistory","History",()=>Command("HISTORY",20000,"history"));
    On("BtnKillStuck","Kill stuck",KillStuck);
    On("BtnOpenTui","Terminal UI",()=>{
        if(active){Line("TUI","Finish or stop the current run first.","WARN");return;}
        Tool.Open(Tool.Exe,"ui");Line("TUI","Opened the terminal view in its own window.","OK");
    });
    On("BtnOpenConfig","Open config",()=>{
        Directory.CreateDirectory(Path.GetDirectoryName(config));Tool.Open("notepad.exe",Tool.Quote(config));
        Line("CONFIG","Opened the settings in Notepad: "+config+" (reloaded here after you save).","OK");
    });
    second.Tick+=(s,e)=>Safely("Timer",Second);second.Start();
    if(File.Exists(config))touched=File.GetLastWriteTimeUtc(config);
    if(saved.Note.Length>0)Line("STATE",saved.Note,"WARN");
 }
 void Second(){
    if(closing)return;
    ticks++;TeachTick();
    if(active){DrawRun();TaskBadge();}
    if(ticks%4!=0)return;
    if(File.Exists(config)){
        var now=File.GetLastWriteTimeUtc(config);
        if(now!=touched){touched=now;if(now!=settings.Stamp){LoadConfig(false,false);Line("CONFIG","The settings file changed on disk; reloaded.");}}
    }
    if(recording||manual)PollRecording();
 }
 void Started(bool again){
    Badge("Rec","READY","REC: IDLE");Scan();
    Label("LblVersion","v"+Version+" preview");
#if !FIXTURE
    Line("SYS","DeskPilot AI v"+Version+" started. The engine runs inside this program.","OK");
    if(!File.Exists(config)){
        var standard=Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"default-config.toml");
        if(File.Exists(standard)){Directory.CreateDirectory(Path.GetDirectoryName(config));File.Copy(standard,config,false);LoadConfig(true,false);Line("CONFIG","Created the settings file: "+config,"OK");}
    }
    Health("startup");PollRecording();
    if(again)return;
    // New PC: ask for a key once, then show the tour.
    WithKeys(names=>{
        var s=Catalog.Find(settings.Provider);
        if(s!=null&&names!=null&&!HasKey(s,names))ShowKey(null,true);
        if(!saved.Get("tutorialSeen",false))Tour();
    });
#endif
 }
 internal const string Version=Build.Version; // From VERSION.txt, written by BuildPreview.ps1.
 bool MayClose(){
    if(restarting)return true;
    if(active&&!closing&&!Ask("A task is still running.\n\nStop it and exit?",MessageBoxImage.Warning))return false;
    if(!recording)return true;
    var a=Box("The screen is being recorded.\n\nYes: stop the recording, then exit\nNo: exit and leave it recording\nCancel: keep the window open",MessageBoxButton.YesNoCancel,MessageBoxImage.Question);
    if(a==MessageBoxResult.Cancel)return false;
    if(a==MessageBoxResult.No){recording=manual=false;return true;}
    main.Cursor=Cursors.Wait;
    try{if(!RecorderOff()&&!Ask("Could not confirm that the recording stopped.\n\nExit anyway?",MessageBoxImage.Warning))return false;}finally{main.Cursor=null;}
    return true;
 }
 void ShowPill(){
    if(Check("ChkShowHud")){if(!pill.IsVisible)pill.Show();Draw();}
    else{pill.Hide();Publish();}
 }
 void RestoreMain(){
    if(!minimised)return;minimised=false;
    if(main.WindowState==WindowState.Minimized&&!closing)ShowWindow(new WindowInteropHelper(main).Handle,4);
 }
 // Colours are applied while a window is built, so the program reopens itself in the other theme.
 void SwitchTheme(){
    if(active||teach!=TeachState.Off){Line("SYS","Finish or stop the current run before switching themes.","WARN");return;}
    Theme.Light=!Theme.Light;
    if(!SaveState()){Theme.Light=!Theme.Light;return;}
    restarting=true;
#if !FIXTURE
    using(Process.Start(new ProcessStartInfo(Tool.Exe,ThemeRestart){UseShellExecute=false})){}
#endif
    main.Close();
 }
 const string ThemeRestart="--theme-restart";
 // ---- hidden helper commands
 void Command(string tag,int limit,params string[] args){Command(tag,limit,null,args);}
 void Command(string tag,int limit,Action<ToolResult> then,params string[] args){
    Line(tag,"Running "+args[0]+(args.Length>1&&!args[1].StartsWith("--")?" "+args[1]:"")+"...","CMD");
    ThreadPool.QueueUserWorkItem(delegate{var r=Tool.Run(limit,null,args);Post(()=>{
        if(closing)return;
        foreach(var l in r.Out.Split('\n'))if(l.Trim().Length>0)Line(tag,l.TrimEnd(),"OUT");
        foreach(var l in r.Err.Split('\n'))if(l.Trim().Length>0)Line(tag,l.TrimEnd(),r.Ok?"SYS":"ERR");
        if(r.TimedOut)Line(tag,"Stopped after "+limit/1000+" seconds without finishing.","WARN");
        else if(r.Error.Length>0)Line(tag,"Could not run: "+r.Error,"DANGER");
        else Line(tag,r.Ok?"Finished.":"Ended with code "+r.Code+".",r.Ok?"OK":"WARN");
        if(then!=null)then(r);
    });});
 }
 // ---- health check
 static readonly Regex Bad=new Regex(@"\bERRORS?\b|(?i:\berror\s*:)|(?i:\bfail(ed|ure|ures|ing|s)?\b)|(?i:\bnot found\b)|(?i:\bmissing\b)|(?i:\binvalid\b)|(?i:\bunreachable\b)|(?i:\bdenied\b)|\[[xX]\]|\u2717|\u2718|\u274C");
 static readonly Regex Iffy=new Regex(@"\bWARN(ING)?S?\b|(?i:\bwarn(ing)?\s*:)|(?i:\bdeprecated\b)|(?i:\bdegraded\b)|\u26A0");
 static readonly Regex Fine=new Regex(@"\b(no|0|zero|without)\s+(errors?|failures?|issues?|problems?|warnings?)\b",RegexOptions.IgnoreCase);
 // Speech starts on the first voice task, so its closed port is normal here.
 internal static string Judge(ToolResult r,out string[] bad,out string[] iffy){
    var lines=r.All.Split('\n').Select(l=>l.Trim()).Where(l=>l.Length>0&&!l.Contains("127.0.0.1:18767")&&!l.Contains("https://openrouter.ai Endpoint returned HTTP 404")&&!Fine.IsMatch(l)).ToArray();
    bad=lines.Where(l=>Bad.IsMatch(l)).ToArray();iffy=lines.Where(l=>Iffy.IsMatch(l)&&!Bad.IsMatch(l)).ToArray();
    return r.TimedOut?"TIMEOUT":r.Error.Length>0?"ERROR":r.Code!=0?"ISSUES":bad.Length>0?"CHECK":iffy.Length>0?"WARNINGS":"OK";
 }
 void Health(string reason){
#if !FIXTURE
    if(checking){Line("HEALTH","A health check is already running.");return;}
    checking=true;Badge("Health","NEUTRAL","HEALTH: CHECKING\u2026","Checking ("+reason+")...");Line("HEALTH","Checking the engine in the background ("+reason+")...");
    ThreadPool.QueueUserWorkItem(delegate{var r=Tool.Run(45000,null,"doctor","--config",config);Post(()=>{checking=false;if(!closing)Healthy(r);});});
#endif
 }
 void Healthy(ToolResult r){
    string[] bad,iffy;var word=Judge(r,out bad,out iffy);
    var level=word=="OK"?"OK":word=="ISSUES"||word=="ERROR"?"ERROR":"WARN";
    var says=word=="OK"?"The health check passed.":word=="TIMEOUT"?"The health check did not finish in 45 seconds.":word=="ERROR"?"The health check could not run: "+r.Error:
        word=="ISSUES"?"The health check found problems (code "+r.Code+").":"The health check passed, with "+(bad.Length+iffy.Length)+" line(s) worth a look.";
    var notes=bad.Concat(iffy).ToArray();
    Badge("Health",level,"HEALTH: "+word,says+string.Concat(notes.Take(12).Select(n=>"\n\u2022 "+Preview(n,110)).ToArray())+"\nChecked at "+DateTime.Now.ToString("HH:mm:ss")+". Click to run again; Doctor Check shows everything.");
    Line("HEALTH",says+" ("+r.Seconds.ToString("0.0")+" s)",level=="ERROR"?"DANGER":level);
    foreach(var n in notes.Take(8))Line("HEALTH",n,bad.Contains(n)?"ERR":"WARN");
 }
 // ---- screen recording, done by the engine's background recorder
 string Recordings {get{return Path.Combine(Path.GetDirectoryName(config),"recordings");}}
 internal static string RecordState(ToolResult r,bool started,out string detail){
    detail="";if(r.TimedOut||r.Error.Length>0)return "UNKNOWN";
    var raw=r.Out.Trim().Length>0?r.Out:r.Err;
    int a=raw.IndexOf('{'),b=raw.LastIndexOf('}');Dictionary<string,object> d=null;
    if(a>=0&&b>a)try{d=new JavaScriptSerializer().DeserializeObject(raw.Substring(a,b-a+1)) as Dictionary<string,object>;}catch(Exception){}
    if(d==null)return raw.Trim().Length==0&&r.Code==0?"IDLE":"UNKNOWN";
    // The recorder lives in the background service; when that is not running nothing can be recording.
    if(RunStats.Str(d,"error")=="unavailable")return started?"UNKNOWN":"IDLE";
    foreach(var k in new[]{"duration","elapsed","duration_secs","elapsed_secs","seconds"}){double n=RunStats.Num(d,k);if(n>0){detail=Clock(TimeSpan.FromSeconds(n));break;}}
    bool known=false;
    foreach(var k in new[]{"recording","is_recording","active","running","status","state"}){
        if(!d.ContainsKey(k))continue;known=true;var v=RunStats.Str(d,k).ToLowerInvariant();
        if(v=="true"||v=="active"||v=="running"||v=="recording")return "RECORDING";
    }
    return known?"IDLE":"UNKNOWN";
 }
 int polling;
 void PollRecording(){
    if(Interlocked.Exchange(ref polling,1)!=0)return;
    ThreadPool.QueueUserWorkItem(delegate{
        var r=Tool.Run(6000,null,"record","status","--json");polling=0;
        Post(()=>{if(closing)return;string detail;var s=RecordState(r,manual,out detail);SetRecording(s,detail);});
    });
 }
 void SetRecording(string s,string detail){
    var before=recState;recState=s;recording=s=="RECORDING";
    Badge("Rec",recording?"ERROR":s=="IDLE"?"READY":"WARN",recording?"RECORDING"+(detail.Length>0?" ("+detail+")":""):"REC: "+s);
    var l=(TextBlock)main.FindName("LblRecInlineState");l.Text=recording?"\u25CF RECORDING":s;l.Foreground=Paint(recording?"#FF3B3B":s=="IDLE"?"#A1A1AA":"#FBBF24");
    Btn(main,"BtnRecycleLatest").IsEnabled=latest!=null&&s=="IDLE";
    if(before!=s&&(before=="RECORDING"||recording))Scan();
 }
 void StartRecording(){
    if(active){Line("RECORD","Screen recording cannot start while a task runs. Each run is saved as a replay (Run History > Watch Replay).","WARN");return;}
    if(manual){Line("RECORD","A recording has already been started.");return;}
    // The recorder gets a copy of the settings with speech off, so it never opens the microphone.
    var copy=Path.Combine(Path.GetDirectoryName(config),"recorder.toml");
    File.WriteAllText(copy,Regex.Replace(File.ReadAllText(config),@"(?m)^speech\s*=.*$","speech = \"disabled\""),new UTF8Encoding(false));
    manual=true;
    Command("RECORD",20000,r=>{
        if(!manual)return;
        var wait=new DispatcherTimer{Interval=TimeSpan.FromSeconds(3)};
        wait.Tick+=(s,e)=>{wait.Stop();if(!manual)return;Command("RECORD",15000,x=>{
            if(x.Ok)Line("RECORD","Recording the screen. Movies are saved in "+Recordings);else{manual=false;ThreadPool.QueueUserWorkItem(delegate{Tool.Run(10000,null,"daemon","stop");});}
            PollRecording();
        },"record","start");};
        wait.Start();
    },"daemon","start","--config",copy);
 }
 void StopRecording(){
    bool mine=manual;manual=false;
    Command("RECORD",15000,r=>{
        PollRecording();Scan();
        if(mine)ThreadPool.QueueUserWorkItem(delegate{Thread.Sleep(4000);Tool.Run(10000,null,"daemon","stop");Post(()=>{if(!closing){PollRecording();Scan();}});});
    },"record","stop");
 }
 // Blocks. Used before a run and when closing, because the recorder and a run cannot share the desktop.
 bool RecorderOff(){
    bool ok=Tool.Run(15000,null,"record","stop").Ok;
    if(manual)Tool.Run(10000,null,"daemon","stop");
    manual=recording=false;return ok;
 }
 void Scan(){
    ThreadPool.QueueUserWorkItem(delegate{
        var r=LatestFileScanner.Scan(Recordings,new[]{".mp4",".mkv",".webm",".mov",".avi",".wmv",".m4v",".gif",".flv",".ts"},2);
        Post(()=>{
            if(closing)return;
            latest=r.Found?r:null;var l=(TextBlock)main.FindName("LblLatestRecording");
            l.Text=r.Found?r.Name+"   \u00B7   "+Size(r.Length)+"   \u00B7   "+r.LastWriteTime.ToString("MMM d HH:mm"):!string.IsNullOrEmpty(r.ErrorMessage)?"Scan failed: "+r.ErrorMessage:"No recordings yet";
            l.ToolTip=r.Found?r.FullPath+"\n"+r.FileCount+" recording(s) found":Recordings;l.Foreground=Paint(r.Found?"#D4D4D8":"#A1A1AA");
            Btn(main,"BtnOpenLatest").IsEnabled=r.Found;Btn(main,"BtnRecycleLatest").IsEnabled=r.Found&&recState=="IDLE";
        });
    });
 }
 internal static string Size(long n){return n>=1L<<30?(n/1073741824.0).ToString("0.00")+" GB":n>=1<<20?(n/1048576.0).ToString("0.0")+" MB":n>=1024?(n/1024.0).ToString("0")+" KB":n+" B";}
 void OpenRecordings(){
    Directory.CreateDirectory(Recordings);
    Tool.Open("explorer.exe",latest!=null&&File.Exists(latest.FullPath)?"/select,\""+latest.FullPath+"\"":"\""+Recordings+"\"");
 }
 void Recycle(){
    var r=latest;if(r==null)return;
    if(recState!="IDLE"){Line("FILES","Stop the recording first.","WARN");return;}
    if(!File.Exists(r.FullPath)){Scan();return;}
    if(!Ask("Send this recording to the Recycle Bin?\n\n"+r.FullPath+"\n"+Size(r.Length)))return;
    try{
        // With all dialogs on, Windows asks before a permanent delete when the bin cannot take the file.
        Microsoft.VisualBasic.FileIO.FileSystem.DeleteFile(r.FullPath,Microsoft.VisualBasic.FileIO.UIOption.AllDialogs,Microsoft.VisualBasic.FileIO.RecycleOption.SendToRecycleBin,Microsoft.VisualBasic.FileIO.UICancelOption.ThrowException);
        Line("FILES","Sent to the Recycle Bin: "+r.Name,"OK");
    }catch(OperationCanceledException){Line("FILES","Recycle cancelled.");}
    Scan();
 }
 // ---- leftover helpers and old engines that no window looks after
 sealed class Stray{public int Id;public DateTime Start;public string Args="",Name="";}
 static List<Stray> Strays(){
    var list=new List<Stray>();int me=Process.GetCurrentProcess().Id;
    using(var q=new ManagementObjectSearcher("SELECT ProcessId,ParentProcessId,Name,CommandLine,CreationDate FROM Win32_Process WHERE Name='DeskPilotAI.exe' OR Name='deskpilot.exe' OR Name='deskdive.exe'"))
    using(var found=q.Get())foreach(ManagementObject p in found)using(p){
        int id=Convert.ToInt32(p["ProcessId"]),parent=Convert.ToInt32(p["ParentProcessId"]);if(id==me||parent==me)continue;
        var name=""+p["Name"];var args=Regex.Replace(""+p["CommandLine"],"^\\s*(\"[^\"]*\"|\\S+)\\s*","");
        // A DeskPilotAI.exe without a command is a window, not a leftover.
        if(name.Equals("DeskPilotAI.exe",StringComparison.OrdinalIgnoreCase)&&(args.Length==0||args.StartsWith("--")))continue;
        list.Add(new Stray{Id=id,Name=name,Args=args,Start=ManagementDateTimeConverter.ToDateTime(""+p["CreationDate"])});
    }
    return list;
 }
 void KillStuck(){
    var found=Strays();
    if(found.Count==0){Line("KILL","No leftover DeskPilot processes are running."+(active?" The current run is inside this window; use Stop to end it.":""));return;}
    var text="End these processes? No part of this window is using them, but another open DeskPilot window may be.\n\n"+string.Join("\n",found.Take(10).Select(p=>p.Name+" "+p.Id+"   started "+p.Start.ToString("HH:mm:ss")+"   "+Preview(p.Args.Length==0?"(no details)":p.Args,70)).ToArray());
    if(found.Any(p=>Regex.IsMatch(p.Args,@"\b(record|daemon)\b")))text+="\n\nOne of them may be the screen recorder; ending it can leave an unfinished movie.";
    if(!Ask(text,MessageBoxImage.Warning)){Line("KILL","Cancelled.");return;}
    int done=0;
    foreach(var x in found)try{
        using(var p=Process.GetProcessById(x.Id)){
            if(!(p.ProcessName+".exe").Equals(x.Name,StringComparison.OrdinalIgnoreCase)||Math.Abs((p.StartTime-x.Start).TotalSeconds)>2)continue;
            p.Kill();done++;
        }
    }catch(ArgumentException){}catch(Exception ex){Line("KILL","Could not end "+x.Name+" "+x.Id+": "+ex.Message,"WARN");}
    Line("KILL","Ended "+done+" of "+found.Count+" process(es).",done==found.Count?"OK":"WARN");PollRecording();
 }
 // ---- tour
 static readonly string[][] Steps={
    new[]{"Welcome to DeskPilot AI","DeskPilot AI controls your mouse and keyboard to carry out tasks you describe in plain English, in any app on your PC.\n\nThis quick tour takes about a minute. It opens each time DeskPilot AI starts until you click Don't show on startup, and the Tour button at the top brings it back any time."},
    new[]{"1. Describe a task","Type what you want done in the Task Prompt box, for example: open Notepad and type a shopping list.\n\nOr click one of the preset chips under the box to fill it in. Then click Run Task or press Enter. You can also type in the small bar at the top of the screen."},
    new[]{"2. Pick a model","The model dropdown chooses which AI does the work. google/gemini-3.8-flash is the default and the best tested.\n\nEach entry shows its price per million tokens. The run summary afterwards tells you how many clicks landed, so you can compare models."},
    new[]{"3. Text or Voice","Text Only runs the prompt you typed.\n\nVoice Mode lets you speak instead. Speech recognition (Whisper) is built in and runs on this PC, so your voice stays on it unless you choose Online next to Voice Mode. Wait for Listening, then talk. Click the microphone to mute it.\n\nWith Speak replies ticked, the answer is read aloud after typed and spoken tasks.\n\nShortcut: press the voice hotkey (Ctrl+Alt+Space, or Ctrl+Alt+V if another app uses that) in any window to start a spoken task."},
    new[]{"4. While it runs","The bar at the top of the screen and the progress card show what DeskPilot is doing, and the console shows details.\n\nMouse movement and clicks do not interrupt a run. Use the bar to pause it, change the task, or stop."},
    new[]{"5. Stopping a run","Click Stop or press Escape to end the current run.\n\nFrom any window, Ctrl+Alt+Shift+Escape is the emergency stop (shown on the red button)."},
    new[]{"6. History and looks","Run History lists every past run with its steps and results. You can load a prompt again or rerun it.\n\nThe Light mode / Dark mode button switches themes.\n\nThat's it. Close this tour and try a preset like Open Notepad."}};
 void Tour(){
    var d=Dialog("Tour");int i=0;var back=Btn(d,"BtnTourBack");var forward=Btn(d,"BtnTourNext");var startup=Btn(d,"BtnTourStartup");
    Action show=()=>{
        ((TextBlock)d.FindName("LblTourStep")).Text="STEP "+(i+1)+" OF "+Steps.Length;((TextBlock)d.FindName("LblTourTitle")).Text=Steps[i][0];((TextBlock)d.FindName("LblTourBody")).Text=Steps[i][1];
        back.IsEnabled=i>0;forward.Content=i==Steps.Length-1?"Finish":"Next";startup.Content=saved.Get("tutorialSeen",false)?"Show on startup":"Don't show on startup";
    };
    back.Click+=(s,e)=>{if(i>0)i--;show();};
    forward.Click+=(s,e)=>{if(i==Steps.Length-1)d.Close();else{i++;show();}};
    startup.Click+=(s,e)=>{bool seen=!saved.Get("tutorialSeen",false);saved.Data["tutorialSeen"]=seen;SaveState();if(seen)d.Close();else show();};
    Btn(d,"BtnTourSkip").Click+=(s,e)=>d.Close();
    show();Open(d);
 }
}
}
