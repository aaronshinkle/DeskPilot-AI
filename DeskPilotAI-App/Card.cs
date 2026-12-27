using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Threading;
namespace DeskPilot {
// The small card at the pill, and the Activity and History tabs of the main window.
internal sealed partial class Program {
 // ---- the card: the last answer, or why it stopped. It is part of the pill's own window.
 readonly DispatcherTimer cardTimer=new DispatcherTimer();
 string cardError="";
 bool cardAbove;
 enum Turn{None,Yours,Soon,Ignored}
 // Heard and not acted on. "Do it" on the card sends it after all.
 string ignored="";
 // When the phrase on the card was replaced by another one. A click right after that was meant for the one before.
 DateTime replaced=DateTime.MinValue;
 void DoIgnored(){
    if((DateTime.UtcNow-replaced).TotalMilliseconds<800)return;
    var words=ignored;ignored="";HideCard();if(words.Length==0||!active||!voice)return;
    Send(Engine.Op.Command,words);Line("TASK","New instruction: "+words,"CMD");
 }
 // What the AI wanted from the person, and for which task.
 string turnTask="",turnSaid="",handover="",nextHandover="";
 internal static string Handover(string said,bool done){
    return "\n(You already worked on this task and then stopped with this message: \""+said+"\" "+(done?
        "The person has done their part now. Look at the screen and go on from there. If it is still not done, say NEEDS_INPUT again.":
        "The person wants you to leave that part out. Go on with the rest without it, and say at the end what was left out.")+
        " What you did before counts as done: do not begin again and do not repeat it.)";
 }
 void TakeTurn(bool done){
    if(active||turnTask.Length==0||teach!=TeachState.Off)return;
    HideCard();var said=turnSaid.Length>600?turnSaid.Substring(0,600):turnSaid;nextHandover=Handover(said,done);
    Line("TASK",done?"You did your part. Going on.":"Going on without that part.","OK");var text=turnTask;turnTask="";Run(text);
 }
 void SetupCard(){
    Btn(pill,"CardDo").Click+=(s,e)=>DoIgnored();
    Btn(pill,"CardReady").Click+=(s,e)=>TakeTurn(true);
    Btn(pill,"CardSkip").Click+=(s,e)=>{if(soon!=null)SkipSoon();else TakeTurn(false);};
    Btn(pill,"CardStop").Click+=(s,e)=>{HideCard();if(turnTask.Length>0)Line("TASK","Left as it is.");turnTask="";};
    Btn(pill,"CardClose").Click+=(s,e)=>HideCard();
    Btn(pill,"CardOpen").Click+=(s,e)=>{HideCard();ComeForward();};
    Btn(pill,"CardResume").Click+=(s,e)=>{HideCard();if(paused){continuing=true;Send(Engine.Op.Resume);}};
    cardTimer.Tick+=(s,e)=>{if(!((UIElement)pill.FindName("Card")).IsMouseOver)HideCard();};
    ((CheckBox)main.FindName("ChkCard")).Click+=(s,e)=>{if(!Check("ChkCard"))HideCard();};
 }
 // seconds 0: stays until something happens or it is closed.
 void ShowCard(string title,string text,string tone,bool resume,int seconds,Turn turn=Turn.None){
    text=Hide((text??"").Trim());if(!Check("ChkCard")||text.Length==0||!pill.IsVisible)return;
    if(text.Length>320)text=text.Substring(0,char.IsHighSurrogate(text[318])?318:319).TrimEnd()+"\u2026";
    var t=(TextBlock)pill.FindName("CardTitle");t.Text=title;t.Foreground=Paint(tone);((TextBlock)pill.FindName("CardText")).Text=text;
    ((ScrollViewer)pill.FindName("CardScroll")).ScrollToTop();
    Show(pill,"CardResume",resume);Show(pill,"CardReady",turn==Turn.Yours);Show(pill,"CardStop",turn==Turn.Yours);Show(pill,"CardSkip",turn==Turn.Yours||turn==Turn.Soon);Show(pill,"CardDo",turn==Turn.Ignored);if(turn!=Turn.Ignored)ignored="";
    Btn(pill,"CardSkip").ToolTip=turn==Turn.Soon?"Do not do it today":"Go on with the task without this part";
    // Near the lower edge of the screen it opens upwards. The pill itself stays where it is.
    var grip=(FrameworkElement)pill.FindName("Grip");double y=pill.Top+(cardAbove?pill.Height-grip.Height:0);
    bool above=y+pill.Height>SystemParameters.WorkArea.Bottom&&y-pill.Height>=SystemParameters.WorkArea.Top;
    if(above!=cardAbove){
        cardAbove=above;var root=(StackPanel)pill.FindName("PillRoot");var card=(UIElement)pill.FindName("Card");
        root.Children.Remove(card);root.Children.Insert(above?0:1,card);root.VerticalAlignment=above?VerticalAlignment.Bottom:VerticalAlignment.Top;
        pill.Top=above?y-(pill.Height-grip.Height):y;
    }
    Show(pill,"Card",true);cardTimer.Stop();if(seconds>0){cardTimer.Interval=TimeSpan.FromSeconds(seconds);cardTimer.Start();}
    pill.UpdateLayout();Publish();
 }
 void HideCard(){ignored="";cardTimer.Stop();Show(pill,"Card",false);}
 // The connection to the AI has trouble. The engine keeps trying by itself for up to five minutes.
 void Offline(bool waiting){
    if(!active||state!="running")return;
    if(waiting){
        offline++;status="Reconnecting";
        // One hiccup is over before anybody could read about it.
        if(offline==2)ShowCard("NO ANSWER FROM THE AI","The connection to the AI has trouble. DeskPilot keeps trying for up to 5 minutes and then goes on by itself. You can stop at any time.","#FBBF24",false,0);
    }else if(offline>0){
        if(offline>1)HideCard();offline=0;status=rechecking?"Double-checking":"Running";
    }
    Draw();
 }
 void ReplyCard(string result,string said){
    if(result=="failed")ShowCard("COULD NOT GO ON",Friendly(cardError.Length>0?cardError:"DeskPilot stopped because of a problem. The console says more."),"#F87171",false,0);
    else if(result=="needs_input"){turnTask=voice?"":prompt;turnSaid=Plain(said);ShowCard("YOUR TURN",turnSaid.Length>0?turnSaid:"DeskPilot needs you to go on.","#FBBF24",false,0,voice?Turn.None:Turn.Yours);}
    else if(result=="completed"&&rounds==0)ShowCard("REPLY",Plain(said),"#34D399",false,14);
 }
 // The engine's messages are for the log. This is what a person can do about it.
 internal static string Friendly(string error){
    if(Regex.IsMatch(error,@"HTTP request failed|HTTP stream interrupted|Cannot reach|DNS lookup"))return "The connection to the AI failed for 5 minutes. Check the internet connection, then press Resume or run the task again.";
    if(Regex.IsMatch(error,@"HTTP (401|403)\b"))return "The AI service did not accept the API key. Check it with the API Keys button.";
    var plan=Regex.Match(error,@"The Codex limit of your ChatGPT plan.*|Codex is not signed in to ChatGPT.*|Your ChatGPT plan does not offer.*");if(plan.Success)return plan.Value;
    if(Regex.IsMatch(error,@"HTTP 402\b"))return "The AI service says your account does not have enough credit for this model. Add credit there, or choose a cheaper model.";
    if(Regex.IsMatch(error,@"HTTP 429\b"))return "The AI service kept saying \"too many requests\". It is busy, or your limit is reached. Wait a few minutes, then press Resume.";
    if(Regex.IsMatch(error,@"HTTP 5\d\d\b"))return "The AI service has a problem right now. Try again in a minute, or choose another model.";
    return error;
 }
 // ---- Activity
 const int MostRows=400;
 TextBlock heard;
 internal static string StepText(string action,string label){
    var named=label.Length>0?" \u201C"+label+"\u201D":"";
    switch(action){
    case "click":return "Clicked"+named;
    case "double click":return "Double-clicked"+named;
    case "move":return "Moved the mouse"+(named.Length>0?" to"+named:"");
    case "drag":return "Dragged"+(named.Length>0?" to"+named:"");
    case "scroll":return "Scrolled "+label;
    case "key":if(label=="what is playing")return "Paused or resumed what was playing";if(label.StartsWith("volume "))return "Changed the volume";return "Pressed "+(label.Length>0?label:"a key");
    case "text":return label.Length>0?"Typed "+label+(label=="1"?" character":" characters"):"Pasted text";
    case "wait":return "Waited "+label+" s";
    case "inspect":return label.Length>0?"Read "+label:"Looked closer";
    case "launch":return "Opened "+(label.Length>0?label:"a program");
    case "focus":return "Switched to "+(label.Length>0?label:"another window");
    default:return action+named;
    }
 }
 static string StepResult(string result,out string tone){
    tone=result=="verified"?"#34D399":result=="failed"||result=="blocked"?"#F87171":"#A1A1AA";
    switch(result){case "verified":return "checked";case "executed":return "done";case "applied_unverified":return "not sure";default:return result;}
 }
 static string Seconds(double ms){return (ms/1000).ToString(ms<9950?"0.0":"0",CultureInfo.InvariantCulture)+" s";}
 void StepRow(Dictionary<string,object> step){
    string action=""+step["action"],label=""+step["label"],result=""+step["result"],tone;
    double think=Convert.ToDouble(step["thinking_ms"]),act=Convert.ToDouble(step["acting_ms"]);
    // How often it was clicked decides whether an icon on the desktop opens.
    if(action=="click"&&step.ContainsKey("clicks")&&Convert.ToInt32(step["clicks"])>1)action="double click";
    var word=StepResult(result,out tone);
    Journal.Write("STEP",action+(label.Length==0?"":action=="text"?" ("+label+" characters)":" \""+label+"\"")+" -> "+result+", waited for the AI "+(long)think+" ms, action "+(long)act+" ms");
    ActivityRow(tone,StepText(action,Hide(label)),"#E4E4E7",word,Seconds(think+act),"Waiting for the AI: "+Seconds(think)+"\nThe action itself: "+Seconds(act));
 }
 TextBlock ActivityRow(string dot,string text,string tone,string word="",string time="",string tip=null,bool strong=false){
    var list=(StackPanel)main.FindName("PnlActivity");var view=(ScrollViewer)main.FindName("ScrActivity");Show(main,"LblNoActivity",false);
    var row=new Grid{Margin=new Thickness(0,strong?10:3,0,3),ToolTip=tip,Background=System.Windows.Media.Brushes.Transparent};
    foreach(var w in new[]{new GridLength(66),new GridLength(18),new GridLength(1,GridUnitType.Star),GridLength.Auto,new GridLength(58)})row.ColumnDefinitions.Add(new ColumnDefinition{Width=w});
    var body=new TextBlock{Text=text,Foreground=Paint(tone),FontSize=12.5,TextWrapping=TextWrapping.Wrap,FontWeight=strong?FontWeights.SemiBold:FontWeights.Normal};
    Action<int,UIElement> put=(column,part)=>{Grid.SetColumn(part,column);row.Children.Add(part);};
    put(0,new TextBlock{Text=DateTime.Now.ToString("HH:mm:ss"),Foreground=Paint("#71717A"),FontSize=11.5,Margin=new Thickness(0,1,0,0)});
    put(1,new System.Windows.Shapes.Ellipse{Width=7,Height=7,Fill=Paint(dot),HorizontalAlignment=HorizontalAlignment.Left,VerticalAlignment=VerticalAlignment.Top,Margin=new Thickness(0,5,0,0)});
    put(2,body);
    if(word.Length>0)put(3,new TextBlock{Text=word,Foreground=Paint(dot),FontSize=11.5,Margin=new Thickness(12,1,0,0)});
    if(time.Length>0)put(4,new TextBlock{Text=time,Foreground=Paint("#71717A"),FontSize=11.5,HorizontalAlignment=HorizontalAlignment.Right,Margin=new Thickness(0,1,0,0)});
    bool follow=view.VerticalOffset>=view.ScrollableHeight-40;
    list.Children.Add(row);while(list.Children.Count>MostRows)list.Children.RemoveAt(0);
    if(follow)view.ScrollToEnd();heard=null;return body;
 }
 // Heard, but taken for talk in the room. Without this it looks as if DeskPilot had not listened.
 void PassedOver(string note){
    const string start="Not acted on, as it was not a clear instruction: ";if(!note.StartsWith(start))return;
    var s="Ignored: "+Hide(note.Substring(start.Length))+". Start with what to do, like \"click\", \"search for\" or \"take off\".";
    if(heard!=null){heard.Text=s;heard.Foreground=Paint("#FBBF24");heard=null;}else ActivityRow("#FBBF24",s,"#FBBF24");
    // The main window is often behind the browser, so it is said at the pill too. A single word is
    // mostly talk in the room. A card that waits for the person stays.
    var words=note.Substring(start.Length).Trim().Trim('"').Trim();
    bool waits=((UIElement)pill.FindName("Card")).IsVisible&&(offline>1||new[]{"CardReady","CardSkip","CardResume"}.Any(x=>((UIElement)pill.FindName(x)).IsVisible));
    // So does one with the mouse on it: the person is about to click "Do it" for the phrase they read there.
    var shown=(UIElement)pill.FindName("Card");bool other=shown.IsVisible&&ignored.Length>0&&ignored!=words;
    if(words.IndexOf(' ')<0||waits||other&&shown.IsMouseOver)return;
    ShowCard("HEARD, BUT NOT DONE","\u201C"+words+"\u201D did not sound like an instruction. Click Do it, or say it again and start with what to do, like \"click\" or \"search for\".","#FBBF24",false,8,Turn.Ignored);
    ignored=words;replaced=other?DateTime.UtcNow:DateTime.MinValue;
 }
 // The console lines a person cares about: the task, what the AI says, what was heard, and every problem.
 void ActivityLine(string tag,string s,string kind){
    // The output of Doctor, Usage and History belongs in the console.
    if(tag=="WHY"&&kind=="OK"||kind=="OUT"&&tag!="TASK"||kind=="CMD"&&tag!="TASK")return;
    if(kind=="DANGER")ActivityRow("#F87171",s,"#F87171");
    else if(kind=="WARN")ActivityRow("#FBBF24",s,"#FBBF24");
    else if(kind=="CMD")ActivityRow("#8B7CFF",s,"#C4B5FD",strong:true);
    else if(kind=="OUT"){
        s=Regex.Replace(s,@"\*{0,2}\b(TASK_COMPLETE|CONTINUE_TASK|NEEDS_INPUT|NOTHING_LEFT)\b[.!]?\*{0,2}","").Trim();
        if(s.Length>0)ActivityRow("#52525B",s,"#D4D4D8");
    }else if(tag=="VOICE"&&s.StartsWith("Heard: ")){
        // Speech arrives in growing pieces. They stay on one line.
        s="You said: "+s.Substring(7);if(heard!=null)heard.Text=s;else heard=ActivityRow("#8B7CFF",s,"#C4B5FD");
    }
 }
 // ---- the tabs
 static readonly string[] OutputTabs={"Activity","History","Console"};
 void SetupTabs(){
    var now=saved.Get("outputTab","Activity");if(Array.IndexOf(OutputTabs,now)<0)now="Activity";
    foreach(var tab in OutputTabs){var name=tab;var box=(RadioButton)main.FindName("Tab"+name);box.Click+=(s,e)=>{Tab(name);saved.Data["outputTab"]=name;SaveState();};}
    On("BtnPastRuns","Run history",ShowRuns);Tab(now);
 }
 void Tab(string name){
    foreach(var tab in OutputTabs){Show(main,"Pnl"+tab+"Tab",tab==name);((RadioButton)main.FindName("Tab"+tab)).IsChecked=tab==name;}
    Show(main,"PnlConsoleTools",name=="Console");Show(main,"BtnPastRuns",name=="History");if(name=="History")DrawPast();
 }
 void DrawPast(){
    var list=(StackPanel)main.FindName("PnlPast");if(!((UIElement)main.FindName("PnlHistoryTab")).IsVisible&&list.Children.Count>0)return;
    list.Children.Clear();if(saved.Runs.Count==0)list.Children.Add(Words("No tasks yet.","#71717A",12.5));
    for(int i=0;i<saved.Runs.Count;i++){
        var r=saved.Runs[i];int at=i;var row=new StackPanel{Margin=new Thickness(0,0,0,10),Cursor=Cursors.Hand,Background=System.Windows.Media.Brushes.Transparent,ToolTip="Open this task in Run History"};
        var cost=r.Cost.HasValue?"   $"+r.Cost.Value.ToString("0.000",CultureInfo.InvariantCulture):"";
        row.Children.Add(Words(r.Result+"   "+r.Duration+"   "+When(r.At,"MMM d  h:mm tt")+cost,Tone(r.Result),11,"SemiBold","0,0,0,2"));row.Children.Add(Words(Preview(r.Prompt),"#E4E4E7",12.5));
        row.MouseLeftButtonUp+=(s,e)=>Safely("Run history",()=>ShowRuns(at));list.Children.Add(row);
    }
 }
}
}
