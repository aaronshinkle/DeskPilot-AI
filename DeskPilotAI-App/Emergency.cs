// One guard per run. The UI only publishes a physical-pixel Stop rectangle.
// Cancellation and the restart deadline never depend on a WPF dispatcher.
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
namespace DeskPilot {
internal sealed class Emergency : IDisposable {
    public enum Source { Button=1, Escape, Chord, Space, Closing, Worker, Hook, Internal }
    // What the person sees in the console and the history.
    public static string Name(Source s){if(s==Source.Closing)return "window close";if(s==Source.Worker)return "engine worker failure";if(s==Source.Hook)return "input hook failure";if(s==Source.Internal)return "session cleanup";return s==Source.Button?"Stop button":s==Source.Escape?"Escape key":s==Source.Space?"Shift+Space":"emergency hotkey";}
    readonly Engine engine;
    readonly Thread pump,guard,cancel;
    readonly ManualResetEvent ready=new ManualResetEvent(false),wake=new ManualResetEvent(false),
        send=new ManualResetEvent(false),returned=new ManualResetEvent(false);
    int requested,closing;
    volatile bool clean;
    uint threadId;
    long start;
    public long Elapsed {get;private set;}
    public static string RecoveryMessage="The last run was force-stopped.";
    [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll")] static extern IntPtr GetModuleHandle(string name);
    [DllImport("kernel32.dll")] static extern bool TerminateProcess(IntPtr process,uint code);
    [StructLayout(LayoutKind.Sequential)] struct Point {public int X,Y;}
    [StructLayout(LayoutKind.Sequential)] struct Msg {public IntPtr w;public uint id;public IntPtr a,b;public uint time;public Point pt;public uint priv;}
    [StructLayout(LayoutKind.Sequential)] struct Mouse {public Point pt;public uint data,flags,time;public UIntPtr extra;}
    [StructLayout(LayoutKind.Sequential)] struct Key {public uint vk,scan,flags,time;public UIntPtr extra;}
    delegate IntPtr Hook(int code,IntPtr msg,IntPtr info);
    [DllImport("user32.dll")] static extern IntPtr SetWindowsHookEx(int type,Hook cb,IntPtr module,uint tid);
    [DllImport("user32.dll")] static extern bool UnhookWindowsHookEx(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr h,int code,IntPtr msg,IntPtr info);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] static extern bool PeekMessage(out Msg msg,IntPtr w,uint lo,uint hi,uint remove);
    [DllImport("user32.dll")] static extern int GetMessage(out Msg msg,IntPtr w,uint lo,uint hi);
    [DllImport("user32.dll")] static extern bool PostThreadMessage(uint id,uint msg,IntPtr a,IntPtr b);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point p);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    const ulong Agent=0x44445645;
    const uint WM_QUIT=18,WM_STOP=0x8221;
    sealed class Target {
        internal IntPtr Window;
        internal int L,T,R,B;
    }
    volatile Target button;
    internal void PublishButton(IntPtr window,int left,int top,int right,int bottom){
        button=window==IntPtr.Zero?null:new Target{Window=window,L=left,T=top,R=right,B=bottom};
    }
    static bool Physical(uint flags,uint injected,ulong marker){return (flags&injected)==0 && marker!=Agent;}
    void MouseDown(Mouse m,IntPtr window) {
        var t=button;
        if(t!=null && t.Window==window && Physical(m.flags,3,m.extra.ToUInt64()) &&
            m.pt.X>=t.L && m.pt.X<t.R && m.pt.Y>=t.T && m.pt.Y<t.B) Signal(Source.Button);
    }
    // An extra stop key from the saved settings, for people who changed the default.
    internal static uint ExtraKey=27,ExtraMods;
    static bool Down(int key){return GetAsyncKeyState(key)<0;}
    static bool Extra(int key){return IsExtra(key,Down);}
    internal static bool IsExtra(int key,Func<int,bool> down){
        return ExtraKey!=27 && key==ExtraKey && ((ExtraMods&1)==0||down(18)) && ((ExtraMods&2)==0||down(17)) && ((ExtraMods&4)==0||down(16)) && ((ExtraMods&8)==0||down(91)||down(92));
    }
    void Escape(Key k,bool chord) {
        if((k.vk==27||k.vk==ExtraKey) && Physical(k.flags,0x12,k.extra.ToUInt64())) Signal(chord?Source.Chord:Source.Escape);
    }
    IntPtr MouseHook(int code,IntPtr msg,IntPtr data){
        try{
            if(code>=0 && msg.ToInt64()==0x201 && button!=null){
                var m=(Mouse)Marshal.PtrToStructure(data,typeof(Mouse));
                MouseDown(m,WindowFromPoint(m.pt));
            }
        }catch(Exception){Signal(Source.Hook);}
        return CallNextHookEx(IntPtr.Zero,code,msg,data);
    }
    IntPtr EscapeHook(int code,IntPtr msg,IntPtr data){
        try{
            if(code>=0 && (msg.ToInt64()==0x100 || msg.ToInt64()==0x104) && (Marshal.ReadInt32(data)==27||Extra(Marshal.ReadInt32(data)))){
                Escape((Key)Marshal.PtrToStructure(data,typeof(Key)),Marshal.ReadInt32(data)!=27||GetAsyncKeyState(16)<0 && GetAsyncKeyState(17)<0 && GetAsyncKeyState(18)<0);
            }
        }catch(Exception){Signal(Source.Hook);}
        return CallNextHookEx(IntPtr.Zero,code,msg,data);
    }
    readonly Hook mouse,key;
    volatile bool hooksReady;
    void Pump(){
        SetThreadDpiAwarenessContext(new IntPtr(-4));
        threadId=GetCurrentThreadId();
        Msg m;
        PeekMessage(out m,IntPtr.Zero,0,0,0);
        var mh=SetWindowsHookEx(14,mouse,GetModuleHandle(null),0);
        var kh=SetWindowsHookEx(13,key,GetModuleHandle(null),0);
        hooksReady=mh!=IntPtr.Zero && kh!=IntPtr.Zero;
        ready.Set();
        try{
            while(hooksReady && GetMessage(out m,IntPtr.Zero,0,0)>0) {
                if(m.id==WM_STOP)Signal(Source.Button);
#if FIXTURE
                if(m.id==WM_STOP+1){
                    int source=m.a.ToInt32();
                    if(source==1)MouseDown(new Mouse{pt=new Point{X=5,Y=5}},new IntPtr(123));
                    if(source==2||source==3)Escape(new Key{vk=27},source==3);
                    if(source==4)MouseDown(new Mouse{pt=new Point{X=5,Y=5},extra=new UIntPtr(Agent)},new IntPtr(123));
                    if(source==5)Escape(new Key{vk=27,flags=16},false);
                    if(source==6)MouseDown(new Mouse{pt=new Point{X=25,Y=25}},new IntPtr(123));
                    if(source==7)StopByKey();
                }
#endif
            }
        }finally{
            if(mh!=IntPtr.Zero)UnhookWindowsHookEx(mh);
            if(kh!=IntPtr.Zero)UnhookWindowsHookEx(kh);
        }
    }
    public void Stop(Source source=Source.Button){Signal(source);}
    public void StopByKey(){Signal(Source.Space);}
    public Source Trigger {get{return (Source)Volatile.Read(ref requested);}}
#if FIXTURE
    public void Simulate(int source){PostThreadMessage(threadId,WM_STOP+1,new IntPtr(source),IntPtr.Zero);}
#endif
    public long SinceStop {get{return Trigger==0?-1:(Stopwatch.GetTimestamp()-start)*1000/Stopwatch.Frequency;}}
    void Signal(Source source){
        if(Volatile.Read(ref closing)!=0 || Interlocked.CompareExchange(ref requested,(int)source,0)!=0)return;
        start=Stopwatch.GetTimestamp();
        wake.Set();
    }
    void Cancel(){
        send.WaitOne();
        if(Volatile.Read(ref requested)==0)return;
        try{
            // Between two rounds of a repeated task there is no engine to stop.
            if(engine!=null){engine.Stop();while(!engine.Done)Thread.Sleep(1);}
            clean=true;
        }catch(Exception){}finally{returned.Set();}
    }
    void Watch(){
        wake.WaitOne();
        if(Volatile.Read(ref requested)==0){send.Set();return;}
        send.Set();
        bool returnedInTime=returned.WaitOne(250);
        Elapsed=(Stopwatch.GetTimestamp()-start)*1000/Stopwatch.Frequency;
        if(clean)return;
#if FIXTURE
        EmergencyTests.RecordTimeout(Elapsed);
#endif
        int id=Process.GetCurrentProcess().Id;
        try {
            var exe=System.Reflection.Assembly.GetEntryAssembly().Location;
            Process.Start(new ProcessStartInfo(exe,"--force-stopped "+id+" "+(int)Trigger+" "+Elapsed+" "+(returnedInTime?1:0)){UseShellExecute=false,CreateNoWindow=true});
        } finally {
            // Never target any other instance or process.
            if(!TerminateProcess(GetCurrentProcess(),70))Environment.FailFast("Emergency shutdown");
        }
    }
    public static bool Recover(string[] args){
        int old;
        if((args.Length!=2 && args.Length!=5) || args[0]!="--force-stopped" || !int.TryParse(args[1],out old)||old<=0)return false;
        if(args.Length==5){
            int trigger;long elapsed;
            if(!int.TryParse(args[2],out trigger)||!Enum.IsDefined(typeof(Source),trigger)||
               !long.TryParse(args[3],out elapsed)||elapsed<0||(args[4]!="0"&&args[4]!="1"))return false;
            RecoveryMessage="The last run was force-stopped. Source: "+Name((Source)trigger)+
                ". "+(args[4]=="1"?"Cancellation failed":"Engine missed the 250 ms stop deadline")+
                " after "+elapsed+" ms. DeskPilot restarted.";
        }
        try {using(var p=Process.GetProcessById(old)){p.WaitForExit(3000);}}catch(ArgumentException){}
        return true;
    }
    static Thread Worker(ThreadStart f,string name){return new Thread(f){Name=name,IsBackground=true};}
    public Emergency(Engine run){
        engine=run; mouse=MouseHook; key=EscapeHook;
        guard=Worker(Watch,"Stop deadline");cancel=Worker(Cancel,"Release held inputs");pump=Worker(Pump,"Emergency input");
        guard.Start();cancel.Start();pump.Start();
        if(!ready.WaitOne(3000)||!hooksReady){Stop(Source.Hook);throw new InvalidOperationException("Emergency input unavailable");}
    }
    public void Dispose(){
        if(engine!=null&&!engine.Done)Stop(Source.Internal);
        if(Interlocked.Exchange(ref closing,1)!=0)return;
        PostThreadMessage(threadId,WM_QUIT,IntPtr.Zero,IntPtr.Zero);
        pump.Join();
        wake.Set();guard.Join();cancel.Join();
        ready.Dispose();wake.Dispose();send.Dispose();returned.Dispose();
        GC.KeepAlive(mouse);GC.KeepAlive(key);
    }
}
}
