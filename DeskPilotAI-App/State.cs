// Saved window settings and history. A copy outside the installed folder keeps its own file and only reads the installed one.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Input;
namespace DeskPilot {
internal sealed class RunEntry {
 public string At="",Prompt="",Result="",Duration="",Summary="",Last="",Model="",Replay="";
 public string[] Steps=new string[0];
 public bool Voice;
 // Rounds of one repeated task share this. Not saved.
 public string Series="";
 public int? Clicks,Landed;
 public double? Cost;
 public int Frames;
}
internal sealed class State {
 public const int MaxPrompts=20,MaxPresets=24,MaxModels=15,MaxRuns=60,MaxChars=8000,MaxSkills=20,MaxNote=4000;
 public string Rules="";
 public readonly List<string[]> Skills=new List<string[]>();
 public Dictionary<string,object> Data=new Dictionary<string,object>();
 public readonly List<string> Prompts=new List<string>(),Models=new List<string>();
 public readonly List<string[]> Presets=new List<string[]>();
 public readonly List<RunEntry> Runs=new List<RunEntry>();
 public string Note="";
 // The saved file exists but could not be opened. Saving would replace everything in it with nothing.
 bool unread;
 public string Get(string key,string other){object v;return Data.TryGetValue(key,out v)&&v is string&&((string)v).Trim().Length>0?((string)v).Trim():other;}
 public bool Get(string key,bool other){object v;return Data.TryGetValue(key,out v)&&v is bool?(bool)v:other;}
 public static string Own=Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"gui-state.json");
 public static string Installed {get{
#if FIXTURE
    return Own;
#else
    return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"DeskPilotAI\\gui-state.json");
#endif
 }}
 static JavaScriptSerializer Json(){return new JavaScriptSerializer{MaxJsonLength=64<<20,RecursionLimit=20};}
 public static State Load(){
    var s=new State();
    foreach(var path in new[]{Own,Installed}){
        if(!File.Exists(path))continue;
        try{
            string text=null;
            for(int i=0;text==null;i++)try{text=File.ReadAllText(path,Encoding.UTF8);}catch(IOException){if(i==9)throw;Thread.Sleep(150);}
            var data=Json().DeserializeObject(text) as Dictionary<string,object>;
            if(data!=null){s.Data=data;break;}
        }catch(Exception ex){
            if(ex is IOException||ex is UnauthorizedAccessException){
                if(path==Own){s.unread=true;s.Note="Your saved history and settings could not be opened ("+ex.Message.TrimEnd('.')+"). They are safe and nothing will be saved over them. Close DeskPilot and start it again.";break;}
                continue;
            }
            if(path!=Own)continue;
            var bad=path+".corrupt-"+DateTime.Now.ToString("yyyyMMdd-HHmmss");
            try{File.Move(path,bad);s.Note="The saved settings could not be read. The old file is kept as "+bad;}catch(IOException){}
        }
    }
    s.Unpack();return s;
 }
 static IEnumerable<object> Items(Dictionary<string,object> d,string key){object v;return d.TryGetValue(key,out v)&&v is object[]?(object[])v:new object[0];}
 static string Str(Dictionary<string,object> d,string key){object v;return d.TryGetValue(key,out v)&&v!=null?Convert.ToString(v,CultureInfo.InvariantCulture):"";}
 static double? Num(Dictionary<string,object> d,string key){double n;return double.TryParse(Str(d,key),NumberStyles.Float,CultureInfo.InvariantCulture,out n)?n:(double?)null;}
 void Unpack(){
    foreach(var o in Items(Data,"promptHistory")){var p=o as string;if(!string.IsNullOrWhiteSpace(p)&&!Prompts.Contains(p)&&Prompts.Count<MaxPrompts)Prompts.Add(p);}
    foreach(var o in Items(Data,"customModels")){var m=(o as string??"").Trim();if(Program.Slug(m)&&!Models.Contains(m)&&Models.Count<MaxModels)Models.Add(m);}
    if(Data.ContainsKey("presets"))foreach(var o in Items(Data,"presets")){
        var d=o as Dictionary<string,object>;if(d==null||Presets.Count>=MaxPresets)continue;
        var p=Str(d,"prompt").Trim();var l=Str(d,"label").Trim();if(p.Length>0)Presets.Add(new[]{l.Length>0?l:Program.PresetLabel(p),p});
    }else Presets.AddRange(Catalog.Presets);
    Rules=Str(Data,"instructions").Trim();
    foreach(var o in Items(Data,"skills")){
        var d=o as Dictionary<string,object>;if(d==null||Skills.Count>=MaxSkills)continue;
        var n=Str(d,"name").Trim();var t=Str(d,"steps").Trim();if(n.Length>0&&t.Length>0)Skills.Add(new[]{n,t,Str(d,"app").Trim()});
    }
    foreach(var o in Items(Data,"runHistory")){
        var d=o as Dictionary<string,object>;if(d==null||Runs.Count>=MaxRuns||Str(d,"prompt").Trim().Length==0)continue;
        var steps=new List<string>();foreach(var x in Items(d,"steps"))if(x!=null)steps.Add(x.ToString());
        object v;Runs.Add(new RunEntry{At=Str(d,"at"),Prompt=Str(d,"prompt"),Result=Str(d,"result"),Duration=Str(d,"duration"),Summary=Str(d,"summary"),Last=Str(d,"last"),
            Model=Str(d,"model"),Replay=Str(d,"replay"),Steps=steps.ToArray(),Voice=d.TryGetValue("voice",out v)&&v is bool&&(bool)v,
            Clicks=(int?)Num(d,"clicks"),Landed=(int?)Num(d,"landed"),Cost=Num(d,"cost"),Frames=(int)(Num(d,"frames")??0)});
    }
 }
 // Same format as v0.6.7, so going back to it keeps everything.
 public void Save(){
    if(unread)throw new IOException("the saved file could not be opened at start, so it is left as it was. Start DeskPilot again.");
    Data["version"]=1;Data["savedAt"]=DateTime.Now.ToString("o");
    Data["promptHistory"]=Prompts.ToArray();Data["customModels"]=Models.ToArray();
    Data["presets"]=Presets.ConvertAll(p=>(object)new Dictionary<string,object>{{"label",p[0]},{"prompt",p[1]}}).ToArray();
    Data["instructions"]=Rules;Data["skills"]=Skills.ConvertAll(k=>(object)new Dictionary<string,object>{{"name",k[0]},{"steps",k[1]},{"app",k.Length>2?k[2]:""}}).ToArray();
    Data["runHistory"]=Runs.ConvertAll(r=>(object)new Dictionary<string,object>{{"at",r.At},{"prompt",r.Prompt},{"result",r.Result},{"duration",r.Duration},{"summary",r.Summary},
        {"last",r.Last},{"steps",r.Steps},{"model",r.Model},{"voice",r.Voice},{"clicks",r.Clicks},{"landed",r.Landed},{"cost",r.Cost},{"replay",r.Replay},{"frames",r.Frames}}).ToArray();
    AtomicFile.WriteAllBytes(Own,new UTF8Encoding(false).GetBytes(Json().Serialize(Data)));
 }
}
internal sealed class Shortcut
 {
 public uint Mods,Key;
 public string Text;
 // "Ctrl+Alt+Space" and friends. Returns null for anything unusable, including a key with no modifier.
 public static Shortcut Parse(string s){
    if(string.IsNullOrWhiteSpace(s))return null;
    uint mods=0;string name=null;
    foreach(var raw in s.Split('+')){
        var p=raw.Trim();if(p.Length==0)continue;
        switch(p.ToLowerInvariant()){
        case "ctrl":case "control":mods|=2;continue;
        case "alt":mods|=1;continue;
        case "shift":mods|=4;continue;
        case "win":case "windows":mods|=8;continue;
        }
        if(name!=null)return null;name=p;
    }
    if(name==null||mods==0)return null;
    switch(name.ToLowerInvariant()){
    case "esc":name="Escape";break;case "del":name="Delete";break;case "ins":name="Insert";break;
    case "pgup":name="PageUp";break;case "pgdn":name="PageDown";break;case "break":name="Pause";break;case "return":name="Enter";break;
    }
    if(name.Length==1&&char.IsDigit(name[0]))name="D"+name;
    Key key;
    if(!Enum.TryParse(name,true,out key)||!Enum.IsDefined(typeof(Key),key)||key==System.Windows.Input.Key.None)return null;
    int vk=KeyInterop.VirtualKeyFromKey(key);if(vk<=0)return null;
    var shown=key.ToString();if(shown=="Escape")shown="Esc";if(shown.Length==2&&shown[0]=='D'&&char.IsDigit(shown[1]))shown=shown.Substring(1);
    return new Shortcut{Mods=mods,Key=(uint)vk,Text=((mods&2)!=0?"Ctrl+":"")+((mods&1)!=0?"Alt+":"")+((mods&4)!=0?"Shift+":"")+((mods&8)!=0?"Win+":"")+shown};
 }
}
}
