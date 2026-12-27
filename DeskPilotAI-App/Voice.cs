using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using System.Runtime.InteropServices;
using System.Speech.Synthesis;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Shapes;
using System.Windows.Interop;
using Microsoft.Win32;
using DeskPilotSpeech;
namespace DeskPilot {
internal sealed partial class Program {
 [DllImport("user32")] static extern bool RegisterHotKey(IntPtr h,int id,uint mods,uint key);
 [DllImport("user32")] static extern bool UnregisterHotKey(IntPtr h,int id);
 readonly SpeechHost relay=new SpeechHost(System.IO.Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"whisper"));
 readonly StringBuilder reply=new StringBuilder();
 SpeechSynthesizer speaker=null;
 Prompt talking;
 bool voice,muted,pillOpen=true,spoke;
 // Mode chosen while a run is active. It takes effect when the run ends; null means no change.
 bool? next;
 // Voice was chosen while a typed task was working: stop that task, then listen.
 bool speakNext;
 State saved;
 string voiceKey="";
 bool Mic {get{return voice&&active&&next!=false;}}
 bool ShownVoice {get{return next??voice;}}
 readonly int[] levels=new int[32];
 bool Check(string id){return ((CheckBox)main.FindName(id)).IsChecked==true;}
 void Label(string id,string s){((TextBlock)main.FindName(id)).Text=s;}
 RadioButton Mode(bool v){return (RadioButton)main.FindName(v?"RdoVoiceMode":"RdoTextOnly");}
 void RegisterVoice(){
#if !FIXTURE
    foreach(var text in new[]{saved.Get("voiceHotkey",""),"Ctrl+Alt+Space","Ctrl+Alt+V"}){
        var key=Shortcut.Parse(text);
        if(key!=null&&RegisterHotKey(handle,912,key.Mods|0x4000,key.Key)){voiceKey=key.Text;break;}
    }
    if(voiceKey.Length>0)Line("HOTKEY","Voice hotkey: "+voiceKey+" (from any window: press to speak a task).");
    else Line("HOTKEY","No voice hotkey could be registered (the key combinations are taken by other apps). Use Voice Mode + Run Task instead.");
#endif
    Label("LblFooterRight",voiceKey.Length>0?"Voice: "+voiceKey:"Voice shortcut unavailable");
 }
 // Speech recognition: "parakeet", "small" and "large" run on this PC, "online" uses the saved OpenRouter key inside the engine.
 static readonly string[][] SpeechChoices={
    new[]{"parakeet","Speech: Parakeet","Runs on this PC. Fast, good with names, English only."},
    new[]{"small","Speech: Whisper Small","Runs on this PC. Fast, but often wrong with names."},
    new[]{"large","Speech: Whisper Large","Runs on this PC. Better with names, takes a few seconds. Needs one extra download, see README."},
    new[]{"online","Speech: Online (OpenRouter)","Sends what you say to OpenRouter with your saved OpenRouter key and costs a little per use. DeskPilot asks for services that do not store recordings."}};
 string speech="small",speechNow="small";
 bool hushed;
 void SetupSpeech(){
    var c=(ComboBox)main.FindName("CmbSpeech");
    speech=saved.Get("speech","small");
    // Parakeet is the default wherever it is installed. A choice made after that stays.
    if(relay.HasParakeet&&!saved.Get("parakeetSeen",false)){if(speech!="online")speech="parakeet";saved.Data["parakeetSeen"]=true;}
    if(!SpeechChoices.Any(x=>x[0]==speech)||!SpeechReady(speech))speech="small";
    foreach(var x in SpeechChoices)c.Items.Add(new ComboBoxItem{Content=x[1],Tag=x[0],ToolTip=x[2],IsEnabled=SpeechReady(x[0])});
    c.SelectedIndex=Array.FindIndex(SpeechChoices,x=>x[0]==speech);
    c.SelectionChanged+=(s,e)=>{
        if(c.SelectedIndex<0)return;
        var x=SpeechChoices[c.SelectedIndex];speech=x[0];SaveState();SpeechFooter();WarmSpeech();
        Line("VOICE",x[1]+". "+x[2]+(voice&&active?" Takes effect at the next voice task.":""));
    };
    SpeechFooter();WarmSpeech();
 }
 // Loading takes about three seconds. Whoever talks to DeskPilot finds the model ready.
 void WarmSpeech(){
#if !FIXTURE
    if(active||!saved.Get("pcSound",false)&&(speech=="online"||!(saved.Get("runMode","text")=="voice"||saved.Runs.Any(r=>r.Voice))))return;
    relay.Model=speech=="online"?"small":speech;relay.BeginStartup(25000);
#endif
 }
 bool SpeechReady(string x){return x=="large"?relay.HasLarge:x!="parakeet"||relay.HasParakeet;}
 static string SpeechName(string x){return x=="online"?"Online speech":x=="parakeet"?"Parakeet speech":x=="large"?"Whisper Large":"Whisper Small";}
 void SpeechFooter(){Label("LblFooterLeft","DeskPilot AI    /    Embedded engine    /    "+SpeechName(speech));}
 void Hear(string heard){
    if(heard.StartsWith("~"))Line("VOICE","Ignored background noise: "+heard.Substring(1));
    else if(heard.StartsWith("="))Line("VOICE","Sounded like \""+heard.Substring(1)+"\". A name from your list was put in.");
    else{Line("VOICE","Heard: \""+heard+"\"","OK");if(run!=null&&run.Voice&&run.Prompt.Length==0)run.Prompt="(spoken task) "+heard;}
 }
 void SetupVoice(){
    // Before anything saves the settings or writes them into the log: until then the choice here is only the built-in one.
    SetupSpeech();
    task.TextChanged+=(s,e)=>Show(main,"LblPromptPlaceholder",task.Text.Length==0);
    Mode(false).Click+=(s,e)=>TextMode();
    Mode(true).Click+=(s,e)=>VoiceMode();
    Btn(pill,"Mic").Click+=(s,e)=>Listen();
    Btn(pill,"Text").Click+=(s,e)=>TextMode();
    Btn(main,"BtnClearLog").Click+=(s,e)=>{output.Clear();Line("SYS","Console cleared.");};
    Btn(main,"BtnCopyLog").Click+=(s,e)=>{try{var log=output.Text;if(log.Trim().Length>0){Clipboard.SetText(log);Line("SYS","Console log copied to the clipboard.","OK");}}catch(Exception ex){Line("SYS","Clipboard copy failed: "+ex.Message,"WARN");}};
    Btn(main,"BtnSaveLog").Click+=(s,e)=>{
        var d=new SaveFileDialog{Filter="Text file|*.txt",FileName="deskpilot-log-"+DateTime.Now.ToString("yyyyMMdd-HHmmss")+".txt"};
        if(d.ShowDialog(main)==true)try{File.WriteAllText(d.FileName,output.Text,new UTF8Encoding(true));Line("SYS","Console log saved to "+d.FileName,"OK");}catch(Exception ex){Line("SYS","Could not save the log: "+ex.Message,"WARN");}
    };
    ((CheckBox)main.FindName("ChkSpeakReplies")).Unchecked+=(s,e)=>Quiet();
    // Ticking the box plays it once, so you know what to listen for.
    ((CheckBox)main.FindName("ChkClickSound")).Click+=(s,e)=>Tick();
    main.Closed+=(s,e)=>{
        UnregisterHotKey(handle,912);Quiet();
        if(speaker!=null)speaker.Dispose();
        relay.Dispose();
    };
    MakeBars((Canvas)main.FindName("CnvMicLevel"),32);
    MakeBars((Canvas)pill.FindName("Meter"),10);
 }
 void MakeBars(Canvas c,int count){
    for(int i=0;i<count;i++){
        var bar=new Rectangle{Width=3,Height=2,RadiusX=1.5,RadiusY=1.5,Fill=Brushes.MediumSlateBlue};
        Canvas.SetLeft(bar,5*i);Canvas.SetTop(bar,c.Height/2-1);c.Children.Add(bar);
    }
 }
 void Level(int n){
    Array.Copy(levels,1,levels,0,31);levels[31]=Math.Max(0,Math.Min(n,15));
    foreach(var c in new[]{(Canvas)main.FindName("CnvMicLevel"),(Canvas)pill.FindName("Meter")}){
        for(int i=0;i<c.Children.Count;i++){
            var b=(Rectangle)c.Children[i];b.Height=2+(c.Height-3)*levels[32-c.Children.Count+i]/15.0;
            Canvas.SetTop(b,(c.Height-b.Height)/2);
        }
    }
    string heard;
    while(relay.Heard.TryDequeue(out heard))Hear(heard);
 }
 // A short, soft tick with every click the AI makes. Much too short for Voice Mode to take it for speech.
 System.Media.SoundPlayer tick;bool noTick;
 internal int Ticks;
 void Tick(){
    if(!Check("ChkClickSound"))return;
    Ticks++;
#if !FIXTURE
    try{if(tick==null){tick=new System.Media.SoundPlayer(new MemoryStream(TickSound()));tick.Load();}tick.Play();}catch(Exception ex){tick=null;if(!noTick){noTick=true;Line("SOUND","Windows could not play the click sound: "+ex.Message,"WARN");}}
#endif
 }
 // 16-bit mono sound file: two falling tones that are gone after 25 ms, then silence so that no player cuts them off.
 internal static byte[] TickSound(){
    const int rate=44100,sound=rate/40,all=rate/10;
    using(var o=new MemoryStream())using(var w=new BinaryWriter(o)){
        w.Write(Encoding.ASCII.GetBytes("RIFF"));w.Write(36+all*2);w.Write(Encoding.ASCII.GetBytes("WAVEfmt "));w.Write(16);w.Write((short)1);w.Write((short)1);w.Write(rate);w.Write(rate*2);w.Write((short)2);w.Write((short)16);
        w.Write(Encoding.ASCII.GetBytes("data"));w.Write(all*2);
        for(int i=0;i<all;i++){
            double t=(double)i/rate,fade=i<sound?Math.Exp(-t*220)*(1-(double)i/sound):0;
            w.Write((short)(18000*fade*(0.7*Math.Sin(2*Math.PI*1800*t)+0.3*Math.Sin(2*Math.PI*3400*t))));
        }
        return o.ToArray();
    }
 }
 void DrawVoice(){
    Mode(ShownVoice).IsChecked=true;
    Btn(main,"Run").Content="\u25B6  Run Task";
    Show(main,"CmbSpeech",!active);Show(main,"BdrMicLevel",Mic);Show(pill,"Meter",Mic&&!editing);
    // The microphone icon always means "listen". Muted adds the circle with a slash.
    Show(pill,"Mic",!active||Mic);Show(pill,"MicSlash",Mic&&muted);Show(pill,"Muted",Mic&&muted&&!editing);
    Show(pill,"Text",Mic||!active&&voice);
    var mic=Btn(pill,"Mic");
    mic.IsEnabled=!active||guard!=null;
    mic.ToolTip=!Mic?"Speak a task"+(voiceKey.Length>0?" (voice hotkey: "+voiceKey+")":""):muted?"Muted. Click to unmute":"Mute the microphone";
    if(!active||muted){Array.Clear(levels,0,32);Level(0);}
    if(voice&&!active&&status=="Ready")((TextBlock)pill.FindName("Status")).Text="Click the mic to talk";
    if(active){
        Show(main,"BdrRunProgress",true);Label("LblRunHeading",rounds==0?state=="listening"?"LISTENING - SAY YOUR NEXT TASK":"NOW RUNNING":between?"NEXT: "+RoundName.ToUpperInvariant():RoundName.ToUpperInvariant());((TextBlock)main.FindName("LblRunHeading")).Foreground=Paint("#8B7CFF");
        Label("LblRunPrompt",run!=null&&run.Prompt.Length>0?run.Prompt:prompt.Length==0?"Spoken task":prompt);DrawRun();
    }
    if(Mic&&muted&&status=="Ready")((TextBlock)pill.FindName("Status")).Text="Voice";
    Show(main,"PrgRun",active&&!paused);
 }
 void Listen(){
    if(!active){Run("",true);return;}
    if(!voice){VoiceMode();return;}
    if(Mic&&guard!=null){Quiet();Send(muted?Engine.Op.Unmute:Engine.Op.Mute);}
 }
 void VoiceMode(){
    if(!active){voice=true;Draw();SaveState();return;}
    if(voice){
        if(next==false){next=null;if(!cancel)Send(Engine.Op.VoiceAgain);Line("VOICE","Listening again.");}
    }else{
        next=true;
        if(!speakNext&&!cancel){
            speakNext=true;Line("VOICE","Voice Mode: stopping the current task, then listening.");
            // An ordinary stop. The emergency one closes DeskPilot itself when the engine needs longer than 0.25 s.
            cancel=true;Quiet();var e=engine;
            if(e!=null)System.Threading.ThreadPool.QueueUserWorkItem(delegate{e.Stop();});
            status="Switching to voice...";
        }
    }
    Draw();
 }
 // Text Only turns the microphone off at once. A task that is still working finishes first.
 void TextMode(){
    if(!active){voice=false;pillOpen=true;Draw();SaveState();return;}
    if(!voice){next=null;speakNext=false;Draw();return;}
    if(next==false)return;
    next=false;Quiet();relay.Muted=true;muted=true;
    bool working=state=="running"||state=="reviewing"||state=="paused"||state=="editing";
    Line("VOICE","Text Only: the microphone is off"+(working?". The current task finishes, then the voice session closes.":" and the voice session is closing."));
    if(engine==null)Stop();else Send(Engine.Op.TextOnly);
    Draw();
 }
 void SyncRelay(){
    relay.Muted=muted||talking!=null||voice&&next==false;
    // Online speech and the sound of the PC are not muted by the relay, so the engine itself ignores DeskPilot's own voice.
    bool hush=talking!=null;
    if(active&&engine!=null&&(pcSound||voice&&speechNow=="online")&&hush!=hushed){hushed=hush;Send(hush?Engine.Op.Hush:Engine.Op.Unhush);}
 }
 void Quiet(){
    if(talking!=null){talking=null;try{speaker.SpeakAsyncCancelAll();}catch(InvalidOperationException){}}
    SyncRelay();
 }
 static string Swap(string s,string pattern,string with){return Regex.Replace(s,pattern,with,RegexOptions.IgnoreCase);}
 // Joins the answer's lines into plain sentences: no markdown marks, code fences or web addresses.
 internal static string Plain(string answer){
    var parts=new List<string>();
    foreach(var line in answer.Split('\n')){
        var t=Swap(Swap(line,@"^\s*DeskPilot AI:\s*",""),@"\b(TASK_COMPLETE|CONTINUE_TASK|NOTHING_LEFT|NEEDS_INPUT)\b:?","");
        t=Swap(Swap(t,@"^\s*(```.*|[-=_*|\s:]+)$",""),@"^\s*(#{1,6}|>|[-*+])\s+","");
        t=Swap(Swap(Swap(t,@"\[([^\]]+)\]\([^)]*\)","$1"),@"https?://\S+","link"),@"\*\*|__|`","");
        t=Swap(Swap(t,@"\s*\|\s*",", "),@"\s+"," ").Trim(' ',',');
        if(t.Length==0)continue;
        parts.Add(Regex.IsMatch(t,@"[.!?:;,][""')\]]?$")?t:t+".");
    }
    return string.Join(" ",parts.ToArray());
 }
 internal static string Spoken(string answer,string result,bool wasVoice){
    if(result=="ended")return "";
    if(result=="stopped")return wasVoice?"Stopped.":"";
    var t=Plain(answer);
    if(result=="completed"){if(t.Length==0)return "Done.";}
    else if(result!="needs_input")t=("The task did not finish. "+t).Trim();
    // About half a minute of speech; longer answers stop at a sentence end.
    const int max=400;
    if(t.Length>max){
        int cut=t.LastIndexOf(". ",max-1);
        if(cut<120)cut=t.LastIndexOf(' ',max-1);
        if(cut<1)cut=max-1;
        if(char.IsHighSurrogate(t[cut]))cut--;
        t=t.Substring(0,cut+1).TrimEnd()+" The rest is in the console.";
    }
    return t;
 }
 void SpeakReply(string result){
    var s=Spoken(reply.ToString(),result,voice);reply.Clear();spoke=true;
    if(closing||voice&&next==false||s.Length==0||!Check("ChkSpeakReplies"))return;
#if !FIXTURE
    try{
        if(speaker==null){
            speaker=new SpeechSynthesizer();
            speaker.SetOutputToDefaultAudioDevice();
            speaker.SpeakCompleted+=(sender,args)=>Post(delegate{
                if(args.Prompt==talking){talking=null;SyncRelay();}
            });
        }
        Quiet();relay.Muted=true;talking=speaker.SpeakAsync(s);SyncRelay();
    }catch(Exception){talking=null;SyncRelay();Line("VOICE","Could not read the reply aloud.");}
#endif
 }
}
}
