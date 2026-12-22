using System;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Threading;
using System.Collections.Generic;
namespace DeskPilot {
internal static class Smoke {
 public static string Fixture(){
    string dir=Path.Combine(Path.GetTempPath(),"dp-test-"+Guid.NewGuid().ToString("N"));
    Directory.CreateDirectory(dir);
    var server=new TcpListener(IPAddress.Loopback,0);
    server.Start();
    var port=((IPEndPoint)server.LocalEndpoint).Port;
    var cfg=Path.Combine(dir,"fixture.toml");
    File.WriteAllText(cfg,@"version = 1
[providers.local]
kind = ""openai-compat""
endpoint = ""http://127.0.0.1:PORT/v1""
model = ""fixture""
[providers.whisper]
kind = ""openai-transcribe""
endpoint = ""http://127.0.0.1:PORT/v1""
model = ""whisper-1""
[routing]
brain = { provider = ""local"", model = ""fixture"" }
speech = ""whisper""
decide = ""local""
motor = ""direct""
verify = ""os""
[control]
takeover_on_input = ""hotkey_only""
shell_confirm = ""never""
uia_enabled = false
[ui]
motion_trail = true
".Replace("PORT",port.ToString()),new UTF8Encoding(false));
    var worker=new Thread((ThreadStart)delegate{
        while(true)try{
            using(var client=server.AcceptTcpClient())
            using(var stream=client.GetStream()){
                stream.ReadTimeout=5000;
                var reader=new StreamReader(stream,Encoding.ASCII);
                string line;int length=0;
                while(!string.IsNullOrEmpty(line=reader.ReadLine())){
                    if(line.StartsWith("Content-Length:",StringComparison.OrdinalIgnoreCase))length=int.Parse(line.Substring(15));
                }
                var buf=new char[8192];
                var sent=new StringBuilder();while(length>0){int k=reader.Read(buf,0,Math.Min(length,buf.Length));if(k==0)break;length-=k;sent.Append(buf,0,k);}
                Interlocked.Increment(ref Asked);
                var asked=sent.ToString();bool whole=asked.Contains("\"stream\":false");
#if UI_TEST
                Thread.Sleep(650);
#endif
                string data="data: {\"id\":\"f\",\"model\":\"fixture\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"caf\\u00e9 \\ud83d\\ude80 TASK_COMPLETE\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
                if(whole)data="{\"choices\":[{\"finish_reason\":\"stop\",\"message\":{\"content\":\"NAME: Save report\\nSTEPS:\\nGoal: save it.\\n1. Pictures seen: "+(asked.Split(new[]{"data:image/jpeg;base64,/9j/"},StringSplitOptions.None).Length-1)+". Tools: "+asked.Contains("\"tools\"")+".\\nCHECK: why?\"}}],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":5}}";
                var response=Encoding.ASCII.GetBytes("HTTP/1.1 200 OK\r\nContent-Type: "+(whole?"application/json":"text/event-stream")+"\r\nConnection: close\r\nContent-Length: "+data.Length+"\r\n\r\n"+data);
                stream.Write(response,0,response.Length);
            }
        }catch(IOException) {}
    });
    worker.IsBackground=true;worker.Start();
    return cfg;
 }
 public static Dictionary<string,object> Wait(Engine e,string type,string field="",string expected=""){
    var sw=Stopwatch.StartNew();
    while(sw.ElapsedMilliseconds<8000) {
        var v=e.Poll();
        if(v==null){Thread.Sleep(4);continue;}
        var name=(string)v["event"];
        if(name=="error" || name=="rejected")throw new Exception(name+" "+(v.ContainsKey("reason")?v["reason"]:v["op"]));
        if(name==type && (field=="" || v[field].ToString()==expected))return v;
        if(name=="finished")throw new Exception("Unexpected "+v["result"]+" waiting for "+type+" "+expected);
    }
    throw new TimeoutException(type+" "+expected);
 }
 public static int Asked;
 // A short command is carried out by the engine itself. The model is never asked.
 public static void Instant(string config){
    foreach(var x in new[]{"scroll down","Press Ctrl+T.","scroll down and read it"}){
        int before=Asked;var e=new Engine(config,x,"(Standing note)",false);bool plain=x.Length>15;
        Wait(e,"answer","text",plain?"caf\u00e9 \ud83d\ude80 TASK_COMPLETE":"Done.");End(e,"completed");
        if(Asked-before!=(plain?1:0))throw new Exception("instant command: "+x+" asked "+(Asked-before));
    }
    Console.WriteLine("PASS instant commands without the model");
 }
 public static void End(Engine e,string result) {
    Wait(e,"finished","result",result);
    if(!SpinWait.SpinUntil(()=>e.Done,1000))throw new Exception("shutdown");
 }
 static void Main(){
    string cfg=Fixture();
    var p=Process.GetCurrentProcess();
    Console.WriteLine("Start threads="+p.Threads.Count);
    for(int i=0;i<20;i++){
        bool voice=i%2==1;
        var e=new Engine(cfg,"","",voice);
        var initial=Wait(e,"state","state",voice?"listening":"ready");
        if((bool)initial["muted"] || (bool)initial["voice"]!=voice)throw new Exception("mode leak");
        if(i==0){
            e.Send(Engine.Op.Edit);Wait(e,"state","state","editing");
            e.Send(Engine.Op.CancelEdit);Wait(e,"state","state","paused");
            e.Send(Engine.Op.Resume);Wait(e,"state","state","ready");
            e.Stop();End(e,"stopped");
        } else if(voice) {
            Wait(e,"level");
            e.Send(Engine.Op.Mute);Wait(e,"mute","muted","True");
            e.Send(Engine.Op.Unmute);Wait(e,"mute","muted","False");
            e.Stop();End(e,"stopped");
        } else {
            e.Send(Engine.Op.Command,"Local check caf\u00e9 \ud83d\ude80");
            Wait(e,"state","state","running");
            Wait(e,"answer","text","caf\u00e9 \ud83d\ude80 TASK_COMPLETE");
            End(e,"completed");
        }
        p.Refresh();
        Console.WriteLine("PASS {0} voice={1} threads={2} MB={3}",i+1,voice,p.Threads.Count,p.WorkingSet64/1048576);
    }
 }
}
}
