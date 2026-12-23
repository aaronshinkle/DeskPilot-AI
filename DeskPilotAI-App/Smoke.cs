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
                var asked=sent.ToString();Last=asked;bool whole=asked.Contains("\"stream\":false");
                // A bad day: hangs up, then has an outage, then wants to scroll, then is done.
                // An AI that stops too early in every known way. The numbers are its answers, in order.
                if(asked.Contains("lighthouse")){
                    int n=Interlocked.Increment(ref early);
                    const string scroll="{\"tool_calls\":[{\"index\":0,\"id\":\"cN\",\"type\":\"function\",\"function\":{\"name\":\"scroll\",\"arguments\":\"{\\\"target\\\":{\\\"point\\\":{\\\"x\\\":0.5,\\\"y\\\":0.5}},\\\"delta\\\":-3FLAG}\"}}]}";
                    // The pretended screen never changes, and three scrolls without an effect rightly pause a task.
                    const string wait="{\"tool_calls\":[{\"index\":0,\"id\":\"cN\",\"type\":\"function\",\"function\":{\"name\":\"wait\",\"arguments\":\"{\\\"ms\\\":1}\"}}]}";
                    var say=n==1?scroll.Replace("FLAG",",\\\"finish_on_success\\\":true"):n==2?"{\"content\":\"Now the next one.\"}":n<7?wait:n==7?"{\"content\":\"All done. TASK_COMPLETE\"}":n==8?wait:"{\"content\":\"One was missing. TASK_COMPLETE\"}";
                    if(asked.Contains("\"finish_on_success\":{"))offered=true;
                    var b=Encoding.ASCII.GetBytes("data: {\"id\":\"f\",\"model\":\"fixture\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":"+say.Replace("cN","c"+n)+",\"finish_reason\":\""+(say[2]=='t'?"tool_calls":"stop")+"\"}]}\n\ndata: [DONE]\n\n");
                    var h=Encoding.ASCII.GetBytes("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: "+b.Length+"\r\n\r\n");
                    stream.Write(h,0,h.Length);stream.Write(b,0,b.Length);continue;
                }
                // Six steps, done, and then a yes to our check without the closing word. Or one plain sentence.
                if(asked.Contains("tidy the attic")||asked.Contains("walk in the garden")){
                    int n=Interlocked.Increment(ref plain);bool walk=asked.Contains("walk in the garden");
                    var say=walk?"{\"content\":\"The gate is open.\"}":n<7?"{\"tool_calls\":[{\"index\":0,\"id\":\"c"+n+"\",\"type\":\"function\",\"function\":{\"name\":\"wait\",\"arguments\":\"{\\\"ms\\\":1}\"}}]}":n==7?"{\"content\":\"Tidy. TASK_COMPLETE\"}":"{\"content\":\"Yes, everything is done.\"}";
                    var b=Encoding.ASCII.GetBytes("data: {\"id\":\"f\",\"model\":\"fixture\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":"+say+",\"finish_reason\":\""+(say[2]=='t'?"tool_calls":"stop")+"\"}]}\n\ndata: [DONE]\n\n");
                    var h=Encoding.ASCII.GetBytes("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: "+b.Length+"\r\n\r\n");
                    stream.Write(h,0,h.Length);stream.Write(b,0,b.Length);continue;
                }
                // Clicks once, waits once, then is done. Keeps the newest picture of every request.
                if(asked.Contains("paint the pier")){
                    int at=asked.LastIndexOf(Picture);if(at>=0){at+=Picture.Length;pier.Add(asked.Substring(at,asked.IndexOf('"',at)-at));}else pier.Add("");
                    ringTold=asked.Contains("thin magenta ring");
                    int n=pier.Count;var say=n>2?"{\"content\":\"Painted. TASK_COMPLETE\"}":"{\"tool_calls\":[{\"index\":0,\"id\":\"c"+n+"\",\"type\":\"function\",\"function\":{\"name\":"+(n==1?"\"click\",\"arguments\":\"{\\\"target\\\":{\\\"point\\\":{\\\"x\\\":0.25,\\\"y\\\":0.75}}}\"":"\"wait\",\"arguments\":\"{\\\"ms\\\":1}\"")+"}}]}";
                    var b=Encoding.ASCII.GetBytes("data: {\"id\":\"f\",\"model\":\"fixture\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":"+say+",\"finish_reason\":\""+(n>2?"stop":"tool_calls")+"\"}]}\n\ndata: [DONE]\n\n");
                    var h=Encoding.ASCII.GetBytes("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: "+b.Length+"\r\n\r\n");
                    stream.Write(h,0,h.Length);stream.Write(b,0,b.Length);continue;
                }
                if(asked.Contains("stormy")){
                    int turn=++storm;if(turn==1)continue;
                    var body=turn==2?"{}":"data: {\"id\":\"f\",\"model\":\"fixture\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":"+(turn==3?"{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"type\":\"function\",\"function\":{\"name\":\"scroll\",\"arguments\":\"{\\\"target\\\":{\\\"point\\\":{\\\"x\\\":0.5,\\\"y\\\":0.5}},\\\"delta\\\":-3}\"}}]},\"finish_reason\":\"tool_calls\"":"{\"content\":\"Calm again. TASK_COMPLETE\"},\"finish_reason\":\"stop\"")+"}]}\n\ndata: [DONE]\n\n";
                    var bytes=Encoding.ASCII.GetBytes("HTTP/1.1 "+(turn==2?"503 Service Unavailable":"200 OK")+"\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: "+body.Length+"\r\n\r\n"+body);
                    stream.Write(bytes,0,bytes.Length);continue;
                }
