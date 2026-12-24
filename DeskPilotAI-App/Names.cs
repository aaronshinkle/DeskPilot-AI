using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace DeskPilot {
// Speech recognition does not know the names a person uses: "Drudge Report" becomes "Fredge Report".
// This puts a name from the person's own list back where something that sounds much like it was heard.
internal static class Names {
 internal const int Most=100;
 // One name per line or between commas.
 internal static string[] Split(string text){
    return (text??"").Split('\n','\r',',',';').Select(x=>Regex.Replace(x.Trim(),@"\s+"," ")).Where(x=>x.Length>2&&x.Length<=60&&Plain(x).Length>2).Distinct(StringComparer.OrdinalIgnoreCase).Take(Most).ToArray();
 }
 static string Plain(string s){
    var b=new StringBuilder();foreach(var c in s.Normalize(NormalizationForm.FormD))if(char.IsLetterOrDigit(c))b.Append(char.ToLowerInvariant(c));return b.ToString();
 }
 // How a word sounds, roughly: letters that sound alike become one, and vowels after the start go.
 static string Sound(string plain){
    var s=plain.Replace("ph","f").Replace("ck","k").Replace("gh","g").Replace("kn","n").Replace("wr","r").Replace("dge","j").Replace("ge","j").Replace("gi","j");
    var b=new StringBuilder();
    for(int i=0;i<s.Length;i++){
        var c=s[i];
        if(c=='c'||c=='q')c='k';else if(c=='v')c='b';else if(c=='z')c='s';else if(c=='d')c='t';
        if("aeiouyhw".IndexOf(c)>=0){if(i>0)continue;c='a';}
        if(b.Length==0||b[b.Length-1]!=c)b.Append(c);
    }
    return b.ToString();
 }
 static int Apart(string a,string b){
    var row=Enumerable.Range(0,b.Length+1).ToArray();
    for(int i=1;i<=a.Length;i++){int last=row[0];row[0]=i;for(int j=1;j<=b.Length;j++){int now=Math.Min(Math.Min(row[j]+1,row[j-1]+1),last+(a[i-1]==b[j-1]?0:1));last=row[j];row[j]=now;}}
    return row[b.Length];
 }
 static double Like(string a,string b){return 1-Apart(a,b)/(double)Math.Max(1,Math.Max(a.Length,b.Length));}
 // 0 when it is not the name, else how much it is like it. 1 is the name itself.
 internal static double Match(string heard,string name){
    string h=Plain(heard),n=Plain(name);if(h.Length==0||n.Length==0)return 0;if(h==n)return 1;
    double like=Like(h,n);string x=Sound(h),y=Sound(n);
    // Short words are easily alike by chance, so there the sound must agree as well.
    if(n.Length>=9&&like>=.8)return like;
    if(n.Length>=6&&like>=.65&&x==y&&x.Length>1)return like;
    if(x==y&&x.Length>=5&&like>=.4)return .7;
    if(n.Length>=5&&like>=.75&&Like(x,y)>=.75)return like;
    return 0;
 }
 internal static string Fix(string heard,string[] names){
    if(names==null||names.Length==0||string.IsNullOrWhiteSpace(heard))return heard;
    var words=Regex.Matches(heard,@"[\p{L}\p{N}][\p{L}\p{N}'\u2019.-]*[\p{L}\p{N}]|[\p{L}\p{N}]").Cast<Match>().ToArray();
    var found=new List<Tuple<double,int,int,string>>();
    foreach(var name in names){
        int count=name.Split(' ').Length;
        for(int size=Math.Max(1,count-1);size<=count+1;size++)for(int i=0;i+size<=words.Length;i++){
            // A web address stays as it is.
            if(words.Skip(i).Take(size).Any(w=>w.Value.IndexOf('.')>0&&w.Value.Length-w.Value.LastIndexOf('.')>2))continue;
            int from=words[i].Index,to=words[i+size-1].Index+words[i+size-1].Length;
            var score=Match(heard.Substring(from,to-from),name);if(score>(size>count?.85:0))found.Add(Tuple.Create(score-(size==count?0:.02),from,to,name));
        }
    }
    var taken=new List<Tuple<double,int,int,string>>();
    foreach(var f in found.OrderByDescending(f=>f.Item1))if(!taken.Any(t=>f.Item2<t.Item3&&t.Item2<f.Item3))taken.Add(f);
    foreach(var t in taken.OrderByDescending(t=>t.Item2))heard=heard.Substring(0,t.Item2)+t.Item4+heard.Substring(t.Item3);
    return heard;
 }
}
}
