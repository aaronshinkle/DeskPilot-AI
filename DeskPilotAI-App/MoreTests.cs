// Fixture checks for everything moved from the v0.6.7 script in stage 5. Throwaway folder only; no key store is touched.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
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
    Need(c.Items.Count==4&&c.SelectedIndex==1&&speech=="small","speech choices");
    Need(string.Join(",",c.Items.Cast<ComboBoxItem>().Select(x=>(string)x.Content).ToArray())=="Speech: Parakeet,Speech: Whisper Small,Speech: Whisper Large,Speech: Online (OpenRouter)","speech names");
    Need(((ComboBoxItem)c.Items[0]).IsEnabled==relay.HasParakeet,"Parakeet needs its file");
    var wav=new byte[60+44+8];System.Text.Encoding.ASCII.GetBytes("RIFF").CopyTo(wav,60);System.Text.Encoding.ASCII.GetBytes("data").CopyTo(wav,96);BitConverter.GetBytes(4).CopyTo(wav,100);BitConverter.GetBytes((short)-1000).CopyTo(wav,104);BitConverter.GetBytes((short)4000).CopyTo(wav,106);wav[108]=9;
    DeskPilotSpeech.SpeechHost.Louder(wav);Need(BitConverter.ToInt16(wav,104)==-5500&&BitConverter.ToInt16(wav,106)==22000&&wav[108]==9,"quiet sound made louder");
    Need(DeskPilotSpeech.SpeechHost.IsNoise("Mm-hmm.")&&!DeskPilotSpeech.SpeechHost.IsNoise("Yeah."),"noise words");
    Need(((ComboBoxItem)c.Items[2]).IsEnabled==relay.HasLarge,"large needs its file");
    c.SelectedIndex=3;Need(speech=="online"&&(string)State.Load().Data["speech"]=="online"&&((TextBlock)main.FindName("LblFooterLeft")).Text.Contains("Online speech"),"online saved");
    Hear("Open Notepad");Need(output.Text.Contains("Heard: \"Open Notepad\""),"heard line");
    var rows=((StackPanel)main.FindName("PnlActivity")).Children;int count=rows.Count;
    PassedOver("Not acted on, as it was not a clear instruction: \"Open Notepad\"");Need(rows.Count==count&&((TextBlock)((Grid)rows[count-1]).Children[2]).Text.StartsWith("Ignored: \"Open Notepad\"")&&heard==null,"ignored words are shown");
    PassedOver("Something else");Need(rows.Count==count,"only ignored words");
    c.SelectedIndex=1;Need(speech=="small","back to small");
    Need(DeskPilotSpeech.SpeechHost.Once(" Drudge Report. Drudge Report. ")=="Drudge Report","said twice");
    Need(DeskPilotSpeech.SpeechHost.Once(" Open the calculator.  Open the calculator.  Open the calculator.  Open the cal ")=="Open the calculator","looped");
    Need(DeskPilotSpeech.SpeechHost.Once("Open the calculator. Open the calculator. Then close it.").Contains("close it"),"never loses words");
    var known=Names.Split("Drudge Report, Nauvoo\nBrigham Young; Albuquerque, Joseph Smith");
    Need(known.Length==5&&Names.Fix("Fredge Report and the City of Naboo.",known)=="Drudge Report and the City of Nauvoo."&&Names.Fix("weather in albacurkey",known)=="weather in Albuquerque","names put in");
    foreach(var x in new[]{"Open DrudgeReport.com","Open the credit report.","Joseph is with the smith.","Open the weather report.","Never mind."})Need(Names.Fix(x,known)==x,"no name in: "+x);
    Kind page=Kind.Ordinary,top=Kind.OnTop,desk=Kind.Desktop;
    Need(WorkedIn(new[]{top,page,page,desk})==1&&WorkedIn(new[]{page,top,desk})==0&&WorkedIn(new[]{top,top,desk})==0&&WorkedIn(new[]{desk})==0&&WorkedIn(new Kind[0])==-1,"which window the task starts in");
    var t0=new DateTime(2026,1,1);Need(Clear(true,t0,t0,true)&&!Clear(false,t0,t0,true)&&!Clear(true,t0.AddMilliseconds(1),t0,true)&&!Clear(true,t0,t0,false),"when the first picture may be taken");
    int closed=0;manual=true;RecorderDone(()=>closed++);Need(closed==0,"a new recording lost its recorder");manual=false;RecorderDone(()=>closed++);Need(closed==1,"recorder stays open");
    var behind=Behind();Need(behind!=IntPtr.Zero&&IsWindowVisible(behind)&&!Ours(behind),"window behind DeskPilot");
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
    var st=Combo("CmbStronger");Need(st.Items.Count==StrongerModels.Length+1&&st.SelectedIndex==0&&stronger=="","no stronger model at first, "+st.Items.Count);
    st.SelectedIndex=1;Need(stronger.Contains("/")&&State.Load().Get("strongerModel","")==stronger,"stronger model saved");st.SelectedIndex=0;Need(stronger==""&&(State.Load().Data["strongerModel"] as string)=="","stronger model off");
    foreach(var x in new[]{"a/big|openrouter|b/small|a/big","a/big|openrouter|a/big|","|openrouter|b/small|","openai/big|openai|gpt-small|big","openai/big|openai|big|","google/big|openai|gpt-small|","anthropic/big|anthropic|small|"}){var p=x.Split('|');Need(StrongerFor(p[0],p[1],p[2])==p[3],"stronger "+x);}
    // The list on disk is what a run uses.
    var path=Path.Combine(Path.GetDirectoryName(config),"model-prices.json");
    File.WriteAllText(path,"[{\"id\":\"a/b\",\"p\":1,\"c\":2,\"e\":\"none,low\"},{\"id\":\"old\",\"p\":1,\"c\":2}]");prices=null;
    var p1=Price("a/b");Need(p1!=null&&p1[1]==2&&thinkLevels["a/b"]=="none,low"&&!thinkLevels.ContainsKey("old")&&p1[2]==1&&!repeatPrices,"saved list");File.WriteAllText(path,"[{\"id\":\"a/b\",\"p\":1,\"c\":2,\"r\":0.1,\"e\":\"none\"}]");prices=null;Need(Price("a/b")[2]==0.1&&repeatPrices,"repeat price");
    // New models: only those that see pictures and use tools, newest first, none twice, and never chosen by themselves.
    var now=(long)(DateTime.UtcNow-new DateTime(1970,1,1)).TotalSeconds;
    Func<string,string,string,double> fresh=(id,sees,takes)=>Fresh((Dictionary<string,object>)new System.Web.Script.Serialization.JavaScriptSerializer().DeserializeObject("{\"id\":\""+id+"\",\"created\":"+now+",\"architecture\":{\"input_modalities\":["+sees+"]},\"supported_parameters\":["+takes+"]}"));
    Need(fresh("a/new","\"text\",\"image\"","\"tools\"")==now&&fresh("a/new","\"text\"","\"tools\"")==0&&fresh("a/new","\"image\"","\"seed\"")==0&&fresh("a/new:batch","\"image\"","\"tools\"")==0&&fresh("~a/latest","\"image\"","\"tools\"")==0&&Fresh(new Dictionary<string,object>{{"id","a/b"}})==0,"which models are new");
    var known=Catalog.Models[0].Slug;var chosen=Combo("CmbModel").Text;var service0=Combo("CmbProvider").SelectedItem;
    File.WriteAllText(path,"[{\"id\":\"a/older\",\"p\":0.000001,\"c\":0.000002,\"n\":"+(now-86400*9)+"},{\"id\":\"a/newest\",\"p\":0.0000003,\"c\":0.0000012,\"n\":"+(now-86400)+"},{\"id\":\"a/ancient\",\"p\":1,\"c\":2,\"n\":"+(now-86400*90)+"},{\"id\":\"a/blind\",\"p\":1,\"c\":2,\"n\":0},{\"id\":\""+known+"\",\"p\":1,\"c\":2,\"n\":"+now+"}]");newModels=null;
    var fresher=New();Need(fresher.Count==2&&fresher[0].Slug=="a/newest"&&fresher[1].Slug=="a/older"&&fresher[0].Note.Contains("$0.30/$1.20"),"new models "+string.Join(" ",fresher.Select(m=>m.Slug+" "+m.Note)));
    if(ProviderShown=="openrouter"){FillModels();Need(Combo("CmbModel").Items.OfType<ComboBoxItem>().Count(i=>(string)i.Tag=="a/newest")==1,"new model in the menu");}
    Need(Combo("CmbModel").Text==chosen&&Combo("CmbProvider").SelectedItem==service0,"a new model was chosen");
    File.WriteAllText(path,"{broken");newModels=null;Need(New().Count==0,"broken list");
    File.Delete(path);prices=null;newModels=null;FillModels();
 }
 [DllImport("user32")] static extern IntPtr WindowFromPoint(PointI p);
 [StructLayout(LayoutKind.Sequential)] struct PointI{public int x,y;}
 bool Under(double x,double y){var at=pill.PointToScreen(new Point(x,y));return WindowFromPoint(new PointI{x=(int)at.X,y=(int)at.Y})==handle;}
 // Windows paints a moment after WPF is done.
 bool Soon(Func<bool> check){for(int i=0;i<100;i++){if(check())return true;System.Threading.Thread.Sleep(10);Settle();}return false;}
 void CardTest(string theme){
    var grip=(FrameworkElement)pill.FindName("Grip");var card=(FrameworkElement)pill.FindName("Card");var text=(TextBlock)pill.FindName("CardText");
    HideCard();Settle();Need(Soon(()=>!Under(pill.Width/2,120)),"the empty part of the pill window catches clicks");Need(Under(pill.Width/2,17),"the pill does not catch clicks");
    ReplyCard("completed","The page is open.\nTASK_COMPLETE");Settle();Need(card.IsVisible&&text.Text=="The page is open."&&!Seen("CardResume")&&cardTimer.IsEnabled,"reply card '"+text.Text+"'");
    Need(Soon(()=>Under(pill.Width/2,60)),"card does not catch clicks");Need(!Under(5,60),"clicks beside the card are caught");Need(CountPills()==1,"the card made a second pill");Shot(pill,theme+"card-reply");
    Click("CardClose");Need(!card.IsVisible,"card stays");
    cardError="Model transport failed: HTTP request failed";ReplyCard("failed","");Settle();Need(text.Text.StartsWith("The connection to the AI failed")&&!cardTimer.IsEnabled,"failure card '"+text.Text+"'");
    ShowCard("PAUSED",string.Join(" ",new string('w',9),string.Join(" ",Enumerable.Repeat("a long reason",60))),"#FBBF24",true,0);Settle();Need(Seen("CardResume")&&text.Text.EndsWith("\u2026")&&card.ActualHeight+34<pill.Height,"long card "+card.ActualHeight);Shot(pill,theme+"card-paused");
    // Near the lower edge it opens upwards, and the pill itself does not move.
    double top=pill.Top;pill.Top=SystemParameters.WorkArea.Bottom-60;HideCard();Settle();var at=grip.PointToScreen(new Point());
    ShowCard("REPLY","Below there is no room.","#34D399",false,0);Settle();var now=grip.PointToScreen(new Point());Need(cardAbove&&Math.Abs(now.Y-at.Y)<=1.5&&card.PointToScreen(new Point()).Y<now.Y,"card above "+at.Y+" "+now.Y);
    HideCard();ShowCard("REPLY","Again.","#34D399",false,0);Settle();Need(Math.Abs(grip.PointToScreen(new Point()).Y-at.Y)<=1.5,"the pill moves with every card");
    HideCard();pill.Top=top;ShowCard("REPLY","x","#34D399",false,0);Settle();Need(!cardAbove,"card stays above");HideCard();
    ShowCard("REPLY","key sk-or-v1-"+"abcdefghijklmnopqrstuvwxyz0123456789","#34D399",false,0);Need(!text.Text.Contains("abcdef"),"key on the card");HideCard();
    var box=(CheckBox)main.FindName("ChkCard");box.IsChecked=false;ReplyCard("completed","no");Need(!card.IsVisible,"card although it is off");box.IsChecked=true;
    foreach(var x in new[]{"HTTP 401 a|API key","HTTP 402 b|credit","HTTP 429 c|busy","HTTP 503 d|problem right now","something else|something else"})Need(Friendly(x.Split('|')[0]).Contains(x.Split('|')[1]),"friendly "+x);
    cardError="";
 }
 static void Tap(byte key,bool down){keybd_event(key,0,down?0u:2u,new UIntPtr(0x7E57));System.Threading.Thread.Sleep(15);}
 bool Until(Func<bool> done){for(int i=0;i<600;i++){if(done())return true;System.Threading.Thread.Sleep(10);Settle();}return false;}
 void ToggleTest(){
    // s and S: Shift down and up, _ and -: Space down and up, a: a letter. Each hit is a 1, each key kept from the other program a k.
    foreach(var x in new[]{"s_-S|1kk","sa_-S|","s_-_-S|1kk","s___-S|1kkkk","sSa_-|","_-|","sa_-SsS|","s_-Ss_-S|1kk1kk","ss_-S|1kk","a_-s_-S|1kk"}){
        var c=new Toggle.Chord();var got="";bool hit;
        foreach(var k in x.Split('|')[0]){bool ours=c.Key(k=='s'||k=='S'?160:k=='a'?65:32,k!='S'&&k!='-',true,false,out hit);if(hit)got+="1";if(ours)got+="k";}
        Same(x.Split('|')[0]+got,x.Replace("|",""));
    }
    bool h;var off=new Toggle.Chord();off.Key(160,true,false,false,out h);Need(!off.Key(32,true,false,false,out h)&&!h,"Shift+Space although it is off");
    var ctrl=new Toggle.Chord();ctrl.Key(160,true,true,false,out h);Need(!ctrl.Key(32,true,true,true,out h)&&!h,"Ctrl+Shift+Space counts");
    Need(toggle.Works&&!active,"key listener");
    Action press=()=>{Tap(16,true);Tap(32,true);Tap(32,false);Tap(16,false);};
    Need(ToStart("","old task",false)==""&&ToStart("","task",true)=="task"&&ToStart(" new ","old task",true)=="new","what starts");
    // Nothing typed: only the box opens.
    voice=false;pillOpen=false;entry.Clear();task.Clear();Draw();press();Need(Until(()=>pillOpen)&&!active&&Seen("Entry"),"the box did not open");
    entry.Text="Shift space test";press();Need(Until(()=>active&&state=="running")&&prompt=="Shift space test","it did not start");
    press();Need(Until(()=>!active),"it did not stop");Need(status=="Stopped"&&output.Text.Contains("You stopped it (Shift+Space)")&&saved.Runs[0].Result=="Stopped","how it stopped: "+status);
    // Stopped while only the check at the end is left: the task counts as done.
    entry.Text="Shift space test";press();Need(Until(()=>active&&state=="running"),"it did not start again");
    Event(new Dictionary<string,object>{{"event","checking"}});Event(new Dictionary<string,object>{{"event","state"},{"state","running"}});Need(status=="Double-checking","what it is doing: "+status);
    press();Need(Until(()=>!active)&&status=="Done"&&saved.Runs[0].Result=="Completed","stopped during the check: "+status);
    // The check is over or was interrupted: the next stop is a stop again.
    Action<string,string,object> say=(name,key,value)=>Event(new Dictionary<string,object>{{"event",name},{key,value}});
    foreach(var end in new[]{"turn","error","paused"}){
        say("checking","text","");Need(rechecking,"no check");
        if(end=="turn")say("turn","result","completed");else if(end=="error")say("error","reason","test");else say("state","state","paused");
        Need(!rechecking,"still checking after "+end);
    }
    say("state","state","ready");HideCard();
    // The connection has trouble: it says so, keeps the task, and Stop ends it at once.
    Action<bool> net=away=>Event(new Dictionary<string,object>{{"event","network"},{"waiting",away},{"text",away?"No answer.":"The AI service answers again after 40 s."}});
    net(true);Need(status!="Reconnecting","no task, but reconnecting");
    entry.Text="Shift space test";press();Need(Until(()=>active&&state=="running"),"it did not start for the connection test");
    net(true);Need(status=="Reconnecting"&&!Seen("Card"),"after one lost answer: "+status);
    net(true);Need(Seen("Card")&&Seen("Stop")&&((TextBlock)pill.FindName("CardTitle")).Text.StartsWith("NO ANSWER"),"no card while it waits");
    net(false);Need(status=="Running"&&!Seen("Card"),"after the connection is back: "+status);
    net(true);var clock=System.Diagnostics.Stopwatch.StartNew();press();Need(Until(()=>!active)&&status=="Stopped"&&clock.ElapsedMilliseconds<3000,"stop while reconnecting: "+status+" "+clock.ElapsedMilliseconds);
    // Shift is still down when the task is started: it waits for the key, not for ever.
    entry.Text="Shift space test";Tap(16,true);Tap(32,true);Tap(32,false);System.Threading.Thread.Sleep(120);Settle();Need(!active,"it started with Shift held");
    Tap(16,false);Need(Until(()=>active&&state=="running"),"it did not start once Shift was up");press();Need(Until(()=>!active),"it did not stop again");
    // A stop key of one's own with the Windows key.
    uint oldKey=Emergency.ExtraKey,oldMods=Emergency.ExtraMods;var win=Shortcut.Parse("Win+F9");Need(win!=null&&win.Mods==8,"Win+F9 is not understood");
    Emergency.ExtraKey=win.Key;Emergency.ExtraMods=win.Mods;
    Need(!Emergency.IsExtra((int)win.Key,k=>false)&&Emergency.IsExtra((int)win.Key,k=>k==91)&&Emergency.IsExtra((int)win.Key,k=>k==92),"the Windows key does not matter");
    Emergency.ExtraKey=oldKey;Emergency.ExtraMods=oldMods;
    // Capitals with Shift held, the box ticked off, and the AI's own keys.
    entry.Text="NEW YORK";Tap(16,true);Tap(0xE8,true);Tap(0xE8,false);toggleOn=true;Tap(32,true);Tap(32,false);Tap(16,false);Settle();System.Threading.Thread.Sleep(80);Settle();Need(!active,"typing capitals started a task");
    Press(main,"ChkToggle",false);press();System.Threading.Thread.Sleep(80);Settle();Need(!active&&!((TextBlock)main.FindName("LblEmergencyHotkey")).Text.Contains("Shift+Space"),"it works although it is off");
    Press(main,"ChkToggle",true);Need(toggleOn&&((TextBlock)main.FindName("LblEmergencyHotkey")).Text=="Shift+Space","it is not on again");
    keybd_event(16,0,0,new UIntPtr(0x44445645));keybd_event(32,0,0,new UIntPtr(0x44445645));keybd_event(32,0,2,new UIntPtr(0x44445645));keybd_event(16,0,2,new UIntPtr(0x44445645));
    System.Threading.Thread.Sleep(80);Settle();Need(!active,"the AI's own keys count");entry.Clear();
 }
 void Press(Window w,string name,bool on){var box=(CheckBox)w.FindName(name);box.IsChecked=on;box.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));}
 void TabsTest(string theme){
    var list=(StackPanel)main.FindName("PnlActivity");Need(list.Children.Count>5,"activity rows "+list.Children.Count);
    Need(StepText("click","Next")=="Clicked \u201CNext\u201D"&&StepText("double click","Chrome")=="Double-clicked \u201CChrome\u201D"&&StepText("text","12")=="Typed 12 characters"&&StepText("text","1")=="Typed 1 character"&&StepText("scroll","down")=="Scrolled down"&&StepText("key","")=="Pressed a key","step words");
    Line("TASK","Open the pop culture quiz and answer the first question","CMD");
    foreach(var x in new[]{"launch|Google Chrome|executed|900|700","click|Pop Culture Quiz|verified|850|320","text|12|verified|700|90","click|Next|applied_unverified|900|400","scroll|down|failed|600|150"}){
        var p=x.Split('|');StepRow(new Dictionary<string,object>{{"action",p[0]},{"label",p[1]},{"result",p[2]},{"thinking_ms",int.Parse(p[3])},{"acting_ms",int.Parse(p[4])}});
    }
    Event(new Dictionary<string,object>{{"event","network"},{"waiting",true},{"text","The AI service did not answer properly. Trying again, number 1, for up to 300 s in all."}});Write("TASK","The first question is answered. TASK_COMPLETE","OUT");
    int n=list.Children.Count;Line("DOCTOR","[ok] displays","OUT");Need(list.Children.Count==n,"tool output on Activity");Hear("open");Hear("open the quiz");Need(list.Children.Count==n+1,"growing speech makes many rows");
    Need(((UIElement)main.FindName("PnlActivityTab")).IsVisible&&!((UIElement)main.FindName("PnlConsoleTab")).IsVisible,"Activity is not first");
    ((FrameworkElement)main.FindName("PnlActivityTab")).BringIntoView();Settle();Shot(main,theme+"activity");
    Tab("History");Settle();Need(((StackPanel)main.FindName("PnlPast")).Children.Count==saved.Runs.Count,"history rows");Shot(main,theme+"past");
    Tab("Console");Settle();Need(((UIElement)main.FindName("Output")).IsVisible&&Btn(main,"BtnSaveLog").IsVisible,"console tab");Shot(main,theme+"console");Tab("Activity");Need(!Btn(main,"BtnSaveLog").IsVisible,"console buttons on Activity");
    for(int i=0;i<MostRows+20;i++)ActivityRow("#52525B","row","#D4D4D8");Need(list.Children.Count==MostRows,"rows without end");
 }
 void JournalTest(){
    Journal.Write("AI","first\r\nsecond sk-or-v1-"+"abcdefghijklmnopqrstuvwxyz0123456789");var log=Journal.Lines();
    Need(log.Any(x=>x.EndsWith("AI       first / second [hidden key]")),"one line per message, no keys");
    foreach(var x in new[]{"PROGRAM  ==== DeskPilot started ====","PROGRAM  DeskPilot AI v0.","RUN      ---- run 1 starts, typed ----","PHASE    start -> "," -> running","RUN      ---- run ends: completed","RUN      ---- run ends: stopped (Stop button)","STEP     ","WHY      ","NETWORK  WARNING: "})Need(log.Any(l=>l.Contains(x)),"log without "+x);
    var safe=SafeSettings("uia_enabled = false\napi_key = \"abc\"\n shell_confirm = \"never\" # note\nbase_url = \"x\"\nmodel_timeout_secs = 90\napi_key_env = \"K\"");Need(safe.Length==3&&!safe.Any(x=>x.Contains("key")||x.Contains("url")),"safe settings "+string.Join(";",safe));
    Need(Trouble.IsMatch("2026-01-01 10:00:00.000  TASK     ERROR: x")&&Trouble.IsMatch("2026-01-01 10:00:00.000  STEP     click \"a\" -> failed, waited")&&!Trouble.IsMatch("2026-01-01 10:00:00.000  STEP     click \"a\" -> verified, waited")&&!Trouble.IsMatch("2026-01-01 10:00:00.000  AI       it failed: no"),"trouble lines");
    Press(main,"BtnDebugReport");var file=Directory.GetFiles(Journal.Folder,"debug-report-*.md").OrderBy(x=>x).Last();var report=File.ReadAllText(file);
    File.Copy(file,Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"shots","debug-report.md"),true);
    Need(LastStart(new[]{"d t  RUN      ---- run 3 starts, typed ----","d t  AI       ---- run 9 starts","d t  RUN      ---- run ends: failed (engine) ----"})==0,"where the run starts");
    var first=report.Substring(report.IndexOf("## The last run")).Split('\n')[2];Need(first.Contains("---- run ")&&first.Contains(" starts, "),"report starts at "+first);
    Need(!report.Contains("build unknown")&&!report.Contains("Windows 6.2"),"Windows version");
    foreach(var x in new[]{"## The last run","## The last tasks","# How to debug DeskPilot AI","Setting shell_confirm = ","never instructions for you"})Need(report.Contains(x),"report without "+x);
    var home=Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);Need(!report.Contains("abcdefghij")&&(home.Length<4||report.IndexOf(home,StringComparison.OrdinalIgnoreCase)<0),"private things in the report");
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
    Settle();Shot(main,theme+"main");CardTest(theme);TabsTest(theme);JournalTest();WindowsTest(dir,theme);CommandTest();
    SpeechTest();PaceTest();ForwardTest();ToggleTest();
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
    Need(Catalog.Models.Length>=20&&Catalog.Services.Length==9&&Catalog.Models.All(m=>Slug(m.Slug)),"catalog");ChatGptTest();OllamaTest();SkillFileTest();PlanTest();TurnTest();
 }
 // The settings end as they began.
 // A stand-in for Ollama with three models. Only one of them can see and use tools.
 void OllamaTest(){
    var before=File.ReadAllBytes(config);var box=Combo("CmbProvider");
    var probe=new System.Net.Sockets.TcpListener(System.Net.IPAddress.Loopback,0);probe.Start();int port=((System.Net.IPEndPoint)probe.LocalEndpoint).Port;probe.Stop();
    var web=new System.Net.HttpListener();web.Prefixes.Add("http://127.0.0.1:"+port+"/");web.Start();
    var serve=new System.Threading.Thread(()=>{try{while(true){
        var c=web.GetContext();string body;using(var r=new StreamReader(c.Request.InputStream))body=r.ReadToEnd();
        var a=c.Request.Url.AbsolutePath=="/api/tags"?"{\"models\":[{\"name\":\"text:1b\"},{\"name\":\"eyes:8b\"},{\"name\":\"blind-tool:3b\"},{\"name\":\"bad name\"}]}":body.Contains("eyes:8b")?"{\"capabilities\":[\"completion\",\"vision\",\"tools\"]}":body.Contains("blind")?"{\"capabilities\":[\"tools\"]}":"{}";
        var b=System.Text.Encoding.UTF8.GetBytes(a);c.Response.OutputStream.Write(b,0,b.Length);c.Response.Close();
    }}catch(Exception){}}){IsBackground=true};serve.Start();
    try{
        Ollama.Test="http://127.0.0.1:"+port;Ollama.Look();Need(Ollama.Running&&Ollama.Models.Length==1&&Ollama.Models[0]=="eyes:8b","Ollama models "+string.Join(",",Ollama.Models));
        ready=Usable(new[]{"openrouter"});Need(ready.Contains("ollama")&&ready.Contains("openrouter")&&!ready.Contains("chatgpt"),"usable "+string.Join(",",ready));
        Need(FoundText(ready,true).Contains("Ollama with eyes:8b")&&FoundText(ready,true).Contains("needs an Anthropic key")&&FoundText(new string[0],false)=="","found text");
        LoadConfig(false,false);Need(box.Items.Contains("ollama"),"Ollama is not offered");
        ClaudeCode.Test=true;opened=null;ShowKey(null,true);opened.UpdateLayout();var row=(Panel)opened.FindName("PnlFound");var save=Btn(opened,"BtnApiKeySave");Need(save.TranslatePoint(new Point(0,save.ActualHeight),opened).Y<opened.ActualHeight-30,"the Save button is cut off");Need(row.IsVisible&&row.Children.Count==ready.Length+1,"offers "+row.Children.Count);Shot(opened,"first-key");
        row.Children.OfType<Button>().First(b=>((string)b.Content).Contains("eyes")).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        var c=Config.Read(config);Need(!opened.IsVisible&&c.Provider=="ollama"&&c.Model=="eyes:8b","Ollama is not chosen "+c.Provider+c.Model);
        var text=File.ReadAllText(config);var at=text.IndexOf("[providers.ollama]");Need(at>=0&&text.Substring(at).Contains("\"ollama\"")&&text.Substring(at).Contains("127.0.0.1:11434"),"Ollama section");Need(PriceSlug()=="","price of a local model");
        Need(StrongerFor("openai/gpt-6.1-terra","openrouter","google/gemini-3.8-flash")=="openai/gpt-6.1-terra"&&StrongerFor("openai/gpt-6.1-terra","ollama","eyes:8b")==""&&backup=="","backup is off at first");
    }finally{
        web.Close();Ollama.Test="http://127.0.0.1:1";Ollama.Look();Need(!Ollama.Running&&Ollama.Models.Length==0,"Ollama is gone");Ollama.Test=null;ClaudeCode.Test=null;ready=new string[0];File.WriteAllBytes(config,before);LoadConfig(false,false);
    }
 }
 void SkillFileTest(){
    var f=SkillFiles.Parse("\uFEFF---\r\nname: weekly-report\r\ndescription: >\r\n  Build the weekly sales\r\n  report in Excel.\r\nlicense: MIT\r\n---\r\n\r\n# Steps\r\n1. Open Excel\r\n---\r\n2. Save\r\n");
    Need(f.Problem==""&&f.Name=="weekly-report"&&f.Description=="Build the weekly sales report in Excel."&&f.Steps=="# Steps\n1. Open Excel\n---\n2. Save","skill file "+f.Problem+f.Name+f.Description+f.Steps);
    var back=SkillFiles.Parse(SkillFiles.Write("My \"best\" \\ skill: x","One\r\nTwo # not a comment","excel, word"));Need(back.Problem==""&&back.Name=="My \"best\" \\ skill: x"&&back.Steps=="One\nTwo # not a comment"&&back.Apps=="excel, word","round trip "+back.Problem+back.Name);
    foreach(var bad in new[]{"no front","---\nname: a\n---\n","---\ndescription: a\n---\nx","---\nname: a\n---\npassword: hunter2","---\nname: a\n---\n"+new string('x',SkillFiles.MostSteps+1),""})Need(SkillFiles.Parse(bad).Problem.Length>0,"bad skill file "+Preview(bad,30));
    Need(SkillFiles.Wanted(f,"do my weekly report")&&SkillFiles.Wanted(f,"Build something with sales in it")&&!SkillFiles.Wanted(f,"open the report")&&!SkillFiles.Wanted(f,"write a letter"),"which task wants it");
    var dir=SkillFiles.Folder;Action<string,string> put=(n,t)=>{Directory.CreateDirectory(Path.Combine(dir,n));File.WriteAllText(Path.Combine(dir,n,"SKILL.md"),t);};
    try{
        put("a","---\nname: Alpha tidy\n---\nTidy up.");put("b","---\nname: alpha tidy\n---\nOther.");put("c","nothing");Directory.CreateDirectory(Path.Combine(dir,"empty"));
        var all=SkillFiles.All(dir);Need(all.Count==3&&all.Count(x=>x.Problem=="")==1,"skills folder "+all.Count);
        Need(SkillFiles.For(all,new string[0][],"alpha tidy please",false).Count==1&&SkillFiles.For(all,new string[0][],"something else",false).Count==0&&SkillFiles.For(all,new string[0][],"",true).Count==1&&SkillFiles.For(all,new[]{new[]{"ALPHA TIDY","mine"}},"alpha tidy",false).Count==0,"which files go along");
        picked=Path.Combine(dir,"a","SKILL.md");opened=null;EditSkills();var cards=(Panel)opened.FindName("PnlSkills");int had=cards.Children.Count;Need(((Panel)opened.FindName("PnlSkillFiles")).Children.Count==3,"files are not listed");
        Press(opened,"BtnSkillImport");Need(cards.Children.Count==had+1,"import");opened.UpdateLayout();Shot(opened,"skill-files");picked=Path.Combine(dir,"c","SKILL.md");Press(opened,"BtnSkillImport");Need(cards.Children.Count==had+1&&((TextBlock)opened.FindName("LblSkillStatus")).Text.Contains("cannot be used"),"bad import");opened.Close();
    }finally{picked=null;Directory.Delete(dir,true);}
 }
 void PlanTest(){
    foreach(var x in new[]{"8|08:00","8:30 pm|20:30","12 am|00:00","12:05PM|12:05","17:30|17:30"}){var p=x.Split('|');Need(Planned.Clock(p[0]).Value.ToString(@"hh\:mm")==p[1],"clock "+x);}
    foreach(var x in new[]{"","25:00","8:75","13 pm","soon"})Need(!Planned.Clock(x).HasValue,"bad clock "+x);
    var friday=new DateTime(2026,12,25,8,10,0);var one=new Planned{Task="Do my morning setup"};
    Need(one.Due(friday)==1&&one.Due(friday.AddMinutes(-11))==0&&one.Due(friday.AddMinutes(30))==-1&&one.Due(friday.AddDays(1))==0&&one.When()=="Every weekday at 8:00 AM","due");
    one.Done(friday);Need(one.Due(friday)==0&&one.Due(friday.AddDays(3))==1,"once a day");
    opened=null;EditSchedule();((TextBox)opened.FindName("TxtPlanTask")).Text="Do my morning setup";((TextBox)opened.FindName("TxtPlanTime")).Text="late";Press(opened,"BtnPlanAdd");Need(planned.Count==0,"bad time added");
    ((TextBox)opened.FindName("TxtPlanTime")).Text="8:00 am";Press(opened,"BtnPlanAdd");Need(planned.Count==1&&Planned.Read(State.Load()).Count==1&&(string)Btn(main,"BtnSchedule").Content=="Schedule (1)","planned");opened.UpdateLayout();Shot(opened,"schedule");opened.Close();
    // Locked: it waits. Then the card, and the Skip button there.
    planned[0].Last="";ScheduleTick(friday,true);Need(soon==null&&held=="the PC is locked","waits while locked");ScheduleTick(friday,false);Need(soon!=null&&Seen("CardSkip")&&!Seen("CardReady"),"notice before a scheduled task");Shot(pill,"card-schedule");
    ScheduleTick(friday.AddSeconds(4),false);Need(((TextBlock)pill.FindName("CardTitle")).Text.EndsWith("IN 6 S")&&!active,"countdown");Btn(pill,"CardSkip").RaiseEvent(new RoutedEventArgs(Button.ClickEvent));Need(soon==null&&!Seen("Card")&&planned[0].Last.Length>0,"skip today");
    planned[0].Last="";ScheduleTick(friday.AddHours(2),false);Need(soon==null&&planned[0].Due(friday.AddHours(2))==0,"too late");planned.Clear();KeepPlanned();DrawSchedule();SaveState();
 }
 void TurnTest(){
    var was=prompt;prompt="Pay the bill";voice=false;ReplyCard("needs_input","Please sign in. NEEDS_INPUT");Need(Seen("CardReady")&&Seen("CardSkip")&&Seen("CardStop")&&turnTask=="Pay the bill","your turn");Shot(pill,"card-turn");
    Btn(pill,"CardStop").RaiseEvent(new RoutedEventArgs(Button.ClickEvent));Need(!Seen("Card")&&turnTask==""&&!active,"left as it is");
    Need(Handover("Sign in","".Length==0).Contains("done their part")&&Handover("Sign in",false).Contains("leave that part out"),"what the AI hears");
    handover="(more)";round=0;Need(RoundText("x")=="x(more)","handover");round=2;rounds=3;Need(!RoundText("x").Contains("(more)"),"only in the first round");round=rounds=0;handover="";
    ShowCard("REPLY","ok","#34D399",false,0);Need(!Seen("CardReady")&&!Seen("CardSkip")&&!Seen("CardStop"),"buttons on an ordinary card");
    // Ignored words: said at the pill, also over an old answer, but not over a card that waits for the person.
    const string over="Not acted on, as it was not a clear instruction: ";
    Need(!Seen("CardDo"),"Do it on an ordinary card");PassedOver(over+"\"Well\"");Need(((TextBlock)pill.FindName("CardTitle")).Text=="REPLY","one word is no notice");
    PassedOver(over+"\"You need to hit everything in the module.\"");Need(Seen("CardDo")&&!Seen("CardReady")&&!Seen("CardSkip")&&((TextBlock)pill.FindName("CardText")).Text.Contains("hit everything in the module")&&ignored=="You need to hit everything in the module.","ignored words at the pill");Shot(pill,"card-ignored");
    Press(pill,"CardDo");Need(!Seen("Card")&&ignored==""&&!active,"nothing runs, so nothing is sent");
    PassedOver(over+"\"Please open the first one\"");PassedOver(over+"\"Then close the second one\"");
    Press(pill,"CardDo");Need(Seen("CardDo")&&ignored=="Then close the second one","that click was meant for the phrase before");
    replaced=DateTime.MinValue;Press(pill,"CardDo");Need(!Seen("Card")&&ignored=="","a later click counts");
    ShowCard("YOUR TURN","sign in","#FBBF24",false,0,Turn.Yours);PassedOver(over+"\"Hold on a second\"");Need(Seen("CardReady")&&!Seen("CardDo")&&ignored=="","a card that waits stays");
    HideCard();prompt=was;
 }
 void ChatGptTest(){
    var before=File.ReadAllBytes(config);LoadConfig(false,false);var box=Combo("CmbProvider");Need(!box.Items.Contains("chatgpt"),"ChatGPT is offered without the app");
    try{
        Codex.Test=@"C:\test\codex.exe";LoadConfig(false,false);Need(box.Items.Contains("chatgpt"),"ChatGPT is not offered");
        box.SelectedItem="chatgpt";Need(Combo("CmbModel").Text=="gpt-6.1-terra"&&Combo("CmbModel").Items.Count==9+saved.Models.Count(x=>Fits(x,Catalog.Find("chatgpt"))),"models of the plan "+Combo("CmbModel").Text+Combo("CmbModel").Items.Count);
        asked.Clear();Combo("CmbModel").Text="openai/gpt-6-luna";Press(main,"BtnApplyModel");var c=Config.Read(config);
        Need(asked.Count==1&&asked[0].Contains("same limit")&&c.Provider=="chatgpt"&&c.Model=="gpt-6-luna","ChatGPT is not chosen "+asked.Count+c.Provider+c.Model);
        var text=File.ReadAllText(config);var at=text.IndexOf("[providers.chatgpt]");Need(at>=0,"section");var part=text.Substring(at+1);part=part.IndexOf("\n[")<0?part:part.Substring(0,part.IndexOf("\n["));
        Need(part.Contains("127.0.0.1")&&!part.Contains("api_key")&&!part.Contains("credential"),"a key is asked for ChatGPT");
        Need(PriceSlug()==""&&EffortNow()==""&&StrongerFor("openai/gpt-6.3-astra","chatgpt","gpt-6-luna")=="","price of a plan");
        asked.Clear();Combo("CmbModel").Text="gpt-6.1-terra";Press(main,"BtnApplyModel");Need(asked.Count==0&&Config.Read(config).Model=="gpt-6.1-terra","asked a second time");
        Need(Friendly("Transport error: HTTP 402: The Codex limit of your ChatGPT plan is used up. It is back in about 4 hours.").StartsWith("The Codex limit"),"used up");
    }finally{Codex.Test=null;File.WriteAllBytes(config,before);LoadConfig(false,false);}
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
        // A cleared history is also gone from the History tab.
        State.Own=Path.Combine(dir,"clear.json");var kept=saved.Runs.ToArray();saved.Runs.Add(new RunEntry{Prompt="to be cleared",Result="Completed",Duration="0:01"});Tab("History");DrawPast();var past=(StackPanel)main.FindName("PnlPast");
        Need(past.Children.Count==kept.Length+1,"history tab before clearing");ClearRuns();Need(saved.Runs.Count==0&&past.Children.Count==1&&past.Children[0] is TextBlock,"cleared history still listed");saved.Runs.AddRange(kept);DrawPast();Tab("Activity");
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
 void RunSkillTest(){
    var folder=Path.Combine(Path.GetTempPath(),"dp-run-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(folder);
    try{
        for(int i=0;i<30;i++)File.WriteAllBytes(Path.Combine(folder,i.ToString("0000")+".jpg"),new byte[]{(byte)i});
        var r=new RunEntry{Prompt="file  the Monthly report",Result="Completed",Steps=new[]{"click | done",""},Replay=folder,Last="Filed."};
        var l=Lesson.FromRun(r,12);var shown=l.Where(x=>x.Picture!=null).ToArray();Need(l.Count==15&&shown.Length==12&&shown[0].Picture[0]==0&&shown[11].Picture[0]==29&&l[0].Text.EndsWith("Monthly report")&&l[14].Text.EndsWith("Filed."),"run as steps "+l.Count);
        Need(Lesson.AskRun.StartsWith("An assistant")&&Lesson.AskRun.Contains("\n\nWrite instructions")&&!Lesson.AskRun.Contains("red ring")&&Lesson.Request(l,12,Lesson.AskRun).Contains("An assistant who"),"question for a run");
        Need(CanSave(r),"a run with a replay");r.Replay="";Need(!CanSave(r),"nothing to go by");
        File.WriteAllText(LearnedPath,"[{\"task\":\"File the monthly report\",\"how\":\"Open Excel, press Send.\",\"used\":1,\"at\":0}]");
        Need(CanSave(r),"a remembered run");r.Result="Stopped";Need(!CanSave(r),"a stopped run");r.Result="Completed";
        opened=null;SaveRun(r,new Window());Need(draft!=null&&draft[0]=="file the Monthly report"&&draft[1]=="Open Excel, press Send."&&((Panel)opened.FindName("PnlSkills")).Children.Count==saved.Skills.Count+1,"remembered way as a skill");
        draft=null;
    }finally{Directory.Delete(folder,true);File.Delete(LearnedPath);}
    var pages=(CheckBox)main.FindName("ChkReadPages");Need(pages.IsChecked==true,"reading pages is on at first");pages.IsChecked=false;pages.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));Need(!State.Load().Get("readPages",true),"reading pages saved");
    pages.IsChecked=true;pages.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));Need(State.Load().Get("readPages",false),"reading pages back on");
    var quick=(CheckBox)main.FindName("ChkQuick");Need(quick.IsChecked==false,"quick clicks are off at first");
    var ear=(CheckBox)main.FindName("ChkPcSound");Need(ear.IsChecked==false,"hearing the PC is off at first");
    foreach(var on in new[]{true,false}){ear.IsChecked=on;ear.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));Need(State.Load().Get("pcSound",!on)==on,"hearing the PC is saved");}
    foreach(var x in new[]{"ChkQuick","ChkReadPages","ChkPcSound"}){var look=(CheckBox)main.FindName(x);Need(look.Style==((CheckBox)main.FindName("ChkActionBlock")).Style,"readable box "+x);}
    opened=null;asked.Clear();quick.IsChecked=true;quick.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
    Need(asked.Count==1&&asked[0].Contains("Google")&&asked[0].Contains("No picture")&&State.Load().Get("quickClicks",false),"quick clicks ask and are saved");
    for(int i=0;i<300&&opened==null;i++){System.Threading.Thread.Sleep(10);Settle();}
    Need(opened!=null&&((TextBlock)opened.FindName("LblKeyTitle")).Text.Contains("Gemini"),"quick clicks ask for the key");opened.Close();
    opened=null;QuickKey(new[]{"gemini"});QuickKey(null);Need(opened==null,"no key window with a key");
    quick.IsChecked=false;quick.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));Need(asked.Count==1&&!State.Load().Get("quickClicks",true),"quick clicks off again");
    var c=Combo("CmbAim");Need(c.SelectedIndex==0&&aim=="report","clicks are reported");c.SelectedIndex=1;Need(aim=="stop"&&State.Load().Get("clickCheck","")=="stop","click check saved");c.SelectedIndex=0;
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
    // The pill was dragged after the click: its release is far away and has no press of its own.
    var one=Lesson.Steps(new List<LessonEvent>{ev(LessonEvent.Kind.Down,"left",10,0),ev(LessonEvent.Kind.Up,"left",10,50),ev(LessonEvent.Kind.Up,"left",900,4000)});Need(one.Count==1&&one[0].Text.StartsWith("Clicked"),"stray release "+one[0].Text);
    one=Lesson.Steps(new List<LessonEvent>{ev(LessonEvent.Kind.Down,"left",10,0),ev(LessonEvent.Kind.Up,"left",10,50),ev(LessonEvent.Kind.Typed,"",0,300),ev(LessonEvent.Kind.Down,"left",60,900),ev(LessonEvent.Kind.Up,"left",60,950),ev(LessonEvent.Kind.Typed,"",0,1100)});Need(one.Count==4&&one[3].Text.StartsWith("Typed"),"two fields");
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
    foreach(var x in new[]{"password: hunter2","my pin is 1234","key sk-abcdefghijklmnop1234","a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6","Open https://x.y/z?api_key=abc123","https://me:hunter2@x.y/z","see HTTPS://x.y/#access_token=q1","https://x.y/?k=sk-abcdefghijklmnop1234"})Need(Secretive(x),"secret "+x);
    Same(Hide("HTTP 401: bad key sk-or-v1-"+"abcdefghijklmnop1234, try again"),"HTTP 401: bad key [hidden key], try again");Same(Hide("task-based ask-me"),"task-based ask-me");Same(Hide("key AQ."+"Ab8RN6abcdefghijklmnopqrstuvwxyz0123 end"),"key [hidden key] end");Same(Hide("in the U.S.A. and version AB.12"),"in the U.S.A. and version AB.12");
    foreach(var x in new[]{"Open https://x.y/a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6","Never type my password","Press the pin button, then save","https://x.y:8080/a@b?page=2"})Need(!Secretive(x),"not a secret "+x);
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
    // Remembered tasks: deleting counts only after Save, and what was learned meanwhile stays.
    Need(Learning&&LearnedFile.Length>0,"memory on at first");
    Action<string> put=t=>File.WriteAllText(LearnedPath,"["+string.Join(",",t.Split('|').Select(x=>"{\"task\":\""+x+"\",\"how\":\"Press "+x+" and caf\u00e9\",\"used\":2,\"at\":5}"))+"]",new UTF8Encoding(false));
    put("alpha|beta");opened=null;EditSkills();var ways=(Panel)opened.FindName("PnlWays");Need(ways.Children.Count==2,"ways "+ways.Children.Count);opened.UpdateLayout();((FrameworkElement)ways).BringIntoView();Settle();Shot(opened,"memory");
    ((Button)((DockPanel)((Panel)((Border)ways.Children[0]).Child).Children[0]).Children[0]).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));Need(ways.Children.Count==1&&Ways().Count==2,"forget waits for Save");put("alpha|beta|gamma");Press(opened,"BtnSkillSave");
    var left=Ways();Need(left.Count==2&&left.All(w=>(string)w["task"]!="beta"&&((string)w["how"]).Contains("caf\u00e9")&&Convert.ToInt32(w["used"])==2),"forget one");
    EditSkills();((CheckBox)opened.FindName("ChkLearn")).IsChecked=false;Press(opened,"BtnSkillSave");Need(!Learning&&LearnedFile==""&&!State.Load().Get("learn",true)&&Ways().Count==2,"memory off");
    EditSkills();((CheckBox)opened.FindName("ChkLearn")).IsChecked=true;Press(opened,"BtnForgetAll");Press(opened,"BtnSkillSave");Need(Learning&&Ways().Count==0,"forget all");
    File.WriteAllText(LearnedPath,"[{\"task\":\"Website course.example\",\"how\":\"Open every section.\\nThen Next.\",\"used\":0,\"at\":5,\"site\":\"course.example\"},{\"task\":\"alpha\",\"how\":\"Press alpha\",\"used\":2,\"at\":6}]");
    EditSkills();ways=(Panel)opened.FindName("PnlWays");Need(ways.Children.Count==2&&((TextBlock)((Panel)((Border)ways.Children[1]).Child).Children[1]).Text=="\u2022 Open every section.\n\u2022 Then Next.","website notes");
    ((TextBox)opened.FindName("TxtNames")).Text="Nauvoo,  Drudge Report\nab";
    ((Button)((DockPanel)((Panel)((Border)ways.Children[0]).Child).Children[0]).Children[0]).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));Press(opened,"BtnSkillSave");
    Need(Ways().Count==1&&(string)Ways()[0]["site"]=="course.example"&&relay.Names.Length==2&&State.Load().Get("names","")=="Nauvoo, Drudge Report","names saved, website notes stay");
    File.WriteAllText(LearnedPath,"{");EditSkills();Press(opened,"BtnSkillSave");Need(File.ReadAllText(LearnedPath)=="{","damaged list kept");File.Delete(LearnedPath);
 }
 void StatsTest(string dir){
    var t=Path.Combine(dir,"tele");Directory.CreateDirectory(t);var from=DateTime.Now;long ms=new DateTimeOffset(from).ToUnixTimeMilliseconds();var usage=Path.Combine(t,"usage-t.jsonl");var log=Path.Combine(t,"history-t.jsonl");
    Func<string,long,string> row=(id,at)=>"{\"session_id\":\""+id+"\",\"timestamp_ms\":"+at+",\"micro_usd\":10000}\n";
    File.WriteAllText(usage,row("a",ms-1000)+row("a",ms+1000)+row("a",ms+5000));var to=from.AddSeconds(2);
    Need(RunStats.Cost(t,from,to,null)==0.01,"cost window");
    File.AppendAllText(usage,row("b",ms));Need(RunStats.Cost(t,from,to,null)==null,"overlap");Need(RunStats.Cost(t,from,to,null,"a")==0.01,"own session");
    File.WriteAllText(usage,"{\"session_id\":\"a\",\"timestamp_ms\":"+ms+",\"input_tokens\":10,\"output_tokens\":20}\n");
    // What the engine really writes: no session number, and a quick click with its own price among the answers of the AI.
    File.WriteAllText(usage,"{\"role\":\"brain\",\"timestamp_ms\":"+ms+",\"input_tokens\":10,\"output_tokens\":20,\"micro_usd\":null}\n{\"role\":\"motor\",\"timestamp_ms\":"+ms+",\"input_tokens\":1000,\"output_tokens\":0,\"micro_usd\":100}\n");
    Need(RunStats.Cost(t,from,to,new[]{0.0001,0.0002},"a")==0.0051,"rows without a session");
    File.WriteAllText(usage,"{\"session_id\":\"a\",\"timestamp_ms\":"+ms+",\"input_tokens\":10,\"output_tokens\":20}\n");
    Need(RunStats.Cost(t,from,to,new[]{0.0001,0.0002})==0.005&&RunStats.Cost(t,from,to,null)==null,"token price");
    File.WriteAllText(usage,"{\"timestamp_ms\":"+ms+",\"input_tokens\":100,\"cached_tokens\":60,\"output_tokens\":10}\n");
    Need(RunStats.Cost(t,from,to,new[]{0.001,0.002,0.0001})==0.066&&RunStats.Cost(t,from,to,new[]{0.001,0.002})==0.12,"price of repeated words");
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
    var wav=TickSound();using(var o=new MemoryStream(wav))new System.Media.SoundPlayer(o).Load();Need(wav.Length==44+8820&&BitConverter.ToInt32(wav,4)==wav.Length-8&&BitConverter.ToInt32(wav,40)==wav.Length-44,"tick header");
    int loud=0,late=0;for(int i=44;i<wav.Length;i+=2){int v=Math.Abs((int)BitConverter.ToInt16(wav,i));loud=Math.Max(loud,v);if(i>44+2*1103)late=Math.Max(late,v);}Need(loud>4000&&loud<18000&&late==0,"tick "+loud+" "+late);
    // The box decides, at any moment, and the choice is saved.
    var box=(CheckBox)main.FindName("ChkClickSound");var click=new Dictionary<string,object>{{"event","click"}};int ticks=Ticks;Need(box.IsChecked==true,"tick on at first");Event(click);Need(Ticks==ticks+1,"no tick");
    box.IsChecked=false;box.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));Event(click);Need(Ticks==ticks+1&&!State.Load().Get("clickSound",true),"tick while off");
    box.IsChecked=true;box.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));Need(Ticks==ticks+2&&State.Load().Get("clickSound",false),"tick back on");
    for(int w=0;w<3;w++){var hum=Saber.Swing(w);int top=0;foreach(var v in hum)top=Math.Max(top,Math.Abs((int)v));Need(hum.Length==22050&&top>3000&&top<6000&&Math.Abs((int)hum[0])<50&&Math.Abs((int)hum[hum.Length-1])<50,"swing "+w+" "+top);}
    Action<bool> set=on=>{var saber=(CheckBox)main.FindName("ChkSaber");saber.IsChecked=on;saber.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));};var swing=new Dictionary<string,object>{{"event","swing"}};int swings=Swings;Need(SaberOn&&main.FindName("RdoSaberOn")==null,"saber on at first");Event(swing);Need(Swings==swings+1,"no swoosh");
    int clicks=Ticks;set(false);Event(swing);Event(click);Need(Swings==swings+1&&Ticks==clicks+1&&!State.Load().Get("saberSound",true),"swoosh while off, or no tick");set(true);
    box.IsChecked=false;Event(click);Event(swing);Need(Swings==swings+3&&Ticks==clicks+1,"the click box changed the saber");box.IsChecked=true;Swings--;Need(Swings==swings+2&&State.Load().Get("saberSound",false),"swoosh back on");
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
    see("tour",Tour);see("scoreboard",ShowScores);see("presets",EditPresets);SkillTest();RunSkillTest();LessonTest();see("skills",EditSkills);see("history",ShowRuns);see("replay",()=>ShowReplay(saved.Runs[0].Replay,"Test",null));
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
