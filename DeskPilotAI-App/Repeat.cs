// Runs one typed task again and again. Every round is a fresh engine session; Stop, Escape and the hotkey end the whole series.
using System;
using System.Globalization;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
namespace DeskPilot {
internal sealed partial class Program {
 const string NothingLeft="NOTHING_LEFT";
 const int Endless=-1,MaxRounds=1000,FailLimit=3,KeepRounds=10;
 // rounds is 0 when nothing repeats.
 int round,rounds,failures,finished,pauseSeconds;
 double spent;
 bool between;
 string series="",lastRound="",ended;
 // Watches the stop keys between two rounds, when there is no engine to guard.
 volatile Emergency bridge;
 [DllImport("kernel32")] static extern uint SetThreadExecutionState(uint flags);
 static void StayAwake(bool on){SetThreadExecutionState(on?0x80000003:0x80000000);}
 string RoundName {get{return "Round "+round+(rounds>0?" of "+rounds:"");}}
 // 1 = once, Endless = until stopped, 0 = not understood.
 internal static int Times(string s){
    s=(s??"").Trim().ToLowerInvariant();
    if(s.Length==0||s.StartsWith("once"))return 1;
    if(s.StartsWith("until"))return Endless;
    var m=Regex.Match(s,@"^(\d{1,4})( ?times?| ?x)?$");int n;
    return m.Success&&int.TryParse(m.Groups[1].Value,out n)&&n>=1&&n<=MaxRounds?n:0;
 }
 void SetupRepeat(){
    var c=Combo("CmbRepeat");foreach(var s in new[]{"Once","5 times","10 times","25 times","50 times","100 times","Until I stop it"})c.Items.Add(s);c.Text="Once";
    var w=Combo("CmbRepeatWait");
    foreach(var o in new[]{new{T="No wait",S=1},new{T="Wait 10 seconds",S=10},new{T="Wait 30 seconds",S=30},new{T="Wait 1 minute",S=60},new{T="Wait 5 minutes",S=300},new{T="Wait 15 minutes",S=900},new{T="Wait 1 hour",S=3600}})
        w.Items.Add(new ComboBoxItem{Content=o.T,Tag=o.S});
    w.SelectedIndex=0;PickWait();w.SelectionChanged+=(s,e)=>PickWait();
    c.DropDownClosed+=(s,e)=>Safely("Repeat",ChangeRepeat);c.LostKeyboardFocus+=(s,e)=>{if(!c.IsKeyboardFocusWithin)Safely("Repeat",ChangeRepeat);};
    c.PreviewKeyDown+=(s,e)=>{if(e.Key==System.Windows.Input.Key.Return){e.Handled=true;Safely("Repeat",ChangeRepeat);}};
 }
 void DrawRepeat(){
    Combo("CmbRepeat").IsEnabled=Combo("CmbRepeatWait").IsEnabled=!(active&&voice);
    var b=Btn(pill,"Repeat");bool last=rounds>0&&round>=rounds;
    Show(pill,"Repeat",!voice&&!editing&&!(active&&cancel));b.Foreground=Paint(rounds!=0&&!last?"#A497FF":"#A1A1AA");
    b.ToolTip=!active?"Repeat the typed task, or the last one, until you stop it":rounds==0||last?"Keep repeating this task until you stop it":between?"Stop repeating":"Stop repeating after this round";
 }
 // The Repeat button on the pill: starts repeating at any moment, or lets the current round be the last.
 void RepeatNow(){
    if(voice||editing||active&&cancel||teach!=TeachState.Off)return;
    if(!active){
        var s=entry.IsVisible&&entry.Text.Trim().Length>0?entry.Text:saved.Prompts.Count>0?saved.Prompts[0]:"";
        if(s.Length==0){Line("REPEAT","Type a task first, then click Repeat.","WARN");return;}
        if(Times(Combo("CmbRepeat").Text)<2)Combo("CmbRepeat").Text="Until I stop it";
        Run(s);return;
    }
    if(between){Stop();return;}
    Combo("CmbRepeat").Text=rounds==0||rounds>0&&round>=rounds?"Until I stop it":"Once";ChangeRepeat();
 }
 // Applies the Repeat box to the task that is already running.
 void ChangeRepeat(){
    if(!active||voice||cancel)return;
    int n=Times(Combo("CmbRepeat").Text);
    if(n==0){Line("REPEAT","Repeat needs a number from 1 to "+MaxRounds+", \"Once\" or \"Until I stop it\". Nothing was changed.","WARN");return;}
    if(rounds==0){if(n==1)return;round=1;series=Guid.NewGuid().ToString("N");}
    int now=n==Endless?n:Math.Max(n,round);if(now==rounds)return;
    rounds=now;Line("REPEAT",n==Endless?"This task now repeats until you stop it.":round>=rounds?"Repeating stops after this round.":"This task now runs "+rounds+" rounds in all.");
    Draw();
 }
 void PickWait(){pauseSeconds=(int)((ComboBoxItem)Combo("CmbRepeatWait").SelectedItem).Tag;}
 // Reads the Repeat box for a new run. False when it holds something that is not a number.
 bool PlanRepeat(bool listen){
    round=rounds=failures=finished=0;spent=0;series=lastRound="";ended=null;
    int n=once?1:Times(Combo("CmbRepeat").Text);
    if(listen){if(n!=1)Line("REPEAT","Repeat works with typed tasks, so this spoken session runs once.","WARN");return true;}
    if(n==0){Line("REPEAT","Repeat needs a number from 1 to "+MaxRounds+", \"Once\" or \"Until I stop it\". Nothing was started.","WARN");return false;}
    if(n==1)return true;
    rounds=n;round=1;series=Guid.NewGuid().ToString("N");
    Line("REPEAT",(n==Endless?"Repeating until you stop it.":"Repeating "+n+" times.")+" Stop, Escape or Shift+Space ends all of it. Every round costs about the same as one run.");
    return true;
 }
 // A scheduled task runs once, whatever the Repeat box says.
 bool once;
 string RoundText(string text){
    if(round<=1)text+=handover;
    if(rounds==0)return text;
    var s=text+"\n(This is "+RoundName.ToLowerInvariant()+" of a repeated task. Do the task once, starting from what is on the screen now, then finish; the next round starts by itself. If everything is already done and nothing is left to repeat, write "+NothingLeft+" in the final answer.";
    if(lastRound.Length>0)s+=" The previous round ended with this report, which may be wrong, so trust the screen: \""+lastRound+"\"";
    return s+")";
 }
 // Why the series is over, or null to go on.
 internal static string RepeatEnd(string final,bool stopped,bool armed,string answer,int failures,int round,int rounds){
    if(stopped||final=="stopped")return "you stopped it";
    if(final=="needs_input")return "the AI needs you";
    if(final=="completed"&&answer.Contains(NothingLeft))return "the AI says nothing is left to do";
    if(rounds>0&&round>=rounds)return "that was the last round";
    if(failures>=FailLimit)return FailLimit+" rounds in a row failed";
    return armed?null:"the stop keys could not be prepared for the next round";
 }
 bool Another(string final,bool hit){
    if(rounds==0)return false;
    failures=final=="failed"?failures+1:0;if(final=="completed")finished++;
    var b=bridge;
    ended=RepeatEnd(final,hit||cancel||closing||b!=null&&(int)b.Trigger!=0,b!=null,reply.ToString(),failures,round,rounds);
    return ended==null;
 }
 // On the worker thread. False when the owner stopped it.
 bool WaitRound(ref string source){
    var b=bridge;var end=DateTime.UtcNow.AddSeconds(pauseSeconds);int shown=-1;
    while(true){
        if(cancel||b==null||(int)b.Trigger!=0){
            if(b!=null&&(int)b.Trigger!=0)source=Emergency.Name(b.Trigger);
            return false;
        }
        int left=(int)Math.Ceiling((end-DateTime.UtcNow).TotalSeconds);if(left<=0)break;
        if(left!=shown){shown=left;Post(delegate{if(between&&!cancel){status="Next in "+Clock(TimeSpan.FromSeconds(left));Draw();}});}
        Thread.Sleep(50);
    }
    main.Dispatcher.Invoke(new Action(()=>{between=false;if(cancel)return;BeginRun(false);StartReplay();status="Starting...";Draw();}));
    return !cancel;
 }
 // After the round is in the history.
 void RoundDone(){
    var r=saved.Runs.Count>0?saved.Runs[0]:null;
    if(r!=null&&r.Series==series){
        spent+=r.Cost??0;lastRound=Regex.Replace(r.Last,@"\s+"," ").Trim();if(lastRound.Length>300)lastRound=lastRound.Substring(0,300);
        // A long series must not push every other run out of the history.
        foreach(var old in saved.Runs.Where(x=>x.Series==series).Skip(KeepRounds).ToArray())saved.Runs.Remove(old);
    }
 }
 void SeriesDone(){
    var b=bridge;bridge=null;if(b!=null)ThreadPool.QueueUserWorkItem(delegate{b.Dispose();});
    between=false;if(rounds==0)return;
    Line("REPEAT","Repeat ended after "+finished+" finished round"+(finished==1?"":"s")+(rounds>0?" of "+rounds:"")+": "+ended+"."+(spent>0?" Cost so far: about $"+spent.ToString("0.000",CultureInfo.InvariantCulture)+".":"")+" Repeat is set back to Once.");
    LastCard();
    round=rounds=0;Combo("CmbRepeat").Text="Once";
 }
}
}
