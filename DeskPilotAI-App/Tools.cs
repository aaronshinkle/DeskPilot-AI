// Doctor, Usage, History, keys and recording run as a short-lived hidden copy of this same program.
using System;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Threading;
namespace DeskPilot {
internal sealed class ToolResult {
 public string Out="",Err="",Error="";
 public int Code=-1;
 public bool TimedOut;
 public double Seconds;
 public bool Ok {get{return Code==0&&!TimedOut&&Error.Length==0;}}
 public string All {get{return (Out+"\n"+Err).Trim();}}
}
internal static class Tool {
 public static string Exe {get{return System.Reflection.Assembly.GetEntryAssembly().Location;}}
 // Windows command-line quoting: backslashes double only in front of a quote.
 public static string Quote(string s){
    if(s.Length>0&&s.IndexOfAny(new[]{' ','\t','\n','\v','"'})<0)return s;
    var b=new StringBuilder("\"");int slashes=0;
    foreach(char c in s){
        if(c=='\\'){slashes++;continue;}
        b.Append('\\',c=='"'?slashes*2+1:slashes).Append(c);slashes=0;
    }
    return b.Append('\\',slashes*2).Append('"').ToString();
 }
 public static string Join(string[] args){return string.Join(" ",Array.ConvertAll(args,Quote));}
 // Blocks until the command ends. Never call it on the window's thread without a short limit.
 public static ToolResult Run(int limitMs,string input,params string[] args){
    var r=new ToolResult();var clock=Stopwatch.StartNew();
    try{
        var info=new ProcessStartInfo(Exe,Join(args)){UseShellExecute=false,CreateNoWindow=true,RedirectStandardInput=true,
            RedirectStandardOutput=true,RedirectStandardError=true,StandardOutputEncoding=Encoding.UTF8,StandardErrorEncoding=Encoding.UTF8,
            WorkingDirectory=AppDomain.CurrentDomain.BaseDirectory};
        using(var p=new Process{StartInfo=info}){
            var o=new StringBuilder();var e=new StringBuilder();
            p.OutputDataReceived+=(s,a)=>{if(a.Data!=null)lock(o)o.AppendLine(a.Data);};
            p.ErrorDataReceived+=(s,a)=>{if(a.Data!=null)lock(e)e.AppendLine(a.Data);};
            p.Start();p.BeginOutputReadLine();p.BeginErrorReadLine();
            if(input!=null){var raw=new UTF8Encoding(false).GetBytes(input+"\n");p.StandardInput.BaseStream.Write(raw,0,raw.Length);p.StandardInput.BaseStream.Flush();}
            p.StandardInput.Close();
            if(!p.WaitForExit(limitMs)){
                r.TimedOut=true;
                try{p.Kill();p.WaitForExit(2000);}catch(InvalidOperationException){}catch(System.ComponentModel.Win32Exception){}
            }else{
                r.Code=p.ExitCode;
                // A background child (the recorder) can keep the pipes open, so never wait for them without a limit.
                for(int i=0,last=-1;i<20;i++){int now;lock(o)lock(e)now=o.Length+e.Length;if(now==last&&i>2)break;last=now;Thread.Sleep(25);}
            }
            lock(o)r.Out=TextUtil.CleanBlock(o.ToString());lock(e)r.Err=TextUtil.CleanBlock(e.ToString());
        }
    }catch(Exception ex){r.Error=ex.Message;}
    r.Seconds=clock.Elapsed.TotalSeconds;
    return r;
 }
 public static void Open(string target,string args=""){
    using(Process.Start(new ProcessStartInfo(target,args){UseShellExecute=true})){}
 }
}
}