#if UI_TEST
                Thread.Sleep(650);
#endif
                string data="data: {\"id\":\"f\",\"model\":\"fixture\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"caf\\u00e9 \\ud83d\\ude80 TASK_COMPLETE\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
                if(asked.Contains("harbour"))data=data.Replace(" TASK_COMPLETE","\\nHOW_TO_REPEAT: Open harbour.example and press Reserve.\\nTASK_COMPLETE");
                if(whole)data="{\"choices\":[{\"finish_reason\":\"stop\",\"message\":{\"content\":\"NAME: Save report\\nSTEPS:\\nGoal: save it.\\n1. Pictures seen: "+(asked.Split(new[]{"data:image/jpeg;base64,/9j/"},StringSplitOptions.None).Length-1)+". Tools: "+asked.Contains("\"tools\"")+".\\nCHECK: why?\"}}],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":5}}";
                var response=Encoding.ASCII.GetBytes("HTTP/1.1 200 OK\r\nContent-Type: "+(whole?"application/json":"text/event-stream")+"\r\nConnection: close\r\nContent-Length: "+data.Length+"\r\n\r\n"+data);
                stream.Write(response,0,response.Length);
            }
        }catch(IOException) {}
    });
    worker.IsBackground=true;worker.Start();
    return cfg;
 }
 const string Picture="data:image/jpeg;base64,";static readonly List<string> pier=new List<string>();static volatile bool ringTold;
 // How many magenta pixels a picture has near a point, and elsewhere.
 static int[] Magenta(string jpeg,double x,double y){
    var n=new int[3];
    using(var m=new MemoryStream(Convert.FromBase64String(jpeg)))using(var p=new System.Drawing.Bitmap(m)){
        double cx=x*p.Width,cy=y*p.Height,reach=Math.Max(9,Math.Max(p.Width,p.Height)/110.0)+4;
        for(int i=0;i<p.Width;i++)for(int j=0;j<p.Height;j++){
            var c=p.GetPixel(i,j);if(c.R-c.G<80||c.B-c.G<80)continue;
            var d=Math.Sqrt((i-cx)*(i-cx)+(j-cy)*(j-cy));n[d<reach/3?1:d<=reach?0:2]++;
        }
    }
    return n;
 }
 // Only the picture right after a click shows where it landed, and the model is told what the ring means.
 public static void Ring(string cfg){
    var old=Environment.GetEnvironmentVariable("DESKPILOT_RING");
    try{
        foreach(var on in new[]{true,false}){
            Environment.SetEnvironmentVariable("DESKPILOT_RING",on?"1":"0");pier.Clear();
            var e=new Engine(cfg,"paint the pier","",false);var sw=Stopwatch.StartNew();var text="";
            while(!text.Contains("TASK_COMPLETE")){
                if(sw.ElapsedMilliseconds>20000)throw new Exception("ring: no end after "+pier.Count+" answers");
                var v=e.Poll();if(v==null){Thread.Sleep(4);continue;}
                if((string)v["event"]=="answer")text+=v["text"];else if((string)v["event"]=="error")throw new Exception("ring: "+v["reason"]);
            }
            End(e,"completed");
            if(pier.Count!=3||pier.Contains("")||ringTold!=on)throw new Exception("ring: "+pier.Count+" pictures, told "+ringTold);
            for(int i=0;i<3;i++){
                var n=Magenta(pier[i],.25,.75);var seen="picture "+(i+1)+": "+n[0]+" on the ring, "+n[1]+" inside, "+n[2]+" elsewhere";
                if(on&&i==1?n[0]<20||n[1]+n[2]>0:n[0]+n[1]+n[2]>0)throw new Exception("ring "+on+", "+seen);
            }
        }
    }finally{Environment.SetEnvironmentVariable("DESKPILOT_RING",old);}
    Console.WriteLine("PASS the picture after a click shows where it landed");
 }
 static int storm;
 // A lost connection and an outage must not end a task, and every step and problem must reach the window.
 static int early;static volatile bool offered;
 // None of its early stops may end the task: a "last" action, a note, and a claim that something else is still missing from.
 public static void Early(string cfg){
    early=0;int steps=0,turns=0,checks=0;var text="";var log="";var e=new Engine(cfg,"visit every lighthouse","",false);var sw=Stopwatch.StartNew();
    while(turns==0&&sw.ElapsedMilliseconds<30000){
        var v=e.Poll();if(v==null){Thread.Sleep(4);continue;}
        var name=(string)v["event"];if(name=="step")steps++;else if(name=="answer")text+=v["text"];else if(name=="log")log+=v["text"]+"\n";else if(name=="checking")checks++;else if(name=="error")throw new Exception("early: "+v["reason"]);
        else if(name=="turn"){turns++;if((string)v["result"]!="completed")throw new Exception("early ended "+v["result"]);}
    }
    End(e,"completed");
    if(early!=9||steps!=6||checks!=1||offered||text!="Now the next one.\nAll done. TASK_COMPLETE\nOne was missing. TASK_COMPLETE"||!log.Contains("whether everything is done"))throw new Exception("early: "+early+" answers, "+steps+" steps, offered "+offered+": "+text+"\n"+log);
    Console.WriteLine("PASS an AI that stops too early is sent back to work");
 }
 static int plain;
 // Answers to our check in its own words, and a spoken task that goes on after a pause: neither is asked again.
 public static void Plain(string cfg){
    foreach(bool voice in new[]{false,true}){
        // The hint for the next time is given once, not again with our own check.
        var file=Path.Combine(Path.GetTempPath(),"dp-learned-"+Guid.NewGuid().ToString("N")+".json");Environment.SetEnvironmentVariable("DESKPILOT_LEARNED",file);
        plain=0;var text="";var log="";var result="";var e=new Engine(cfg,voice?"":"tidy the attic","",voice);var sw=Stopwatch.StartNew();
        if(voice){Wait(e,"state","state","listening");e.Send(Engine.Op.Command,"Continue the same walk in the garden.");}
        while(result==""&&sw.ElapsedMilliseconds<20000){
            var v=e.Poll();if(v==null){Thread.Sleep(4);continue;}
            var name=(string)v["event"];if(name=="answer")text+=v["text"];else if(name=="log")log+=v["text"]+"\n";else if(name=="error")throw new Exception("plain: "+v["reason"]);else if(name=="turn")result=""+v["result"];
        }
        e.Stop();sw.Restart();while(!e.Done&&sw.ElapsedMilliseconds<3000)Thread.Sleep(5);
        Environment.SetEnvironmentVariable("DESKPILOT_LEARNED",null);File.Delete(file);
        int hints=Last.Split(new[]{"add one more line to your last answer"},StringSplitOptions.None).Length-1;if(!voice&&hints!=1)throw new Exception("plain: "+hints+" hints");
        int asks=log.Split(new[]{"Asking it once"},StringSplitOptions.None).Length-1;
        if(result!="completed"||plain!=(voice?1:8)||asks!=(voice?0:1)||text!=(voice?"The gate is open.":"Tidy. TASK_COMPLETE\nYes, everything is done."))throw new Exception("plain "+voice+": "+result+", "+plain+" answers, "+asks+" checks: "+text+"\n"+log);
    }
    Console.WriteLine("PASS a plain yes ends the check, and a resumed spoken task is not checked");
 }
 public static void Storm(string cfg){
    storm=0;var seen=new List<string>();string result="";
    var e=new Engine(cfg,"stormy weather","",false);{
        var sw=Stopwatch.StartNew();
        while(result==""&&sw.ElapsedMilliseconds<20000){
            var v=e.Poll();if(v==null){Thread.Sleep(4);continue;}
            var name=(string)v["event"];
            if(name=="step"){var s=(Dictionary<string,object>)v["step"];seen.Add("step "+s["action"]+" "+s["label"]+" "+s["result"]);}
            else if(name=="log"||name=="network"||name=="error")seen.Add(name+" "+(v.ContainsKey("text")?v["text"]:v["reason"]));
            else if(name=="turn")result=""+v["result"];
        }
        e.Stop();sw.Restart();while(!e.Done&&sw.ElapsedMilliseconds<3000)Thread.Sleep(5);
    }
    var all=string.Join("\n",seen);
    foreach(var x in new[]{"log Waited ","log AI request failed after ","log AI request: HTTP 503","log AI request: HTTP 200","network The AI service did not answer properly. Trying again, number 1, for up to ","network The AI service did not answer properly. Trying again, number 2, for up to ","network The AI service answers again after ","step scroll down "})if(!all.Contains(x))throw new Exception("storm without '"+x+"':\n"+all);
    if(result!="completed"||seen.Exists(x=>x.StartsWith("error ")))throw new Exception("storm ended "+result+":\n"+all);
    Console.WriteLine("PASS lost connection and outage: the task went on, and every step was reported");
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
 static volatile string Last="";
 // The hidden line about how a task was done is kept, never shown, and handed back with the same task.
 public static void Learn(string config){
    var file=Path.Combine(Path.GetDirectoryName(config),"learned-test.json");var old=Environment.GetEnvironmentVariable("DESKPILOT_LEARNED");Environment.SetEnvironmentVariable("DESKPILOT_LEARNED",file);
    try{
        for(int i=0;i<2;i++){
            var e=new Engine(config,"Reserve a table at the harbour","",false);var text="";
            if(i==1)Wait(e,"learned","fresh","False");
            while(true){var v=Wait(e,"answer");text+=(string)v["text"];if(text.Contains("TASK_COMPLETE"))break;}
            Wait(e,"learned","fresh","True");End(e,"completed");
            if(text!="caf\u00e9 \ud83d\ude80\nTASK_COMPLETE")throw new Exception("hidden line: "+text);
            if(Last.Contains("This worked before")!=(i==1)||!File.ReadAllText(file).Contains("press Reserve"))throw new Exception("memory round "+i);
        }
    }finally{Environment.SetEnvironmentVariable("DESKPILOT_LEARNED",old);}
 }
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
    Storm(cfg);Early(cfg);Plain(cfg);Ring(cfg);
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
