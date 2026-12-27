// Skills as SKILL.md files, the plain-text form that other AI programs use as well: a few lines between "---", then the steps.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
namespace DeskPilot {
internal sealed class SkillFile { public string Name="",Description="",Apps="",Steps="",Problem="",Folder=""; }
internal static class SkillFiles {
 public const int MostFiles=60,MostSteps=12000,MostBytes=256*1024;
 internal static string Folder {get{return Path.Combine(Path.GetDirectoryName(State.Own),"skills");}}
 static string Plain(string v){
    v=v.Trim();
    if(v.Length>1&&v[0]=='"'&&v[v.Length-1]=='"')return v.Substring(1,v.Length-2).Replace("\\\"","\"").Replace("\\\\","\\");
    if(v.Length>1&&v[0]=='\''&&v[v.Length-1]=='\'')return v.Substring(1,v.Length-2).Replace("''","'");
    return Regex.Replace(v,@"\s+#.*$","");
 }
 public static SkillFile Parse(string text){
    var s=new SkillFile();text=(text??"").TrimStart('\uFEFF').Replace("\r\n","\n").Replace('\r','\n');
    var m=Regex.Match(text,@"\A---[ \t]*\n(.*?)(?:^|\n)---[ \t]*(?:\n|\z)",RegexOptions.Singleline|RegexOptions.Multiline);
    if(!m.Success){s.Problem="It does not begin with a name between two lines of ---.";return s;}
    s.Steps=text.Substring(m.Length).Trim();
    var lines=m.Groups[1].Value.Split('\n');
    for(int i=0;i<lines.Length;i++){
        var f=Regex.Match(lines[i],@"^([A-Za-z_-]+)[ \t]*:(.*)$");if(!f.Success)continue;
        var v=f.Groups[2].Value.Trim();
        // "|" and ">": the text stands in the indented lines below. So does a value that simply goes on.
        bool block=Regex.IsMatch(v,@"^[|>][+-]?$");var parts=new List<string>();if(!block)parts.Add(v);
        while(i+1<lines.Length&&(lines[i+1].StartsWith(" ")||lines[i+1].StartsWith("\t")||lines[i+1].Trim().Length==0))parts.Add(lines[++i].Trim());
        v=string.Join(" ",parts.Where(p=>p.Length>0).ToArray());if(!block)v=Plain(v);
        switch(f.Groups[1].Value.ToLowerInvariant()){case "name":s.Name=Regex.Replace(v,@"\s+"," ").Trim();break;case "description":s.Description=v.Trim();break;case "apps":s.Apps=v.Trim();break;}
    }
    if(s.Name.Length==0)s.Problem="It has no name.";else if(s.Name.Length>60)s.Problem="Its name is too long.";
    else if(s.Steps.Length==0)s.Problem="It has no steps.";else if(s.Steps.Length>MostSteps)s.Problem="It is longer than "+MostSteps+" characters.";
    else if(Program.Secretive(s.Name+"\n"+s.Description+"\n"+s.Steps))s.Problem="It seems to hold a password or key. Skills are sent to the AI.";
    return s;
 }
 static string Quoted(string v){return "\""+Regex.Replace(v,@"\s+"," ").Replace("\\","\\\\").Replace("\"","\\\"")+"\"";}
 public static string Write(string name,string steps,string apps){
    var about=Regex.Replace(steps,@"\s+"," ").Trim();if(about.Length>160)about=about.Substring(0,160).TrimEnd()+"...";
    return "---\nname: "+Quoted(name)+"\ndescription: "+Quoted("Use when asked for \""+name+"\". "+about)+"\n"+(apps.Length>0?"apps: "+Quoted(apps)+"\n":"")+"---\n\n"+steps.Replace("\r\n","\n").Trim()+"\n";
 }
 public static SkillFile Read(string path){
    try{
        if(new FileInfo(path).Length>MostBytes)return new SkillFile{Problem="It is too large."};
        return Parse(File.ReadAllText(path,Encoding.UTF8));
    }catch(Exception ex){if(ex is IOException||ex is UnauthorizedAccessException)return new SkillFile{Problem=ex.Message};throw;}
 }
 // Every skills\<name>\SKILL.md, good or not.
 public static List<SkillFile> All(string folder){
    var all=new List<SkillFile>();
    try{
        if(!Directory.Exists(folder))return all;
        foreach(var dir in Directory.GetDirectories(folder).OrderBy(x=>x,StringComparer.OrdinalIgnoreCase).Take(MostFiles)){
            var path=Path.Combine(dir,"SKILL.md");if(!File.Exists(path))continue;
            var s=Read(path);s.Folder=Path.GetFileName(dir);if(s.Name.Length==0)s.Name=s.Folder;
            if(s.Problem.Length==0&&all.Any(x=>x.Name.Equals(s.Name,StringComparison.OrdinalIgnoreCase)))s.Problem="Another skill has the same name.";
            all.Add(s);
        }
    }catch(IOException){}catch(UnauthorizedAccessException){}
    return all;
 }
 static readonly HashSet<string> Small=new HashSet<string>("this that with from when what will your have about into then them they task tasks user users asks asked skill skills using used use open page file files make need needs want wants should would could computer deskpilot".Split(' '));
 static HashSet<string> Words(string s,int least){return new HashSet<string>(Regex.Matches(s.ToLowerInvariant(),@"\w+").Cast<Match>().Select(m=>m.Value).Where(w=>w.Length>=least&&!Small.Contains(w)));}
 // The task names it, or shares at least two telling words with its description.
 public static bool Wanted(SkillFile s,string task){
    var said=Words(task,3);var name=Words(s.Name.Replace('-',' ').Replace('_',' '),3);
    if(name.Count>0&&name.All(said.Contains)||task.IndexOf(s.Name,StringComparison.OrdinalIgnoreCase)>=0)return true;
    return Words(s.Description,4).Count(said.Contains)>=2;
 }
 // For one task. A spoken session does not begin with a task, so there the short ones go along until it gets too much.
 public static List<string[]> For(List<SkillFile> all,IEnumerable<string[]> own,string task,bool spoken){
    var names=new HashSet<string>(own.Select(x=>x[0]),StringComparer.OrdinalIgnoreCase);var take=new List<string[]>();int left=2*MostSteps;
    foreach(var s in all.Where(s=>s.Problem.Length==0&&!names.Contains(s.Name)&&(spoken||Wanted(s,task))).OrderBy(s=>spoken?s.Steps.Length:0)){
        if(s.Steps.Length>left)continue;left-=s.Steps.Length;take.Add(new[]{s.Name,s.Steps,s.Apps});
    }
    return take;
 }
}
}
