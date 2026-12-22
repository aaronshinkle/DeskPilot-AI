// Fixture checks for everything moved from the v0.6.7 script in stage 5. Throwaway folder only; no key store is touched.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;
namespace DeskPilot {
internal sealed partial class Program {
 static void Need(bool ok,string what){if(!ok)throw new Exception("stage 5: "+what);}
 static void Refuses(Action act,string what){try{act();}catch(InvalidOperationException){return;}throw new Exception("stage 5 accepted: "+what);}
 void Press(Window w,string name){Btn(w,name).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));}
 static void Settle(){main_.Invoke(new Action(()=>{}),DispatcherPriority.ApplicationIdle);}
 static Dispatcher main_{get{return Dispatcher.CurrentDispatcher;}}
 void SpeechTest(){
    var c=(ComboBox)main.FindName("CmbSpeech");
    Need(c.Items.Count==3&&c.SelectedIndex==0&&speech=="small","speech choices");
    Need(((ComboBoxItem)c.Items[1]).IsEnabled==relay.HasLarge,"large needs its file");
    c.SelectedIndex=2;Need(speech=="online"&&(string)State.Load().Data["speech"]=="online"&&((TextBlock)main.FindName("LblFooterLeft")).Text.Contains("Online speech"),"online saved");
    Hear("Open Notepad");Need(output.Text.Contains("Heard: \"Open Notepad\""),"heard line");
    c.SelectedIndex=0;Need(speech=="small","back to small");
    Need(DeskPilotSpeech.SpeechHost.Once(" Drudge Report. Drudge Report. ")=="Drudge Report","said twice");
    Need(DeskPilotSpeech.SpeechHost.Once(" Open the calculator.  Open the calculator.  Open the calculator.  Open the cal ")=="Open the calculator","looped");
    Need(DeskPilotSpeech.SpeechHost.Once("Open the calculator. Open the calculator. Then close it.").Contains("close it"),"never loses words");
    foreach(var x in new[]{"Go to DrudgeReport.com","no no","open the report and report back"})Need(DeskPilotSpeech.SpeechHost.Once(x)==x,"said once: "+x);
    var clip=System.Text.Encoding.ASCII.GetBytes("--b\r\nrest"+new string('x',96000));
    var fit=System.Text.Encoding.ASCII.GetString(DeskPilotSpeech.SpeechHost.FitToClip(clip,"multipart/form-data; boundary=b"));
    Need(fit.StartsWith("--b\r\nContent-Disposition: form-data; name=\"audio_ctx\"\r\n\r\n256\r\n--b\r\n")&&fit.EndsWith("x")&&fit.Contains("--b\r\nrest"),"clip size");
    Need(DeskPilotSpeech.SpeechHost.FitToClip(clip,"text/plain")==clip,"unknown body unchanged");
 }
 void PaceTest(){
    Func<string,string> lv=j=>Levels((Dictionary<string,object>)new System.Web.Script.Serialization.JavaScriptSerializer().DeserializeObject(j));
    Need(lv("{\"reasoning\":{\"mandatory\":false,\"supported_efforts\":[\"max\",\"high\",\"low\",\"none\"]}}")=="none,low,high,max","levels");
    Need(lv("{\"reasoning\":{\"mandatory\":true,\"supported_efforts\":[\"high\",\"none\",\"medium\"]}}")=="medium,high","mandatory never off");
    Need(lv("{\"reasoning\":{\"mandatory\":true,\"supported_efforts\":null}}").StartsWith("minimal,low")&&lv("{\"reasoning\":{\"mandatory\":false}}")=="none"&&lv("{\"reasoning\":{\"mandatory\":true}}")==""&&lv("{\"id\":\"x\"}")=="","levels not listed");
    foreach(var x in new[]{"fastest|none,low,high|openrouter|none","balanced|none,low,high|openrouter|low","careful|none,low|openrouter|","fastest|medium,high|openrouter|medium","fastest||openrouter|","fastest|?|openrouter|low","balanced|none|openrouter|",
        "fastest|none,low|openai|low","fastest|?|openai|","turbo|none,low|openrouter|none","fastest|?|deepseek|none","balanced|?|deepseek|","turbo|?|ollama|none","fastest|low|anthropic|"}){
        var p=x.Split('|');Need(Effort(p[0],p[1]=="?"?null:p[1],p[2])==p[3],"effort "+x);
    }
    var c=Combo("CmbPace");Need(c.Items.Count==4&&c.SelectedIndex==0&&pace=="fastest","fastest is the default");
    c.SelectedIndex=3;Need(pace=="careful"&&State.Load().Get("pace","")=="careful","speed saved");c.SelectedIndex=0;
    // The list on disk is what a run uses.
    var path=Path.Combine(Path.GetDirectoryName(config),"model-prices.json");
    File.WriteAllText(path,"[{\"id\":\"a/b\",\"p\":1,\"c\":2,\"e\":\"none,low\"},{\"id\":\"old\",\"p\":1,\"c\":2}]");prices=null;
    var p1=Price("a/b");Need(p1!=null&&p1[1]==2&&thinkLevels["a/b"]=="none,low"&&!thinkLevels.ContainsKey("old"),"saved list");File.Delete(path);prices=null;
 }
 void ForwardTest(){
    main.WindowState=WindowState.Minimized;Settle();
    using(var show=System.Threading.EventWaitHandle.OpenExisting("Local\\DeskPilotFixture070Show"))show.Set();
    var until=DateTime.Now.AddSeconds(3);while(main.WindowState==WindowState.Minimized&&DateTime.Now<until){System.Threading.Thread.Sleep(20);Settle();}
    Need(main.WindowState!=WindowState.Minimized,"second start did not bring the window back");
 }
 void StageFive(){
    var dir=Path.GetDirectoryName(config);var theme=Theme.Light?"light-":"dark-";
    RunsTest();ConfigTest();StateTest(dir);PresetTest();StatsTest(dir);ReplayTest(dir);SmallTest();
    Settle();Shot(main,theme+"main");WindowsTest(dir,theme);CommandTest();
    SpeechTest();PaceTest();ForwardTest();
    Need(((TextBlock)main.FindName("LblVersion")).Text=="v"+File.ReadAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"..\\VERSION.txt")).Trim()+" preview","version badge");
    Need(CountPills()==1,"one pill at the end");
    var pillBox=(CheckBox)main.FindName("ChkShowHud");
    pillBox.IsChecked=false;ShowPill();Need(CountPills()==0,"pill hidden");pillBox.IsChecked=true;ShowPill();Need(CountPills()==1,"pill back");
    Console.WriteLine("PASS stage 5 history, settings, state, presets, costs, replays, scoreboard, windows, commands ("+(Theme.Light?"light":"dark")+")");
 }
 // The fixture runs above must have been recorded the way v0.6.7 did.
 void RunsTest(){
    var r=saved.Runs;Need(r.Count>=14&&r.Count<=16,"run count "+r.Count);
    Need(r.Any(x=>x.Prompt=="Test"&&x.Result=="Completed"&&x.Last.Contains("caf\u00e9")&&!x.Last.Contains("TASK_COMPLETE")),"completed run");
    Need(r.Any(x=>x.Prompt=="Stop test"&&x.Result=="Stopped"),"stopped run");Need(r.Any(x=>x.Voice),"voice run");
    Need(r[0].Model.Contains("fixture"),"model name "+r[0].Model);
    Need(output.Text.Contains("[WHY] Run ended (Completed)")&&output.Text.Contains("You stopped it (Stop button)"),"reasons");
    Need(saved.Prompts.Contains("Stop test")&&saved.Prompts.Count(p=>p=="Test")==1,"prompt history");
    Need(((TextBlock)main.FindName("LblRunHeading")).Text=="LAST RUN: COMPLETED","card");
    foreach(var q in QuickModels)Need(Btn(main,q[0])!=null&&Catalog.Models.Any(m=>m.Slug==q[1]),"quick model "+q[1]);
 }
 void ConfigTest(){
    var c=Config.Read(config);Need(c.Provider=="local"&&c.Model=="fixture"&&!c.Mismatch&&c.Error=="","read");
    Need(!c.Providers.Contains("whisper"),"speech service listed as an AI service");
    var before=File.ReadAllText(config);string backup;
    Config.SetModel(config,"local","other/model-1",false,out backup);
    Need(backup!=null&&File.ReadAllText(backup)==before,"backup");
    c=Config.Read(config);Need(c.Model=="other/model-1"&&c.ProviderModel=="other/model-1","model");
    Need(Config.SetModel(config,"local","other/model-1",false,out backup)==null&&backup==null,"no change");
    foreach(var keep in new[]{"takeover_on_input = \"hotkey_only\"","shell_confirm = \"never\"","uia_enabled = false","motion_trail = true"})Need(File.ReadAllText(config).Contains(keep),keep);
    var now=File.ReadAllText(config);
    Refuses(()=>Config.Update(config,ed=>new[]{ed.SetString("providers.local","api_key_env","X")},null,false,out backup),"key entry edit");
    Refuses(()=>Config.Update(config,ed=>new[]{ed.SetString("providers.local","model","z")},ed=>"no",false,out backup),"failed check");
    Need(File.ReadAllText(config)==now,"refused edits changed the file");
    for(int i=0;i<12;i++)Config.Backup(config);
    Need(Directory.GetFiles(Path.Combine(Path.GetDirectoryName(config),"backups")).Length==10,"backup limit");
    // Through the window itself.
    LoadConfig(false,false);Combo("CmbModel").Text="bad name";Press(main,"BtnApplyModel");Need(Config.Read(config).Model=="other/model-1","bad name applied");
    Combo("CmbModel").Text="fixture";Press(main,"BtnApplyModel");Need(Config.Read(config).Model=="fixture","apply");Need(saved.Models.Contains("fixture"),"custom model saved");
    Combo("CmbTimeout").Text="4";Settle();Need(!Btn(main,"BtnSaveQuickConfig").IsEnabled,"timeout 4");
    Combo("CmbTimeout").Text="120";Settle();Need(Btn(main,"BtnSaveQuickConfig").IsEnabled,"timeout 120");
    asked.Clear();Press(main,"BtnSaveQuickConfig");Need(asked.Count==1&&Config.Read(config).Timeout==120,"save timeout "+asked.Count);
    var end=File.ReadAllText(config);Need(end.IndexOf("model_timeout_secs")>end.IndexOf("[control]")&&end.IndexOf("model_timeout_secs")<end.IndexOf("[ui]"),"timeout section");
    foreach(var id in new[]{"openrouter","deepseek","openai"}){
        var s=new Service{Id=id,Vendor=id=="openrouter"?null:id};
        foreach(var slug in new[]{"plain","deepseek/custom","openai/custom"})Need(Fits(slug,s)==(id=="openrouter"?slug.Contains("/"):slug=="plain"||slug.StartsWith(id+"/")),"model filter");
    }
    Need(Catalog.Models.Length>=20&&Catalog.Services.Length==7&&Catalog.Models.All(m=>Slug(m.Slug)),"catalog");
 }
 void CoverTest(){
    foreach(var n in new[]{"KeePassXC","1Password","Proton Pass"})Need(Private.Is(n),n);foreach(var n in new[]{"chrome","notepad","DeskPilotAI"})Need(!Private.Is(n),n);
    // Our own window stands in for a password manager.
    var h=new System.Windows.Interop.WindowInteropHelper(main).Handle;var at=main.PointToScreen(new Point(main.ActualWidth/2,main.ActualHeight/2));int x=(int)at.X-2000,y=(int)at.Y-2000;
    using(var b=new System.Drawing.Bitmap(4000,4000))using(var g=System.Drawing.Graphics.FromImage(b)){
        g.Clear(System.Drawing.Color.White);Private.Cover(g,x,y,id=>false);Need(b.GetPixel(2000,2000).R==255,"covered without reason");
        Private.Cover(g,x,y,id=>id==(uint)System.Diagnostics.Process.GetCurrentProcess().Id);int dark=0;for(int i=0;i<4000;i+=20)for(int j=0;j<4000;j+=20)if(b.GetPixel(i,j).R!=255)dark++;
        Need(dark>0&&dark<40000,"private window not covered: "+dark);
    }
 }
 void StateTest(string dir){
    saved.Data["fromOlder"]="kept";saved.Data["tutorialSeen"]=true;Need(SaveState(),"save");
    var s=State.Load();Need(s.Runs.Count==saved.Runs.Count&&s.Runs[0].Last==saved.Runs[0].Last&&s.Prompts.SequenceEqual(saved.Prompts)&&s.Presets.Count==saved.Presets.Count&&s.Get("tutorialSeen",false)&&s.Get("fromOlder","")=="kept","round trip");
    Need(s.Get("runMode","")=="text"&&s.Get("theme","")==(Theme.Light?"light":"dark"),"modes");
    var own=State.Own;
    try{
        State.Own=Path.Combine(dir,"old.json");
        File.WriteAllText(State.Own,"{\"theme\":\"light\",\"promptHistory\":[\"a\",\"a\",\"b\",\"\"],\"customModels\":[\"x/y\",\"bad name\"],\"presets\":[{\"label\":\"L\",\"prompt\":\"P\"}],\"runHistory\":[{\"prompt\":\"p\",\"result\":\"Completed\",\"duration\":\"1:05\",\"summary\":\"3 steps, 1/2 clicks landed\",\"clicks\":null,\"cost\":0.25,\"steps\":[\"s\"]}]}");
        s=State.Load();Need(s.Prompts.Count==2&&s.Models.Count==1&&s.Presets.Count==1&&s.Runs.Count==1&&s.Runs[0].Cost==0.25&&s.Runs[0].Clicks==null,"old file");
        var score=Scores(s.Runs)[0];Need(score.Landed==1&&score.Clicks==2&&score.Secs==65&&score.Done==1&&score.Steps==3&&score.StepSecs==65,"scoreboard from old summary");CoverTest();
        File.WriteAllText(State.Own,"{broken");s=State.Load();Need(s.Note.Length>0&&!File.Exists(State.Own)&&Directory.GetFiles(dir,"old.json.corrupt-*").Length==1&&s.Presets.Count==4,"broken file");
        // In use by another program at start: wait a little, then leave it alone instead of saving over it.
        State.Own=Path.Combine(dir,"busy.json");const string old="{\"promptHistory\":[\"keep me\"]}";File.WriteAllText(State.Own,old);
        var held=new FileStream(State.Own,FileMode.Open,FileAccess.Read,FileShare.None);
        s=State.Load();held.Dispose();bool refused=false;try{s.Save();}catch(IOException){refused=true;}
        Need(refused&&s.Note.Contains("safe")&&File.ReadAllText(State.Own)==old,"busy file overwritten");
        held=new FileStream(State.Own,FileMode.Open,FileAccess.Read,FileShare.None);var free=held;System.Threading.ThreadPool.QueueUserWorkItem(x=>{System.Threading.Thread.Sleep(300);free.Dispose();});
        s=State.Load();Need(s.Prompts.Count==1&&s.Note.Length==0,"briefly busy file");
        // A failed save must not lose the history.
        State.Own=Path.Combine(config,"x.json");int n=saved.Runs.Count;ClearRuns();Need(saved.Runs.Count==n,"history lost after failed save");
    }finally{State.Own=own;}
 }
 void PresetTest(){
    string error;var list=new List<string[]>{new[]{"A","one\ntwo \\n | x"},new[]{"B","plain"}};
    var back=ParsePresets(PresetText(list),out error);Need(error==null&&back.Count==2&&back[0][1]==list[0][1]&&back[1][0]=="B","preset text");
    ParsePresets("A | ",out error);Need(error!=null,"empty preset");
    task.Text="A brand new prompt to keep here";int n=saved.Presets.Count;Press(main,"BtnAddPreset");Press(main,"BtnAddPreset");Need(saved.Presets.Count==n+1&&saved.Presets[n][0]=="A brand new prompt","add preset");
    var panel=(Panel)main.FindName("PnlPresets");Need(panel.Children.Count==n+1,"chips");
    ((Button)panel.Children[0]).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));Need(task.Text==saved.Presets[0][1],"load preset");task.Clear();
 }
 void LessonTest(){
    Need(Lesson.Named(65,false,false,false,false)==""&&Lesson.Named(65,false,false,true,false)==""&&Lesson.Named(81,true,true,false,false)==""&&Lesson.Named(0x32,false,false,true,false)=="","typed keys stay unknown");
    Need(Lesson.Named(83,true,false,false,false)=="Ctrl+S"&&Lesson.Named(13,false,false,false,false)=="Enter"&&Lesson.Named(9,false,true,false,false)=="Alt+Tab"&&Lesson.Named(82,false,false,false,true)=="Windows+R"&&Lesson.Named(17,true,false,false,false)==null&&Lesson.Named(0x74,false,false,false,false)=="F5","shortcuts");
    var p=new byte[]{1};Func<LessonEvent.Kind,string,int,long,LessonEvent> ev=(k,b,x,ms)=>new LessonEvent{What=k,Button=b,Key=b,X=x,Ms=ms,Window="W",Picture=k==LessonEvent.Kind.Down?p:null};
    var s=Lesson.Steps(new List<LessonEvent>{ev(LessonEvent.Kind.Down,"left",10,0),ev(LessonEvent.Kind.Up,"left",10,50),ev(LessonEvent.Kind.Down,"left",11,200),ev(LessonEvent.Kind.Up,"left",11,250),
        ev(LessonEvent.Kind.Wheel,"down",0,900),ev(LessonEvent.Kind.Wheel,"down",0,950),ev(LessonEvent.Kind.Down,"left",10,2000),ev(LessonEvent.Kind.Up,"left",110,2500),ev(LessonEvent.Kind.Typed,"",0,3000),ev(LessonEvent.Kind.Typed,"",0,5000),
        ev(LessonEvent.Kind.Key,"Tab",0,6000),ev(LessonEvent.Kind.Key,"Tab",0,6100),ev(LessonEvent.Kind.Key,"Tab",0,6200),new LessonEvent{What=LessonEvent.Kind.Up,Button="end",Picture=p}});
    Need(s.Count==6&&s[0].Text.StartsWith("Double-clicked")&&s[0].Text.Contains("window \"W\"")&&s[1].Text=="Scrolled down"&&s[2].Text.Contains("dragged 100 pixels right")&&s[3].Text.StartsWith("Typed")&&s[4].Text=="Pressed Tab more than once"&&s[5].Picture!=null,"steps "+string.Join(" / ",s.Select(x=>x.Text)));
    Need(Lesson.Steps(new List<LessonEvent>{new LessonEvent{What=LessonEvent.Kind.Up,Button="end",Picture=p}}).Count==0,"empty lesson");
    var many=Enumerable.Range(0,50).Select(i=>new LessonStep{Picture=p}).ToList();var keep=Lesson.Keep(many,20);Need(keep.Count==20&&keep.Contains(0)&&keep.Contains(49)&&Lesson.Keep(s,20).Count==3,"pictures kept");
    var r=Lesson.Read("```\n**NAME:** \"Pay bills\"\n**STEPS:**\nGoal: x\n1. A\n```");Need(r[0]=="Pay bills"&&r[1]=="Goal: x\n1. A","answer "+r[0]+"|"+r[1]);
    r=Lesson.Read("1. Just steps");Need(r[0]=="New skill"&&r[1]=="1. Just steps","loose answer");
 }
 void SkillTest(){
    Need(Notes("","".Length==0?new string[0][]:null)=="","no notes");
    var n=Notes("Use Chrome.",new[]{new[]{"setup","Open Mail"}});Need(n.Contains("Use Chrome.")&&n.Contains("Skill \"setup\": Open Mail"),"notes");
    var some=new[]{new[]{"Monthly report","A","excel"},new[]{"Tidy","B",""},new[]{"Post","C","chrome, edge"},new[]{"Old","D"}};
    foreach(var x in new[]{"Book1 (EXCEL)|go|ABD","Inbox (msedge)|go|BCD","Notes (notepad)|go|BD","Notes (notepad)|do the mothly reprot|ABD","Notes (notepad)|write a letter|BD","Notes (notepad)|open Chrome|BCD","|go|ABCD"}){
        var p=x.Split('|');var got=string.Concat(Fitting(some,p[0],p[1]).Select(k=>k[1]));Need(got==p[2],"fitting "+x+" got "+got);
    }
    Need(Notes("",some).Contains("Skill \"Post\" (only in chrome, edge): C"),"app note");
    foreach(var x in new[]{"again","Do that again.","repeat it","Repeat"})Need(SameAgain.IsMatch(x),"again "+x);foreach(var x in new[]{"repeat after me","again and again","try again"})Need(!SameAgain.IsMatch(x),"not again "+x);
    foreach(var x in new[]{"password: hunter2","my pin is 1234","key sk-abcdefghijklmnop1234","a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6"})Need(Secretive(x),"secret "+x);
    foreach(var x in new[]{"Open https://x.y/a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6","Never type my password","Press the pin button, then save"})Need(!Secretive(x),"not a secret "+x);
    foreach(var x in new[]{"1","once","Once",""})Need(Times(x)==1,"once "+x);
    Need(Times("5 times")==5&&Times("12")==12&&Times("1000")==1000&&Times("until I stop it")==Endless,"times");foreach(var x in new[]{"0","1001","-3","a","5.5"})Need(Times(x)==0,"bad times "+x);
    Need(RepeatEnd("completed",false,true,"x",0,2,5)==null&&RepeatEnd("failed",false,true,"",2,2,Endless)==null&&RepeatEnd("failed",false,true,"",3,3,Endless)!=null&&RepeatEnd("needs_input",false,true,"",0,1,5)!=null&&RepeatEnd("completed",false,true,"All done NOTHING_LEFT",0,1,5)!=null&&RepeatEnd("completed",false,false,"",0,1,5)!=null&&RepeatEnd("completed",false,true,"",0,5,5)!=null,"repeat end");
    opened=null;EditSkills();var rules=(TextBox)opened.FindName("TxtRules");var note=(TextBlock)opened.FindName("LblSkillStatus");var list=(Panel)opened.FindName("PnlSkills");
    rules.Text="password: abc";Press(opened,"BtnSkillSave");Need(note.Text.Contains("password")&&opened.IsVisible,"secret saved");
    rules.Text="Use Chrome for websites.\nAlways save as PDF.";Press(opened,"BtnSkillAdd");Settle();Need(list.Children.Count==1,"skill card");
    var boxes=new List<TextBox>();Action<DependencyObject> walk=null;walk=o=>{if(o is TextBox)boxes.Add((TextBox)o);for(int i=0;i<System.Windows.Media.VisualTreeHelper.GetChildrenCount(o);i++)walk(System.Windows.Media.VisualTreeHelper.GetChild(o,i));};walk(list);
    boxes[0].Text="Morning setup";Press(opened,"BtnSkillSave");Need(note.Text.Contains("no steps"),"skill without steps");
    boxes[1].Text="Open Mail, then the calendar.";boxes[2].Text=" outlook ";Press(opened,"BtnSkillSave");Need(!opened.IsVisible&&saved.Skills.Count==1,"skill saved");
    var s=State.Load();Need(s.Skills.Count==1&&s.Skills[0][0]=="Morning setup"&&s.Skills[0][2]=="outlook"&&s.Rules.Contains("PDF"),"skill round trip");
 }
 void StatsTest(string dir){
    var t=Path.Combine(dir,"tele");Directory.CreateDirectory(t);var from=DateTime.Now;long ms=new DateTimeOffset(from).ToUnixTimeMilliseconds();var usage=Path.Combine(t,"usage-t.jsonl");var log=Path.Combine(t,"history-t.jsonl");
    Func<string,long,string> row=(id,at)=>"{\"session_id\":\""+id+"\",\"timestamp_ms\":"+at+",\"micro_usd\":10000}\n";
    File.WriteAllText(usage,row("a",ms-1000)+row("a",ms+1000)+row("a",ms+5000));var to=from.AddSeconds(2);
    Need(RunStats.Cost(t,from,to,null)==0.01,"cost window");
    File.AppendAllText(usage,row("b",ms));Need(RunStats.Cost(t,from,to,null)==null,"overlap");Need(RunStats.Cost(t,from,to,null,"a")==0.01,"own session");
    File.WriteAllText(usage,"{\"session_id\":\"a\",\"timestamp_ms\":"+ms+",\"input_tokens\":10,\"output_tokens\":20}\n");
    Need(RunStats.Cost(t,from,to,new[]{0.0001,0.0002})==0.005&&RunStats.Cost(t,from,to,null)==null,"token price");
    Func<string,string> steps=id=>"{\"timestamp_ms\":"+ms+",\"session_id\":\""+id+"\",\"steps\":[{\"action\":\"click\",\"disposition\":\"verified\",\"descriptor\":{\"point\":[0.1,0.5]}},{\"action\":\"text\",\"disposition\":\"executed\",\"descriptor\":\"private words\"},{\"action\":\"click\",\"disposition\":\"failed\",\"descriptor\":\"private words\"}]}\nnot json\n";
    File.WriteAllText(log,steps("a"));var s=RunStats.Read(t,from,to);
    Need(s.Session=="a"&&s.Steps==3&&s.Clicks==2&&s.Landed==1&&s.Keys==1&&s.Failed==1&&s.NamedMissed==1&&!string.Join("",s.Lines).Contains("private"),"step log");
    File.AppendAllText(log,steps("b"));Need(RunStats.Read(t,from,to)==null,"two sessions");
 }
 void ReplayTest(string dir){
    Need(Replays.StartsWith(dir),"replay folder "+Replays);Directory.CreateDirectory(Path.Combine(Replays,"unrelated"));
    Func<bool,string> make=done=>{
        var f=Path.Combine(Replays,DateTime.Now.ToString("yyyyMMdd-HHmmss-fffffff")+"-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(f);
        var frame=new System.Windows.Media.Imaging.JpegBitmapEncoder();frame.Frames.Add(System.Windows.Media.Imaging.BitmapFrame.Create(System.Windows.Media.Imaging.BitmapSource.Create(64,36,96,96,System.Windows.Media.PixelFormats.Gray8,null,new byte[64*36],64)));
        using(var o=File.Create(Path.Combine(f,"00001.jpg")))frame.Save(o);
        if(done)FinishReplay(f);return f;
    };
    var old=make(true);var kept=make(true);var extra=make(true);File.WriteAllText(Path.Combine(extra,"keep.txt"),"x");var open=make(false);
    saved.Runs[0].Replay=kept;saved.Runs[0].Frames=1;CleanReplays();
    Need(!Directory.Exists(old),"old replay kept");foreach(var f in new[]{kept,extra,open,Path.Combine(Replays,"unrelated")})Need(Directory.Exists(f),"deleted "+f);
    var gap=make(false);File.Copy(Path.Combine(gap,"00001.jpg"),Path.Combine(gap,"00003.jpg"));Need(Frames(gap)==null,"gap");
 }
 void SmallTest(){
    Need(Tool.Join(new[]{"a b","c\"d","e\\","f g\\",""})=="\"a b\" \"c\\\"d\" e\\ \"f g\\\\\" \"\"","quoting "+Tool.Join(new[]{"a b","c\"d","e\\","f g\\",""}));
    string[] bad,iffy;string detail;
    Need(Judge(new ToolResult{Code=0,Out="0 errors\nall good"},out bad,out iffy)=="OK"&&Judge(new ToolResult{Code=0,Out="x: not found"},out bad,out iffy)=="CHECK"&&Judge(new ToolResult{Code=0,Out="WARN y"},out bad,out iffy)=="WARNINGS"&&Judge(new ToolResult{Code=3},out bad,out iffy)=="ISSUES"&&Judge(new ToolResult{TimedOut=true},out bad,out iffy)=="TIMEOUT","health words");
    Need(Judge(new ToolResult{Code=0,Out="[missing] http://127.0.0.1:18767 TCP connection failed"},out bad,out iffy)=="OK","speech port");
    Need(RecordState(new ToolResult{Code=1,Out="{\"error\":\"unavailable\"}"},false,out detail)=="IDLE"&&RecordState(new ToolResult{Code=1,Out="{\"error\":\"unavailable\"}"},true,out detail)=="UNKNOWN"&&RecordState(new ToolResult{Code=0,Out="{\"recording\":true,\"elapsed\":65}"},true,out detail)=="RECORDING"&&detail=="1:05"&&RecordState(new ToolResult{Code=0,Out="{\"recording\":false}"},true,out detail)=="IDLE"&&RecordState(new ToolResult{Code=1,Err="boom"},false,out detail)=="UNKNOWN","recording words");
    Need(Clock(TimeSpan.FromSeconds(3725))=="1:02:05"&&Seconds("1:02:05")==3725&&Size(1536)=="2 KB","clock and size");
    Need(Emergency.ExtraKey==27,"default stop key");
    var emoji=char.ConvertFromUtf32(0x1F600);const string rest=" The rest is in the console.";
    Same(Spoken(new string('x',399)+emoji,"completed",false),new string('x',399)+rest);Same(Spoken(new string('x',150)+". "+new string('y',300),"completed",false),new string('x',150)+"."+rest);
    // Only the pill may be borderless.
    foreach(var n in new[]{"Main","Pill","ApiKey","ApiKeys","Presets","Replay","RunHistory","Scoreboard","Skills","Tour"})Need(Resource(n).Contains("WindowStyle=\"None\"")==(n=="Pill"),"title bar "+n);
 }
 void TourTest(string theme){
    // Every page names controls that exist, fits its columns and can be opened.
    foreach(var p in TourText.Pages){
        Need(p.Where.Length==0||main.FindName(p.Where) is FrameworkElement,"tour points at "+p.Where);Need(p.Press.Length==0||Btn(main,p.Press)!=null&&p.Label.Length>0,"tour presses "+p.Press);
        foreach(var line in p.Text.Split('\n')){var s=line.TrimEnd();Need(s.All(c=>c<128)&&(s.Split(new[]{"**"},StringSplitOptions.None).Length%2==1)&&(!s.StartsWith("|")||s.Trim('|').Split('|').Length==2)&&(!s.StartsWith("@")||s.Split('|').Length==(s[1]=='>'?2:3)),"tour line: "+s);}
    }
    saved.Data.Remove("tourPage");saved.Data.Remove("tourRead");opened=null;Tour();var list=(ListBox)opened.FindName("LstTour");int n=TourText.Pages.Length;
    for(int i=0;i<n;i++){
        var p=TourText.Pages[i];Need(((TextBlock)opened.FindName("LblTourTitle")).Text==p.Title&&((ListBoxItem)list.SelectedItem).Tag.Equals(i),"tour page "+p.Title);Settle();Shot(opened,theme+"tour-"+(i+1).ToString("00"));
        if(p.Where.Length>0){Press(opened,"BtnTourWhere");Need(ring!=null&&ring.AdornedElement==main.FindName(p.Where),"no pointer at "+p.Where);if(i==9){Settle();Shot(main,theme+"tour-ring");}}
        if(i==1){var w=opened;opened=null;Press(w,"BtnTourPress");Need(opened!=null&&opened!=w,"tour opens keys");opened.Close();opened=w;}
        if(i<n-1)Press(opened,"BtnTourNext");
    }
    DropRing();Press(opened,"BtnTourNext");Need(!opened.IsVisible&&saved.Get("tourPage","")=="0","tour finish");
    // It remembers the page and what was read, and an example goes to the box without starting.
    Tour();Need(saved.Get("tourRead","").Split('|').Length==n,"tour read");((ListBox)opened.FindName("LstTour")).SelectedIndex=3;var use=Descendants(opened).OfType<Button>().First(b=>"Use".Equals(b.Content));
    use.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));Need(!opened.IsVisible&&!active&&task.Text.StartsWith("Take a screenshot")&&State.Load().Get("tourPage","")=="2","tour example "+task.Text);task.Clear();
    Tour();bool seen=saved.Get("tutorialSeen",false);Press(opened,"BtnTourStartup");Need(saved.Get("tutorialSeen",false)!=seen,"startup choice");if(opened.IsVisible)Press(opened,"BtnTourStartup");saved.Data["tutorialSeen"]=seen;if(opened.IsVisible)opened.Close();
 }
 static IEnumerable<DependencyObject> Descendants(DependencyObject o){foreach(var c in LogicalTreeHelper.GetChildren(o).OfType<DependencyObject>()){yield return c;foreach(var x in Descendants(c))yield return x;}}
 void WindowsTest(string dir,string theme){

    Action<string,Action> see=(name,act)=>{opened=null;act();Need(opened!=null,name+" did not open");Settle();Shot(opened,theme+name);opened.Close();};
    see("tour",Tour);see("scoreboard",ShowScores);see("presets",EditPresets);SkillTest();LessonTest();see("skills",EditSkills);see("history",ShowRuns);see("replay",()=>ShowReplay(saved.Runs[0].Replay,"Test",null));
    see("key",()=>ShowKey(null,true));see("keys",ShowKeys);
    TourTest(theme);
    opened=null;EditPresets();((TextBox)opened.FindName("TxtPresetEditor")).Text="One | first\nTwo | second";Press(opened,"BtnPresetSave");Need(saved.Presets.Count==2&&!opened.IsVisible,"preset editor");
    opened=null;ShowKey(null,true);((PasswordBox)opened.FindName("PwdApiKey")).Password="short";Press(opened,"BtnApiKeySave");Need(((TextBlock)opened.FindName("LblApiKeyStatus")).Text.Length>0&&opened.IsVisible,"short key");opened.Close();
 }
 // Read-only commands, run by a hidden copy of this same program.
 void CommandTest(){
    var r=Tool.Run(20000,null,"--version");Need(r.Ok&&r.Out.Contains("0."),"version "+r.Code+r.All+r.Error);
    r=Tool.Run(20000,null,"usage","--config",config);Need(r.Code>=0&&!r.TimedOut,"usage");
    string detail;r=Tool.Run(20000,null,"record","status","--json");Need(RecordState(r,false,out detail)=="IDLE","record status "+r.Code+r.All);
    r=Tool.Run(20000,null,"no-such-command");Need(!r.Ok&&r.Err.Length>0,"unknown command");
    r=Tool.Run(1,null,"--version");Need(r.TimedOut,"time limit");
 }
}
}
