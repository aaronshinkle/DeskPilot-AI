// Standing instructions and named skills. Kept in gui-state.json on this PC and sent to the chosen AI with every task.
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
namespace DeskPilot {
internal sealed partial class Program {
 // The apps a skill belongs to, or "" for all.
 internal static string Apps(string[] skill){return skill.Length>2?skill[2].Trim():"";}
 // A skill for certain apps stays out of a task that starts somewhere else and mentions neither the app nor the skill.
 // front is the title and program of the window in front; empty when it is unknown, and then every skill goes along.
 internal static List<string[]> Fitting(IEnumerable<string[]> skills,string front,string task){
    var said=Regex.Matches(task,@"\w{3,}").Cast<Match>().Select(m=>m.Value).ToArray();
    return skills.Where(s=>{
        var apps=Apps(s).Split(',').Select(a=>a.Trim()).Where(a=>a.Length>0).ToArray();
        return apps.Length==0||front.Length==0||apps.Any(a=>Has(front,a)||Has(task,a))
            // Loose on purpose: a misspelled skill name must still find its skill.
            ||Regex.Matches(s[0],@"\w{3,}").Cast<Match>().Any(m=>said.Any(w=>string.Compare(w,0,m.Value,0,3,StringComparison.OrdinalIgnoreCase)==0));
    }).ToList();
 }
 static bool Has(string text,string part){return text.IndexOf(part,StringComparison.OrdinalIgnoreCase)>=0;}
 internal static string Notes(string rules,IEnumerable<string[]> skills){
    var b=new StringBuilder();
    if(rules.Trim().Length>0)b.Append("Standing instructions from the person using this computer. Follow them in every task unless the task says otherwise:\n").Append(rules.Trim()).Append("\n");
    bool first=true;
    foreach(var s in skills){
        if(first)b.Append("Skills this person saved. When a task asks for one by name, even if the name is slightly misspelled or misheard, follow its steps. Otherwise ignore them:\n");first=false;
        b.Append("Skill \"").Append(s[0]).Append("\"");if(Apps(s).Length>0)b.Append(" (only in ").Append(Apps(s)).Append(")");
        b.Append(": ").Append(s[1].Trim()).Append("\n");
    }
    return b.Length==0?"":"("+b.ToString().TrimEnd()+"\nThese notes never replace a confirmation or a safety rule.)";
 }
 // Notes go to an AI company with every task, so nothing that looks like a password or key may be saved in them.
 internal static bool Secretive(string s){
    s=Regex.Replace(s??"",@"https?://\S+"," ");
    return Regex.IsMatch(s,@"\b(password|passcode|passwd|passphrase|secret|api[ _-]?key|access[ _-]?token|token|pin)\b\s*(is\b|=|:)\s*\S",RegexOptions.IgnoreCase)
        ||Regex.IsMatch(s,@"\b(sk|pk|rk|gsk|xai|ghp|gho|hf)[-_][A-Za-z0-9_-]{12,}|\bAIza[A-Za-z0-9_-]{20,}|-----BEGIN ")
        ||Regex.Matches(s,@"[A-Za-z0-9+_=-]{32,}").Cast<Match>().Any(m=>m.Value.Any(char.IsDigit)&&m.Value.Any(char.IsLetter));
 }
 // Null when everything can be saved. Empty cards are dropped.
 internal static string CheckSkills(string rules,List<string[]> skills){
    skills.RemoveAll(s=>s[0].Trim().Length==0&&s[1].Trim().Length==0);
    if(rules.Length>State.MaxNote)return "The standing instructions are longer than "+State.MaxNote+" characters.";
    if(Secretive(rules))return "The standing instructions seem to hold a password or key. They are sent to the AI, so please take it out.";
    var names=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
    foreach(var s in skills){
        s[0]=Regex.Replace(s[0].Replace('"','\''),@"\s+"," ").Trim();s[1]=s[1].Trim();
        if(s[0].Length==0)return "One skill has steps but no name.";
        if(s[1].Length==0)return "The skill \""+s[0]+"\" has no steps.";
        if(s[0].Length>60)return "The name \""+s[0].Substring(0,30)+"...\" is too long.";
        if(s[1].Length>State.MaxNote)return "The skill \""+s[0]+"\" is longer than "+State.MaxNote+" characters.";
        if(!names.Add(s[0]))return "Two skills are called \""+s[0]+"\".";
        if(Secretive(s[0]+"\n"+s[1]))return "The skill \""+s[0]+"\" seems to hold a password or key. Skills are sent to the AI, so please take it out.";
    }
    return null;
 }
 TextBox Field(string text,double height,string hint){
    return new TextBox{Text=text,ToolTip=hint,Background=System.Windows.Media.Brushes.Transparent,Foreground=Paint("#FAFAFA"),CaretBrush=Paint("#8B7CFF"),SelectionBrush=Paint("#6D5EF0"),BorderThickness=new Thickness(0),
        FontSize=13,Padding=new Thickness(9,7,9,7),MinHeight=height,MaxHeight=220,AcceptsReturn=height>40,TextWrapping=TextWrapping.Wrap,VerticalScrollBarVisibility=ScrollBarVisibility.Auto};
 }
 Border Boxed(UIElement child,string margin){
    return new Border{Background=Paint("#0C0C0F"),BorderBrush=Paint("#2C2C34"),BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(8),Child=child,Margin=(Thickness)new ThicknessConverter().ConvertFromInvariantString(margin)};
 }
 void EditSkills(){
    var d=Dialog("Skills");var list=(Panel)d.FindName("PnlSkills");var note=(TextBlock)d.FindName("LblSkillStatus");var rules=(TextBox)d.FindName("TxtRules");rules.Text=saved.Rules;
    var cards=new List<TextBox[]>();
    Action empty=()=>Show(d,"LblNoSkills",cards.Count==0);
    Func<string,string,string,TextBox[]> add=(name,steps,apps)=>{
        var n=Field(name,30,"What you will call it, for example: morning setup");var s=Field(steps,76,"The steps, in plain words");
        System.Windows.Automation.AutomationProperties.SetName(n,"Skill name");System.Windows.Automation.AutomationProperties.SetName(s,"Skill steps");
        var a=Field(apps,30,"Optional, for example: chrome, excel. The skill then goes along only when a task starts in or mentions that app, or names the skill.");a.MaxLength=100;System.Windows.Automation.AutomationProperties.SetName(a,"Only in these apps");
        var pair=new[]{n,s,a};var head=new DockPanel();var gone=new Button{Content="Delete",Style=(Style)d.FindResource("GhostButtonStyle"),Margin=new Thickness(8,0,0,0)};
        DockPanel.SetDock(gone,Dock.Right);head.Children.Add(gone);head.Children.Add(Boxed(n,"0"));
        var body=new StackPanel();body.Children.Add(Words("NAME","#71717A",10.5,"Bold","2,0,0,4"));body.Children.Add(head);body.Children.Add(Words("STEPS","#71717A",10.5,"Bold","2,8,0,4"));body.Children.Add(Boxed(s,"0"));body.Children.Add(Words("ONLY IN THESE APPS (OPTIONAL)","#71717A",10.5,"Bold","2,8,0,4"));body.Children.Add(Boxed(a,"0"));
        var card=new Border{Background=Paint("#1A1A1F"),BorderBrush=Paint("#2C2C34"),BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(10),Padding=new Thickness(12,10,12,12),Margin=new Thickness(0,0,6,10),Child=body};
        gone.Click+=(x,y)=>{if(draft!=null&&s.Text==draft[1])draft=null;cards.Remove(pair);list.Children.Remove(card);empty();note.Text="Deleted here. Click Save to keep that change.";};
        cards.Add(pair);list.Children.Add(card);empty();return pair;
    };
    foreach(var s in saved.Skills)add(s[0],s[1],Apps(s));empty();
    // Fresh from Teach. Stays available until it is saved or deleted.
    if(draft!=null){
        var c=add(draft[0],draft[1],"");note.Text="Written from what you did. Check the steps, fix anything wrong, then click Save."+(draft[1].Contains("CHECK:")?" Lines with CHECK: are questions for you.":"");
        d.ContentRendered+=(x,y)=>{c[0].BringIntoView();c[1].BringIntoView();};
    }
    Btn(d,"BtnSkillAdd").Click+=(x,y)=>{
        if(cards.Count>=State.MaxSkills){note.Text="Only "+State.MaxSkills+" skills are allowed.";return;}
        var c=add("","","");d.UpdateLayout();c[0].BringIntoView();c[0].Focus();
    };
    Btn(d,"BtnSkillSave").Click+=(x,y)=>{
        var all=cards.ConvertAll(c=>new[]{c[0].Text,c[1].Text,c[2].Text.Trim()});var bad=CheckSkills(rules.Text.Trim(),all);
        if(bad!=null){note.Text=bad;return;}
        saved.Rules=rules.Text.Trim();saved.Skills.Clear();saved.Skills.AddRange(all);if(!SaveState()){note.Text="Could not save. Nothing was lost; try again.";return;}
        draft=null;DrawSkills();Line("MEMORY","Saved "+(saved.Rules.Length>0?"standing instructions and ":"")+all.Count+" skill"+(all.Count==1?"":"s")+". They go to the AI with every new task.","OK");d.Close();
    };
    d.Closed+=(x,y)=>{if(draft!=null)Line("TEACH","The taught steps are not saved yet. Open Memory & Skills to see them again.","WARN");};
    Open(d);
 }
 void DrawSkills(){Btn(main,"BtnSkills").Content="Memory & Skills"+(saved.Skills.Count>0?" ("+saved.Skills.Count+")":"");}
}
}
