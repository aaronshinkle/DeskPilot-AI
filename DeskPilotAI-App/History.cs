// What happens around a run: the live card, the result, costs, history, replays, scoreboard, presets.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
namespace DeskPilot {
// Numbers read from the engine's own logs after a run.
internal sealed class RunStats {
 public string Session="";
 public int Steps,Clicks,Landed,Keys,Failed,NamedMissed,Spatial;
 public string[] Lines=new string[0];
 static JavaScriptSerializer Json(){return new JavaScriptSerializer{MaxJsonLength=64<<20};}
 static long Ms(DateTime t){return new DateTimeOffset(t).ToUnixTimeMilliseconds();}
 internal static string Str(IDictionary<string,object> d,string key){object v;return d.TryGetValue(key,out v)&&v!=null?Convert.ToString(v,CultureInfo.InvariantCulture):"";}
 internal static double Num(IDictionary<string,object> d,string key){double n;return double.TryParse(Str(d,key),NumberStyles.Float,CultureInfo.InvariantCulture,out n)?n:0;}
 static IEnumerable<Dictionary<string,object>> Rows(string dir,string pattern,DateTime from,DateTime to){
    if(!Directory.Exists(dir))yield break;
    long a=Ms(from),b=Ms(to);
    foreach(var file in new DirectoryInfo(dir).GetFiles(pattern)){
        if(file.LastWriteTime<from.AddMinutes(-1))continue;
        string text;
        using(var f=new FileStream(file.FullName,FileMode.Open,FileAccess.Read,FileShare.ReadWrite|FileShare.Delete))using(var r=new StreamReader(f,Encoding.UTF8))text=r.ReadToEnd();
        foreach(var line in text.Split('\n')){
            if(line.Trim().Length==0)continue;
            Dictionary<string,object> d;try{d=Json().DeserializeObject(line) as Dictionary<string,object>;}catch(Exception){continue;}
            if(d==null)continue;
            double t=Num(d,"timestamp_ms");if(t>=a&&t<=b)yield return d;
        }
    }
 }
 static string Step(Dictionary<string,object> s){
    var action=Str(s,"action");var where="";object v;s.TryGetValue("descriptor",out v);var d=v as Dictionary<string,object>;object p;
    if(d!=null&&d.TryGetValue("point",out p)&&p is object[]&&((object[])p).Length>1){
        var xy=(object[])p;where=string.Format(CultureInfo.InvariantCulture," at {0:0}%, {1:0}% of the screen",Convert.ToDouble(xy[0])*100,Convert.ToDouble(xy[1])*100);
    }else if(action=="click"||action=="focus")where=" on a named element";
    var r=Str(s,"disposition");
    return action+where+" | "+(r=="verified"?"done (checked)":r=="executed"?"done":r=="applied_unverified"?"done (not checked)":r=="failed"?"missed":r);
 }
 // Null when there is no log, or more than one session wrote to it at that time.
 public static RunStats Read(string telemetry,DateTime from,DateTime to){
    var best=new Dictionary<string,object[]>();
    foreach(var row in Rows(telemetry,"history-*.jsonl",from,to)){
        object v;var steps=row.TryGetValue("steps",out v)?v as object[]:null;if(steps==null)continue;
        var id=Str(row,"session_id");object[] old;if(!best.TryGetValue(id,out old)||old.Length<=steps.Length)best[id]=steps;
    }
    if(best.Count!=1)return null;
    var only=best.First();var all=only.Value.OfType<Dictionary<string,object>>().ToArray();
    var r=new RunStats{Session=only.Key,Steps=all.Length};
    foreach(var s in all){
        var act=Str(s,"action");var how=Str(s,"disposition");object v;s.TryGetValue("descriptor",out v);bool named=v is string;
        if(how=="failed")r.Failed++;
        if(act=="key"||act=="text")r.Keys++;
        if(act!="click")continue;
        r.Clicks++;if(how=="verified"||how=="executed")r.Landed++;
        if(!named)r.Spatial++;else if(how=="failed")r.NamedMissed++;
    }
    r.Lines=all.Take(150).Select(Step).ToArray();return r;
 }
 // The engine's own cost when it knows the price; otherwise tokens times the public list price.
 public static double? Cost(string telemetry,DateTime from,DateTime to,double[] price,string only=null){
    double total=0,input=0,output=0,again=0;bool found=false;string session=null;
    foreach(var u in Rows(telemetry,"usage-*.jsonl",from,to)){
        var id=Str(u,"session_id");
        // The engine writes no session number into these rows. A row without one counts by its time alone.
        if(id.Length>0){if(only!=null&&id!=only)continue;if(session!=null&&session!=id)return null;session=id;}
        if(Str(u,"micro_usd").Length>0){total+=Num(u,"micro_usd")/1000000;found=true;}
        else{input+=Num(u,"input_tokens");output+=Num(u,"output_tokens");again+=Math.Min(Num(u,"cached_tokens"),Num(u,"input_tokens"));}
    }
    // What the service still knew from the step before has a price of its own, usually a tenth.
    if(input+output>0){if(price==null)return null;total+=(input-again)*price[0]+again*(price.Length>2?price[2]:price[0])+output*price[1];found=true;}
    return found?Math.Round(total,5):(double?)null;
 }
}
internal sealed partial class Program {
 sealed class Live {
    public DateTime Started=DateTime.Now;
    public string Prompt="",Model="",PriceSlug="",Last="",Error="",Replay="";
    public bool Voice,WasPaused,Worked,Pauses;
    public int Updates;
 }
 Live run;
 DateTime confirmAt=DateTime.MinValue;
 readonly DeskPilotReplay.RunRecorder recorder=new DeskPilotReplay.RunRecorder();
 string Telemetry {get{return Path.Combine(Path.GetDirectoryName(config),"telemetry");}}
 // A copy outside the installed folder keeps its replays apart, so its clean-up can never touch the installed app's.
 string Replays {get{
#if FIXTURE
    return Path.Combine(Path.GetDirectoryName(config),"replays");
#else
    return string.Equals(State.Own,State.Installed,StringComparison.OrdinalIgnoreCase)?Path.Combine(Path.GetDirectoryName(config),"replays"):Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"replays");
#endif
 }}
 internal static string Clock(TimeSpan t){if(t<TimeSpan.Zero)t=TimeSpan.Zero;return t.TotalHours>=1?string.Format("{0}:{1:00}:{2:00}",(int)t.TotalHours,t.Minutes,t.Seconds):string.Format("{0}:{1:00}",(int)t.TotalMinutes,t.Seconds);}
 internal static int Seconds(string clock){int n=0;foreach(var p in (clock??"").Split(':')){int k;int.TryParse(p,out k);n=n*60+k;}return n;}
 internal static string Preview(string s,int max=90){s=Regex.Replace(s??"",@"\r?\n"," \u23CE ").Trim();return s.Length>max?s.Substring(0,max-1)+"\u2026":s;}
 internal static string PresetLabel(string prompt){
    var words=Regex.Replace(prompt,@"\s+"," ").Trim().Split(' ');var s=string.Join(" ",words.Take(4).ToArray());
    return s.Length==0?"Preset":s.Length>24?s.Substring(0,23)+"\u2026":s;
 }
 bool SaveState(){
    try{
        saved.Data["theme"]=Theme.Light?"light":"dark";saved.Data["runMode"]=ShownVoice?"voice":"text";
        saved.Data["speakReplies"]=Check("ChkSpeakReplies");saved.Data["clickSound"]=Check("ChkClickSound");saved.Data["saberSound"]=SaberOn;saved.Data["readPages"]=Check("ChkReadPages");saved.Data["quickClicks"]=Check("ChkQuick");saved.Data["pcSound"]=Check("ChkPcSound");saved.Data["recordReplays"]=Check("ChkRecordReplay");
        saved.Data["speech"]=speech;saved.Data["pace"]=pace;saved.Data["strongerModel"]=stronger;saved.Data["backupModel"]=backup;
        saved.Data["showHud"]=Check("ChkShowHud");saved.Data["replyCard"]=Check("ChkCard");saved.Data["shiftSpace"]=Check("ChkToggle");saved.Data["keepAwake"]=Check("ChkAwake");saved.Data["autoScroll"]=Check("ChkAutoScroll");
        saved.Data["voiceHotkey"]=saved.Get("voiceHotkey","Ctrl+Alt+Space");saved.Data["emergencyHotkey"]=saved.Get("emergencyHotkey","Ctrl+Alt+Shift+Escape");
        if(main.IsLoaded){
            var b=main.WindowState==WindowState.Normal?new Rect(main.Left,main.Top,main.ActualWidth,main.ActualHeight):main.RestoreBounds;
            if(!b.IsEmpty&&b.Width>0&&b.Height>0&&!double.IsInfinity(b.Left)&&!double.IsNaN(b.Left))
                saved.Data["window"]=new Dictionary<string,object>{{"left",Math.Round(b.Left)},{"top",Math.Round(b.Top)},{"width",Math.Round(b.Width)},{"height",Math.Round(b.Height)},{"maximized",main.WindowState==WindowState.Maximized}};
        }
        saved.Save();return true;
    }catch(Exception ex){Line("STATE","Could not save the window settings: "+ex.Message,"WARN");return false;}
 }
 void RestoreWindow(){
    var work=SystemParameters.WorkArea;
    main.MinHeight=Math.Min(main.MinHeight,Math.Max(480,work.Height-8));main.MinWidth=Math.Min(main.MinWidth,Math.Max(640,work.Width-8));
    main.Height=Math.Min(main.Height,Math.Max(main.MinHeight,work.Height-16));main.Width=Math.Min(main.Width,Math.Max(main.MinWidth,work.Width-16));
    object v;var d=saved.Data.TryGetValue("window",out v)?v as Dictionary<string,object>:null;
    if(d==null||new[]{"left","top","width","height"}.Any(k=>RunStats.Str(d,k).Length==0))return;
    double x0=SystemParameters.VirtualScreenLeft,y0=SystemParameters.VirtualScreenTop,x1=x0+SystemParameters.VirtualScreenWidth,y1=y0+SystemParameters.VirtualScreenHeight;
    double x=RunStats.Num(d,"left"),y=RunStats.Num(d,"top"),w=Math.Max(main.MinWidth,Math.Min(RunStats.Num(d,"width"),x1-x0)),h=Math.Max(main.MinHeight,Math.Min(RunStats.Num(d,"height"),y1-y0));
    // Ignore a place on a screen that is no longer there.
    if(Math.Min(x+w,x1)-Math.Max(x,x0)<120||Math.Min(y+h,y1)-Math.Max(y,y0)<80)return;
    main.WindowStartupLocation=WindowStartupLocation.Manual;main.Left=x;main.Top=Math.Max(y,y0);main.Width=w;main.Height=h;
    if(d.TryGetValue("maximized",out v)&&v is bool&&(bool)v)main.WindowState=WindowState.Maximized;
 }
 // ---- the run in progress
 void BeginRun(bool listen){
    run=new Live{Prompt=prompt,Voice=listen,Last="Working on it... (details appear as the engine reports them)"};
    settings=Config.Read(config);
    run.Model=settings.Model+(settings.Provider=="openrouter"||settings.Model.Length==0?"":" (direct "+settings.Provider+")");run.PriceSlug=PriceSlug();
    if(settings.Model.Length>0)Line("TASK","Model: "+settings.Provider+" \u00B7 "+settings.Model);
    if(prompt.Length>0){Remember(prompt);SaveState();}
    confirmAt=DateTime.MinValue;
 }
 void Remember(string p){saved.Prompts.Remove(p);saved.Prompts.Insert(0,p);if(saved.Prompts.Count>State.MaxPrompts)saved.Prompts.RemoveRange(State.MaxPrompts,saved.Prompts.Count-State.MaxPrompts);}
 void Progress(string s,bool counts=true){
    if(run==null)return;
    s=Regex.Replace(s??"",@"\*{0,2}\b(TASK_COMPLETE|CONTINUE_TASK|NOTHING_LEFT)\b[.!]?\*{0,2}","").Trim();if(s.Length==0)return;
    run.Last=s;if(counts)run.Updates++;DrawRun();
 }
 void DrawRun(){
    if(run==null)return;
    Label("LblRunMeta",Clock(DateTime.Now-run.Started)+"  |  "+run.Updates+" updates");
    var t=(TextBlock)main.FindName("LblRunProgress");t.Text=Regex.Replace(run.Last,@"\s+"," ");t.ToolTip=run.Last;
 }
 static bool Reparse(string path){return (File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0;}
 void StartReplay(){
#if !FIXTURE
    if(run==null||!Check("ChkRecordReplay"))return;
    try{
        Directory.CreateDirectory(Replays);if(Reparse(Replays))return;
        var folder=Path.Combine(Replays,DateTime.Now.ToString("yyyyMMdd-HHmmss-fffffff")+"-"+Guid.NewGuid().ToString("N"));
        if(recorder.Start(folder))run.Replay=folder;else Line("REPLAY","Replay recording could not start: "+recorder.LastError,"WARN");
    }catch(Exception ex){Line("REPLAY","Replay recording failed: "+ex.Message,"WARN");}
#endif
 }
 const string Mark=".deskpilot-complete";
 static readonly Regex Folder=new Regex(@"^\d{8}-\d{6}-\d{7}-[a-f0-9]{32}$");
 // The marker text for a folder that holds only an unbroken set of frames; null for anything else.
 static string Frames(string folder){
    var d=new DirectoryInfo(folder);
    if(!Folder.IsMatch(d.Name)||(d.Attributes&FileAttributes.ReparsePoint)!=0)return null;
    var names=new List<string>();
    foreach(var i in d.GetFileSystemInfos()){
        if((i.Attributes&(FileAttributes.Directory|FileAttributes.ReparsePoint))!=0)return null;
        if(i.Name!=Mark)names.Add(i.Name);
    }
    names.Sort(StringComparer.Ordinal);
    for(int n=0;n<names.Count;n++)if(names[n]!=(n+1).ToString("00000")+".jpg")return null;
    return names.Count==0?null:d.Name+"\n"+string.Join("\n",names.ToArray());
 }
 internal static void FinishReplay(string folder){
    var text=Frames(folder);if(text==null)return;
    using(var f=new FileStream(Path.Combine(folder,Mark),FileMode.CreateNew)){var b=Encoding.UTF8.GetBytes(text);f.Write(b,0,b.Length);}
 }
 // Keeps the newest 20 replays that the history still lists. Only folders this program finished are ever deleted.
 void CleanReplays(){
    if(!Directory.Exists(Replays)||Reparse(Replays))return;
    var keep=new HashSet<string>(saved.Runs.Where(r=>r.Replay.Length>0).Select(r=>r.Replay.TrimEnd('\\')).Take(20),StringComparer.OrdinalIgnoreCase);
    foreach(var folder in Directory.GetDirectories(Replays))try{
        if(keep.Contains(folder)||recorder.IsRunning&&folder==recorder.Folder)continue;
        var want=Frames(folder);var mark=Path.Combine(folder,Mark);
        if(want==null||!File.Exists(mark)||File.ReadAllText(mark)!=want)continue;
        foreach(var f in Directory.GetFiles(folder,"*.jpg"))File.Delete(f);
        File.Delete(mark);Directory.Delete(folder,false);
    }catch(IOException){}catch(UnauthorizedAccessException){}
 }
 void Alert(){
#if !FIXTURE
    System.Media.SystemSounds.Exclamation.Play();WindowAlert.FlashTaskbar(new System.Windows.Interop.WindowInteropHelper(main).Handle,5);
#endif
 }
 static string Name(string final){return final=="completed"?"Completed":final=="needs_input"?"Needs you":final=="stopped"?"Stopped":final=="ended"?"Ended":"Failed";}
 // Puts the newest finished run back on the card after something that is not a run itself.
 void LastCard(){
    if(saved.Runs.Count==0){Show(main,"BdrRunProgress",false);return;}
    var r=saved.Runs[0];Label("LblRunHeading","LAST RUN: "+r.Result.ToUpperInvariant());((TextBlock)main.FindName("LblRunHeading")).Foreground=Paint(Tone(r.Result));
    Label("LblRunPrompt",r.Prompt);Label("LblRunMeta",r.Duration+(r.Summary.Length>0?"  |  "+r.Summary:""));
    var p=(TextBlock)main.FindName("LblRunProgress");p.Text=Regex.Replace(r.Last,@"\s+"," ");p.ToolTip=r.Last;
 }
 void EndRun(string final,string source,bool more=false){
    var r=run;run=null;if(r==null)return;
    var ended=DateTime.Now;int frames=0;
    if(r.Replay.Length>0){
        frames=recorder.Stop();
        if(frames>0&&!recorder.IsRunning)try{FinishReplay(r.Replay);}catch(IOException){}catch(UnauthorizedAccessException){}
    }
    // A voice session where nobody spoke is not a run.
    if(r.Voice&&!r.Worked&&final!="failed"){LastCard();return;}
    RunStats stats=null;double? cost=null;
    try{stats=RunStats.Read(Telemetry,r.Started,ended);cost=RunStats.Cost(Telemetry,r.Started,ended,Price(r.PriceSlug),stats==null?null:stats.Session);}catch(IOException){}catch(UnauthorizedAccessException){}
    var took=Clock(ended-r.Started);var brief="";var result=Name(final);
    if(stats!=null){
        brief=stats.Steps+" steps, "+stats.Landed+"/"+stats.Clicks+" clicks landed";
        Line("TASK","Run summary: "+brief+", "+stats.Keys+" key/typing steps, "+stats.Failed+" failed steps. Took "+took+".");
        if(stats.NamedMissed>=3&&stats.NamedMissed>=stats.Spatial)Line("TASK","Several clicks were aimed at named page elements and missed. Keep uia_enabled = false in the settings, or use a model that clicks by position (gemini-3.8-flash does).","WARN");
    }
    if(final=="needs_input"){r.Last="The model stopped and needs you: "+Regex.Replace(r.Last,@"\bNEEDS_INPUT\b[: \t]*","").Trim();Alert();}
    Why(r,result,source);
    if(r.Updates==0)r.Last=result=="Completed"?"The model finished without writing an answer. Run it again, or try another model.":"The engine sent no progress messages for this run.";
    Label("LblRunHeading","LAST RUN: "+result.ToUpperInvariant());((TextBlock)main.FindName("LblRunHeading")).Foreground=Paint(Tone(result));
    var p=(TextBlock)main.FindName("LblRunProgress");p.Text=Regex.Replace(r.Last,@"\s+"," ");p.ToolTip=r.Last;
    Label("LblRunMeta",took+(brief.Length>0?"  |  "+brief:""));
    saved.Runs.Insert(0,new RunEntry{At=r.Started.ToString("o"),Prompt=r.Prompt.Length>0?r.Prompt:"(spoken task)",Result=result,Duration=took,Summary=brief,Last=r.Last,Steps=stats==null?new string[0]:stats.Lines,
        Model=r.Model,Voice=r.Voice,Series=series,Clicks=stats==null?(int?)null:stats.Clicks,Landed=stats==null?(int?)null:stats.Landed,Cost=cost,Replay=frames>0?r.Replay:"",Frames=frames});
    if(rounds!=0)RoundDone();
    if(saved.Runs.Count>State.MaxRuns)saved.Runs.RemoveRange(State.MaxRuns,saved.Runs.Count-State.MaxRuns);
    if(SaveState())CleanReplays();
    DrawPast();
    if(frames>0)Line("REPLAY","Replay saved ("+frames+" frames). Watch it from Run History.");
    LastRun();
#if !FIXTURE
    if(!more&&!main.IsActive&&!closing)System.Media.SystemSounds.Asterisk.Play();
#endif
 }
 static string Tone(string result){return result=="Completed"?"#34D399":result=="Stopped"||result=="Needs you"||result=="Ended"?"#FBBF24":"#F87171";}
 void Why(Live r,string result,string source){
    var last=Regex.Replace(r.Last,@"\s+"," ").Trim();if(r.Updates==0)last="";if(last.Length>300)last=last.Substring(0,300)+"...";
    string why,tone="WARN";
    switch(result){
    case "Completed":
        if(last.Length>0){tone="OK";why="The model decided the task was finished. Its last message: \""+last+"\"";}
        else why="The model finished without writing an answer. Run it again, or try another model.";
        why+=" If it stopped too early, say exactly what \"done\" means in the prompt (for example: \"answer every question until the results page\").";break;
    case "Needs you":why=last+" Answer it, or change the prompt, then run again.";break;
    case "Stopped":why="You stopped it ("+source+").";break;
    case "Ended":tone="OK";why="You switched to Text Only, so the voice session closed.";break;
    default:tone="DANGER";why="The engine could not go on."+(r.Error.Length>0?" Last error: "+r.Error:" Use Save Log... or Doctor Check for details.");break;
    }
    if(result=="Failed"&&r.WasPaused)why+=" It had been paused.";
    Line("WHY","Run ended ("+result+"): "+why,tone);
 }
 void LastRun(){
    var t=(TextBlock)main.FindName("LblLastRunQuick");
    if(saved.Runs.Count==0){t.Text="Last run: none yet";t.ToolTip="No runs recorded yet.";return;}
    var r=saved.Runs[0];var m=r.Model.Trim().Length>0?r.Model.Trim():"unknown model";
    var cost=r.Cost.HasValue?" | $"+r.Cost.Value.ToString("0.000",CultureInfo.InvariantCulture):"";
    t.Text="Last: "+m.Substring(m.IndexOf('/')+1)+" | "+r.Result+cost;t.ToolTip="Last run: "+m+" | "+r.Result+" | "+r.Duration+cost;
 }
 // ---- prices and thinking levels (OpenRouter's public list, no key, refreshed weekly)
 Dictionary<string,double[]> prices;
 readonly Dictionary<string,string> thinkLevels=new Dictionary<string,string>();
 static readonly string[] Thinking={"none","minimal","low","medium","high","xhigh","max"};
 // Thinking levels a model accepts, quickest first. Empty when it offers no choice.
 internal static string Levels(Dictionary<string,object> model){
    object v;var r=model.TryGetValue("reasoning",out v)?v as Dictionary<string,object>:null;if(r==null)return "";
    bool must=r.TryGetValue("mandatory",out v)&&v is bool&&(bool)v,listed=r.TryGetValue("supported_efforts",out v);var some=v as object[];
    var ok=!listed?new[]{"none"}:some==null?Thinking:some.Select(x=>x as string).ToArray();
    return string.Join(",",Thinking.Where(t=>ok.Contains(t)&&!(must&&t=="none")));
 }
 // The level to ask for. Empty leaves the model's own. An unknown level list means the list has not arrived yet or the model is brand new.
 internal static string Effort(string pace,string levels,string service){
    // These two take only an on/off switch.
    if(service=="deepseek"||service=="ollama")return pace=="fastest"||pace=="turbo"?"none":"";
    if(pace=="careful"||!new[]{"openrouter","openai","gemini","xai"}.Contains(service))return "";
    if(levels==null)return service=="openrouter"?"low":"";
    // Direct services do not document the two lowest levels for every model.
    bool little=pace=="balanced"||service!="openrouter";
    return levels.Split(',').FirstOrDefault(x=>!little||x!="none"&&x!="minimal")??"";
 }
 bool pcSound;
 string EffortNow(){
    var slug=PriceSlug();string found;Price(slug);
    if(!thinkLevels.TryGetValue(slug,out found)&&!thinkLevels.TryGetValue(slug.Split(':')[0],out found))found=null;
    return Effort(pace,found,settings.Provider);
 }
 int fetching;
 bool listed; // The list of models was looked at since the start: once then, and each week while the program stays open.
 // When a model came out, in seconds since 1970, if it can do the work: see pictures and use tools. Otherwise 0.
 // Variants such as ":batch" answer too late or are the same model again, and "~" names only point to another one.
 internal static double Fresh(Dictionary<string,object> m){
    var id=RunStats.Str(m,"id");if(id.IndexOf(':')>=0||id.StartsWith("~",StringComparison.Ordinal)||!Slug(id))return 0;
    object v;var a=m.TryGetValue("architecture",out v)?v as Dictionary<string,object>:null;object[] sees=null,takes=null;
    if(a!=null&&a.TryGetValue("input_modalities",out v))sees=v as object[];if(m.TryGetValue("supported_parameters",out v))takes=v as object[];
    return sees!=null&&takes!=null&&sees.Contains("image")&&takes.Contains("tools")?RunStats.Num(m,"created"):0;
 }
 // The newest models that the built-in list does not have yet, newest first.
 List<Model> newModels;
 const int NewModels=12;
 List<Model> New(){
    if(newModels!=null)return newModels;
    newModels=new List<Model>();
    try{
        var path=Path.Combine(Path.GetDirectoryName(config),"model-prices.json");if(!File.Exists(path))return newModels;
        var list=((object[])new JavaScriptSerializer{MaxJsonLength=64<<20}.DeserializeObject(File.ReadAllText(path))).OfType<Dictionary<string,object>>();
        var since=(DateTime.UtcNow.AddDays(-60)-new DateTime(1970,1,1)).TotalSeconds;
        foreach(var m in list.Where(m=>RunStats.Num(m,"n")>since&&!Catalog.Models.Any(x=>x.Slug==RunStats.Str(m,"id"))).OrderByDescending(m=>RunStats.Num(m,"n")).Take(NewModels))
            newModels.Add(new Model(RunStats.Str(m,"id"),"New "+new DateTime(1970,1,1).AddSeconds(RunStats.Num(m,"n")).ToString("d MMM",System.Globalization.CultureInfo.InvariantCulture)+", not tried yet ("+Cents(RunStats.Num(m,"p"))+"/"+Cents(RunStats.Num(m,"c"))+")"));
    }catch(Exception){}
    return newModels;
 }
 static string Cents(double perToken){return "$"+(perToken*1e6).ToString("0.00",System.Globalization.CultureInfo.InvariantCulture);}
 bool repeatPrices; // A list saved before 0.7.0.46 lacks them and is fetched anew.
 double[] Price(string slug){
    var path=Path.Combine(Path.GetDirectoryName(config),"model-prices.json");
#if !FIXTURE
    LoadPrices(path);
    if((thinkLevels.Count==0||!repeatPrices||!File.Exists(path)||File.GetLastWriteTime(path)<DateTime.Now.AddHours(listed?-168:-1))&&Interlocked.Exchange(ref fetching,1)==0&&(listed=true))ThreadPool.QueueUserWorkItem(delegate{
        try{
            ServicePointManager.SecurityProtocol|=SecurityProtocolType.Tls12;var json=new JavaScriptSerializer{MaxJsonLength=64<<20};
            using(var web=new WebClient{Encoding=Encoding.UTF8}){
                var list=(object[])((Dictionary<string,object>)json.DeserializeObject(web.DownloadString("https://openrouter.ai/api/v1/models")))["data"];
                var slim=new List<object>();
                foreach(Dictionary<string,object> m in list){object v;var p=m.TryGetValue("pricing",out v)?v as Dictionary<string,object>:null;if(p!=null)slim.Add(new Dictionary<string,object>{{"id",m["id"]},{"p",RunStats.Num(p,"prompt")},{"c",RunStats.Num(p,"completion")},{"r",p.ContainsKey("input_cache_read")?RunStats.Num(p,"input_cache_read"):RunStats.Num(p,"prompt")},{"e",Levels(m)},{"n",Fresh(m)}});}
                if(slim.Count>0){AtomicFile.WriteAllBytes(path,new UTF8Encoding(false).GetBytes(json.Serialize(slim)));Post(()=>{prices=null;newModels=null;if(!Combo("CmbModel").IsDropDownOpen)FillModels();});}
            }
        }catch(Exception){}finally{Interlocked.Exchange(ref fetching,0);}
    });
#endif
    LoadPrices(path);
    double[] found;return slug.Length>0&&prices.TryGetValue(slug,out found)?found:null;
 }
 void LoadPrices(string path){
    if(prices!=null)return;
    prices=new Dictionary<string,double[]>();thinkLevels.Clear();repeatPrices=false;
    try{foreach(var o in (object[])new JavaScriptSerializer{MaxJsonLength=64<<20}.DeserializeObject(File.ReadAllText(path))){
        var d=o as Dictionary<string,object>;if(d==null)continue;
        var id=RunStats.Str(d,"id");prices[id]=new[]{RunStats.Num(d,"p"),RunStats.Num(d,"c"),RunStats.Num(d,d.ContainsKey("r")?"r":"p")};repeatPrices|=d.ContainsKey("r");
        if(d.ContainsKey("e"))thinkLevels[id]=RunStats.Str(d,"e");
    }}
    catch(Exception){}
 }
 string PriceSlug(){
    var m=settings.Model;if(m.Length==0||settings.Provider=="openrouter")return m;
    var s=Catalog.Find(settings.Provider);if(s==null||s.Vendor==null||s.KeyEnv==null)return ""; // A plan has no price per task.
    if(s.Id=="anthropic")m=Regex.Replace(m,@"(\d)-(\d)$","$1.$2");
    if(s.Id=="deepseek"&&new[]{"deepseek-flash","deepseek-v4-flash","deepseek-v4-flash-vision-exp"}.Contains(m.ToLowerInvariant()))return "deepseek/deepseek-v4.1-flash-1214";
    return s.Vendor+"/"+m;
 }
 // ---- presets and prompt history
 void SetupHistory(){
    On("BtnPromptHistory","Prompt history",PromptMenu);On("BtnRunHistory","Run history",ShowRuns);On("BtnScoreboard","Scoreboard",ShowScores);
    On("BtnAddPreset","Save preset",AddPreset);On("BtnEditPresets","Edit presets",EditPresets);On("BtnSkills","Memory and skills",EditSkills);
    SetupRepeat();SetupTeach();DrawSkills();
    FillPresets();LastRun();
 }
 static bool Ctrl {get{return (Keyboard.Modifiers&ModifierKeys.Control)!=0;}}
 void Put(string s){if(active&&!editing){Line("SYS","Wait for the current run to finish first.","WARN");return;}task.Text=s;task.CaretIndex=s.Length;task.Focus();}
 void Again(string s){if(active){Line("SYS","A task is already running. Stop it first.","WARN");return;}if(voice)TextMode();Run(s);}
 void Pick(string s){if(Ctrl)Again(s);else Put(s);}
 MenuItem Item(string text,string tip,Action act){
    var i=new MenuItem{Style=(Style)main.FindResource("DarkMenuItemStyle"),Header=new TextBlock{Text=text,TextTrimming=TextTrimming.CharacterEllipsis,MaxWidth=580},ToolTip=tip,IsEnabled=act!=null};
    if(act!=null)i.Click+=(s,e)=>Safely("Menu",act);
    return i;
 }
 ContextMenu Menu(){return new ContextMenu{Style=(Style)main.FindResource("DarkContextMenuStyle")};}
 Separator Rule(){return new Separator{Style=(Style)main.FindResource("DarkMenuSeparatorStyle")};}
 void PromptMenu(){
    var m=Menu();
    if(saved.Prompts.Count==0)m.Items.Add(Item("No prompts yet",null,null));
    else{
        foreach(var p in saved.Prompts){var x=p;m.Items.Add(Item(Preview(x,96),x,()=>Pick(x)));}
        m.Items.Add(Rule());m.Items.Add(Item("Clear history",null,()=>{saved.Prompts.Clear();SaveState();Line("SYS","Prompt history cleared.");}));
    }
    m.PlacementTarget=Btn(main,"BtnPromptHistory");m.Placement=System.Windows.Controls.Primitives.PlacementMode.Bottom;m.IsOpen=true;
 }
 void FillPresets(){
    var panel=(Panel)main.FindName("PnlPresets");panel.Children.Clear();
    if(saved.Presets.Count==0){panel.Children.Add(Words("No presets yet. Type a prompt and click \"+ Save Prompt\".","#71717A",12,null,"0,5,0,0"));return;}
    foreach(var preset in saved.Presets){
        var p=preset;var chip=new Button{Style=(Style)main.FindResource("PresetChipStyle"),Content=p[0],ToolTip=p[1]+"\n\nClick: load into the prompt   \u2022   Ctrl+Click: run now   \u2022   Right-click: more"};
        chip.Click+=(s,e)=>Safely("Preset",()=>{Pick(p[1]);if(!Ctrl&&!active)Line("PRESET","Loaded preset '"+p[0]+"'. Press Enter to run it.");});
        var m=Menu();m.Items.Add(Item("Run now",null,()=>Again(p[1])));m.Items.Add(Item("Load into prompt",null,()=>Put(p[1])));m.Items.Add(Rule());
        m.Items.Add(Item("Remove preset",null,()=>{saved.Presets.Remove(p);FillPresets();SaveState();Line("PRESET","Removed preset '"+p[0]+"'.");}));
        chip.ContextMenu=m;panel.Children.Add(chip);
    }
 }
 void AddPreset(){
    var s=task.Text.Trim();
    if(s.Length==0){Line("PRESET","Type a prompt first, then click \"+ Save Prompt\".","WARN");return;}
    var same=saved.Presets.FirstOrDefault(p=>p[1]==s);if(same!=null){Line("PRESET","That prompt is already saved as '"+same[0]+"'.");return;}
    if(saved.Presets.Count>=State.MaxPresets){Line("PRESET","You already have "+State.MaxPresets+" presets (the maximum). Remove one first.","WARN");return;}
    saved.Presets.Add(new[]{PresetLabel(s),s});FillPresets();SaveState();Line("PRESET","Saved preset '"+PresetLabel(s)+"'. Use Edit Presets to rename or reorder it.","OK");
 }
 internal static string PresetText(IEnumerable<string[]> list){
    var b=new StringBuilder("# Label | Prompt      (write \\n for a line break inside a prompt)\r\n");
    foreach(var p in list)b.Append(p[0].Replace('|','/')).Append(" | ").Append(Regex.Replace(p[1].Replace("\\","\\\\"),@"\r?\n","\\n")).Append("\r\n");
    return b.ToString();
 }
 internal static List<string[]> ParsePresets(string text,out string error){
    var list=new List<string[]>();error=null;int no=0;
    foreach(var raw in text.Split('\n')){
        no++;var t=raw.Trim();if(t.Length==0||t[0]=='#')continue;
        int bar=t.IndexOf('|');var label=bar<0?"":t.Substring(0,bar).Trim();
        var p=Regex.Replace(t.Substring(bar+1).Trim(),@"\\(\\|n)",m=>m.Groups[1].Value=="n"?"\n":"\\").Trim();
        if(p.Length==0){error=error??"Line "+no+": the prompt is empty.";continue;}
        if(p.Length>State.MaxChars){error=error??"Line "+no+": the prompt is longer than "+State.MaxChars+" characters.";continue;}
        if(list.Count>=State.MaxPresets){error=error??"Only "+State.MaxPresets+" presets are allowed.";break;}
        if(label.Length==0)label=PresetLabel(p);if(label.Length>32)label=label.Substring(0,31)+"\u2026";
        list.Add(new[]{label,p});
    }
    return list;
 }
 void EditPresets(){
    var d=Dialog("Presets");var box=(TextBox)d.FindName("TxtPresetEditor");var note=(TextBlock)d.FindName("LblPresetStatus");box.Text=PresetText(saved.Presets);
    Btn(d,"BtnPresetDefaults").Click+=(s,e)=>{box.Text=PresetText(Catalog.Presets);note.Text="Default presets loaded. Click Save Presets to keep them.";};
    Btn(d,"BtnPresetSave").Click+=(s,e)=>{
        string error;var list=ParsePresets(box.Text,out error);if(error!=null){note.Text=error;return;}
        saved.Presets.Clear();saved.Presets.AddRange(list);FillPresets();SaveState();Line("PRESET","Saved "+list.Count+" preset(s).","OK");d.Close();
    };
    d.ContentRendered+=(s,e)=>box.Focus();Open(d);
 }
 // ---- run history, replay and scoreboard windows
 static string When(string at,string format){DateTime t;return DateTime.TryParse(at,CultureInfo.InvariantCulture,DateTimeStyles.RoundtripKind,out t)?t.ToString(format):"";}
 Border Bubble(string title,string body,string back,HorizontalAlignment side){
    var s=new StackPanel();s.Children.Add(Words(title,"#A1A1AA",11,"SemiBold","0,0,0,4"));s.Children.Add(Words(body,"#FAFAFA",13.5));
    return new Border{Background=Paint(back),CornerRadius=new CornerRadius(14),Padding=new Thickness(14,10,14,11),Margin=new Thickness(0,0,0,14),MaxWidth=560,HorizontalAlignment=side,Child=s};
 }
 void Detail(Panel to,RunEntry r){
    to.Children.Clear();
    if(r==null){to.Children.Add(Words("Select a run on the left.","#71717A"));return;}
    to.Children.Add(Words(When(r.At,"dddd MMM d, h:mm tt"),"#71717A",11.5,null,"0,0,0,8"));
    var facts=new List<string>();
    if(r.Model.Trim().Length>0)facts.Add("Model: "+r.Model);if(r.Voice)facts.Add("spoken task");
    if(r.Cost.HasValue)facts.Add("cost about $"+r.Cost.Value.ToString("0.0000",CultureInfo.InvariantCulture));if(r.Frames>0)facts.Add("replay: "+r.Frames+" frames");
    if(facts.Count>0)to.Children.Add(Words(string.Join("   |   ",facts.ToArray()),"#A1A1AA",11.5,null,"0,0,0,8"));
    to.Children.Add(Bubble("YOU ASKED",r.Prompt,"#2B2752",HorizontalAlignment.Right));
    var steps=r.Steps.Where(x=>x.Trim().Length>0).ToArray();
    to.Children.Add(Words("STEPS ("+steps.Length+")","#8B7CFF",11,"Bold","0,0,0,8"));
    if(steps.Length==0)to.Children.Add(Words("No step log was recorded for this run.","#71717A",13,null,"0,0,0,14"));
    for(int i=0;i<steps.Length;i++){
        var row=new DockPanel{Margin=new Thickness(0,0,0,i==steps.Length-1?14:6)};
        var dot=new System.Windows.Shapes.Ellipse{Width=8,Height=8,Margin=new Thickness(2,6,10,0),VerticalAlignment=VerticalAlignment.Top,Fill=Paint(steps[i].EndsWith("| missed")?"#F87171":steps[i].Contains("not checked")?"#FBBF24":"#34D399")};
        DockPanel.SetDock(dot,Dock.Left);row.Children.Add(dot);row.Children.Add(Words((i+1)+".  "+steps[i].Replace(" | ","   -   "),"#D4D4D8",12.5));to.Children.Add(row);
    }
    var body=r.Result+" in "+r.Duration+(r.Summary.Trim().Length>0?" | "+r.Summary:"")+(r.Last.Trim().Length>0?"\n\n"+r.Last:"");
    to.Children.Add(Bubble("DESKPILOT AI",body,r.Result=="Completed"?"#16261F":r.Result=="Stopped"||r.Result=="Needs you"||r.Result=="Ended"?"#2A2212":"#2A1616",HorizontalAlignment.Left));
 }
 void ClearRuns(){
    if(!Ask("Clear the run history and delete its replays?\n\nThis cannot be undone. Replays that DeskPilot did not finish itself are kept.",MessageBoxImage.Warning))return;
    var before=saved.Runs.ToArray();saved.Runs.Clear();
    if(!SaveState()){saved.Runs.AddRange(before);return;}
    CleanReplays();LastRun();DrawPast();Line("SYS","Run history cleared.");
 }
 void ShowRuns(){ShowRuns(0);}
 void ShowRuns(int pick){
    var d=Dialog("RunHistory");var list=(ListBox)d.FindName("LstRuns");var panel=(Panel)d.FindName("PnlRunDetail");var replay=Btn(d,"BtnRunReplay");var skill=Btn(d,"BtnRunSkill");
    Func<RunEntry> now=()=>{var i=list.SelectedItem as FrameworkElement;return i==null?null:(RunEntry)i.Tag;};
    Action fill=()=>{
        list.Items.Clear();
        foreach(var r in saved.Runs){
            var s=new StackPanel{Tag=r};s.Children.Add(Words(r.Result+"   "+r.Duration+"   "+When(r.At,"MMM d  h:mm tt"),Tone(r.Result),11,"SemiBold","0,0,0,3"));s.Children.Add(Words(Preview(r.Prompt),"#E4E4E7",12.5));list.Items.Add(s);
        }
        ((TextBlock)d.FindName("LblRunCount")).Text=saved.Runs.Count+" runs";
        if(list.Items.Count>0){list.SelectedIndex=Math.Min(pick,list.Items.Count-1);list.ScrollIntoView(list.SelectedItem);}else Detail(panel,null);
    };
    list.SelectionChanged+=(s,e)=>{var r=now();Detail(panel,r);skill.IsEnabled=CanSave(r);replay.IsEnabled=r!=null&&r.Replay.Length>0&&Directory.Exists(r.Replay);replay.ToolTip=replay.IsEnabled?r.Frames+" frames, about one a second":"No replay was saved for this run.";};
    replay.Click+=(s,e)=>Safely("Replay",()=>{var r=now();if(r!=null)ShowReplay(r.Replay,r.Prompt,d);});
    skill.Click+=(s,e)=>Safely("Save as skill",()=>{var r=now();if(r!=null)SaveRun(r,d);});
    Btn(d,"BtnRunScores").Click+=(s,e)=>Safely("Scoreboard",ShowScores);
    Btn(d,"BtnRunLoad").Click+=(s,e)=>{var r=now();if(r!=null){d.Close();Put(r.Prompt);}};
    Btn(d,"BtnRunAgain").Click+=(s,e)=>{var r=now();if(r!=null){d.Close();if(r.Prompt.StartsWith("(spoken task"))Line("SYS","That task was spoken, so there is no text to run again.","WARN");else Safely("Run again",()=>Again(r.Prompt));}};
    Btn(d,"BtnRunClear").Click+=(s,e)=>Safely("Clear history",()=>{ClearRuns();fill();});
    Btn(d,"BtnRunClose").Click+=(s,e)=>d.Close();
    fill();Open(d);
 }
 void ShowReplay(string folder,string title,Window owner){
    var frames=Directory.Exists(folder)?Directory.GetFiles(folder,"*.jpg"):new string[0];Array.Sort(frames,StringComparer.Ordinal);
    if(frames.Length==0){Box("This run has no replay (it was not recorded, or its replay was cleaned up).",MessageBoxButton.OK,MessageBoxImage.Information);return;}
    var d=Dialog("Replay");if(owner!=null&&owner.IsVisible)d.Owner=owner;
    var img=(Image)d.FindName("ImgReplay");var slide=(Slider)d.FindName("SldReplay");var play=Btn(d,"BtnReplayPlay");var speed=(ComboBox)d.FindName("CmbReplaySpeed");
    var head=(TextBlock)d.FindName("LblReplayTitle");head.Text=title;head.ToolTip=title;
    var timer=new DispatcherTimer{Interval=TimeSpan.FromMilliseconds(500)};
    Action<int> show=i=>{
        try{var b=new BitmapImage();b.BeginInit();b.CacheOption=BitmapCacheOption.OnLoad;b.UriSource=new Uri(frames[i]);b.EndInit();b.Freeze();img.Source=b;}catch(Exception){}
        ((TextBlock)d.FindName("LblReplayPos")).Text=(i+1)+" / "+frames.Length+"   ("+Clock(TimeSpan.FromSeconds(i))+")";
    };
    Action<bool> run=on=>{play.Content=on?"\u275A\u275A  Pause":"\u25B6  Play";timer.IsEnabled=on;};
    slide.Maximum=frames.Length-1;slide.ValueChanged+=(s,e)=>show((int)slide.Value);
    foreach(var n in new[]{"1x","2x","4x","8x"})speed.Items.Add(n);
    speed.SelectedIndex=1;speed.SelectionChanged+=(s,e)=>timer.Interval=TimeSpan.FromMilliseconds(1000>>speed.SelectedIndex);
    timer.Tick+=(s,e)=>{if(slide.Value>=slide.Maximum)run(false);else slide.Value++;};
    play.Click+=(s,e)=>{if(!timer.IsEnabled&&slide.Value>=slide.Maximum)slide.Value=0;run(!timer.IsEnabled);};
    Btn(d,"BtnReplayFolder").Click+=(s,e)=>Safely("Open folder",()=>Tool.Open("explorer.exe",Tool.Quote(folder)));
    Btn(d,"BtnReplayClose").Click+=(s,e)=>d.Close();d.Closed+=(s,e)=>timer.Stop();
    show(0);Open(d);
 }
 internal sealed class Score{public string Model;public int Runs,Done,Clicks,Landed,Secs,Priced,Steps,StepSecs;public double Cost;}
 internal static List<Score> Scores(IEnumerable<RunEntry> runs){
    const string old="Earlier runs (model not recorded)";var all=new Dictionary<string,Score>();
    foreach(var r in runs){
        var m=r.Model.Trim().Length==0?old:r.Model;Score s;if(!all.TryGetValue(m,out s))all[m]=s=new Score{Model=m};
        s.Runs++;if(r.Result=="Completed")s.Done++;s.Secs+=Seconds(r.Duration);if(r.Cost.HasValue){s.Cost+=r.Cost.Value;s.Priced++;}
        // A spoken task's time includes listening, so it says nothing about the model's speed.
        var n=Regex.Match(r.Summary,@"^(\d+) steps");if(!r.Voice&&n.Success&&n.Groups[1].Value!="0"){s.Steps+=int.Parse(n.Groups[1].Value);s.StepSecs+=Seconds(r.Duration);}
        if(r.Clicks.HasValue){s.Clicks+=r.Clicks.Value;s.Landed+=r.Landed??0;}
        else{var x=Regex.Match(r.Summary,@"(\d+)/(\d+) clicks landed");if(x.Success){s.Landed+=int.Parse(x.Groups[1].Value);s.Clicks+=int.Parse(x.Groups[2].Value);}}
    }
    return all.Values.OrderBy(s=>s.Model==old).ThenByDescending(s=>s.Clicks>0?(double)s.Landed/s.Clicks:-1).ThenByDescending(s=>s.Runs).ToList();
 }
 void ShowScores(){
    var d=Dialog("Scoreboard");var g=(Grid)d.FindName("GrdScores");Btn(d,"BtnScoreClose").Click+=(s,e)=>d.Close();
    ((TextBlock)d.FindName("LblScoreNote")).Text="How each model has done on this PC, from the last "+saved.Runs.Count+" runs in Run History. \"Clicks landed\" counts clicks the engine confirmed hit their target; it is the best sign of a model that can drive the desktop. \"Per step\" is the time from one step to the next in typed tasks: lower is faster. Best clicks first.";
    foreach(var w in new[]{0,55,80,135,75,80,85})g.ColumnDefinitions.Add(new ColumnDefinition{Width=w==0?new GridLength(1,GridUnitType.Star):new GridLength(w)});
    Action<string[],string,string> add=(cells,color,landed)=>{
        g.RowDefinitions.Add(new RowDefinition{Height=GridLength.Auto});
        for(int i=0;i<cells.Length;i++){var t=Words(cells[i],i==3&&landed!=null?landed:i==0&&landed!=null?"#F4F4F5":color,12.5,landed==null?"Bold":i==0||i==3?"SemiBold":null,"0,0,10,10");Grid.SetRow(t,g.RowDefinitions.Count-1);Grid.SetColumn(t,i);g.Children.Add(t);}
    };
    add(new[]{"MODEL","RUNS","FINISHED","CLICKS LANDED","PER STEP","AVG TIME","AVG COST"},"#8B7CFF",null);
    if(saved.Runs.Count==0)add(new[]{"No runs yet. Run a few tasks and come back."},"#71717A","#71717A");
    foreach(var s in Scores(saved.Runs)){
        int pct=s.Clicks>0?(int)Math.Round(100.0*s.Landed/s.Clicks):-1;
        add(new[]{s.Model,s.Runs.ToString(),s.Done+"/"+s.Runs,pct<0?"-":pct+"%  ("+s.Landed+"/"+s.Clicks+")",s.Steps==0?"-":((double)s.StepSecs/s.Steps).ToString("0.0",CultureInfo.InvariantCulture)+" s",Clock(TimeSpan.FromSeconds(s.Secs/s.Runs)),s.Priced==0?"-":"$"+(s.Cost/s.Priced).ToString("0.000",CultureInfo.InvariantCulture)},"#D4D4D8",pct<0?"#71717A":pct>=80?"#34D399":pct>=50?"#FBBF24":"#F87171");
    }
    Open(d);
 }
}
}
