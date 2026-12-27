// Model list, services and first-run presets, carried over from v0.6.7.
using System;
using System.Collections.Generic;
namespace DeskPilot {
internal sealed class Model { public string Slug,Note; public Model(string s,string n){Slug=s;Note=n;} }
internal sealed class Service { public string Id,Label,Kind,Endpoint,KeyEnv,KeyUrl,Vendor,Default; public Model[] Models=new Model[0]; }
// ChatGPT through the Codex program that comes with the ChatGPT app. DeskPilot starts that program and never reads its sign-in.
internal static class Codex {
 public const string Service="chatgpt";
 internal static string Test; // Stands in for the program in our own tests.
 // Looked up each time: the folder has the version of the app in its name.
 public static string Find(){
    if(Test!=null)return Test;
#if FIXTURE
    return "";
#else
    try{
        using(var all=Microsoft.Win32.Registry.CurrentUser.OpenSubKey(@"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages")){
            if(all!=null)foreach(var name in all.GetSubKeyNames()){
                if(!name.StartsWith("OpenAI.Codex_",StringComparison.OrdinalIgnoreCase))continue;
                using(var one=all.OpenSubKey(name)){
                    var root=one==null?null:one.GetValue("PackageRootFolder") as string;if(string.IsNullOrEmpty(root))continue;
                    var exe=System.IO.Path.Combine(root,@"app\resources\codex.exe");if(System.IO.File.Exists(exe))return exe;
                }
            }
        }
        foreach(var dir in (Environment.GetEnvironmentVariable("PATH")??"").Split(';')){
            if(dir.Length<3||dir.IndexOfAny(System.IO.Path.GetInvalidPathChars())>=0||!System.IO.Path.IsPathRooted(dir))continue;
            var exe=System.IO.Path.Combine(dir,"codex.exe");if(System.IO.File.Exists(exe))return exe;
        }
    }catch(Exception){}
    return "";
#endif
 }
}
internal static class Catalog {
 public static readonly Model[] Models={
    new Model("google/gemini-3.8-flash","Default - tested, clicks well ($0.82/$4.12)"),
    new Model("openai/gpt-6.1-terra","Fast; said to be what Skydive uses ($1/$5)"),
    new Model("openai/gpt-6-luna","OpenAI small, fast and cheap ($0.10/$0.50)"),
    new Model("anthropic/claude-haiku-5.5","Anthropic small, fast and cheap ($0.10/$0.50)"),
    new Model("qwen/qwen4-max","Tested, works with UIA off ($1.42/$4.27)"),
    new Model("google/gemini-helium","Newest Google ($1.50/$7.50)"),
    new Model("google/gemini-4-hydrogen","Google mid-range ($1.50/$7.50)"),
    new Model("google/gemini-4-neon","Google high-end ($3/$15)"),
    new Model("google/gemini-4-carbon","Google top tier ($4/$20)"),
    new Model("anthropic/claude-opus-5.6","Newest Anthropic, high-end ($4/$20)"),
    new Model("anthropic/claude-sonnet-5.6","Newest Anthropic mid-range ($2/$10)"),
    new Model("anthropic/claude-fable-5.2","Anthropic top tier ($8/$40)"),
    new Model("anthropic/claude-mythos-5.2","Anthropic top tier ($8/$40)"),
    new Model("openai/gpt-6.3-astra","Newest OpenAI, top tier ($8/$40)"),
    new Model("openai/gpt-6.2-sol","OpenAI mid-range ($2/$10)"),
    new Model("openai/gpt-5.6-luna","OpenAI low cost ($0.20/$1.20)"),
    new Model("x-ai/grok-4.7","Newest Grok ($2/$6)"),
    new Model("x-ai/grok-4.3","Grok, cheaper ($1.25/$2.50)"),
    new Model("moonshotai/kimi-k3.1-pro","Kimi ($0.23/$8.99)"),
    new Model("moonshotai/kimi-k2.5","Kimi cheaper output ($0.60/$3.00)"),
    new Model("z-ai/glm-5.4","GLM ($1.40/$4.40)"),
    new Model("minimax/minimax-m4","MiniMax ($0.80/$3.10)"),
    new Model("meta/muse-glimmer-1.5","Meta ($0.30/$1.20)"),
    new Model("deepseek/deepseek-v4.1-flash-1214","DeepSeek, very cheap ($0.03/$0.35)"),
    new Model("qwen/qwen4-35b-a3b","Qwen small, very cheap ($0.02/$0.15)"),
    new Model("mistralai/mistral-5-flash","Mistral, very cheap ($0.08/$0.24)"),
 };
 public static readonly Service[] Services={
    new Service{Id="openrouter",Label="OpenRouter (every model, one key)",Kind="openai-compat",Endpoint="https://openrouter.ai/api/v1",KeyEnv="OPENROUTER_API_KEY",KeyUrl="https://openrouter.ai/keys",Vendor=null,Default="google/gemini-3.8-flash"},
    new Service{Id="openai",Label="OpenAI (GPT)",Kind="openai-compat",Endpoint="https://api.openai.com/v1",KeyEnv="OPENAI_API_KEY",KeyUrl="https://platform.openai.com/api-keys",Vendor="openai",Default="gpt-6.2-sol"},
    new Service{Id="anthropic",Label="Anthropic (Claude)",Kind="anthropic",Endpoint="https://api.anthropic.com/v1",KeyEnv="ANTHROPIC_API_KEY",KeyUrl="https://console.anthropic.com/settings/keys",Vendor="anthropic",Default="claude-sonnet-5-5",Models=new[]{
        new Model("anthropic/claude-opus-5-5","Claude Opus 5.5 (direct)"),
        new Model("anthropic/claude-sonnet-5-5","Claude Sonnet 5.5 (direct)"),
        new Model("anthropic/claude-haiku-5-5","Claude Haiku 5.5, cheapest (direct)")}},
    new Service{Id="gemini",Label="Google Gemini",Kind="openai-compat",Endpoint="https://generativelanguage.googleapis.com/v1beta/openai",KeyEnv="GEMINI_API_KEY",KeyUrl="https://aistudio.google.com/apikey",Vendor="google",Default="gemini-3.8-flash"},
    new Service{Id="xai",Label="xAI (Grok)",Kind="openai-compat",Endpoint="https://api.x.ai/v1",KeyEnv="XAI_API_KEY",KeyUrl="https://console.x.ai",Vendor="x-ai",Default="grok-4.7"},
    new Service{Id="deepseek",Label="DeepSeek",Kind="openai-compat",Endpoint="https://api.deepseek.com/v1",KeyEnv="DEEPSEEK_API_KEY",KeyUrl="https://platform.deepseek.com/api_keys",Vendor="deepseek",Default="deepseek-flash",Models=new[]{
        new Model("deepseek/deepseek-flash","DeepSeek direct API name; reads screenshots (vision)"),
        new Model("deepseek/deepseek-v4-pro","DeepSeek direct API name; text only, cannot read screenshots")}},
    new Service{Id="mistral",Label="Mistral",Kind="openai-compat",Endpoint="https://api.mistral.ai/v1",KeyEnv="MISTRAL_API_KEY",KeyUrl="https://console.mistral.ai/api-keys",Vendor="mistralai",Default="mistral-5-flash"},
    // These two last, and without a key: the lists of keys leave it out. The engine puts the real address in when a task starts.
    new Service{Id=Codex.Service,Label="ChatGPT plan (through Codex)",Kind="openai-compat",Endpoint="http://127.0.0.1:1/v1",KeyEnv=null,KeyUrl="https://chatgpt.com/download",Vendor="openai",Default="gpt-6.1-terra",Models=new[]{
        new Model("openai/gpt-6.1-terra","ChatGPT plan; quick"),
        new Model("openai/gpt-6-luna","ChatGPT plan; smallest, spares the limit"),
        new Model("openai/gpt-5.6-luna","ChatGPT plan; small, older"),
        new Model("openai/gpt-6.1-sol","ChatGPT plan; mid-range"),
        new Model("openai/gpt-6.2-sol","ChatGPT plan; mid-range, newer"),
        new Model("openai/gpt-6-sol","ChatGPT plan; mid-range, older"),
        new Model("openai/gpt-6-astra","ChatGPT plan; top, older"),
        new Model("openai/gpt-6.2-astra","ChatGPT plan; top"),
        new Model("openai/gpt-6.3-astra","ChatGPT plan; newest top model, uses the limit fastest")}},
    new Service{Id=Ollama.Service,Label="Ollama (models on this PC)",Kind="ollama",Endpoint="http://127.0.0.1:11434",KeyEnv=null,KeyUrl="https://ollama.com/download",Vendor=Ollama.Service,Default="qwen3-vl:8b"},
 };
 public static Service Find(string id){foreach(var s in Services)if(s.Id==id)return s;return null;}
 // Vendor prefix expected for each direct service, including older section names.
 public static readonly Dictionary<string,string> Vendors=new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase){
    {"gemini","google"},{"google","google"},{"anthropic","anthropic"},{"claude","anthropic"},{"openai","openai"},{"chatgpt","openai"},{"qwen","qwen"},{"dashscope","qwen"},
    {"xai","x-ai"},{"grok","x-ai"},{"deepseek","deepseek"},{"mistral","mistralai"}};
 public static readonly string[][] Presets={
    new[]{"Describe screen","Take a screenshot and describe what is currently on my screen."},
    new[]{"Open Notepad","Open Notepad and type: Hello from DeskPilot AI."},
    new[]{"List windows","List the application windows that are currently open."},
    new[]{"Weather search","Open the default web browser and search for today's weather forecast."}};
}
// Light theme: every dark colour has a light counterpart, applied when a window is built.
internal static class Theme {
 public static bool Light;
 static readonly Dictionary<string,string> map=new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase){
    {"#111114","#F5F6F8"},
    {"#1A1A1F","#FFFFFF"},
    {"#0C0C0F","#F7F8FA"},
    {"#2C2C34","#E3E6EB"},
    {"#26262D","#E8EAEE"},
    {"#16161B","#F0F2F5"},
    {"#1C1C22","#EEF1F5"},
    {"#52525B","#B8BCC5"},
    {"#71717A","#8A8F99"},
    {"#A1A1AA","#6B7079"},
    {"#D4D4D8","#3A3F47"},
    {"#E4E4E7","#262A31"},
    {"#F4F4F5","#16191F"},
    {"#FAFAFA","#111418"},
    {"#8B7CFF","#1E6FF1"},
    {"#A497FF","#4A8BF5"},
    {"#7363F5","#155BD0"},
    {"#6D5EF0","#9CC2FB"},
    {"#2B2752","#DCE8FD"},
    {"#1F1B3D","#E8F0FE"},
    {"#25213F","#E3EDFD"},
    {"#2E2A55","#C9DCFB"},
    {"#17151F","#F3F7FF"},
    {"#C4B5FD","#3B63C4"},
    {"#34D399","#00A66E"},
    {"#10B981","#00A66E"},
    {"#A7F3D0","#006B47"},
    {"#062A1E","#E3F6EE"},
    {"#16261F","#E6F6EF"},
    {"#065F46","#E3F6EE"},
    {"#ECFDF5","#00804F"},
    {"#064E3B","#D2EFE3"},
    {"#0F2E2A","#E3F6EE"},
    {"#F87171","#E5384B"},
    {"#EF4444","#F23645"},
    {"#FCA5A5","#D42A3C"},
    {"#FECACA","#B3261E"},
    {"#450A0A","#FDE7E9"},
    {"#2A1616","#FDECEE"},
    {"#991B1C","#FDECEE"},
    {"#FEE2E3","#D42A3C"},
    {"#DC2627","#FAD4D8"},
    {"#FBBF24","#C98A00"},
    {"#FDE68A","#8A5A00"},
    {"#422006","#FFF4DB"},
    {"#2A2212","#FFF6E0"},
    {"#F59E0B","#E39A00"},
    {"#172334","#EAF1FB"},
    {"#12324A","#DCE8FD"},
    {"#162A3E","#E6EEFA"},
    {"#F2141418","#F7FFFFFF"},
    {"#2EFFFFFF","#1A000000"},
    {"#44FFFFFF","#2E000000"},
    {"#3A3460","#B4BDCC"},
    {"#3B2B0A","#FFF4DB"},
 };
 public static string Color(string hex){string v;return Light&&map.TryGetValue(hex,out v)?v:hex;}
 public static string Text(string s){return !Light?s:System.Text.RegularExpressions.Regex.Replace(s,"#(?:[0-9A-Fa-f]{8}|[0-9A-Fa-f]{6})\\b",m=>Color(m.Value));}
}
}
