using System;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Markup;
using System.Windows.Threading;
using System.Collections.Generic;

namespace DeskPilot {
internal sealed partial class Program {
 [DllImport("user32")] static extern bool SetWindowDisplayAffinity(IntPtr h,uint a);
 [DllImport("user32")] static extern bool GetWindowDisplayAffinity(IntPtr h,out uint a);
 [DllImport("user32")] static extern int GetWindowLong(IntPtr h,int i);
 [DllImport("user32")] static extern int SetWindowLong(IntPtr h,int i,int value);
 [DllImport("user32")] static extern IntPtr GetMessageExtraInfo();
 [DllImport("user32")] static extern IntPtr GetForegroundWindow();
 [DllImport("user32")] static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32")] static extern bool IsWindow(IntPtr h);
 [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32")] static extern bool IsIconic(IntPtr h);
 [DllImport("user32")] static extern IntPtr GetTopWindow(IntPtr h);
 [DllImport("user32")] static extern IntPtr GetWindow(IntPtr h,uint way);
 [DllImport("user32")] static extern int GetWindowTextLength(IntPtr h);
 [DllImport("user32",EntryPoint="GetWindowLongW")] static extern int WindowStyle(IntPtr h,int which);
 [DllImport("user32",EntryPoint="GetWindowThreadProcessId")] static extern uint OwnerOf(IntPtr h,out uint process);
 [DllImport("dwmapi")] static extern int DwmGetWindowAttribute(IntPtr h,int which,out int value,int size);
 static readonly uint Me=OwnProcess();
 static uint OwnProcess(){using(var p=System.Diagnostics.Process.GetCurrentProcess())return (uint)p.Id;}
 static bool Ours(IntPtr h){uint p;OwnerOf(h,out p);return p==Me;}
 [DllImport("user32")] static extern IntPtr GetShellWindow();
 // Which of these windows, listed from the front to the back, the person was working in: the first ordinary one. One that
 // always stays on top, such as a small film or the Task Manager, says little about that: it only counts before the desktop.
 internal enum Kind{Ordinary,OnTop,Desktop}
 internal static int WorkedIn(IList<Kind> windows){
    foreach(var k in new[]{Kind.Ordinary,Kind.OnTop,Kind.Desktop}){int i=windows.IndexOf(k);if(i>=0)return i;}
    return -1;
 }
 // The window of another program that the person was working in.
 internal static IntPtr Behind(){
    var found=new List<IntPtr>();var kinds=new List<Kind>();var desktop=GetShellWindow();
    for(var h=GetTopWindow(IntPtr.Zero);h!=IntPtr.Zero;h=GetWindow(h,2)){
        int hidden;if(!IsWindowVisible(h)||IsIconic(h)||GetWindowTextLength(h)==0||Ours(h))continue;
        // 0x80 and 0x08000000: helper windows and those that never take the keyboard. 14: on another desktop, or asleep.
        if((WindowStyle(h,-20)&0x08000080)!=0||DwmGetWindowAttribute(h,14,out hidden,4)==0&&hidden!=0)continue;
        found.Add(h);kinds.Add(h==desktop?Kind.Desktop:(WindowStyle(h,-20)&8)!=0?Kind.OnTop:Kind.Ordinary);
        if(kinds[kinds.Count-1]==Kind.Ordinary)break;
    }
    int i=WorkedIn(kinds);return i<0?IntPtr.Zero:found[i];
 }
 [DllImport("user32")] static extern bool AllowSetForegroundWindow(int process);
 [DllImport("user32",CharSet=CharSet.Unicode)] static extern bool SetProp(IntPtr h,string name,IntPtr value);
 const long Marker=0x44445645;
 const int NoActivate=0x08000000,Transparent=32;
 readonly DispatcherTimer restore=new DispatcherTimer{Interval=TimeSpan.FromMilliseconds(95)};
 readonly Window main=Load("Main"),pill=Load("Pill");
 IntPtr handle,target;
 TextBox entry,task;
 LogView output;
 static string config;
 string status="Ready",state="",prompt="";
 bool editing,paused,continuing;
 // The key listener reads these from its own thread.
 volatile bool active,closing;
 volatile bool cancel;
 volatile Engine engine;
 volatile Emergency guard;
 static Button Btn(Window w,string name){return (Button)w.FindName(name);}
 static void Show(Window w,string name,bool visible){((UIElement)w.FindName(name)).Visibility=visible?Visibility.Visible:Visibility.Collapsed;}
 void Style(int bit,bool add){
    int old=GetWindowLong(handle,-20),next=add?old|bit:old&~bit;
    if(old!=next)SetWindowLong(handle,-20,next);
 }
 IntPtr Hook(IntPtr h,int msg,IntPtr a,IntPtr b,ref bool handled){
    if(msg==0x312 && a.ToInt32()==912 && h==handle){handled=true;if(!active||!voice)Listen();return IntPtr.Zero;}
    if(h==handle && msg==0x8000+173 && a.ToInt64()==Marker && active){
        Style(Transparent,true);restore.Stop();restore.Start();handled=true;return new IntPtr(1);
    }
    if(h==handle && msg==0x21 && !entry.IsVisible){
        handled=true;return new IntPtr(3);
    }
    if(((msg>=0x200 && msg<=0x20e)||(msg>=0x100 && msg<=0x109)) && GetMessageExtraInfo().ToInt64()==Marker)handled=true;
    return IntPtr.Zero;
 }
 void Publish(){
    var g=guard;var button=Btn(pill,"Stop");
    if(g==null)return;
    // With the pill hidden there is no Stop button on it to watch.
    if(!button.IsVisible || button.ActualWidth==0){g.PublishButton(IntPtr.Zero,0,0,0,0);return;}
    var a=button.PointToScreen(new Point());
    var b=button.PointToScreen(new Point(button.ActualWidth,button.ActualHeight));
    g.PublishButton(handle,(int)a.X,(int)a.Y,(int)b.X,(int)b.Y);
 }
 void Draw(){
    bool input=(!active&&!voice&&pillOpen)||editing;
    ((TextBlock)pill.FindName("Status")).Text=status+(active&&rounds!=0?"  \u00B7  "+(rounds>0?round+"/"+rounds:"round "+round):"");TaskBadge();DrawRepeat();
    foreach(var w in new[]{main,pill}){
        Show(w,"Stop",active);Show(w,"Pause",active&&!editing&&!between);Show(w,"Run",w==main?!active||editing:input);
        Btn(w,"Pause").ToolTip=paused?"Resume":"Pause";
    }
    Btn(main,"Pause").Content=paused?"Resume":"Pause";
    Btn(pill,"Pause").Content=paused?"\uE768":"\uE769";
    Btn(pill,"Edit").Content=editing?"\uE711":"\uE70F";
    Btn(pill,"Edit").ToolTip=editing?"Cancel edit and pause":active?"Change the task":pillOpen?"Hide the task box":"Type a task";
    Show(pill,"Edit",active?!between&&(!paused&&next!=false||editing):!voice);Show(pill,"Entry",input);Show(pill,"Status",!input);
    ((System.Windows.Shapes.Shape)pill.FindName("Dot")).Fill=Paint(paused||status=="Needs you"?"#FBBF24":active?"#8B7CFF":status=="Failed"?"#F87171":"#34D399");
    Show(pill,"Hint",input && entry.Text.Length==0);
    task.IsReadOnly=active&&!editing;
    DrawVoice();DrawTeach();
    Style(NoActivate,!input||teach!=TeachState.Off);
    pill.UpdateLayout();Publish();
 }
 internal static System.Windows.Media.Brush Paint(string hex){hex=Theme.Color(hex);var b=(System.Windows.Media.Brush)new System.Windows.Media.BrushConverter().ConvertFromString(hex);b.Freeze();return b;}
 readonly System.Text.StringBuilder pending=new System.Text.StringBuilder();
 void Line(string tag,string s,string kind="SYS"){
    Flush();Write(tag,s,kind);
 }
 void Write(string tag,string s,string kind){Journal.Write(tag=="TASK"&&kind=="OUT"?"AI":tag,(kind=="DANGER"?"ERROR: ":kind=="WARN"?"WARNING: ":"")+s);ActivityLine(tag,s,kind);output.Append(tag,s,kind,Check("ChkAutoScroll"));}
 // The answer arrives in pieces; the console shows whole lines.
 void Answer(string s){
    pending.Append(s.Replace("\r",""));
    while(true){
        var all=pending.ToString();int i=all.IndexOf('\n');if(i<0)return;
        pending.Remove(0,i+1);if(i>0){Write("TASK",all.Substring(0,i),"OUT");Progress(all.Substring(0,i));}
    }
 }
 void Flush(){var s=pending.ToString();pending.Clear();if(s.Trim().Length>0){Write("TASK",s,"OUT");Progress(s);}}
 volatile Emergency.Source stopCause=Emergency.Source.Button;
 void Stop(Emergency.Source cause=Emergency.Source.Button){Quiet();if(!active)return;stopCause=cause;cancel=true;var g=guard;if(g!=null)g.Stop(cause);}
 void Send(Engine.Op op,string s=""){
    try{var e=engine;if(e==null||cancel)return;e.Send(op,s);}
    catch(InvalidOperationException){Line("TASK","The session ended before the command arrived.");}
 }
 static readonly System.Text.RegularExpressions.Regex SameAgain=new System.Text.RegularExpressions.Regex(@"^\s*(do (it|that|this) again|again|repeat( it| that)?)[.!]?\s*$",System.Text.RegularExpressions.RegexOptions.IgnoreCase);
 string front="";
 void Run(string s,bool listen=false,bool again=false){
    if(!listen && string.IsNullOrWhiteSpace(s)|| (active&&!editing))return;
    if(teach!=TeachState.Off){Line("TEACH","Teaching is on. Click Done or the X on the pill first.","WARN");return;}
    if(!active&&!listen&&!again&&prompt.Length>0&&SameAgain.IsMatch(s)){s=prompt;Line("TASK","Doing the last task again.");}
    if(!active&&!again&&!PlanRepeat(listen))return;
    if(!active&&!again){handover=nextHandover;nextHandover="";}
    prompt=s.Trim();task.Text=prompt;entry.Clear();
    if(active){editing=false;Send(Engine.Op.Command,prompt);Line("TASK","New instruction: "+prompt,"CMD");Remember(prompt);Progress("New instruction: "+prompt);}
    else{
        next=null;spoke=false;pillOpen=true;Quiet();voice=listen;cardError="";HideCard();JournalRun(listen);rechecking=false;offline=0;if(toggle!=null)toggle.Renew();muted=false;relay.Muted=false;speechNow=speech;relay.Model=speech=="online"?"small":speech;relay.Names=Names.Split(saved.Get("names",""));hushed=false;Environment.SetEnvironmentVariable("DESKPILOT_SPEECH",speech);Environment.SetEnvironmentVariable("DESKPILOT_LEARNED",LearnedFile);Environment.SetEnvironmentVariable("DESKPILOT_CLICKCHECK",aim);Environment.SetEnvironmentVariable("DESKPILOT_READER",Check("ChkReadPages")?"1":"0");Environment.SetEnvironmentVariable("DESKPILOT_RING",saved.Get("clickRing",true)?"1":"0");Environment.SetEnvironmentVariable("DESKPILOT_LIST",saved.Get("clickList",true)?"1":"0");Environment.SetEnvironmentVariable("DESKPILOT_QUICK",Check("ChkQuick")?"1":"0");pcSound=Check("ChkPcSound");Environment.SetEnvironmentVariable("DESKPILOT_PCSOUND",pcSound?"1":"0");Environment.SetEnvironmentVariable("DESKPILOT_CODEX",settings.Provider==Codex.Service?Codex.Find():"");var effort=EffortNow();Environment.SetEnvironmentVariable("DESKPILOT_EFFORT",effort);Environment.SetEnvironmentVariable("DESKPILOT_BACKUP",StrongerFor(backup,settings.Provider,settings.Model));Environment.SetEnvironmentVariable("DESKPILOT_STRONGER",StrongerFor(stronger,settings.Provider,settings.Model));Environment.SetEnvironmentVariable("DESKPILOT_ROUTE",pace=="turbo"?"throughput":"");Environment.SetEnvironmentVariable("DESKPILOT_STEPS",pace=="fastest"||pace=="turbo"?"1":"");front=listen||target==IntPtr.Zero?"":Lesson.Title(target);reply.Clear();active=true;cancel=false;continuing=false;state="";Line("TASK",listen?"Listening for a spoken task.":again?RoundName+": "+prompt:"Task: "+prompt,"CMD");between=again;if(!again){BeginRun(listen);if(effort.Length>0)Line("TASK","Thinking level: "+(effort=="none"?"off":effort)+" (Speed: "+Array.Find(PaceChoices,x=>x[0]==pace)[1]+").");}
        placed=false;gone=DateTime.UtcNow;ThreadPool.QueueUserWorkItem(delegate{Worker();});
    }
    status=listen?"Starting voice...":"Starting...";Draw();if(again){placed=true;return;}
#if !FIXTURE
    // Typed in the main window: the page is the window behind it, not the one that was in front when the pill was last clicked.
    if(main.IsActive){target=IntPtr.Zero;minimised=true;main.WindowState=WindowState.Minimized;gone=DateTime.UtcNow.AddMilliseconds(300);}
    if(Ours(target))target=IntPtr.Zero;
    // The pill can have the keyboard without a click on it, for example after a task. Then the AI would get
    // the buttons of the pill instead of the page.
    if(target==IntPtr.Zero||!IsWindow(target)){var at=GetForegroundWindow();target=at==IntPtr.Zero||Ours(at)?Behind():IntPtr.Zero;if(target!=IntPtr.Zero)Line("SYS","Gave the keyboard back to the window behind DeskPilot.");}
    if(target!=IntPtr.Zero)SetForegroundWindow(target);
    target=IntPtr.Zero;placed=true;StartReplay();
#endif
 }
 // The engine takes its first picture almost at once. It must show the page, not this window on its way out, and the
 // buttons it lists must not be those of the pill. Gives up after 0.6 seconds, because there may be no other window.
 volatile bool placed;
 DateTime gone;
 internal static bool Clear(bool placed,DateTime gone,DateTime now,bool other){return placed&&now>=gone&&other;}
 void WaitForPage(){
    var clock=System.Diagnostics.Stopwatch.StartNew();bool clear=false;
    while(!cancel&&clock.ElapsedMilliseconds<600){
        var front=GetForegroundWindow();clear=Clear(placed,gone,DateTime.UtcNow,front!=IntPtr.Zero&&!Ours(front));
        if(clear)break;Thread.Sleep(10);
    }
    Journal.Write("RUN",(clear?"The page was in front after ":"No other window came to the front within ")+clock.ElapsedMilliseconds+" ms.");
 }
 void Post(Action f){main.Dispatcher.BeginInvoke(f);}
 // DeskPilot was started a second time. During a task the window stays out of the AI's way.
 void ComeForward(){
    if(closing||teach!=TeachState.Off)return;
    if(active){Line("SYS","DeskPilot is already running. The window comes back when this task ends.");return;}
    minimised=false;if(main.WindowState==WindowState.Minimized)main.WindowState=WindowState.Normal;
    main.Activate();SetForegroundWindow(new WindowInteropHelper(main).Handle);
 }
 // Windows counts this per thread, so only the thread of the run may ask for it and take it back. A spoken session
 // that only listens lets the screen go dark as usual.
 volatile bool keepAwake=true;
 bool awake;
 void KeepAwake(){
    bool want=keepAwake&&(!voice||state=="running"||state=="reviewing");if(want==awake)return;
    StayAwake(want);awake=want;
 }
 // Skills from files that fit this task.
 List<string[]> FromFiles(){
    var use=SkillFiles.For(SkillFiles.All(SkillFiles.Folder),saved.Skills.ToArray(),prompt,voice);
    if(use.Count>0){var names=string.Join(", ",use.Select(x=>x[0]).ToArray());Post(delegate{Line("MEMORY","Skill files for this task: "+names+".");});}
    return use;
 }
#if !FIXTURE
 void NoSpeech(){
    var why=relay.LastError;
    Post(delegate{Line("VOICE","Speech recognition unavailable. "+why+" The voice task was ended. Retry or select Text Only.","WARN");if(run!=null)run.Error="Speech recognition unavailable.";});
 }
#endif
 void Worker(){
    string final="failed",source="Stop button";Emergency g=null;Engine e=null;
    System.Threading.Tasks.Task<bool> ready=null,ear=null;System.Diagnostics.Stopwatch loading=null;
    KeepAwake();
    try{
        if(round>1&&!WaitRound(ref source)){final="stopped";return;}
        if(manual||recording){Post(delegate{Line("RECORD","Ending the screen recording first; a run and the recorder cannot share the desktop.");});RecorderOff();Post(delegate{SetRecording("IDLE","");});}
        #if !FIXTURE
        if(voice&&speechNow=="online")Post(delegate{Line("VOICE","Using online speech recognition: what you say is sent to OpenRouter.");});
        else if(voice){
            // The microphone does not wait for the model: what is said meanwhile is kept and understood once it is there.
            // Until 0.7.0.49 it waited three seconds, and the first words were lost.
            loading=System.Diagnostics.Stopwatch.StartNew();
            if(relay.StartRelay())ready=relay.BeginStartup(25000);
            if(ready==null||ready.Wait(0)&&!ready.Result){NoSpeech();return;}
            var there=ready.IsCompleted;
            Post(delegate{Line("VOICE","Speech recognition on this PC: "+SpeechName(speechNow)+(there?".":". It is still loading, but you can already talk."));});
        }
#endif
#if !FIXTURE
        if(pcSound){
            bool open=relay.StartRelay();if(open&&ready==null)ear=relay.BeginStartup(25000);
            Post(delegate{if(open)Line("VOICE","The AI hears what this PC plays, as words.");else Line("VOICE","The sound of this PC cannot be understood: the speech port is in use.","WARN");});
        }
#endif
#if !FIXTURE
        if(!voice)WaitForPage();
#endif
        if(cancel){final="stopped";return;}
        e=new Engine(config,RoundText(prompt),Notes(saved.Rules,Fitting(saved.Skills,front,prompt).Concat(FromFiles())),voice);
        engine=e;g=new Emergency(e);guard=g;
        var b=bridge;bridge=null;if(b!=null){if((int)b.Trigger!=0)g.Stop(b.Trigger);b.Dispose();}
        if(cancel)g.Stop(stopCause);
        Post(Publish);
        while(true){
            KeepAwake();
#if !FIXTURE
            // A typed task goes on without the sound of the PC, but the user should know.
            if(ear!=null&&ear.IsCompleted){
                var deaf=ear.IsFaulted||!ear.Result;var why=relay.LastError;var notice=relay.Notice;ear=null;
                if(deaf)Post(delegate{Line("VOICE","The sound of this PC cannot be understood: speech recognition did not start. "+why+" The task goes on without it.","WARN");});
                else if(notice!=null)Post(delegate{Line("VOICE",notice,"WARN");});
            }
            if(ready!=null&&ready.IsCompleted){
                var ok=ready.Result;var told=relay.Notice;var took=loading.ElapsedMilliseconds;ready=null;
                if(told!=null)Post(delegate{Line("VOICE",told,"WARN");});
                if(!ok){NoSpeech();e.Stop();}
                else if(took>400)Post(delegate{Line("VOICE","The speech model is loaded, "+took+" ms after the start.");});
            }
#endif
            var item=e.Poll();
            if(item!=null){
                if((string)item["event"]=="finished")final=(string)item["result"];
                else Post(delegate{Event(item);});
            }else if(e.Done){
                var tail=e.Poll();
                if(tail==null)break;
                if((string)tail["event"]=="finished")final=(string)tail["result"];
                else Post(delegate{Event(tail);});
            }else Thread.Sleep(10);
        }
#if FIXTURE
        var sinceStop=g.SinceStop;if(sinceStop>=0)Console.WriteLine("stopped in "+sinceStop+" ms");
#endif
        if((int)g.Trigger!=0){final="stopped";source=Emergency.Name(g.Trigger);}
    }catch(Exception ex){
        if(g!=null)g.Stop(Emergency.Source.Worker);else if(e!=null)e.Stop();
        var reason=ex.Message;Post(delegate{Line("TASK","Could not start or monitor the engine: "+reason,"DANGER");if(run!=null&&run.Error.Length==0)run.Error="The engine could not be started.";});
    }finally{
        var old=bridge;bridge=null;if(old!=null)old.Dispose();
        // The stop keys stay watched until the next round has its own guard.
        if(rounds!=0&&g!=null&&!cancel&&final!="stopped")try{bridge=new Emergency(null);}catch(InvalidOperationException){}
        bool hit=g!=null&&(int)g.Trigger!=0;
        if(g!=null)g.Dispose();
        if(awake){StayAwake(false);awake=false;}
        Post(delegate{
            // Escape or the hotkey, pressed while switching to Voice Mode, means stop: do not start listening.
            bool speak=speakNext&&!closing&&source=="Stop button";speakNext=false;if(speak&&final=="stopped")source="switched to Voice Mode";
            // Stopped after the answer, while only our check was left: the task was done.
            if(final=="stopped"&&rechecking)final="completed";
            bool more=!speak&&Another(final,hit);
            // Whatever goes wrong while the result is shown, the window must not stay in "running" for good.
            Safely("Showing the result",()=>{
#if FIXTURE
                if(atEnd!=null)atEnd();
#endif
                Journal.Write("RUN","---- run ends: "+final+(final=="stopped"?" ("+source+")":"")+" ----");
                if(final=="stopped"||final=="ended")HideCard();else if(final=="failed"||!spoke)ReplyCard(final,reply.ToString());
                Quiet();Flush();if(more)reply.Clear();else if(!spoke||final=="stopped")SpeakReply(final);
            });
            if(next.HasValue)voice=next.Value;next=null;muted=false;SyncRelay();entry.Clear();engine=null;guard=bridge;active=paused=editing=continuing=false;
            status=final=="completed"?"Done":final=="needs_input"?"Needs you":final=="stopped"?"Stopped":final=="ended"?"Ready":"Failed";
            Safely("Saving the run",()=>{Line("TASK",final=="ended"?"Voice session closed.":"Run ended: "+status+".");EndRun(final,source,more);});
            if(more){round++;Run(prompt,false,true);return;}
            ThreadPool.QueueUserWorkItem(delegate{Thread.Sleep(600);if(!active)Saber.Rest();});
            guard=null;SeriesDone();RestoreMain();Draw();
            if(closing)main.Close();else if(speak)Run("",true);
        });
    }
 }
 void Event(Dictionary<string,object> item){
    switch((string)item["event"]){
      case "answer": reply.Append((string)item["text"]);Answer((string)item["text"]);return;
      case "turn": rechecking=false;Flush();ReplyCard((string)item["result"],reply.ToString());if(rounds==0)SpeakReply((string)item["result"]);return;
      // The answer is there. Only the question whether everything is done is still open.
      case "checking": Flush();rechecking=true;ReplyCard("completed",reply.ToString());Line("TASK","The answer is ready. Checking once that nothing was missed; you can stop now if it is.");return;
      case "step": rechecking=false;Flush();StepRow((Dictionary<string,object>)item["step"]);return;
      case "log": Journal.Write("ENGINE",(string)item["text"]);PassedOver((string)item["text"]);return;
      case "network": Line("NETWORK",Hide((string)item["text"]),(bool)item["waiting"]?"WARN":"SYS");Offline((bool)item["waiting"]);return;
      case "heard": Hear((string)item["text"]);return;
      case "click": Tick();return;
      case "swing": Swoosh();return;
      case "aim": Line("CLICK",Hide((string)item["text"]),"WARN");return;
      case "quick": Line("QUICK",Hide((string)item["text"]),"SYS");return;
      case "read": Line("READ",Hide((string)item["text"]),"SYS");return;
      case "learned": Line("MEMORY",(bool)item["fresh"]?"Remembered how this was done, for the next time.":"Done before. Using what worked then.");return;
      case "level": Level(Convert.ToInt32(item["value"]));return;
      case "mute": muted=(bool)item["muted"];if(next!=false)Line("VOICE",muted?"Microphone muted: DeskPilot ignores what it hears until you unmute on the pill.":"Microphone unmuted: DeskPilot is listening again.");SyncRelay();Draw();return;
      case "error": rechecking=false;if((""+item["reason"])=="Model deadline exceeded")item["reason"]="The AI did not answer within the time limit.";item["reason"]=Hide(""+item["reason"]);Line("TASK",""+item["reason"],"DANGER");cardError=""+item["reason"];if(run!=null)run.Error=cardError;return;
      case "rejected": continuing=false;Journal.Write("REJECTED","command "+item["op"]+" in state "+state);Line("TASK","That is not available right now.","WARN");return;
      case "state":break;
      default:return;
    }
    Journal.Write("PHASE",(state.Length>0?state:"start")+" -> "+item["state"]+(item.ContainsKey("pause")&&item["pause"]!=null?", cause "+item["pause"]:""));
    bool asked=state=="reviewing";state=(string)item["state"];if(state=="running")spoke=false;paused=state=="paused";offline=0;if(state!="running")rechecking=false;if(run!=null){run.Worked|=state=="running";run.WasPaused=paused;}editing=state=="editing";
    status=rechecking&&state=="running"?"Double-checking":char.ToUpperInvariant(state[0])+state.Substring(1);
    if(paused && item.ContainsKey("pause")){
        // Only a click on Confirm leads to this pause: the screen moved on before the step could run. Nothing was
        // done, so let the AI look again. A new step that needs confirming gets its own card.
        if((""+item["pause"])=="Review(TargetChanged)"){continuing=true;Line("TASK","The screen changed before the confirmed step could run. Looking again and carrying on.","WARN");Send(Engine.Op.Resume);}
        else if((""+item["pause"])=="Review(Expired)")Line("CONFIRM","Nobody confirmed in time, so that step was not done. Press Resume to let the AI try it again.","WARN");
        else if(asked&&(""+item["pause"])=="Operator")Line("CONFIRM","That step was cancelled and was not done: Cancel or Pause was used, or Confirm was clicked just after the card's time ran out. Press Resume to let the AI try it again.","WARN");
        else Line("TASK",(item["pause"]==null?"Paused.":"Paused ("+item["pause"]+").")+" Press Resume to go on.","WARN");
        var cause=""+item["pause"];
        // The person's own Pause needs no explanation.
        if(!continuing&&cause!="Operator")ShowCard("PAUSED",cause=="Review(Expired)"?"Nobody confirmed in time, so that step was not done.":cardError.Length>0?Friendly(cardError):"The task is waiting."+(cause.Length>0?" Reason: "+cause+".":""),"#FBBF24",true,0);
    }
    if(state=="running"&&!rechecking||state=="editing"){cardError="";HideCard();}
    if(state=="reviewing"&&(DateTime.Now-confirmAt).TotalSeconds>3){confirmAt=DateTime.Now;Line("CONFIRM","The engine is asking you to confirm an action.","WARN");Alert();}
    if(continuing && (state=="ready"||state=="listening")){
        continuing=false;Send(Engine.Op.Command,"Continue the same task from where you paused. Stop if complete or blocked.");
    }
    Draw();
    if(!editing && active)entry.Clear();
    if(editing){
        entry.Text=prompt;
#if !FIXTURE
        pill.Activate();entry.Focus();entry.SelectAll();
#endif
    }
 }
 void Start(bool recovered,bool again){
    task=(TextBox)main.FindName("Task");entry=(TextBox)pill.FindName("Task");output=new LogView((RichTextBox)main.FindName("Output"));
    target=GetForegroundWindow();
#if FIXTURE
    main.ShowActivated=false;
#endif
    voice=saved.Get("runMode","text")=="voice";
    SetupShell();SetupSettings();SetupHistory();SetupVoice();SetupCard();SetupTabs();SetupToggle();SetupSaber();StartJournal();
    if(recovered)Line("STOP",Emergency.RecoveryMessage,"WARN");
    main.Closing+=(s,e)=>{
        if(!MayClose()){e.Cancel=true;return;}
        SaveState();closing=true;TeachCancel(false);
        if(active){e.Cancel=true;Stop(Emergency.Source.Closing);}else{second.Stop();recorder.Dispose();pill.Close();}
    };
    // Until the last task has really stopped, Shift+Space can still stop it.
    main.Closed+=(s,e)=>{if(toggle!=null)toggle.Dispose();};
    pill.Closing+=(s,e)=>{if(main.IsVisible && (!closing || active)){e.Cancel=true;main.Dispatcher.BeginInvoke(new Action(()=>{main.Close();}));}};

    pill.Left=SystemParameters.WorkArea.Left+(SystemParameters.WorkArea.Width-pill.Width)/2;
    pill.Top=SystemParameters.WorkArea.Top+8;
    handle=new WindowInteropHelper(pill).EnsureHandle();
    foreach(var w in new[]{main,pill}){
        HwndSource.FromHwnd(new WindowInteropHelper(w).EnsureHandle()).AddHook(Hook);
        Btn(w,"Stop").Click+=(s,e)=>{speakNext=false;Stop();};
        if(w==pill)Btn(w,"Repeat").Click+=(s,e)=>RepeatNow();
        Btn(w,"Pause").Click+=(s,e)=>{continuing=paused;Send(paused?Engine.Op.Resume:Engine.Op.Pause);};
        Btn(w,"Run").Click+=(s,e)=>{if(!active&&voice)Listen();else Run(w==pill?entry.Text:task.Text);};
    }
    if(!SetWindowDisplayAffinity(handle,17)||!SetProp(handle,"DeskDive.Pill",handle)||!SetProp(handle,"DeskPilot.ExternalPill",handle))throw new InvalidOperationException();
    restore.Tick+=(s,e)=>{restore.Stop();Style(Transparent,false);};
    Btn(pill,"Edit").Click+=(s,e)=>{
        if(!active){pillOpen=!pillOpen;Draw();if(pillOpen){pill.Activate();entry.Focus();}return;}
#if !FIXTURE
        if(editing && target!=IntPtr.Zero)SetForegroundWindow(target);
#endif
        Send(editing?Engine.Op.CancelEdit:Engine.Op.Edit);
    };
    pill.LocationChanged+=(s,e)=>Publish();
    pill.LayoutUpdated+=(s,e)=>Publish();
    ((UIElement)pill.FindName("Grip")).MouseLeftButtonDown+=(s,e)=>{if(e.ButtonState==MouseButtonState.Pressed)pill.DragMove();};
    pill.PreviewMouseDown+=(s,e)=>{var h=GetForegroundWindow();if(h!=handle)target=Ours(h)?IntPtr.Zero:h;};
    entry.TextChanged+=(s,e)=>Show(pill,"Hint",entry.IsVisible&&entry.Text.Length==0);
    entry.PreviewKeyDown+=(s,e)=>{
        if(e.Key==Key.Return){e.Handled=true;Run(entry.Text);}
        else if(e.Key==Key.Escape&&!active){e.Handled=true;if(entry.Text.Length>0)entry.Clear();else{pillOpen=false;Draw();}}
    };
    task.PreviewKeyDown+=(s,e)=>{if(!task.IsReadOnly && e.Key==Key.Return && Keyboard.Modifiers!=ModifierKeys.Shift){e.Handled=true;Run(task.Text);}};
    RegisterVoice();main.Show();ShowPill();Draw();Started(again);
#if FIXTURE
    Test();
#else
    pill.Activate();entry.Focus();
#endif
 }
 [STAThread] public static int Main(string[] args){
    bool again=args.Length==1&&args[0]==ThemeRestart,recovered=Emergency.Recover(args),first;
    // Any other words are a command, such as "doctor". It runs in this short-lived copy and never opens a window.
    if(args.Length>0&&!again&&!recovered){
        if(args[0]=="ui"||args[0]=="tui"){AllocConsole();Console.Title="DeskPilot AI";}
        return Engine.Command();
    }
    #if FIXTURE
    const string instance="Local\\DeskPilotFixture070";
#else
    const string instance="Local\\DeskPilotPreview070";
#endif
    using(var mutex=new Mutex(true,instance,out first)){
        if(!first&&again)try{first=mutex.WaitOne(15000);}catch(AbandonedMutexException){first=true;}
        bool fresh;var show=new EventWaitHandle(false,EventResetMode.AutoReset,instance+"Show",out fresh);
        // Already running: bring that window forward instead of appearing to do nothing.
        if(!first){AllowSetForegroundWindow(-1);show.Set();return 2;}
        var app=new Application{ShutdownMode=ShutdownMode.OnMainWindowClose};
        try{
            
#if FIXTURE
            config=Smoke.Fixture();Smoke.Instant(config);Smoke.Learn(config);State.Own=Path.Combine(Path.GetDirectoryName(config),"gui-state.json");
#else
            config=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),@".config\deskdive\deskdive.toml");
#endif
            
#if FIXTURE
            if(Environment.GetEnvironmentVariable("DP_THEME")=="light")File.WriteAllText(State.Own,"{\"theme\":\"light\"}");
#endif
            var state=State.Load();Theme.Light=state.Get("theme","dark")=="light";
            var p=new Program{saved=state};app.MainWindow=p.main;
            #if !FIXTURE
            AppDomain.CurrentDomain.UnhandledException+=(s,e)=>Journal.Write("CRASH",""+e.ExceptionObject);
            app.DispatcherUnhandledException+=(s,e)=>{e.Handled=true;p.Line("ERROR","Unexpected problem: "+e.Exception.Message,"DANGER");Journal.Write("ERROR",e.Exception.ToString());};
#endif
            ThreadPool.RegisterWaitForSingleObject(show,(s,late)=>p.Post(p.ComeForward),null,-1,false);
            p.Start(recovered,again);var code=app.Run();Journal.Write("PROGRAM","==== DeskPilot closed normally ====");return code;
        }catch(Exception ex){
#if FIXTURE
            Console.WriteLine(ex.GetType().Name+": "+ex.Message+"\n"+string.Join("\n",(ex.StackTrace??"").Split('\n'),0,Math.Min(4,(ex.StackTrace??"").Split('\n').Length)));
#else
            GC.KeepAlive(ex);MessageBox.Show("DeskPilot could not start safely. Check the preview files and Windows screen capture support.","DeskPilot AI");
#endif
            return 1;
        }
    }
 }
}
}
