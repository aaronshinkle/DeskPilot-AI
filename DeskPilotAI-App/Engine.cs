using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using System.Collections.Generic;

namespace DeskPilot {
internal sealed class Engine {
 const string Dll="deskpilot_engine.dll";
 const CallingConvention C=CallingConvention.Cdecl;
 [DllImport(Dll,CallingConvention=C)] static extern ulong dp_start(byte[] path,byte[] text,byte[] notes,int voice);
 [DllImport(Dll,CallingConvention=C)] static extern int dp_send(ulong run,int op,byte[] text);
 [DllImport(Dll,CallingConvention=C)] static extern int dp_done(ulong run);
 [DllImport(Dll,CallingConvention=C)] static extern int dp_stop(ulong run);
 [DllImport(Dll,CallingConvention=C)] static extern int dp_poll(ulong run,[Out] byte[] buffer,int length);
 [DllImport(Dll,CallingConvention=C)] static extern int dp_command();
 public static int Command(){return dp_command();}
 [DllImport(Dll,CallingConvention=C)] static extern int dp_describe(byte[] path,byte[] parts);
 [DllImport(Dll,CallingConvention=C)] static extern int dp_describe_text([Out] byte[] buffer,int length);
 [DllImport(Dll,CallingConvention=C)] static extern void dp_describe_cancel();
 public static void CancelDescribe(){dp_describe_cancel();}
 // Asks the AI one question with pictures. Blocks for up to three minutes.
 public static Dictionary<string,object> Describe(string path,string parts){
    int ok=dp_describe(Utf8(Path.GetFullPath(path)),Utf8(parts));
    var b=new byte[Math.Max(1,dp_describe_text(null,0))];int n=dp_describe_text(b,b.Length);
    var r=n>0?new JavaScriptSerializer().DeserializeObject(Encoding.UTF8.GetString(b,0,n)) as Dictionary<string,object>:null;
    if(r!=null&&ok!=1&&!r.ContainsKey("error"))r=null;
    return r??new Dictionary<string,object>{{"error","The engine did not answer."}};
 }
 public readonly ulong Id;
 public enum Op { Command=1,Pause,Resume,Mute,Unmute,Edit,CancelEdit,TextOnly,VoiceAgain,Hush,Unhush }
 static byte[] Utf8(string s) {
    if(s==null || s.Contains("\0")) throw new ArgumentException("Invalid text");
    return Encoding.UTF8.GetBytes(s+"\0");
 }
 public Engine(string path,string prompt,string notes,bool voice) {
    Id=dp_start(Utf8(Path.GetFullPath(path)),Utf8(prompt),Utf8(notes),voice?1:0);
    if(Id==0) throw new InvalidOperationException("Could not start session");
 }
 public bool Done { get {return dp_done(Id)==1;} }
 public void Stop(){dp_stop(Id);}
 public void Send(Op op,string text="") {
    if(dp_send(Id,(int)op,Utf8(text))==0) throw new InvalidOperationException("Session no longer accepting commands");
 }
 readonly JavaScriptSerializer json = new JavaScriptSerializer();
 byte[] buffer=new byte[8192];
 public Dictionary<string,object> Poll(){
    int n=dp_poll(Id,buffer,buffer.Length);
    if(n==0)return null;
    if(n<0){ if(n < -2097152)throw new InvalidDataException();buffer=new byte[-n];return Poll();}
    return json.Deserialize<Dictionary<string,object>>(Encoding.UTF8.GetString(buffer,0,n));
 }
}
}
