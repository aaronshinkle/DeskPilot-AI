// Which AIs this PC can use already. Programs are only looked for, never started, and keys are never read: only their names.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows;
using System.Windows.Controls;
namespace DeskPilot {
internal static class Ollama {
 public const string Service="ollama";
 internal static string Test; // Another address in our own tests.
 // Models on this PC that can see pictures and use tools. Without both, a model cannot work here.
 public static volatile string[] Models=new string[0];
 public static volatile bool Running;
 static object Ask(string path,string body){
    var q=(HttpWebRequest)WebRequest.Create((Test??"http://127.0.0.1:11434")+path);q.Proxy=null;q.Timeout=q.ReadWriteTimeout=2000;q.AllowAutoRedirect=false;
    if(body!=null){q.Method="POST";q.ContentType="application/json";var b=Encoding.UTF8.GetBytes(body);using(var o=q.GetRequestStream())o.Write(b,0,b.Length);}
    using(var a=q.GetResponse())using(var r=new StreamReader(a.GetResponseStream(),Encoding.UTF8))return new JavaScriptSerializer{MaxJsonLength=16<<20}.DeserializeObject(r.ReadToEnd());
 }
 public static void Look(){
#if FIXTURE
    if(Test==null)return;
#endif
    var fit=new List<string>();Running=false;
    try{
        var d=Ask("/api/tags",null) as Dictionary<string,object>;object v;Running=d!=null;
        if(d!=null&&d.TryGetValue("models",out v)&&v is object[])foreach(var m in ((object[])v).OfType<Dictionary<string,object>>().Take(30)){
            var name=RunStats.Str(m,"name");if(!Program.Slug(name))continue;
            try{
                var one=Ask("/api/show",new JavaScriptSerializer().Serialize(new Dictionary<string,object>{{"model",name}})) as Dictionary<string,object>;object can;
                if(one!=null&&one.TryGetValue("capabilities",out can)&&can is object[]&&((object[])can).Contains("vision")&&((object[])can).Contains("tools"))fit.Add(name);
            }catch(Exception){}
        }
    }catch(Exception){}
    Models=fit.ToArray();
 }
}
internal static class ClaudeCode {
 internal static bool? Test;
 public static bool Here(){
    if(Test.HasValue)return Test.Value;
#if FIXTURE
    return false;
#else
    try{
        var home=Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);var roaming=Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
        return File.Exists(Path.Combine(home,@".local\bin\claude.exe"))||File.Exists(Path.Combine(roaming,@"npm\claude.cmd"));
    }catch(Exception){return false;}
#endif
 }
}
internal sealed partial class Program {
 // Services that could be used right now, besides those in the settings file.
 string[] ready=new string[0];
 internal static string[] Usable(string[] names){
    return Catalog.Services.Where(s=>s.Id==Codex.Service?Codex.Find().Length>0:s.Id==Ollama.Service?Ollama.Models.Length>0:HasKey(s,names)).Select(s=>s.Id).ToArray();
 }
 // On a thread of its own: Ollama gets up to two seconds for each answer.
 void FindAIs(Action<string[]> then){
    ThreadPool.QueueUserWorkItem(delegate{
        var names=KeyNames();Ollama.Look();var all=Usable(names);
        Post(()=>{if(closing)return;Safely("Looking for AIs",()=>{ready=all;OfferReady();if(then!=null)then(names);});});
    });
 }
 void OfferReady(){
    var box=Combo("CmbProvider");foreach(var id in ready)if(!box.Items.Contains(id))box.Items.Add(id);
    if(ProviderShown==Ollama.Service)FillModels();
 }
 internal static string FoundText(string[] ready,bool claude){
    var parts=new List<string>();
    foreach(var id in ready)parts.Add(id==Codex.Service?"ChatGPT app (your plan)":id==Ollama.Service?"Ollama with "+First(Catalog.Find(id)):"a key for "+Catalog.Find(id).Label);
    if(claude&&!ready.Contains("anthropic"))parts.Add("Claude Code (needs an Anthropic key)");
    return parts.Count==0?"":"Found on this PC: "+string.Join(", ",parts.ToArray())+".";
 }
 // In the first question for a key: what works without typing one.
 void ShowReady(Window d,ComboBox list){
    var row=(Panel)d.FindName("PnlFound");
    Action<string,string,Action> offer=(text,tip,act)=>{
        var b=new Button{Content=text,ToolTip=tip,Style=(Style)d.FindResource("SecondaryButtonStyle"),Margin=new Thickness(0,0,8,6)};
        b.Click+=(s,e)=>Safely("Choosing an AI",act);row.Children.Add(b);
    };
    foreach(var x in ready){
        var id=x;var s=Catalog.Find(id);if(id==Ollama.Service&&Ollama.Models.Length==0)continue; // Closed in the meantime.
        offer(id==Codex.Service?"Use my ChatGPT plan":id==Ollama.Service?"Use "+First(s)+" on this PC":"Use "+s.Label,id==Ollama.Service?"Free, and no picture leaves this PC. It is slower and makes more mistakes than the big models.":null,()=>{
            if(id==Codex.Service)UseCodex();else{if(!AddService(s))return;LoadConfig(false,true);Combo("CmbProvider").SelectedItem=id;Combo("CmbModel").Text=First(s);ApplyModel();}
            if(settings.Provider==id)d.Close();
        });
    }
    if(ClaudeCode.Here()&&!ready.Contains("anthropic")){
        offer("Use Claude","Anthropic does not allow other programs to use a Claude plan, so this needs an API key from console.anthropic.com.",()=>{list.SelectedIndex=Array.FindIndex(Catalog.Services,s=>s.Id=="anthropic");});
    }
    Show(d,"PnlFoundBox",row.Children.Count>0);
 }
 internal static string First(Service s){var here=Ollama.Models;return s.Id==Ollama.Service&&here.Length>0?here[0]:s.Default;}
}
}
