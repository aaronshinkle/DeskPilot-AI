using System;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Runtime.InteropServices;
namespace DeskPilot {
internal static class EmergencyTests {
 [DllImport("deskpilot_engine.dll",CallingConvention=CallingConvention.Cdecl)]
 static extern int dp_fixture_held(ulong run);
 static string Report(int pid){return Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"stop-"+pid+".log");}
 static int Id {get{return Process.GetCurrentProcess().Id;}}
 public static void RecordTimeout(long ms){
    File.AppendAllText(Report(Id),"deadline "+ms+Environment.NewLine);
 }
 static void Exercise(int path,bool stuck){
    string config=Smoke.Fixture();if(path==1&&!stuck)Smoke.Instant(config);
    var engine=new Engine(config,stuck?"__fixture_hang__":"","",false);
    Smoke.Wait(engine,"state","state","ready");
    if(stuck){
        var v=Smoke.Wait(engine,"stuck");
        if((int)v["held"]!=2 || dp_fixture_held(engine.Id)!=2)throw new Exception("Fixture failed to hold the simulated inputs");
    }
    using(var safety=new Emergency(engine)){
        safety.PublishButton(new IntPtr(123),0,0,10,10);
        safety.Simulate(4);safety.Simulate(5);safety.Simulate(6);
        Thread.Sleep(60);
        if((int)safety.Trigger!=0 || engine.Done)throw new Exception("False stop");
        var t=Stopwatch.StartNew();
        if(stuck){
            var monitor=new Thread((ThreadStart)delegate {
                while(t.ElapsedMilliseconds<240){
                    if(dp_fixture_held(engine.Id)==0){
                        File.AppendAllText(Report(Id),"released "+t.ElapsedMilliseconds+Environment.NewLine);
                        return;
                    }
                    Thread.Sleep(1);
                }
            });
            monitor.IsBackground=true;monitor.Start();
        }
        safety.Simulate(path);
        // Simulate an unresponsive window. No dispatcher or UI work occurs here.
        if(stuck){Thread.Sleep(4500);throw new Exception("Watchdog failed");}
        if(!SpinWait.SpinUntil(()=>engine.Done,1000))throw new Exception("Stop failed");
        if((int)safety.Trigger!=path || t.ElapsedMilliseconds>=250)throw new Exception("Late stop or wrong path");
        Console.WriteLine("PASS normal "+safety.Trigger+" "+t.ElapsedMilliseconds+"ms");
    }
 }
 static int Main(string[] args){
    if(Emergency.Recover(args)){
        File.AppendAllText(Report(int.Parse(args[1])),Emergency.RecoveryMessage+Environment.NewLine);
        return 0;
    }
    if(args.Length==2 && args[0]=="--stall"){
        Exercise(int.Parse(args[1]),true);
        return 99;
    }
    for(int i=1;i<=3;i++)Exercise(i,false);
    for(int i=1;i<=3;i++){
        var exe=System.Reflection.Assembly.GetEntryAssembly().Location;
        using(var p=Process.Start(new ProcessStartInfo(exe,"--stall "+i){UseShellExecute=false,CreateNoWindow=true})){
            if(!p.WaitForExit(12000)||p.ExitCode!=70)throw new Exception("Stall test did not terminate with 70");
            var log=Report(p.Id);
            string[] report=null;
            if(!SpinWait.SpinUntil(()=>{
                try{
                    report=File.ReadAllLines(log);
                    return report.Length>=3 && report[2]==Emergency.RecoveryMessage;
                }catch(IOException){return false;} // Recovery child is still writing.
            },6000))throw new Exception("No restart");
            if(report.Length!=3|| !report[0].StartsWith("released ")||!report[1].StartsWith("deadline "))throw new Exception("Missing release or deadline");
            long ms=long.Parse(report[1].Split(' ')[1]);
            if(ms<240||ms>450)throw new Exception("Deadline missed");
            Console.WriteLine("PASS stuck "+(Emergency.Source)i+": "+String.Join(" / ",report));
        }
    }
    return 0;
 }
}
}
