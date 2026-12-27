// Tasks at a set time. The window's own timer looks at the clock, so this works while DeskPilot is open and the PC is unlocked.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
namespace DeskPilot {
internal sealed class Planned {
 public string Task="",Time="08:00",Last="";
 // Monday first, 1 or 0.
 public string Days="1111100";
 public bool On=true;
 public Dictionary<string,object> Pack(){return new Dictionary<string,object>{{"task",Task},{"time",Time},{"days",Days},{"on",On},{"last",Last}};}
 public static List<Planned> Read(State s){
    object v;var all=new List<Planned>();if(!s.Data.TryGetValue("schedules",out v)||!(v is object[]))return all;
    foreach(var d in ((object[])v).OfType<Dictionary<string,object>>()){
        object on;var p=new Planned{Task=RunStats.Str(d,"task").Trim(),Time=RunStats.Str(d,"time"),Days=RunStats.Str(d,"days"),Last=RunStats.Str(d,"last"),On=!d.TryGetValue("on",out on)||!(on is bool)||(bool)on};
        if(p.Task.Length>0&&Regex.IsMatch(p.Days,"^[01]{7}$")&&Clock(p.Time).HasValue&&all.Count<Most)all.Add(p);
    }
    return all;
 }
 public const int Most=20;
 // "8", "8:30", "8:30 pm" or "20:30".
 public static TimeSpan? Clock(string s){
    var m=Regex.Match((s??"").Trim(),@"^(\d{1,2})(?::(\d{2}))?\s*([ap])?\.?m?\.?$",RegexOptions.IgnoreCase);if(!m.Success)return null;
    int h=int.Parse(m.Groups[1].Value),n=m.Groups[2].Success?int.Parse(m.Groups[2].Value):0;
    if(m.Groups[3].Success){if(h<1||h>12)return null;h=h%12+(m.Groups[3].Value.ToLowerInvariant()=="p"?12:0);}
    return h>23||n>59?(TimeSpan?)null:new TimeSpan(h,n,0);
 }
 public static readonly TimeSpan Late=TimeSpan.FromMinutes(30);
 static string Day(DateTime d){return d.ToString("yyyy-MM-dd",CultureInfo.InvariantCulture);}
 public void Done(DateTime now){Last=Day(now);}
 // 1: now. -1: its time today has passed without a chance to start. 0: nothing to do.
 public int Due(DateTime now){
    if(!On||Days[((int)now.DayOfWeek+6)%7]!='1'||Last==Day(now))return 0;
    var past=now.TimeOfDay-Clock(Time).Value;return past<TimeSpan.Zero?0:past<=Late?1:-1;
 }
 public string When(){
    var names=new[]{"Mon","Tue","Wed","Thu","Fri","Sat","Sun"};
    var days=Days=="1111111"?"Every day":Days=="1111100"?"Every weekday":Days=="0000011"?"Weekends":string.Join(", ",names.Where((x,i)=>Days[i]=='1').ToArray());
    return days+" at "+DateTime.Today.Add(Clock(Time).Value).ToString("h:mm tt",CultureInfo.InvariantCulture);
 }
}
internal sealed partial class Program {
 [DllImport("user32.dll")] static extern IntPtr OpenInputDesktop(uint flags,bool inherit,uint access);
 [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr h);
 // On the lock screen, or where Windows asks for permission, this program cannot get at the desktop.
 internal static bool Locked(){var h=OpenInputDesktop(0,false,0x100);if(h==IntPtr.Zero)return true;CloseDesktop(h);return false;}
 List<Planned> planned=new List<Planned>();
 Planned soon;DateTime soonAt;string held="";
 void SetupSchedule(){planned=Planned.Read(saved);On("BtnSchedule","Schedule",EditSchedule);DrawSchedule();}
 void DrawSchedule(){int n=planned.Count(p=>p.On);Btn(main,"BtnSchedule").Content="Schedule"+(n>0?" ("+n+")":"");}
 void KeepPlanned(){saved.Data["schedules"]=planned.ConvertAll(p=>(object)p.Pack()).ToArray();}
 // Why a task cannot start at this moment, or nothing.
 string Busy(bool locked){
    if(active)return "another task is running";
    if(teach!=TeachState.Off)return "teaching is on";
    if(locked)return "the PC is locked";
    if(manual||recording)return "the screen is being recorded";
    if(entry.IsKeyboardFocusWithin&&entry.Text.Trim().Length>0||task.IsKeyboardFocusWithin&&task.Text.Trim().Length>0&&task.Text.Trim()!=prompt)return "you are typing a task";
#if !FIXTURE
    if(main.OwnedWindows.Cast<Window>().Any(w=>w!=pill&&w.IsVisible))return "a DeskPilot window is open";
#endif
    return "";
 }
 void ScheduleTick(DateTime now,bool locked){
    if(soon!=null){
        var left=(int)Math.Ceiling((soonAt-now).TotalSeconds);var why=Busy(locked);
        if(why.Length>0){HideCard();soon=null;return;}
        if(left>0){((TextBlock)pill.FindName("CardTitle")).Text="SCHEDULED TASK IN "+left+" S";return;}
        var p=soon;soon=null;HideCard();p.Done(now);KeepPlanned();SaveState();Line("SCHEDULE","Starting: "+Preview(p.Task,160),"OK");
        once=true;try{Run(p.Task);}finally{once=false;}return;
    }
    foreach(var p in planned){
        int due=p.Due(now);if(due==0)continue;
        if(due<0){p.Done(now);KeepPlanned();SaveState();Line("SCHEDULE","Not started today: \""+Preview(p.Task,100)+"\" was planned for "+p.When()+", but "+(held.Length>0?held:"DeskPilot was not open")+".","WARN");held="";continue;}
        var why=Busy(locked);if(why.Length>0){if(held!=why){held=why;Line("SCHEDULE","\""+Preview(p.Task,100)+"\" is due and waits, because "+why+".","WARN");}return;}
        held="";soon=p;soonAt=now.AddSeconds(10);
        ShowCard("SCHEDULED TASK IN 10 S",p.Task,"#8B7CFF",false,0,Turn.Soon);return;
    }
 }
 // The Skip button on that card: not today.
 void SkipSoon(){var p=soon;soon=null;HideCard();if(p==null)return;p.Done(DateTime.Now);KeepPlanned();SaveState();Line("SCHEDULE","Skipped for today: "+Preview(p.Task,160));}
 void EditSchedule(){
    var d=Dialog("Schedule");var list=(Panel)d.FindName("PnlPlanned");var note=(TextBlock)d.FindName("LblScheduleStatus");var text=(TextBox)d.FindName("TxtPlanTask");var time=(TextBox)d.FindName("TxtPlanTime");
    var days=new[]{"Mon","Tue","Wed","Thu","Fri","Sat","Sun"}.Select(x=>(CheckBox)d.FindName("ChkDay"+x)).ToArray();
    Action fill=null;
    Func<bool> keep=()=>{KeepPlanned();DrawSchedule();if(SaveState())return true;note.Text="Could not save. Try again.";return false;};
    fill=()=>{
        list.Children.Clear();
        foreach(var x in planned){
            var p=x;var row=new DockPanel{Margin=new Thickness(0,0,0,8)};
            var gone=new Button{Content="Delete",Style=(Style)d.FindResource("GhostButtonStyle"),Margin=new Thickness(8,0,0,0),VerticalAlignment=VerticalAlignment.Top};DockPanel.SetDock(gone,Dock.Right);row.Children.Add(gone);
            System.Windows.Automation.AutomationProperties.SetName(gone,"Delete "+Preview(p.Task,60));
            var on=new CheckBox{IsChecked=p.On,Style=(Style)d.FindResource("ModernCheckBoxStyle"),VerticalAlignment=VerticalAlignment.Top,Margin=new Thickness(0,1,8,0),ToolTip="On or off"};System.Windows.Automation.AutomationProperties.SetName(on,Preview(p.Task,60));row.Children.Add(on);
            var body=new StackPanel();body.Children.Add(Words(p.When(),"#F4F4F5",13,"SemiBold"));body.Children.Add(Words(Preview(p.Task,240),"#A1A1AA",12.5));row.Children.Add(body);
            gone.Click+=(s,e)=>{planned.Remove(p);if(soon==p){soon=null;HideCard();}keep();fill();};on.Click+=(s,e)=>{p.On=on.IsChecked==true;keep();};
            list.Children.Add(row);
        }
        Show(d,"LblNoPlanned",planned.Count==0);
    };
    if(text.Text.Length==0&&saved.Prompts.Count>0&&!active)text.Text=saved.Prompts[0];
    Btn(d,"BtnPlanAdd").Click+=(s,e)=>{
        var at=Planned.Clock(time.Text);var p=new Planned{Task=text.Text.Trim(),Days=string.Concat(days.Select(x=>x.IsChecked==true?"1":"0"))};
        if(p.Task.Length==0){note.Text="Type what DeskPilot should do.";return;}
        if(p.Task.Length>State.MaxChars){note.Text="That task is too long.";return;}
        if(!at.HasValue){note.Text="Type a time like 8:00 am or 17:30.";return;}
        if(!p.Days.Contains("1")){note.Text="Tick at least one day.";return;}
        if(planned.Count>=Planned.Most){note.Text="Only "+Planned.Most+" scheduled tasks are allowed.";return;}
        p.Time=at.Value.ToString(@"hh\:mm");
        // Not at once when its time today has just passed.
        if(p.Due(DateTime.Now)!=0)p.Done(DateTime.Now);
        planned.Add(p);if(!keep()){planned.Remove(p);return;}
        note.Text="";text.Clear();fill();Line("SCHEDULE",p.When()+": "+Preview(p.Task,160),"OK");
    };
    Btn(d,"BtnScheduleClose").Click+=(s,e)=>d.Close();
    fill();Open(d);
 }
}
}
