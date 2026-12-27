// Model, timeout and API key settings. The settings file is only changed after a backup, and never its key entries.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
namespace DeskPilot {
internal sealed class Config {
 public bool Exists,Mismatch,ProviderSet;
 public string Error="",Provider="openrouter",Model="",BrainModel="",ProviderModel="",TimeoutPath,TimeoutRaw,ActionPath,ActionRaw;
 public string[] Warnings=new string[0];
 public List<string> Providers=new List<string>{"openrouter"};
 public DateTime Stamp,Loaded=DateTime.Now;
 public static string Key(string name){return Regex.IsMatch(name,"^[A-Za-z0-9_-]+$")?name:TomlEditor.FormatBasicString(name);}
 static string Trim(string s){return (s??"").Trim();}
 public static Config Read(string path){
    var c=new Config();
    if(!File.Exists(path))return c;
    c.Exists=true;
    try{
        c.Stamp=File.GetLastWriteTimeUtc(path);
        var ed=TomlEditor.Parse(TextFileCodec.Read(path).Text);
        c.Warnings=ed.Warnings;
        var found=ed.GetProviderNames();
        foreach(var p in found){
            if(Regex.IsMatch(ed.GetString("providers."+Key(p)+".kind")??"","transcribe|realtime|live"))continue;
            if(!c.Providers.Contains(p))c.Providers.Add(p);
        }
        c.BrainModel=Trim(ed.GetString("routing.brain.model"));
        var brain=Trim(ed.GetString("routing.brain.provider"));
        c.ProviderSet=brain.Length>0;
        c.Provider=c.ProviderSet?brain:found.Length==0||found.Contains("openrouter")?"openrouter":found[0];
        if(!c.Providers.Contains(c.Provider))c.Providers.Add(c.Provider);
        c.ProviderModel=Trim(ed.GetString("providers."+Key(c.Provider)+".model"));
        c.Model=c.BrainModel.Length>0?c.BrainModel:c.ProviderModel;
        c.Mismatch=c.BrainModel.Length>0&&c.ProviderModel.Length>0&&c.BrainModel!=c.ProviderModel;
        c.TimeoutPath=ed.FindKeyByName("model_timeout_secs");if(c.TimeoutPath!=null)c.TimeoutRaw=ed.GetRaw(c.TimeoutPath);
        c.ActionPath=ed.FindKeyByName("action_block_enabled");if(c.ActionPath!=null)c.ActionRaw=ed.GetRaw(c.ActionPath);
    }catch(Exception ex){c.Error=ex.Message;}
    return c;
 }
 public long? Timeout {get{long n;return long.TryParse((TimeoutRaw??"").Trim().Replace("_",""),NumberStyles.AllowLeadingSign,CultureInfo.InvariantCulture,out n)?n:(long?)null;}}
 public bool? Action {get{var s=(ActionRaw??"").Trim();return s=="true"?true:s=="false"?false:(bool?)null;}}
 // Every environment or key entry, as written. It must be identical before and after an edit.
 static string Protected(TomlEditor ed){
    var items=ed.Entries.Where(e=>TomlEditor.IsProtectedPath(e.FullPath)).Select(e=>e.FullPath+"="+e.Raw).ToList();
    items.Sort(StringComparer.Ordinal);return string.Join("\n",items.ToArray());
 }
 public static string Backup(string path,string note=""){
    var dir=Path.Combine(Path.GetDirectoryName(path),"backups");Directory.CreateDirectory(dir);
    // Two backups in the same millisecond must not replace each other.
    string dest;var at=DateTime.Now;
    do{dest=Path.Combine(dir,"deskdive.toml."+at.ToString("yyyyMMdd-HHmmss-fff")+note+".bak");at=at.AddMilliseconds(1);}while(File.Exists(dest));
    File.Copy(path,dest,false);
    foreach(var old in Directory.GetFiles(dir,"deskdive.toml.*.bak").OrderByDescending(f=>Path.GetFileName(f),StringComparer.Ordinal).Skip(10))
        try{File.Delete(old);}catch(IOException){}catch(UnauthorizedAccessException){}
    return dest;
 }
 // Reads, edits, checks, backs up, writes and reads back. Returns the messages, or null when nothing changed.
 public static string[] Update(string path,Func<TomlEditor,TomlEditResult[]> edit,Func<TomlEditor,string> verify,bool create,out string backup){
    backup=null;bool exists=File.Exists(path);string text="",kind="utf8";
    if(exists){
        var file=TextFileCodec.Read(path);
        if(!TextFileCodec.RoundTrips(file))throw new InvalidOperationException("The settings file has bytes that cannot be rewritten exactly. Nothing was changed; edit it by hand.");
        text=file.Text;kind=file.EncodingKind;
    }else if(!create)throw new FileNotFoundException("The settings file was not found: "+path);
    var before=Protected(TomlEditor.Parse(text));var ed=TomlEditor.Parse(text);
    var results=edit(ed);
    var bad=results.Where(r=>!r.Success).Select(r=>r.Message).ToArray();
    if(bad.Length>0)throw new InvalidOperationException("Nothing was written: "+string.Join("; ",bad));
    var next=ed.ToText();
    if(next==text)return null;
    var check=TomlEditor.Parse(next);
    if(Protected(check)!=before)throw new InvalidOperationException("Refused: an API key or environment setting would have changed.");
    var problem=verify==null?null:verify(check);
    if(problem!=null)throw new InvalidOperationException("Check failed, nothing written: "+problem);
    if(exists)backup=Backup(path);
    AtomicFile.WriteAllBytes(path,TextFileCodec.Encode(next,kind));
    if(TextFileCodec.Read(path).Text!=next)throw new InvalidOperationException("The settings file differs from what was written. Backup: "+backup);
    return results.Select(r=>r.Message).ToArray();
 }
 public static string[] SetModel(string path,string provider,string model,bool create,out string backup){
    var section="providers."+Key(provider);
    // Going to a direct service switches the provider; an existing provider entry is kept in step.
    Func<TomlEditor,bool> named=ed=>provider!="openrouter"||ed.FindEntry("routing.brain.provider")!=null;
    return Update(path,ed=>{
        var list=new List<TomlEditResult>{ed.SetString(section,"model",model)};
        if(named(ed))list.Add(ed.SetString("routing","brain.provider",provider));
        list.Add(ed.SetString("routing","brain.model",model));return list.ToArray();
    },ed=>ed.GetString(section+".model")!=model||ed.GetString("routing.brain.model")!=model||named(ed)&&ed.GetString("routing.brain.provider")!=provider?"the model did not read back":null,create,out backup);
 }
}
internal sealed partial class Program {
 Config settings=new Config();
 bool quiet,actionTouched;
 const string Shown="the settings file";
 ComboBox Combo(string id){return (ComboBox)main.FindName(id);}
 string ProviderShown {get{return (Combo("CmbProvider").SelectedItem as string??"openrouter").Trim();}}
 internal static bool Slug(string s){return !string.IsNullOrWhiteSpace(s)&&s.Length<=200&&Regex.IsMatch(s,@"^[A-Za-z0-9][A-Za-z0-9._:@+~\-]*(?:/[A-Za-z0-9][A-Za-z0-9._:@+~\-]*)*$");}
 // A saved custom model is listed only where it can be used.
 internal static bool Fits(string slug,Service s){
    int i=slug.IndexOf('/');
    if(s==null||s.Vendor==null)return i>=0;
    return i<0||slug.Substring(0,i).Equals(s.Vendor,StringComparison.OrdinalIgnoreCase);
 }
 // How long the model may think before each step. The two fastest also let it send up to three steps at once.
 internal string aim="report";
 static readonly string[][] AimChoices={
    new[]{"report","Report wrong clicks","A click that lands on something else is made and noted in the console."},
    new[]{"stop","Stop wrong clicks","A click that would land on something else is not made. The AI hears what is there and aims again."},
    new[]{"off","Don't check clicks","Control names on the screen are not read. Try this if a web browser feels slower."}};
 void SetupAim(){
    var c=Combo("CmbAim");aim=saved.Get("clickCheck","report");if(!AimChoices.Any(x=>x[0]==aim))aim="report";
    foreach(var x in AimChoices)c.Items.Add(new ComboBoxItem{Content=x[1],Tag=x[0],ToolTip=x[2]});
    c.SelectedIndex=Array.FindIndex(AimChoices,x=>x[0]==aim);
    c.SelectionChanged+=(s,e)=>{
        if(c.SelectedIndex<0)return;var x=AimChoices[c.SelectedIndex];aim=x[0];saved.Data["clickCheck"]=aim;SaveState();
        Line("CONFIG","Clicks: "+x[1]+". "+x[2]+(active?" Takes effect at the next task.":""));
    };
 }
 // Models worth asking when the chosen one gets nowhere. They cost more, but only for a few steps.
 static readonly string[] StrongerModels={"openai/gpt-6.1-terra","google/gemini-4-neon","anthropic/claude-sonnet-5.6","anthropic/claude-opus-5.6","openai/gpt-6.2-sol","openai/gpt-6.3-astra"};
 string stronger="";
 void SetupStronger(){
    var c=Combo("CmbStronger");stronger=saved.Get("strongerModel","");
    c.Items.Add(new ComboBoxItem{Content="Keep my model",Tag="",ToolTip="No other model is used."});
    foreach(var x in Catalog.Models.Where(x=>StrongerModels.Contains(x.Slug)))c.Items.Add(new ComboBoxItem{Content=x.Slug.Substring(x.Slug.IndexOf('/')+1),Tag=x.Slug,ToolTip=x.Note});
    var at=c.Items.Cast<ComboBoxItem>().ToList().FindIndex(x=>(string)x.Tag==stronger);if(at<0){at=0;stronger="";}c.SelectedIndex=at;
    c.SelectionChanged+=(s,e)=>{
        var x=c.SelectedItem as ComboBoxItem;if(x==null)return;stronger=(string)x.Tag;SaveState();
        if(stronger=="")Line("CONFIG","If stuck: keep my model."+(active?" Takes effect at the next task.":""));
        else if(StrongerFor(stronger,settings.Provider,settings.Model)=="")Line("CONFIG","If stuck: "+x.Content+". It is not used with your present model, because it needs the same service and must be a different model.","WARN");
        else Line("CONFIG","If stuck: "+x.Content+" takes over after three steps without any effect, until things work again. It costs more per step."+(active?" Takes effect at the next task.":""));
    };
 }
 // For when the chosen model does not answer. Off until somebody picks one, because it can cost more.
 static readonly string[] BackupModels={"google/gemini-3.8-flash","openai/gpt-6.1-terra","openai/gpt-6-luna","anthropic/claude-haiku-5.5","anthropic/claude-sonnet-5.6","qwen/qwen4-max","google/gemini-4-neon","x-ai/grok-4.7"};
 string backup="";
 void SetupBackup(){
    var c=Combo("CmbBackup");backup=saved.Get("backupModel","");
    c.Items.Add(new ComboBoxItem{Content="No backup",Tag="",ToolTip="DeskPilot keeps trying your model for up to 5 minutes."});
    foreach(var x in Catalog.Models.Where(x=>BackupModels.Contains(x.Slug)))c.Items.Add(new ComboBoxItem{Content=x.Slug.Substring(x.Slug.IndexOf('/')+1),Tag=x.Slug,ToolTip=x.Note});
    var at=c.Items.Cast<ComboBoxItem>().ToList().FindIndex(x=>(string)x.Tag==backup);if(at<0){at=0;backup="";}c.SelectedIndex=at;
    c.SelectionChanged+=(s,e)=>{
        var x=c.SelectedItem as ComboBoxItem;if(x==null)return;backup=(string)x.Tag;SaveState();
        if(backup=="")Line("CONFIG","If no answer: keep trying my model."+(active?" Takes effect at the next task.":""));
        else if(StrongerFor(backup,settings.Provider,settings.Model)=="")Line("CONFIG","If no answer: "+x.Content+". It is not used with your present model, because it needs the same service (OpenRouter or OpenAI) and must be a different model.","WARN");
        else Line("CONFIG","If no answer: "+x.Content+" takes over for the rest of a task when your model fails three times in a row. It has its own price: "+x.ToolTip+"."+(active?" Takes effect at the next task.":""));
    };
 }
 // The name of that model at the service in use, or nothing when it cannot take over there.
 internal static string StrongerFor(string wanted,string provider,string model){
    if(string.IsNullOrEmpty(wanted)||wanted==model)return "";
    var id=(provider??"").ToLowerInvariant();if(id=="openrouter")return wanted;
    string vendor;if(id=="openai"&&Catalog.Vendors.TryGetValue(id,out vendor)&&wanted.StartsWith(vendor+"/")){var name=wanted.Substring(vendor.Length+1);return name==model||wanted==model?"":name;}
    return "";
 }
 // Off at first: it needs a key of the person's own and tells Google the names on the screen.
 void SetupQuick(){
    var box=(CheckBox)main.FindName("ChkQuick");box.IsChecked=saved.Get("quickClicks",false);
    box.Click+=(s,e)=>{
        if(box.IsChecked==true&&!Ask("Quick clicks use Gemini Decision 2 from Google, with your own Google Gemini key. It costs roughly 15 to 45 cents per 1,000 clicks.\n\nFor a click by name, DeskPilot sends Google the names and places of the buttons, links and fields in the front window. No picture is sent. Mail addresses and long numbers are taken out, but a name can still be private.\n\nWith a key without billing, Google may use what is sent, and people may read it.\n\nTurn on quick clicks?"))box.IsChecked=false;
        SaveState();
        if(box.IsChecked==true)WithKeys(QuickKey);
        else Line("CONFIG","Quick clicks are off."+(active?" Takes effect at the next task.":""));
    };
 }
 void QuickKey(string[] names){
    var box=(CheckBox)main.FindName("ChkQuick");var google=Catalog.Find("gemini");if(box.IsChecked!=true)return;
    if(names==null)Line("KEYS","The saved key list could not be read. Quick clicks only work with a Google Gemini key.","WARN");
    else if(HasKey(google,names))Line("CONFIG","Quick clicks are on."+(active?" Takes effect at the next task.":""),"OK");
    else{Line("KEYS","Quick clicks need a Google Gemini key. Until one is saved, clicks work as before.","WARN");ShowKey(google,false);}
 }
 static readonly string[][] PaceChoices={
    new[]{"fastest","Fastest (least thinking)","Uses the lowest thinking level the chosen model accepts."},
    new[]{"turbo","Fastest + fast lane (can cost double)","Also asks for the quickest server and, where the service sells one, its paid fast lane. GPT-6.1 Terra then costs about $2/$10 instead of $1/$5. The cost shown after a run can be too low."},
    new[]{"balanced","Balanced (a little)","Slower. Try this if a model makes careless mistakes."},
    new[]{"careful","Careful (model decides)","Slowest. Some models then use their highest level."}};
 string pace="fastest";
 void SetupPace(){
    SetupAim();var c=Combo("CmbPace");pace=saved.Get("pace","fastest");if(!PaceChoices.Any(x=>x[0]==pace))pace="fastest";
    foreach(var x in PaceChoices)c.Items.Add(new ComboBoxItem{Content=x[1],Tag=x[0],ToolTip=x[2]});
    c.SelectedIndex=Array.FindIndex(PaceChoices,x=>x[0]==pace);
    c.SelectionChanged+=(s,e)=>{
        if(c.SelectedIndex<0)return;
        var x=PaceChoices[c.SelectedIndex];pace=x[0];SaveState();Line("CONFIG","Speed: "+x[1]+". "+x[2]+(active?" Takes effect at the next task.":""));
    };
 }
 void SetupSettings(){
    SetupPace();SetupStronger();SetupBackup();
    var provider=Combo("CmbProvider");var model=Combo("CmbModel");var timeout=Combo("CmbTimeout");var action=(CheckBox)main.FindName("ChkActionBlock");
    provider.SelectionChanged+=(s,e)=>{if(!quiet)Safely("Provider change",ProviderChanged);};
    On("BtnApplyModel","Apply Model",ApplyModel);
    foreach(var pair in QuickModels){var slug=pair[1];On(pair[0],"Quick model",()=>QuickModel(slug));}
    On("BtnReloadConfig","Reload config",()=>{LoadConfig(false,false);Line("CONFIG","Reloaded "+config);});
    On("BtnSaveQuickConfig","Save quick config",SaveQuick);
    On("BtnApiKeys","API keys",ShowKeys);
    model.PreviewKeyDown+=(s,e)=>{if(e.Key==Key.Return&&Keyboard.Modifiers==ModifierKeys.None&&!model.IsDropDownOpen){e.Handled=true;Safely("Apply Model",ApplyModel);}};
    timeout.AddHandler(System.Windows.Controls.Primitives.TextBoxBase.TextChangedEvent,new TextChangedEventHandler((s,e)=>{if(!quiet)DrawQuick();}));
    timeout.SelectionChanged+=(s,e)=>{if(!quiet)Post(DrawQuick);};
    action.Click+=(s,e)=>{actionTouched=true;DrawQuick();};
    LoadConfig(true,false);Price(""); // Looks for new models as well.
 }
 void LoadConfig(bool first,bool keepText){
    settings=Config.Read(config);var c=settings;var provider=Combo("CmbProvider");var model=Combo("CmbModel");
    quiet=true;
    try{
        provider.Items.Clear();foreach(var p in c.Providers)provider.Items.Add(p);if(!c.Providers.Contains(Codex.Service)&&Codex.Find().Length>0)provider.Items.Add(Codex.Service);foreach(var id in ready)if(!provider.Items.Contains(id))provider.Items.Add(id);provider.SelectedItem=c.Provider;
        FillModels();
        if(!keepText){
            if(c.Model.Length>0)model.Text=c.Model;
            else if(first)model.Text=saved.Get("lastModel",Catalog.Models[0].Slug);
        }
    }finally{quiet=false;}
    ModelBadge();FillQuick(first);
    if(c.Error.Length>0)Line("CONFIG","Could not read "+Shown+": "+c.Error,"DANGER");
    foreach(var w in c.Warnings)Line("CONFIG",Shown+" "+w,"WARN");
 }
 void FillModels(){
    var box=Combo("CmbModel");var text=box.Text;var service=Catalog.Find(ProviderShown);var seen=new HashSet<string>();
    bool before=quiet;quiet=true;
    try{
        box.Items.Clear();
        Action<string,string> add=(slug,note)=>{
            if(!seen.Add(slug))return;
            var t=new TextBlock();t.Inlines.Add(new Run(slug));
            t.Inlines.Add(new Run("    "+note){Foreground=Paint("#71717A"),FontSize=11.5});
            var item=new ComboBoxItem{Content=t,Tag=slug,ToolTip=slug};TextSearch.SetText(item,slug);box.Items.Add(item);
        };
        var vendor=service==null||service.Vendor==null?null:service.Vendor+"/";
        if(service!=null)foreach(var m in service.Models)add(m.Slug,m.Note);
        if(service!=null&&service.Id==Ollama.Service)foreach(var m in Ollama.Models)add(m,"on this PC, free");
        if(service==null||service.KeyEnv!=null)foreach(var m in Catalog.Models)if(vendor==null||m.Slug.StartsWith(vendor,StringComparison.Ordinal))add(m.Slug,m.Note);
        if(service!=null&&service.Id=="openrouter")foreach(var m in New())add(m.Slug,m.Note);
        foreach(var s in saved.Models)if(Fits(s,service))add(s,"custom");
        box.Text=text;
    }finally{quiet=before;}
 }
 void ModelBadge(){
    var c=settings;string text;
    if(!c.Exists){Badge("Model","ERROR","MODEL: NO CONFIG","The settings file was not found:\n"+config);Label("LblModelSource","No settings file");}
    else if(c.Error.Length>0){Badge("Model","ERROR","MODEL: CONFIG ERROR","The settings file could not be read:\n"+c.Error);Label("LblModelSource","Settings could not be read");}
    else{
        text=c.Provider+" \u00B7 "+(c.Model.Length>0?c.Model:"(model not set)");
        var tip="AI service: "+c.Provider+"\nModel for tasks: "+(c.BrainModel.Length>0?c.BrainModel:"(not set)")+"\nModel under the service: "+(c.ProviderModel.Length>0?c.ProviderModel:"(not set)");
        if(c.Mismatch)tip+="\n\u26A0 These two models differ. Apply Model sets both.";
        Badge("Model",c.Mismatch||c.Model.Length==0?"WARN":"ACTIVE",text,tip+"\nSettings: "+config+"\nLoaded: "+c.Loaded.ToString("HH:mm:ss"));
        Label("LblModelSource","Active: "+text);
    }
    foreach(var pair in QuickModels){
        var b=Btn(main,pair[0]);
        if(c.Provider=="openrouter"&&c.Model==pair[1]){b.Foreground=Paint("#8B7CFF");b.FontWeight=FontWeights.Bold;}
        else{b.ClearValue(Control.ForegroundProperty);b.ClearValue(Control.FontWeightProperty);}
    }
 }
 void ProviderChanged(){
    var id=ProviderShown;var service=Catalog.Find(id);var box=Combo("CmbModel");
    FillModels();quiet=true;
    try{if(id==settings.Provider)box.Text=settings.Model;else if(service!=null)box.Text=First(service);}finally{quiet=false;}
    if(id==Codex.Service)Line("MODEL",Codex.Find().Length>0?"This uses your ChatGPT plan through the ChatGPT app, without an API key. Pick a model and click Apply Model.":NoCodex,Codex.Find().Length>0?"INFO":"WARN");
    else if(id==Ollama.Service){
        Line("MODEL","Looking for Ollama models that can see pictures and use tools...");
        FindAIs(names=>{
            if(Ollama.Models.Length>0){if(ProviderShown==id&&settings.Provider!=id)Combo("CmbModel").Text=First(service);Line("MODEL","Found "+string.Join(", ",Ollama.Models)+". Pick one and click Apply Model. It is free and private, but slower and less exact than the big models.");}
            else Line("MODEL",Ollama.Running?"Ollama runs, but it has no model that can see pictures and use tools. Try: ollama pull qwen3-vl:8b":"Ollama does not answer on this PC. Get it from ollama.com/download and start it.","WARN");
        });
    }else if(service!=null)WithKeys(names=>{if(!HasKey(service,names))Line("KEYS",service.Label+" has no API key yet. Add one with the API Keys button, then Apply Model.","WARN");});
 }
 static readonly string[][] QuickModels={
    new[]{"BtnQuickTerra","openai/gpt-6.1-terra"},new[]{"BtnQuickKimi","moonshotai/kimi-k3.1-pro"},new[]{"BtnQuickDeepSeek","deepseek/deepseek-v4.1-flash-1214"},new[]{"BtnQuickGemini","google/gemini-3.8-flash"},
    new[]{"BtnQuickOpus","anthropic/claude-opus-5.6"},new[]{"BtnQuickFable","anthropic/claude-fable-5.2"},new[]{"BtnQuickGpt","openai/gpt-6.3-astra"},new[]{"BtnQuickCarbon","google/gemini-4-carbon"}};
 void QuickModel(string slug){
    var box=Combo("CmbProvider");
    if(!box.Items.Contains("openrouter")){Line("MODEL","The quick buttons need OpenRouter. Add an OpenRouter key first.","WARN");return;}
    box.SelectedItem="openrouter";Combo("CmbModel").Text=slug;ApplyModel();
 }
 bool Ask(string text,MessageBoxImage icon=MessageBoxImage.Question){return Box(text,MessageBoxButton.YesNo,icon)==MessageBoxResult.Yes;}
 MessageBoxResult Box(string text,MessageBoxButton buttons,MessageBoxImage icon){
#if FIXTURE
    asked.Add(text);return buttons==MessageBoxButton.OK?MessageBoxResult.OK:MessageBoxResult.Yes;
#else
    return main.IsVisible?MessageBox.Show(main,text,"DeskPilot AI",buttons,icon):MessageBox.Show(text,"DeskPilot AI",buttons,icon);
#endif
 }
 void ApplyModel(){
    var slug=(Combo("CmbModel").Text??"").Trim();var provider=ProviderShown;
    if(slug.Length==0){Line("MODEL","Pick a model from the list or type one first.","WARN");return;}
    if(!Slug(slug)){Line("MODEL","'"+slug+"' is not a valid model name (no spaces or quotes; for example vendor/model-name).","WARN");return;}
    var model=slug;int slash=slug.IndexOf('/');
    if(provider!="openrouter"&&provider!=Ollama.Service&&slash>0){
        var vendor=slug.Substring(0,slash).ToLowerInvariant();string expected;
        if(Catalog.Vendors.TryGetValue(provider,out expected)&&expected!=vendor&&!Ask("'"+slug+"' is a "+vendor+" model, but the selected AI service is '"+provider+"'.\n\nUse it with "+provider+" anyway?",MessageBoxImage.Warning)){Line("MODEL","Apply Model cancelled.");return;}
        model=slug.Substring(slash+1);if(provider=="anthropic")model=model.Replace('.','-');
        Line("MODEL","Direct service '"+provider+"': using model name '"+model+"'.");
    }else if(provider=="openrouter"&&slash<0&&!Ask("'"+slug+"' has no vendor prefix. OpenRouter names look like vendor/model.\n\nApply it anyway?")){Line("MODEL","Apply Model cancelled.");return;}
    if(provider==Codex.Service&&!CodexReady()){Line("MODEL","Apply Model cancelled.");return;}
    // Found on this PC, but not in the settings file yet.
    var known=Catalog.Find(provider);if(known!=null&&provider!=Codex.Service&&File.Exists(config)&&!settings.Providers.Contains(provider)&&!AddService(known))return;
    bool create=false;
    if(!File.Exists(config)){
        if(!Ask("The settings file was not found at:\n"+config+"\n\nCreate it with only the model settings?")){Line("MODEL","Apply Model cancelled.");return;}
        create=true;
    }
    string backup;string[] done;
    try{done=Config.SetModel(config,provider,model,create,out backup);}
    catch(Exception ex){Line("MODEL","Apply Model failed: "+ex.Message,"DANGER");Box("The model was not changed.\n\n"+ex.Message,MessageBoxButton.OK,MessageBoxImage.Error);return;}
    if(done==null)Line("MODEL","Already using "+provider+" \u00B7 "+model+"; nothing to change.");
    else{
        foreach(var m in done)Line("MODEL",m,"OK");
        Line("MODEL",backup!=null?"Backup: "+backup:"Created "+config);
        if(active)Line("MODEL","A task is running; the new model applies to the next run.","WARN");
    }
    if(!Catalog.Models.Any(m=>m.Slug==slug)){
        saved.Models.Remove(slug);saved.Models.Insert(0,slug);
        if(saved.Models.Count>15)saved.Models.RemoveRange(15,saved.Models.Count-15);
    }
    saved.Data["lastModel"]=slug;SaveState();LoadConfig(false,false);
    if(done!=null)Health("model change");
 }
 // Timeout and Action Block
 bool TimeoutEntry(out long? value){
    value=null;var s=(Combo("CmbTimeout").Text??"").Trim();int n;
    if(s.Length==0)return !settings.Timeout.HasValue;
    if(!int.TryParse(s,out n)||n<5||n>3600)return false;
    value=n;return true;
 }
 void DrawQuick(){
    long? t;bool valid=TimeoutEntry(out t);bool on=Check("ChkActionBlock");
    bool dirty=t.HasValue&&t!=settings.Timeout||(settings.Action.HasValue?on!=settings.Action:actionTouched);
    Btn(main,"BtnSaveQuickConfig").IsEnabled=dirty&&valid;
    var l=(TextBlock)main.FindName("LblQuickConfigState");
    l.Text=!valid?"TIMEOUT 5-3600":dirty?"UNSAVED":!settings.Exists?"NO CONFIG":"SYNCED";
    l.Foreground=Paint(!valid||!settings.Exists&&!dirty?"#F87171":dirty?"#FBBF24":"#34D399");
 }
 void FillQuick(bool force){
    if(!force&&Btn(main,"BtnSaveQuickConfig").IsEnabled){DrawQuick();return;}
    quiet=true;
    try{
        var box=Combo("CmbTimeout");var choices=new SortedSet<long>{60,90,120,180,300};
        if(settings.Timeout.HasValue)choices.Add(settings.Timeout.Value);
        box.Items.Clear();foreach(var n in choices)box.Items.Add(n.ToString());
        box.Text=settings.Timeout.HasValue?settings.Timeout.Value.ToString():"";
        ((CheckBox)main.FindName("ChkActionBlock")).IsChecked=settings.Action==true;actionTouched=false;
    }finally{quiet=false;}
    DrawQuick();
 }
 void SaveQuick(){
    long? t;
    if(!TimeoutEntry(out t)){Line("CONFIG","The timeout must be a whole number of seconds from 5 to 3600.","WARN");return;}
    bool on=Check("ChkActionBlock"),time=t.HasValue&&t!=settings.Timeout,act=settings.Action.HasValue?on!=settings.Action:actionTouched;
    if(!time&&!act){Line("CONFIG","Nothing to save.");return;}
    var missing=new List<string>();
    if(time&&settings.TimeoutPath==null)missing.Add("model_timeout_secs");
    if(act&&settings.ActionPath==null)missing.Add("action_block_enabled");
    // Both live under [control] in the engine's settings.
    if(missing.Count>0&&!Ask(string.Join(" and ",missing.ToArray())+" is not in the settings file yet.\n\nAdd it?")){Line("CONFIG","Save cancelled.");return;}
    var tp=settings.TimeoutPath;var ap=settings.ActionPath;string backup;
    try{
        var done=Config.Update(config,ed=>{
            var list=new List<TomlEditResult>();
            if(time)list.Add(tp!=null?ed.SetInteger("",tp,t.Value):ed.SetInteger("control","model_timeout_secs",t.Value));
            if(act)list.Add(ap!=null?ed.SetBoolean("",ap,on):ed.SetBoolean("control","action_block_enabled",on));
            return list.ToArray();
        },ed=>time&&ed.GetRaw(tp??"control.model_timeout_secs")!=t.Value.ToString()||act&&ed.GetRaw(ap??"control.action_block_enabled")!=(on?"true":"false")?"a value did not read back":null,false,out backup);
        if(done!=null)foreach(var m in done)Line("CONFIG",m,"OK");
        if(backup!=null)Line("CONFIG","Backup: "+backup);
    }catch(Exception ex){Line("CONFIG","Save failed: "+ex.Message,"DANGER");Box("Nothing was saved.\n\n"+ex.Message,MessageBoxButton.OK,MessageBoxImage.Error);return;}
    LoadConfig(true,true);Health("settings change");
 }
 // API keys. Only names are ever read back; the key itself goes straight to the engine's private store.
 static string keyTrouble="";
 static string[] KeyNames(){
#if FIXTURE
    // Tests never touch a key store.
    return new[]{"openrouter"};
#else
    var r=Tool.Run(10000,null,"credential","list","--json");
    keyTrouble="";
    if(!r.Ok){keyTrouble=Hide(Preview(r.Error+" "+r.All,200));return null;}
    try{
        var d=new JavaScriptSerializer().DeserializeObject(r.Out) as Dictionary<string,object>;object v;
        if(d==null||!d.TryGetValue("credentials",out v))return null;
        return ((object[])v).Select(x=>x as string).ToArray();
    }catch(Exception){return null;}
#endif
 }
 void WithKeys(Action<string[]> then){ThreadPool.QueueUserWorkItem(delegate{var names=KeyNames();Post(()=>{if(!closing)Safely("API keys",()=>then(names));});});}
 const string NoCodex="The ChatGPT app for Windows was not found on this PC. Install it from chatgpt.com/download, open it and sign in. Then try again.";
 // Asked once, when it is chosen for the first time.
 bool CodexReady(){
    if(Codex.Find().Length==0){Line("MODEL",NoCodex,"WARN");return false;}
    if(settings.Providers.Contains(Codex.Service))return true;
    return Ask("Use your ChatGPT plan for DeskPilot?\n\nDeskPilot starts the Codex program of your ChatGPT app, which is signed in to your account. DeskPilot does not see the sign-in.\n\nPictures of your screen go to OpenAI under your ChatGPT account. Tasks count towards the same limit as your work in Codex, so a long task can use it up.")&&AddService(Catalog.Find(Codex.Service));
 }
 void UseCodex(){
    if(!CodexReady())return;var s=Catalog.Find(Codex.Service);
    LoadConfig(false,true);Combo("CmbProvider").SelectedItem=s.Id;Combo("CmbModel").Text=s.Models[0].Slug;ApplyModel();
 }
 static bool HasKey(Service s,string[] names){if(s.KeyEnv==null)return true;return !string.IsNullOrEmpty(Environment.GetEnvironmentVariable(s.KeyEnv))||names!=null&&names.Contains(s.Id);}
 static bool SaveKey(string name,string key){var r=Tool.Run(10000,key,"credential","set","--stdin",name,"--json");return r.Ok&&Regex.IsMatch(r.Out,"\"stored\"\\s*:\\s*true");}
 static bool RemoveKey(string name){
    if(!Tool.Run(10000,null,"credential","remove",name,"--json").Ok)return false;
    var left=KeyNames();return left!=null&&!left.Contains(name)&&!left.Contains(null);
 }
 bool AddService(Service s){
    try{if(TomlEditor.Parse(TextFileCodec.Read(config).Text).GetProviderNames().Contains(s.Id))return true;}catch(IOException){}
    try{Config.Backup(config,".pre-add-"+s.Id);}catch(IOException){}
    var words=new List<string>{"provider","add",s.Id,"--kind",s.Kind,"--endpoint",s.Endpoint,"--model",s.Default};
    if(s.KeyEnv!=null)words.AddRange(new[]{"--api-key-env",s.KeyEnv,"--credential-name",s.Id});
    words.AddRange(new[]{"--json","--config",config});
    var r=Tool.Run(15000,null,words.ToArray());
    Line("KEYS",r.Ok?"Added "+s.Label+" to the settings.":"Could not add "+s.Label+" to the settings: "+r.All+r.Error,r.Ok?"OK":"WARN");
    return r.Ok;
 }
 void ShowKey(Service only,bool first){
    var d=Dialog("ApiKey");var box=(PasswordBox)d.FindName("PwdApiKey");var note=(TextBlock)d.FindName("LblApiKeyStatus");var list=(ComboBox)d.FindName("CmbKeyProvider");
    foreach(var s in Catalog.Services)if(s.KeyEnv!=null)list.Items.Add(s.Label);
    Service now=null;
    Action pick=()=>{now=Catalog.Services[Math.Max(0,list.SelectedIndex)];((TextBlock)d.FindName("LblKeyHelp")).Text="Create a key at "+now.KeyUrl+" and paste it below. It is stored privately on this PC and never shown again.";note.Text="";};
    list.SelectionChanged+=(s,e)=>pick();
    list.SelectedIndex=only==null?0:Array.IndexOf(Catalog.Services,only);pick();if(first)ShowReady(d,list);
    if(!first){
        ((UIElement)d.FindName("PnlKeyProvider")).Visibility=Visibility.Collapsed;((TextBlock)d.FindName("LblKeyStep")).Text="API KEY";
        ((TextBlock)d.FindName("LblKeyTitle")).Text=now.Label+" key";Btn(d,"BtnApiKeyLater").Content="Cancel";
    }
    Btn(d,"BtnApiKeyGet").Click+=(s,e)=>Safely("Open website",()=>Tool.Open(now.KeyUrl));
    Btn(d,"BtnApiKeySave").Click+=(s,e)=>{
        var key=box.Password.Trim();var service=now;
        if(key.Length<10||key.Any(char.IsWhiteSpace)){note.Text="That does not look like an API key. Paste the whole key.";return;}
        bool ok=SaveKey(service.Id,key);box.Clear();key=null;
        if(!ok){note.Text="The key could not be saved. Try again.";return;}
        Line("KEYS",service.Label+" key saved privately on this PC.","OK");
        if(AddService(service)&&first&&service.Id!=settings.Provider)try{
            string backup;Config.SetModel(config,service.Id,service.Default,false,out backup);Line("KEYS","DeskPilot AI now uses "+service.Label+" ("+service.Default+").","OK");
        }catch(Exception ex){Line("KEYS","Could not switch to "+service.Label+": "+ex.Message,"WARN");}
        LoadConfig(false,false);d.Close();
    };
    Btn(d,"BtnApiKeyLater").Click+=(s,e)=>{if(first)Line("KEYS","No API key yet. Runs will fail until you add one with the API Keys button.","WARN");d.Close();};
    d.ContentRendered+=(s,e)=>box.Focus();
    Open(d);
 }
 void ShowKeys(){
    var d=Dialog("ApiKeys");var rows=(StackPanel)d.FindName("PnlKeyRows");var ghost=(Style)d.FindResource("GhostButtonStyle");
    Btn(d,"BtnKeysClose").Click+=(s,e)=>d.Close();
    Action fill=null;
    fill=()=>{
        rows.Children.Clear();var names=KeyNames();
        if(names==null)rows.Children.Add(Words(("The saved key list could not be read, so every service shows \"No key\". "+keyTrouble).Trim(),"#FBBF24",12,null,"0,0,0,8"));
        foreach(var service in Catalog.Services){
            var x=service;bool local=x.Id==Ollama.Service,plan=x.KeyEnv==null,has=local?Ollama.Models.Length>0:plan?Codex.Find().Length>0:HasKey(x,names);var g=new Grid{Margin=new Thickness(0,0,0,8)};
            for(int i=0;i<4;i++)g.ColumnDefinitions.Add(new ColumnDefinition{Width=i==0?new GridLength(1,GridUnitType.Star):GridLength.Auto});
            var t=new StackPanel();t.Children.Add(Words(x.Label,"#F4F4F5",13.5,"SemiBold"));t.Children.Add(Words(plan?(has?settings.Provider==x.Id?"In use, no key needed":"Found on this PC, no key needed":local?(Ollama.Running?"Runs, but has no model that can see pictures":"Not running on this PC"):"The ChatGPT app was not found"):has?"Key saved":x.Id=="anthropic"&&ClaudeCode.Here()?"No key. Claude Code is on this PC, but its plan cannot be used by other programs":"No key",has?"#34D399":"#71717A",11.5));g.Children.Add(t);
            Action<int,string,string,bool,Action> button=(col,text,tip,on,act)=>{
                var b=new Button{Content=text,Style=ghost,ToolTip=tip,IsEnabled=on,Margin=new Thickness(0,0,col<3?8:0,0)};Grid.SetColumn(b,col);
                b.Click+=(s,e)=>Safely("API keys",act);g.Children.Add(b);
            };
            if(plan){
                button(1,"Get the app",x.KeyUrl,!has,()=>Tool.Open(x.KeyUrl));
                button(2,"Use it",local?"Tasks then use "+First(x)+" on this PC":"Tasks then run on your ChatGPT plan",has&&settings.Provider!=x.Id,()=>{if(local){if(!AddService(x))return;LoadConfig(false,true);Combo("CmbProvider").SelectedItem=x.Id;Combo("CmbModel").Text=First(x);ApplyModel();}else UseCodex();fill();});
                rows.Children.Add(g);continue;
            }
            button(1,"Get a key",x.KeyUrl,true,()=>Tool.Open(x.KeyUrl));
            button(2,has?"Replace key":"Add key",null,true,()=>{ShowKey(x,false);fill();});
            button(3,"Remove",null,names!=null&&names.Contains(x.Id),()=>{
                if(!Ask("Delete the saved "+x.Label+" key from this PC?\n\nThis cannot be undone; you would need to paste the key again.",MessageBoxImage.Warning))return;
                if(RemoveKey(x.Id))Line("KEYS","Removed the saved "+x.Label+" key.","OK");else Line("KEYS","Removal could not be confirmed. Open API Keys again to check.","WARN");
                fill();
            });
            rows.Children.Add(g);
        }
    };
    fill();Open(d);LoadConfig(false,false);
 }
}
}
