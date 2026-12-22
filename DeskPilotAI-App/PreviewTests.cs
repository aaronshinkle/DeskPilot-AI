using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Threading;
namespace DeskPilot {
internal sealed partial class Program {
 [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32")] static extern bool GetWindowRect(IntPtr h,out RectI r);
 [StructLayout(LayoutKind.Sequential)] struct RectI{public int l,t,r,b;}
 void Click(string n){Btn(pill,n).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));}
 delegate bool Visit(IntPtr h,IntPtr unused);
 [DllImport("user32")] static extern bool EnumWindows(Visit v,IntPtr unused);
 [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
 [DllImport("user32",CharSet=CharSet.Unicode)] static extern IntPtr GetProp(IntPtr h,string name);
 [DllImport("user32")] static extern IntPtr SendMessage(IntPtr h,int msg,IntPtr a,IntPtr b);
 int CountPills(){
    int count=0;
    uint self=(uint)System.Diagnostics.Process.GetCurrentProcess().Id;
    EnumWindows(delegate(IntPtr h,IntPtr unused){
        uint pid;GetWindowThreadProcessId(h,out pid);
        RectI rect;
        if(pid==self && IsWindowVisible(h) && GetProp(h,"DeskDive.Pill")!=IntPtr.Zero && GetWindowRect(h,out rect) && rect.r-rect.l>1)count++;
        return true;
    },IntPtr.Zero);
    return count;
 }
 // Pictures for checking the look by eye. Drawn by WPF itself, so nothing else on the screen is captured.
 static void Shot(Window w,string name){
    var root=(FrameworkElement)w.Content;w.UpdateLayout();
    int width=(int)Math.Ceiling(w.ActualWidth*1.5),height=(int)Math.Ceiling(w.ActualHeight*1.5);
    var back=new System.Windows.Media.DrawingVisual();
    using(var d=back.RenderOpen()){d.DrawRectangle(w.Background,null,new Rect(0,0,w.ActualWidth,w.ActualHeight));var at=System.Windows.Media.VisualTreeHelper.GetOffset(root);d.DrawRectangle(new System.Windows.Media.VisualBrush(root){Stretch=System.Windows.Media.Stretch.Fill},null,new Rect(at.X,at.Y,root.ActualWidth,root.ActualHeight));}
    var bmp=new System.Windows.Media.Imaging.RenderTargetBitmap(width,height,144,144,System.Windows.Media.PixelFormats.Pbgra32);bmp.Render(back);
    var png=new System.Windows.Media.Imaging.PngBitmapEncoder();png.Frames.Add(System.Windows.Media.Imaging.BitmapFrame.Create(bmp));
    var dir=System.IO.Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"shots");System.IO.Directory.CreateDirectory(dir);
    using(var f=System.IO.File.Create(System.IO.Path.Combine(dir,name+".png")))png.Save(f);
 }
 bool Seen(string name){return ((UIElement)pill.FindName(name)).IsVisible;}
 static void Same(string got,string want){if(got!=want)throw new Exception("got '"+got+"' want '"+want+"'");}
 static void SpokenTest(){
    Same(Spoken("## Result\n- **Two** windows\n```\n| a | b |\nSee [the site](https://x.y/z) or https://q.r\nTASK_COMPLETE","completed",true),"Result. Two windows. a, b. See the site or link.");
    Same(Spoken("TASK_COMPLETE","completed",false),"The model finished without giving an answer.");
    Same(Spoken("","failed",true),"The task did not finish.");
    Same(Spoken("Which file? NEEDS_INPUT","needs_input",true),"Which file?");
    Same(Spoken("x","stopped",true),"Stopped.");Same(Spoken("x","stopped",false),"");Same(Spoken("x","ended",true),"");
    var s=Spoken(string.Join(" ",new string[90])+new string('a',150)+". "+new string('b',600),"completed",true);
    if(s.Length>430||!s.EndsWith(". The rest is in the console."))throw new Exception("long answer "+s);
    if(Shortcut.Parse("ctrl+alt+space").Key!=32||Shortcut.Parse("Ctrl+Alt+Shift+Esc").Text!="Ctrl+Alt+Shift+Esc"||Shortcut.Parse("Space")!=null||Shortcut.Parse("Ctrl+A+B")!=null)throw new Exception("shortcut");
 }
 void Test(){
    int phase=0,samples=0,shown=-1;
    var timer=new DispatcherTimer{Interval=TimeSpan.FromMilliseconds(30)};
    RectI first;GetWindowRect(handle,out first);
    timer.Tick+=(s,e)=>{
        RectI now;uint a;
        if(++samples>1500 || CountPills()!=1 || GetForegroundWindow()==handle || !IsWindowVisible(handle)|| !GetWindowDisplayAffinity(handle,out a)||a!=17||!GetWindowRect(handle,out now)||!now.Equals(first))throw new Exception("sample "+samples+" phase "+phase+" "+state+" "+output.Text);
        if(phase!=shown){shown=phase;Shot(pill,"pill-"+phase.ToString("00"));if(phase==0||phase==8||phase==12)Shot(main,"main-"+phase.ToString("00"));}
        switch(phase){
        case 0:entry.Text="Test";Click("Run");break;
        case 1:if(state!="running")return;
            if((GetWindowLong(handle,-20)&NoActivate)==0 || SendMessage(handle,0x8000+173,new IntPtr(Marker),IntPtr.Zero)==IntPtr.Zero || (GetWindowLong(handle,-20)&Transparent)==0)throw new Exception("pass through");
            Click("Edit");break;
        case 2:if(!editing)return;Click("Edit");break;
        case 3:if(!paused)return;Event(new System.Collections.Generic.Dictionary<string,object>{{"event","state"},{"state","paused"},{"pause","Review(TargetChanged)"}});if(!continuing||!output.Text.Contains("Looking again"))throw new Exception("carry on after confirm");break;
        case 4:if(state!="running")return;Click("Pause");break;
        case 5:if(!paused)return;Click("Pause");break;
        case 6:if(state!="running")return;Click("Edit");break;
        case 7:if(!editing)return;entry.Text="Revised";Click("Run");break;
        case 8:if(active)return;if((GetWindowLong(handle,-20)&Transparent)!=0 || !output.Text.Contains("caf\u00e9 \ud83d\ude80")||status!="Done")throw new Exception(output.Text);entry.Text="Stop test";Click("Run");break;
        case 9:if(state!="running"||guard==null)return;Click("Stop");break;
        case 10:if(active)return;if(status!="Stopped"||!entry.IsVisible)throw new Exception(output.Text);
            Console.WriteLine("PASS edit cancel resume pause edit submit Unicode stop affinity one pill pass-through style fixed HWND and bounds samples="+samples);
            Click("Mic");break;
        case 11:if(state!="listening"||guard==null)return;
            if(muted||!voice)throw new Exception("voice mode");
            Level(15);if(((FrameworkElement)((Canvas)pill.FindName("Meter")).Children[9]).Height<12)throw new Exception("bars");
            Click("Mic");break;
        case 12:if(!muted)return;
            if(!relay.Muted || !Seen("MicSlash") || !Seen("Muted") || !Seen("Mic"))throw new Exception("mute");
            Click("Mic");break;
        case 13:if(muted)return;Click("Mic");break;
        case 14:if(!muted)return;Click("Text");break;
        case 15:if(active)return;if(voice||!entry.IsVisible||status!="Ready")throw new Exception("text "+status);
            SendMessage(handle,0x312,new IntPtr(912),IntPtr.Zero);break;
        case 16:if(state!="listening"||guard==null)return;
            if(muted||relay.Muted||Seen("MicSlash")||!Seen("Mic"))throw new Exception("mute leaked");
            Click("Stop");break;
        // Text Only while a task is working: microphone off at once, the task still finishes.
        case 17:if(active)return;Click("Mic");break;
        case 18:if(state!="listening"||guard==null)return;Click("Edit");break;
        case 19:if(!editing)return;entry.Text="Test";Click("Run");break;
        case 20:if(state!="running")return;Click("Text");
            if(!relay.Muted||!active||cancel||Seen("Mic")||Seen("Text"))throw new Exception("text while working");break;
        case 21:if(state=="listening")throw new Exception("listened after Text Only");if(active)return;
            if(status!="Done"||voice||!entry.IsVisible||relay.Muted)throw new Exception("finish after Text Only: "+status);
            Click("Mic");break;
        // Changing back to voice before the task ends keeps the session.
        case 22:if(state!="listening"||guard==null)return;if(muted)throw new Exception("muted again");Click("Edit");break;
        case 23:if(!editing)return;entry.Text="Test";Click("Run");break;
        case 24:if(state!="running")return;TextMode();VoiceMode();break;
        case 25:if(!active)throw new Exception("session lost");if(state!="listening"||muted)return;if(relay.Muted||!voice)throw new Exception("voice again");Click("Edit");break;
        // Text Only while paused keeps the task until it is resumed and done.
        case 26:if(!editing)return;Click("Edit");break;
        case 27:if(!paused)return;TextMode();break;
        case 28:if(!muted||state!="paused")throw new Exception("paused task lost");Click("Pause");break;
        case 29:if(state=="listening")throw new Exception("listened after resume");if(active)return;if(voice||status!="Done")throw new Exception("resume in Text Only: "+status);
            entry.Text="Stop test";Click("Run");break;
        // Voice Mode while a typed task is working: the task stops and listening starts by itself.
        case 30:if(state!="running"||guard==null)return;VoiceMode();if(!cancel)throw new Exception("task kept going");break;
        case 31:if(!voice||state!="listening"||guard==null)return;if(muted||relay.Muted||!output.Text.Contains("switched to Voice Mode"))throw new Exception("voice after task");Click("Text");break;
        case 32:if(active)return;if(voice)throw new Exception("text again");entry.Text="Stop test";Click("Run");break;
        // The voice shortcut does the same.
        case 33:if(state!="running"||guard==null)return;SendMessage(handle,0x312,new IntPtr(912),IntPtr.Zero);break;
        case 34:if(!voice||state!="listening"||guard==null)return;Click("Text");break;
        // Stop always wins over a waiting switch.
        case 35:if(active)return;entry.Text="Stop test";Click("Run");break;
        case 36:if(state!="running"||guard==null)return;VoiceMode();Click("Stop");break;
        case 37:if(active){if(voice)throw new Exception("listened after Stop");return;}if(status!="Stopped")throw new Exception("stop while switching: "+status);TextMode();
            SpokenTest();
            Console.WriteLine("PASS voice, bars, mute, text only idle/working/paused, back to voice, voice over a task, shortcut, stop. Samples="+samples);
            timer.Stop();StageFive();main.Close();return;
        }
        Console.WriteLine("step "+phase++ +" "+status);
    };timer.Start();
 }
}
}
