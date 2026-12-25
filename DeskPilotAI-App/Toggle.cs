using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
namespace DeskPilot {
// Shift+Space, the easy key to start and stop. It has its own thread, so it also stops a task when the window hangs.
// It only looks at whether a key came between Shift and Space. Which keys are pressed is never kept anywhere.
internal sealed class Toggle : IDisposable {
 // Shift, then Space, with nothing in between. People who type capitals often still hold Shift at the space after a word.
 internal sealed class Chord {
    bool shift,clean,held;
    // True when the program in front must not get this key. "hit" is true once per press.
    internal bool Key(int vk,bool down,bool on,bool others,out bool hit){
        hit=false;
        if(vk==16||vk==160||vk==161){if(down&&!shift)clean=true;if(!down)clean=false;shift=down;return false;}
        if(vk!=32){if(down)clean=false;return false;}
        if(!down){bool ours=held;held=false;return ours;}
        if(held)return true;
        if(!shift||!clean||others||!on){clean=false;return false;}
        held=hit=true;clean=false;return true;
    }
 }
 delegate IntPtr Hook(int code,IntPtr msg,IntPtr info);
 [DllImport("user32")] static extern IntPtr SetWindowsHookEx(int type,Hook cb,IntPtr module,uint tid);
 [DllImport("user32")] static extern bool UnhookWindowsHookEx(IntPtr h);
 [DllImport("user32")] static extern IntPtr CallNextHookEx(IntPtr h,int code,IntPtr msg,IntPtr info);
 [DllImport("user32")] static extern short GetAsyncKeyState(int key);
 [DllImport("user32")] static extern int GetMessage(out MSG msg,IntPtr w,uint lo,uint hi);
 [DllImport("user32")] static extern bool PeekMessage(out MSG msg,IntPtr w,uint lo,uint hi,uint remove);
 [DllImport("user32")] static extern bool PostThreadMessage(uint id,uint msg,IntPtr a,IntPtr b);
 [DllImport("kernel32")] static extern uint GetCurrentThreadId();
 [DllImport("kernel32")] static extern IntPtr GetModuleHandle(string name);
 const uint Quit=18,Again=0x8222;const long Agent=0x44445645;
 readonly Func<bool> wanted;readonly Action pressed;readonly Hook hook;readonly Thread thread;readonly ManualResetEvent ready=new ManualResetEvent(false);
 // Kept when the listener is renewed, because the keys may still be down then.
 readonly Chord chord=new Chord();uint id;
 public volatile bool Works;
 public Toggle(Func<bool> wanted,Action pressed){
    this.wanted=wanted;this.pressed=pressed;hook=Seen;
    thread=new Thread(Pump){IsBackground=true,Name="Shift+Space"};thread.Start();ready.WaitOne(3000);
 }
 // Windows drops such a listener without a word when the PC was very busy. Each run starts with a new one.
 public void Renew(){PostThreadMessage(id,Again,IntPtr.Zero,IntPtr.Zero);}
 void Pump(){
    MSG m;PeekMessage(out m,IntPtr.Zero,0,0,0);id=GetCurrentThreadId();
    var h=SetWindowsHookEx(13,hook,GetModuleHandle(null),0);Works=h!=IntPtr.Zero;ready.Set();
    while(GetMessage(out m,IntPtr.Zero,0,0)>0)if(m.message==Again){
        var next=SetWindowsHookEx(13,hook,GetModuleHandle(null),0);if(next==IntPtr.Zero)continue;
        if(h!=IntPtr.Zero)UnhookWindowsHookEx(h);h=next;Works=true;
    }
    if(h!=IntPtr.Zero)UnhookWindowsHookEx(h);
 }
 internal static bool Down(int key){return GetAsyncKeyState(key)<0;}
 IntPtr Seen(int code,IntPtr msg,IntPtr info){
    try{
        // The AI's own typing and other programs' keys do not count.
        bool real=(Marshal.ReadInt32(info,8)&0x12)==0;
#if FIXTURE
        real|=Marshal.ReadIntPtr(info,16).ToInt64()==0x7E57;
#endif
        if(code>=0&&real&&Marshal.ReadIntPtr(info,16).ToInt64()!=Agent){
            long m=msg.ToInt64();bool hit;int vk=Marshal.ReadInt32(info);
            bool space=vk==32&&(m==0x100||m==0x104);
            bool ours=chord.Key(vk,m==0x100||m==0x104,!space||wanted(),space&&(!Down(16)||Down(17)||Down(18)||Down(91)||Down(92)),out hit);
            if(hit)pressed();
            if(ours)return new IntPtr(1);
        }
    }catch(Exception){}
    return CallNextHookEx(IntPtr.Zero,code,msg,info);
 }
 public void Dispose(){PostThreadMessage(id,Quit,IntPtr.Zero,IntPtr.Zero);if(thread.Join(1000))ready.Dispose();GC.KeepAlive(hook);}
}
internal sealed partial class Program {
 [DllImport("user32")] static extern bool IsWindowEnabled(IntPtr h);
 [DllImport("user32")] static extern void keybd_event(byte key,byte scan,uint flags,UIntPtr extra);
 Toggle toggle;volatile bool toggleOn=true;
 void SetupToggle(){
    var box=(CheckBox)main.FindName("ChkToggle");toggleOn=Check("ChkToggle");
    box.Click+=(s,e)=>{toggleOn=Check("ChkToggle");DrawToggle();};
    toggle=new Toggle(()=>toggleOn&&teach==TeachState.Off&&!closing,TogglePressed);DrawToggle();
    if(!toggle.Works)Line("HOTKEY","Shift+Space could not be set up. Escape and the Stop button still stop a task.","WARN");
 }
 void DrawToggle(){
    Label("LblEmergencyHotkey",toggleOn?"Shift+Space":saved.Get("emergencyHotkey",""));
    var stop="Ends the task now. Keys that do the same in any window: "+(toggleOn?"Shift+Space, ":"")+"Escape, "+saved.Get("emergencyHotkey","")+".";
    Btn(main,"Stop").ToolTip=stop;Btn(pill,"Stop").ToolTip=stop;
 }
 // Runs on the key's own thread. A running task is stopped from here, without waiting for the window.
 void TogglePressed(){
    var g=guard;if(active&&g!=null){g.StopByKey();return;}
    Post(StartKey);
 }
 // The big window keeps the last task in its box. Unless that window is in front, the person does not see it, so it never starts.
 internal static string ToStart(string onPill,string inWindow,bool windowInFront){return onPill.Trim().Length>0?onPill.Trim():windowInFront?inWindow.Trim():"";}
 // A short command such as "scroll down" runs at once. With Shift still held it would do something else.
 void WhenShiftIsUp(Action then){
    if(!Toggle.Down(16)){then();return;}
    var until=DateTime.Now.AddMilliseconds(1500);
    var wait=new System.Windows.Threading.DispatcherTimer{Interval=TimeSpan.FromMilliseconds(15)};
    wait.Tick+=(s,e)=>{if(Toggle.Down(16)&&DateTime.Now<until)return;wait.Stop();then();};
    wait.Start();
 }
 void StartKey(){
    if(closing||teach!=TeachState.Off)return;
    if(active){speakNext=false;Stop();return;}
    var window=new WindowInteropHelper(main).Handle;if(!IsWindowEnabled(window))return;
    if(voice){Listen();return;}
    var at=GetForegroundWindow();if(at!=handle)target=Ours(at)?IntPtr.Zero:at;
    var text=ToStart(entry.Text,task.Text,at==window);
    if(text.Length>0){WhenShiftIsUp(()=>{if(!active&&!closing)Run(text);});return;}
    // Nothing is typed yet, so this opens the box.
#if !FIXTURE
    // Windows lets only the program that had the last key press come to the front.
    keybd_event(0xE8,0,0,new UIntPtr(0x44445645));keybd_event(0xE8,0,2,new UIntPtr(0x44445645));
#endif
    if(!pill.IsVisible){ComeForward();task.Focus();return;}
    pillOpen=true;Draw();
#if !FIXTURE
    pill.Activate();SetForegroundWindow(handle);entry.Focus();
#endif
 }
}
}
