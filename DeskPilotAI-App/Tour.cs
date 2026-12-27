// The tutorial: a chapter list, pages with pictures of the real buttons, and pointers into the main window.
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Documents;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;
namespace DeskPilot {
// Text marks, one per line: "# heading", "* point", "1. step", "! warning", "> task to try", "|left|right" table row,
// "@E720|name|text" pill button with its icon, "@>name|text" window button. **bold** works everywhere. The rest is plain text.
internal sealed class TourPage {
 public string Group,Title,Text;
 // Name of the control that "Show me where" points at, and a button in the main window this page can press.
 public string Where="",Press="",Label="";
 // The button writes to the console, so the tutorial has to close first.
 public bool Leave;
}
internal static class TourText {
 public const string Version="2";
 public static readonly TourPage[] Pages={
  new TourPage{Group="START HERE",Title="Welcome to DeskPilot AI",Text=@"DeskPilot AI uses your mouse and keyboard to do tasks for you. You say what you want in plain English, typed or spoken, and it works in the programs and websites on your PC.
# How it works
1. It takes a picture of your screen.
2. It sends the picture and your task to an AI model, which decides on the next step.
3. DeskPilot does that step: a click, some typing, a scroll.
4. It looks again, and repeats this until the task is done.
# How to use this tutorial
* Read it in order, or pick a chapter on the left. Chapters you have read get a check mark.
* **Show me where** points at the real button in the main window.
* **Use** puts an example task in the Task Prompt box. Nothing runs until you click Run Task.
* The tutorial opens each time DeskPilot starts until you click **Don't show on startup**. The **Tour** button at the top of the main window always brings it back, on the page where you stopped."},
  new TourPage{Group="START HERE",Title="Connect an AI service",Where="BtnApiKeys",Press="BtnApiKeys",Label="Open API Keys",Text=@"DeskPilot needs an AI model to think for it. The models run at a company such as OpenRouter, OpenAI or Google, and an **API key** is your password to that company.
# The easy way: one OpenRouter key
1. Click **API Keys**, choose OpenRouter and open its key page.
2. Sign up there, add a little credit and create a key.
3. Paste the key into the API Keys window and save it.
One OpenRouter key works for every model in the list. You can also use keys from OpenAI, Anthropic, Google, xAI, DeepSeek or Mistral.
# What is there already
At the first start DeskPilot looks for the ChatGPT app, Ollama, Claude Code and saved keys, and offers what it can use. **API Keys** shows the same later. Claude always needs an Anthropic API key, because a Claude plan may not be used by other programs.
# With Ollama, free and private
Models in Ollama run on your own PC, and no picture leaves it. DeskPilot can use those that see pictures and use tools. They are slower and make more mistakes than the big ones.
# With a ChatGPT plan instead
If the ChatGPT app for Windows is installed and signed in, open **API Keys** and click **Use it** next to ChatGPT plan. No key is needed. Tasks then count towards the same limit as your work in Codex.
# Good to know
* You pay the AI company for what you use. DeskPilot itself charges nothing.
* Set a spending limit on the company's website. It protects you if a task runs longer than you expected.
* The key is stored in a file on this PC and is only sent to the company it belongs to.
! Treat a key like a password. Never put it in a task, in a skill or in a message to anyone."},
  new TourPage{Group="START HERE",Title="Your first task",Where="Task",Text=@"1. Click in the **Task Prompt** box and type what you want.
2. Click **Run Task** or press Enter. Shift+Enter starts a new line.
3. Take your hand off the mouse and watch. The small bar at the top of the screen, called the pill, shows what is happening.
4. Every step shows in the **Activity** tab at the bottom. When it is done, the answer appears in a small card at the pill and under the prompt box.
# Try one of these
> Take a screenshot and describe what is currently on my screen.
> Open Notepad and type: Hello from DeskPilot AI.
> Open the default web browser and search for today's weather forecast.
The first one only looks at the screen, so it is the safest way to check that your key works.
# If it asks you something
Sometimes the AI needs you, for example at a sign-in page. A card at the pill then says **Your turn**. Do that part yourself and click **Ready**, and it looks at the screen and goes on. **Skip** goes on without that part, **Stop** leaves it."},
  new TourPage{Group="START HERE",Title="How to stop it",Where="Run",Text=@"Learn this before you give it anything important. Each of these ends the task:
|Stop button|On the pill, and in the main window. There, the red Emergency Stop takes the place of Run Task while a task runs|
|Shift+Space|The easy one. Works in any window: press Shift, then Space. The same keys also start a task|
|Escape|Works in any window while a task runs|
|Ctrl+Alt+Shift+Escape|The emergency stop. It works in any window, even when DeskPilot seems stuck|
# Pause instead
**Pause** on the pill holds the task. Click it again to carry on.
# Moving the mouse does not stop it
You can move or click the mouse while a task runs and it carries on. But you share one mouse and one keyboard with it, so it goes better when you leave them alone.
! Stopping does not undo what was already done. A message that was sent stays sent."},
  new TourPage{Group="EVERY DAY",Title="Writing tasks that work",Where="Task",Text=@"The AI sees only your screen and your words. A few details make a big difference.
# Four things to say
* **Where:** name the program or website. ""In Chrome"", ""in Excel"", ""on drudgereport.com"".
* **What:** give the exact text, names, dates and numbers.
* **When it is done:** ""stop when the search results are showing"".
* **What not to do:** ""do not send it"", ""do not buy anything"".
# Compare
|Too vague|Check my email|
|Better|Open Gmail in Chrome and list the senders and subjects of the five newest messages. Do not open or delete anything.|
|Too vague|Make a list|
|Better|Open Notepad, type a grocery list with milk, eggs and bread, one per line, and leave the window open.|
# More tips
* Open the program or page first if it is hard to find.
* Break a very long job into parts. Each part is quicker, cheaper and easier to check.
* If something goes wrong twice, say how to do it: ""use the search box at the top"".
* If you write the same thing in every task, put it in Memory & Skills instead.
> Open Notepad, type a grocery list with milk, eggs and bread, one per line, and leave the window open."},
  new TourPage{Group="EVERY DAY",Title="The pill",Where="ChkShowHud",Text=@"The pill is the small bar at the top of your screen. It stays on top of everything, and you can drag it anywhere. The AI never sees it. Buttons appear only when they make sense.
# When nothing is running
@E70F|Type|Opens a small box. Type a task and press Enter.
@E720|Microphone|Speak a task instead.
@E8EE|Repeat|Does the typed task, or your last one, over and over until you stop it.
@E7BE|Teach|Watches you do a task once and turns it into a skill.
@E765|Text Only|Leaves Voice Mode.
# While a task runs
@E769|Pause|Holds the task. Click again to carry on.
@E70F|Edit|Changes the task while it is running.
@E8EE|Repeat|Keeps repeating this task. Click again to stop after this round.
@E71A|Stop|Ends the task now.
# In Voice Mode
The moving bars show how loud it hears you. The microphone turns listening off and on: with a **slash and the word MUTED**, it does not listen.
Don't want the pill? Untick **Show HUD Pill** in the main window."},
  new TourPage{Group="EVERY DAY",Title="Voice Mode",Where="RdoVoiceMode",Text=@"1. Click **Voice Mode**, or the microphone on the pill. Begin with what to do: open, go to, find, search for, click, write, show me. Other talk in the room is ignored: a card at the pill then shows what was heard, and **Do it** there takes it as an instruction. To ask anything else, say ""DeskPilot"" first.
2. Speak as soon as it says Listening. If the speech model is still loading, your words are kept.
3. Pause when you are finished. It starts after about a second and a half of silence.
The voice shortcut starts a spoken task from any window. It is Ctrl+Alt+Space, or Ctrl+Alt+V if another program already uses that. The bottom right corner of the main window shows yours.
# Four ways to understand you
Choose one in the **Speech** list.
|Parakeet|Runs on this PC. Fast and good with names. English only. Start with this one.|
|Whisper Small|Runs on this PC. Fast, but often wrong with names.|
|Whisper Large|Runs on this PC. Better with names, but takes a few seconds. Needs an extra file, so it may be greyed out.|
|Online|Sends your voice to OpenRouter and costs a little. Needs an OpenRouter key.|
With the first three, your voice never leaves this PC. If it keeps getting a name wrong, add it under Memory & Skills, **Names you say**.
# Good to know
* Switching to Voice Mode during a typed task stops that task and starts listening.
* **Text Only** turns the microphone off right away.
* Say website names clearly, with the ending: ""go to drudgereport dot com"".
* Background noise is ignored while a task runs.
* You can add to a task or correct it while it runs, and refer to what you asked before: ""keep going"", ""no, the other one"".
* **Pause this** or **stop the video** pauses what plays, without asking the AI. **Play it again** goes on with it.
* **Turn it up**, **turn it down a little**, **mute** and **set the volume to 40 percent** change the volume of Windows at once.
* **Undo that** takes back what it just typed or scrolled. A click cannot be taken back that way.
* **Hear PC sound** in Quick Config lets the AI read what a video or a page says. It is off until you turn it on.
* If it is about to do the wrong thing, say **don't** or **wait**. It holds the next click until you have finished your sentence.
* Untick **Speak replies** if you don't want answers read aloud."},
  new TourPage{Group="EVERY DAY",Title="Instant commands",Where="Task",Text=@"Some short commands don't need the AI. DeskPilot does them at once, and they are free. Type or say one **on its own**:
|scroll down, scroll up|Also ""scroll down 10""|
|page down, page up|A bigger jump|
|next tab, previous tab|In your browser|
|new tab|In your browser|
|go back, go forward|In your browser|
|refresh|In your browser|
|zoom in, zoom out|In your browser|
|find, select all|In your browser|
|open https://...|Opens a full web address|
|press ctrl+s|Presses any keys you name|
|again|Repeats your last typed task|
# Good to know
* The browser commands need the browser to be the window you used last.
* Shortcuts that close things, such as Ctrl+W and Alt+F4, are not done this way, because they can lose your work.
* ""Scroll down and click the first link"" is two things, so it goes to the AI as a normal task."},
  new TourPage{Group="SPEED AND COST",Title="Choosing a model",Where="CmbModel",Text=@"The model is the AI that does the thinking. It decides how fast, how careful and how expensive a task is.
1. Click one of the quick buttons, or choose from the list.
2. If you used the list, click **Apply Model**.
# Where to start
|Gemini 3.8 Flash|The default, and the best tested with DeskPilot.|
|GPT-6.1 Terra|Made for speed. New in DeskPilot, so less tested.|
|GPT-6 Luna, Claude Haiku 5.5|Small, fast and very cheap. Good for simple tasks.|
|DeepSeek Flash|Very cheap and quick.|
|Claude Opus 5.6, GPT-6.3 Astra|For hard tasks. They cost much more.|
# Reading the prices
""$1/$5"" means one dollar per million tokens it reads and five per million it writes. A token is a piece of a word. Every step sends a picture, so reading is most of the cost.
# Which one is best on your PC?
Do the same task with two models, then open the **Scoreboard**. It shows how many clicks landed, the seconds per step and the average cost."},
  new TourPage{Group="SPEED AND COST",Title="Making it faster",Where="CmbPace",Text=@"Most of the waiting is the model thinking before each step. The **Speed** box controls that, for every model.
|Fastest|The least thinking the model allows. Start here.|
|Fastest + fast lane|Also asks for the quickest server and the paid fast lane, where there is one. It can cost about double.|
|Balanced|Thinks a little. Try it if a model makes careless mistakes.|
|Careful|The model decides. The slowest.|
With the two fastest settings, the AI may also send up to three steps at once (up to ten with **Quick clicks**), such as click a box, type, press Enter. DeskPilot still checks each step before it does the next one. A form may be filled in with up to ten steps at once, and that stops as soon as another window comes to the front.
# When it gets stuck
Under **If stuck** you can choose a stronger model. It takes over after three steps without any effect and hands back when things work again. It uses the same service and key, and costs more for those steps.
Under **If no answer** you can choose a backup. It goes on with the task when your model does not answer three times in a row. It is off until you pick one, because it has its own price.
# What else helps
* Choose a fast model. This matters more than anything else.
* Give the web address, so it does not have to search.
* Use the instant commands for scrolling and tabs.
* Close pop-ups and cookie notices first, so the AI does not have to.
* Turn a task you do often into a skill. Then it does not have to find the way each time.
# Fastest setup
GPT-6.1 Terra with **Fastest + fast lane**. It costs about $2/$10 that way."},
  new TourPage{Group="SPEED AND COST",Title="What it costs",Where="BtnUsage",Press="BtnUsage",Label="Show usage and cost",Leave=true,Text=@"You pay the AI company for each step. A short task with a small model usually costs a few cents or less. A long task with a top model can cost dollars.
# Keep it low
* Use a small model for simple work, and a high-end one only when needed.
* Say when the task is finished, so it does not keep going.
* **Repeat costs the full price every round.** Try one round first and look at its cost.
* Every skill you save goes along with each task, so delete the ones you don't use.
# Where to look
|After a task|The card under the prompt box, and the console|
|Run History|The cost of each run|
|Usage / Cost|A summary in the console|
|The company's website|The real bill. DeskPilot's numbers are estimates|"},
  new TourPage{Group="DO MORE",Title="Memory and skills",Where="BtnSkills",Press="BtnSkills",Label="Open Memory & Skills",Text=@"By itself the AI forgets everything when a task ends. **Memory & Skills** gives it what it should know.
# Remembered tasks
This works by itself. When a task of several steps is done, the AI notes the quickest way to do it again. Ask for the same or a very similar task later, and it gets that note.
* The console says **Remembered how this was done**, and later **Done before. Using what worked then.**
* The notes stay on this PC. A note goes to the AI only when it fits your task.
* If a note is wrong, click **Forget** next to it. To turn all of this off, untick **Remember how tasks were done and how websites work**.
* It also keeps short notes about websites that did not work as expected, for example that Next needs every section opened first. They are listed there as **Website** and its name.
# Standing instructions
Things that are true for every task. For example:
* Always use Chrome, not Edge.
* Never send an email. Leave it as a draft.
* My company is called Northside Supply.
# Skills
A skill is a name plus steps. Write it once, then ask for it by name, typed or spoken: ""do my morning setup"".
1. Click **+ Add Skill**.
2. Give it a name that is easy to say.
3. Write the steps, the way you would explain them to a new coworker.
4. Fill in the apps box if the skill is only for certain programs. Then it goes along only when it fits.
5. Click **Save**.
# Skill files
**Export** saves a skill as a SKILL.md file, a plain text form that other AI programs use as well. **Import** reads one. **Open Folder** shows the skills folder: put a folder with a SKILL.md file in it, and the skill is used when your task names it or fits its description.
! Only use skill files that you trust, and read them first. The AI follows their steps.
! These notes are sent to the AI service with your tasks. Never put passwords, card numbers or other secrets in them."},
  new TourPage{Group="DO MORE",Title="Teach it by showing",Where="BtnTeach",Text=@"Instead of writing a skill, you can do the task once and let the AI write it.
1. Click **Teach a Skill**, here or on the pill.
2. Do the task at a normal speed. DeskPilot watches your clicks and shortcuts.
3. Click **Pause** before anything private, and again to go on.
4. Click **Done**. The AI writes the steps.
5. Read them. Lines that start with **CHECK:** are questions for you. Fix what is wrong, then save.
# A good lesson
* Start with the right program already open.
* Do it the simplest way, without detours.
* Keep it short. It stops by itself after 15 minutes.
# What is recorded
* A picture of the screen at each click and shortcut. When you click Done, these go to your AI service. They are never saved on this PC.
* That you typed, but never which keys. Typed text can still be seen in a picture.
* Password manager programs are greyed out. Web pages are not.
Cancel throws everything away."},
  new TourPage{Group="DO MORE",Title="Repeating a task",Where="CmbRepeat",Text=@"For a job that has to be done many times, such as handling a list one line at a time.
1. Write the task for **one** round: ""Take the next unread row in the sheet and copy it into the form.""
2. Choose how many times next to **Repeat**, or type a number.
3. Choose a wait between rounds if the page needs time.
4. Click **Run Task**.
# On the fly
Click **Repeat** on the pill while a task runs to keep doing it. Click it again to stop after this round.
# It ends by itself when
* the number is reached,
* the AI says there is nothing left to do,
* it needs you, or
* three rounds in a row fail.
Stop, Shift+Space, Escape and the emergency keys end all of it.
! Watch the first two or three rounds. A small mistake that is repeated 100 times is a big one."},
  new TourPage{Group="DO MORE",Title="Tasks at a set time",Where="BtnSchedule",Press="BtnSchedule",Label="Open Schedule",Text=@"Let DeskPilot do something by itself, for example every weekday at 8.
1. Click **Schedule**.
2. Write the task, or name a skill: ""do my morning setup"".
3. Tick the days, type the time and click **Add**.
# When the time comes
* A card at the pill counts down 10 seconds. **Skip** leaves it out for today.
* DeskPilot must be open, and the PC on and unlocked. Nothing runs in the background.
* If another task runs, the PC is locked or you are typing a task, it waits up to 30 minutes. After that it is left out for the day, and the console says so.
! It uses your mouse and keyboard at that time, and costs as much as any other task. Try the task by hand first."},
  new TourPage{Group="DO MORE",Title="Presets and earlier prompts",Where="PnlPresets",Press="BtnEditPresets",Label="Edit presets",Text=@"# Presets
The chips under the prompt box hold tasks you use often. Click one to put it in the box.
* **+ Save Prompt** makes a chip from what is in the box now.
* **Edit Presets** renames, reorders and deletes them.
# Earlier prompts
**History** next to Task Prompt lists your last 20 tasks. Click one to use it again. Ctrl+Click runs it right away.
# Preset or skill?
|Preset|The whole task. One click, nothing to add.|
|Skill|Know-how you can use inside other tasks: ""do my morning setup, then open the budget file"".|"},
  new TourPage{Group="LOOK BACK",Title="Run History and replays",Where="BtnRunHistory",Press="BtnRunHistory",Label="Open Run History",Text=@"**Run History** keeps your tasks: what you asked, every step, the result, the time and the cost.
* **Watch Replay** plays back small pictures of the screen, about one per second. This is the best way to see what went wrong.
* **Load Prompt** puts the task back in the box so you can improve it.
* **Run Again** does it once more.
* **Save as Skill** turns a run that worked into steps you can check, name and use again.
# Replays
They stay on this PC, and only the newest 20 are kept. Untick **Record replays** to turn them off. Password manager programs are greyed out in them.
# The Scoreboard
It compares your models: finished tasks, clicks that landed, seconds per step and cost. Use it to choose your everyday model.
# Record a real video
**Start Recording** in the lower part of the main window makes a video of your screen, with or without a task running."},
  new TourPage{Group="STAY SAFE",Title="Your privacy",Text=@"# What leaves this PC
* **Pictures of your screen** go to the AI company you chose, for every step of a task. Anything visible can be in them.
* Your task, your standing instructions and your skills.
* Your voice, but only with Online speech.
# What stays here
* Run history, replays and settings.
* Your keys, except when they are sent to the company they belong to.
* Your voice, with Parakeet or Whisper speech.
# Before you start a task
* Close or minimize windows the AI does not need, such as banking or medical pages.
* Password managers like 1Password, Bitwarden and KeePass are covered with a grey area. This works for the **programs**, not for a password manager inside your browser.
* Type passwords yourself. Never write one in a task."},
  new TourPage{Group="STAY SAFE",Title="What it does without asking",Text=@"DeskPilot is set up to work without interrupting you, so it asks very little.
|It does not ask|Clicking, typing, pressing Enter, opening programs and websites|
|It usually asks|Delete (not when it only clears text in a text box), Ctrl+Enter, Alt+F4, typed system commands, and buttons such as Send or Buy|
It asks before it presses a button that buys, pays, orders, sends or deletes, and before one that gives a website your account, such as **Continue as** or **Sign in with Google**. Then a card with **Confirm** and **Cancel** appears. You have 60 seconds. After that, the step is not done.
! Enter can send a message or a form, and DeskPilot does not ask first. If something must not be sent, say so: ""type the reply but do not send it"".
# Use your own judgment for
* Money, orders and bank accounts.
* Deleting or overwriting files.
* Messages to other people. Ask for a draft and send it yourself.
* Statements you have to confirm personally, tests, and ""I am not a robot"" checks. Do these yourself.
AI models make mistakes. Stay nearby, and check the result."},
  new TourPage{Group="HELP",Title="When something goes wrong",Where="BtnDoctor",Press="BtnDoctor",Label="Run Doctor Check",Leave=true,Text=@"|Nothing happens|Look at the **Activity** tab at the bottom. Red and yellow lines say what went wrong. Then click **Doctor Check**.|
|Problem with the key or credit|Open **API Keys** and save the key again. Check your credit on the company's website.|
|It is slow|Set Speed to Fastest and try GPT-6.1 Terra or another small model. With a Google Gemini key, also try **Quick clicks** in Quick Config.|
|Clicks miss|Maximize the window and set the page zoom to 100% or more. Try another model and compare on the Scoreboard.|
|It stops too early|After longer tasks DeskPilot asks the AI once whether everything is done. If it still stops, say more clearly when the task is finished, for example: until the results page.|
|It goes round in circles|Stop it. Say which button or box to use, or set Speed to Balanced.|
|It does not hear you|Check that the microphone is not muted and that Windows uses the right one. Watch the moving bars.|
|It hears the wrong words|Choose Parakeet or Whisper Large in the Speech list, or add the name under Memory & Skills, Names you say.|
|A task seems stuck|Press Ctrl+Alt+Shift+Escape. If it still hangs, use **Kill Stuck DeskPilot AI**.|
# Asking someone for help
**Debug Report** saves the story of the last run in one file, with a guide for the AI that reads it. Give that file to any AI and ask what went wrong. Read it first: it contains your tasks and the AI's answers, but no keys."},
  new TourPage{Group="HELP",Title="Keys and buttons at a glance",Text=@"# Keys
|Enter|Run the task|
|Shift+Enter|New line in the prompt box|
|Shift+Space|Stop the task. When nothing runs: start what you typed, or open the box to type. In Voice Mode: start listening|
|Escape|Stop the task|
|Ctrl+Alt+Shift+Escape|Emergency stop, from any window|
|Ctrl+Alt+Space|Speak a task, from any window (or Ctrl+Alt+V)|
|Ctrl+Click in History|Run an earlier task right away|
# Other buttons in the main window
@>Light mode|Switches between the dark and the light look.
@>Quick Config|The Speed box, the Clicks box (report or stop clicks that would hit the wrong thing), looking things up without the browser, quick clicks with a Google key, and the time limit for each reply. **Save** keeps a changed limit.
@>Doctor Check|Tests the settings, the key and the speech service.
@>Agent History|The engine's own list of sessions.
@>Open Config|All settings as a text file, for experts.
@>Terminal UI|The engine in a text window, for experts.
@>Shift+Space starts/stops|Turn it off if another program needs these keys. Excel uses them to select a row.
@>Kill Stuck|Ends DeskPilot processes that were left behind."},
  new TourPage{Group="HELP",Title="You are ready",Where="BtnTour",Text=@"# Your first half hour
1. Run the screenshot task to check your key.
2. Press Shift+Space during a task once, so you know how stopping feels.
3. Try a task on a website you know.
4. Do the same task with a second model and look at the Scoreboard.
5. Write one standing instruction.
6. Teach it one thing you do every day.
> Take a screenshot and describe what is currently on my screen.
> Open the default web browser, go to wikipedia.org and tell me the title of today's featured article.
> List the application windows that are currently open.
Click **Don't show on startup** if you don't need this tutorial each time. The **Tour** button brings it back."}};
}
internal sealed partial class Program {
 static readonly FontFamily Icons=new FontFamily("Segoe Fluent Icons, Segoe MDL2 Assets");
 static void Marked(TextBlock t,string text){
    var parts=Regex.Split(text,@"\*\*");
    for(int i=0;i<parts.Length;i++)if(parts[i].Length>0){var r=new Run(parts[i]);if(i%2==1){r.FontWeight=FontWeights.SemiBold;r.Foreground=Paint("#FAFAFA");}t.Inlines.Add(r);}
 }
 TextBlock Prose(string text,string color="#D4D4D8",string margin="0,0,0,10"){
    var t=Words("",color,13.5,null,margin);t.LineHeight=20;Marked(t,text);return t;
 }
 static Grid Two(UIElement left,UIElement right,double width,string margin){
    var g=new Grid{Margin=(Thickness)new ThicknessConverter().ConvertFromInvariantString(margin)};
    g.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(width)});g.ColumnDefinitions.Add(new ColumnDefinition());
    Grid.SetColumn(right,1);g.Children.Add(left);g.Children.Add(right);return g;
 }
 UIElement TourLine(string line,Action<string> use){
    if(line.StartsWith("# "))return Words(line.Substring(2),"#8B7CFF",13.5,"SemiBold","0,8,0,8");
    if(line.StartsWith("* "))return Two(Words("\u2022","#8B7CFF",15,"Bold"),Prose(line.Substring(2),margin:"0,0,0,0"),20,"4,0,0,7");
    if(line.StartsWith("! ")){
        var warn=Prose(line.Substring(2),"#FDE68A","0,0,0,0");foreach(var r in warn.Inlines)r.Foreground=Paint("#FDE68A");
        return new Border{Background=Paint("#2A2212"),BorderBrush=Paint("#FBBF24"),BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(8),Padding=new Thickness(12,9,12,9),Margin=new Thickness(0,4,0,12),Child=warn};
    }
    if(line.StartsWith("> ")){
        var text=line.Substring(2);var b=new Button{Content="Use",Style=(Style)main.FindResource("SecondaryButtonStyle"),Padding=new Thickness(14,5,14,5),Margin=new Thickness(12,0,0,0),VerticalAlignment=VerticalAlignment.Center,ToolTip="Close the tutorial and put this task in the Task Prompt box"};
        System.Windows.Automation.AutomationProperties.SetName(b,"Use: "+text);b.Click+=(s,e)=>use(text);
        var row=new DockPanel();DockPanel.SetDock(b,Dock.Right);row.Children.Add(b);var words=Prose(text,"#FAFAFA","0,0,0,0");words.VerticalAlignment=VerticalAlignment.Center;row.Children.Add(words);
        return new Border{Background=Paint("#0C0C0F"),BorderBrush=Paint("#2C2C34"),BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(8),Padding=new Thickness(12,8,8,8),Margin=new Thickness(0,0,0,8),Child=row};
    }
    if(line.StartsWith("|")){
        var c=line.Trim('|').Split('|');
        return new Border{BorderBrush=Paint("#26262D"),BorderThickness=new Thickness(0,0,0,1),Padding=new Thickness(0,0,0,7),Margin=new Thickness(0,0,0,7),Child=Two(Words(c[0],"#FAFAFA",13,"SemiBold","0,1,14,0"),Prose(c[1],margin:"0,0,0,0"),190,"0,0,0,0")};
    }
    if(line.StartsWith("@")){
        var c=line.Substring(1).Split('|');bool named=c[0][0]=='>';
        var face=named?Words(c[0].Substring(1),"#E4E4E7",11.5,"SemiBold"):new TextBlock{Text=((char)Convert.ToInt32(c[0],16)).ToString(),FontFamily=Icons,FontSize=14,Foreground=Paint(c[1]=="Stop"?"#F87171":"#E4E4E7")};
        face.HorizontalAlignment=HorizontalAlignment.Center;face.VerticalAlignment=VerticalAlignment.Center;
        var key=new Border{Background=Paint("#1C1C22"),BorderBrush=Paint("#2C2C34"),BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(8),MinHeight=30,MinWidth=34,Padding=new Thickness(named?10:0,0,named?10:0,0),HorizontalAlignment=HorizontalAlignment.Left,VerticalAlignment=VerticalAlignment.Top,Child=face};
        var says=Prose(named?c[1]:"**"+c[1]+".** "+c[2],margin:"0,5,0,0");
        return Two(key,says,named?150:48,"0,0,0,8");
    }
    var n=Regex.Match(line,@"^(\d+)\. (.*)$");
    if(n.Success){
        var dot=new Border{Width=22,Height=22,CornerRadius=new CornerRadius(11),Background=Paint("#25213F"),HorizontalAlignment=HorizontalAlignment.Left,VerticalAlignment=VerticalAlignment.Top,Child=new TextBlock{Text=n.Groups[1].Value,Foreground=Paint("#A497FF"),FontSize=11.5,FontWeight=FontWeights.Bold,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center}};
        return Two(dot,Prose(n.Groups[2].Value,margin:"0,1,0,0"),34,"0,0,0,8");
    }
    return Prose(line);
 }
 void Tour(){
    var pages=TourText.Pages;var d=Dialog("Tour");var list=(ListBox)d.FindName("LstTour");var body=(StackPanel)d.FindName("PnlTourBody");var scroll=(ScrollViewer)d.FindName("ScrTour");
    var back=Btn(d,"BtnTourBack");var forward=Btn(d,"BtnTourNext");var startup=Btn(d,"BtnTourStartup");var where=Btn(d,"BtnTourWhere");var press=Btn(d,"BtnTourPress");
    var read=new HashSet<string>(saved.Get("tourRead","").Split('|'));int i;if(!int.TryParse(saved.Get("tourPage","0"),out i)||i<0||i>=pages.Length)i=0;
    saved.Data["tour"]=TourText.Version;
    var marks=new TextBlock[pages.Length];var rows=new ListBoxItem[pages.Length];string group=null;
    for(int n=0;n<pages.Length;n++){
        if(pages[n].Group!=group){group=pages[n].Group;list.Items.Add(new ListBoxItem{Content=Words(group,"#71717A",10.5,"Bold",n==0?"0,2,0,0":"0,10,0,0"),IsEnabled=false,Focusable=false});}
        marks[n]=Words("","#34D399",12,"Bold","8,0,0,0");var row=new DockPanel();DockPanel.SetDock(marks[n],Dock.Right);row.Children.Add(marks[n]);row.Children.Add(Words(pages[n].Title,"#E4E4E7",12.5));
        rows[n]=new ListBoxItem{Content=row,Tag=n};System.Windows.Automation.AutomationProperties.SetName(rows[n],pages[n].Title);list.Items.Add(rows[n]);
    }
    Action leave=()=>{saved.Data["tourPage"]=i.ToString();saved.Data["tourRead"]=string.Join("|",read.Where(x=>x.Length>0).ToArray());SaveState();};
    Action<string> use=text=>{d.Close();Put(text);if(!active)Line("SYS","The example task is in the Task Prompt box. Click Run Task to start it.");};
    Action show=()=>{
        var p=pages[i];read.Add(p.Title);marks[i].Text="\u2713";list.SelectedItem=rows[i];list.ScrollIntoView(rows[i]);
        ((TextBlock)d.FindName("LblTourStep")).Text=p.Group;((TextBlock)d.FindName("LblTourTitle")).Text=p.Title;((TextBlock)d.FindName("LblTourCount")).Text=(i+1)+" of "+pages.Length;
        ((ProgressBar)d.FindName("PrgTour")).Value=100.0*(i+1)/pages.Length;
        body.Children.Clear();foreach(var line in p.Text.Replace("\r","").Split('\n'))if(line.Trim().Length>0)body.Children.Add(TourLine(line,use));scroll.ScrollToTop();
        Show(d,"BtnTourWhere",p.Where.Length>0);Show(d,"BtnTourPress",p.Press.Length>0);press.Content=p.Label;where.Content="Show me where";Show(d,"PnlTourDo",p.Where.Length+p.Press.Length>0);
        back.IsEnabled=i>0;forward.Content=i==pages.Length-1?"Finish":"Next";startup.Content=saved.Get("tutorialSeen",false)?"Show on startup":"Don't show on startup";
    };
    list.SelectionChanged+=(s,e)=>{var row=list.SelectedItem as ListBoxItem;if(row!=null&&row.Tag is int&&(int)row.Tag!=i){i=(int)row.Tag;show();}};
    back.Click+=(s,e)=>{if(i>0){i--;show();}};
    forward.Click+=(s,e)=>{if(i==pages.Length-1){i=0;d.Close();}else{i++;show();}};
    startup.Click+=(s,e)=>{bool seen=!saved.Get("tutorialSeen",false);saved.Data["tutorialSeen"]=seen;SaveState();if(seen)d.Close();else show();};
    where.Click+=(s,e)=>Safely("Tour",()=>{if(!PointAt(d,(FrameworkElement)main.FindName(pages[i].Where)))where.Content="Hidden while a task runs";});
    press.Click+=(s,e)=>{
        var b=Btn(main,pages[i].Press);if(!b.IsEnabled){Line("SYS","That button is not available right now. Try it when no task is running.","WARN");return;}
        if(pages[i].Leave)d.Close();b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));if(pages[i].Leave)((FrameworkElement)main.FindName("SvMain")).Dispatcher.BeginInvoke(DispatcherPriority.Background,new Action(((ScrollViewer)main.FindName("SvMain")).ScrollToEnd));
    };
    Btn(d,"BtnTourSkip").Click+=(s,e)=>d.Close();d.Closed+=(s,e)=>leave();
    show();Open(d);
 }
 // A pulsing frame around a control of the main window.
 sealed class Ring:Adorner {
    readonly Pen pen=new Pen(Paint("#8B7CFF"),4);
    public Ring(UIElement e):base(e){IsHitTestVisible=false;}
    protected override void OnRender(DrawingContext c){var r=new Rect(AdornedElement.RenderSize);r.Inflate(6,6);c.DrawRoundedRectangle(null,pen,r,10,10);}
 }
 Ring ring;DispatcherTimer ringEnd;
 bool PointAt(Window tour,FrameworkElement e){
    if(ringEnd!=null)ringEnd.Stop();DropRing();
    if(main.WindowState==WindowState.Minimized)main.WindowState=WindowState.Normal;
    e.BringIntoView();main.UpdateLayout();
    if(!e.IsVisible)return false;
    // Moves the tutorial to the corner of the screen that hides the least of the control.
    var source=PresentationSource.FromVisual(e);var k=source.CompositionTarget.TransformFromDevice;
    var spot=new Rect(k.Transform(e.PointToScreen(new Point())),k.Transform(e.PointToScreen(new Point(e.ActualWidth,e.ActualHeight))));spot.Inflate(16,16);
    var screen=SystemParameters.WorkArea;double w=tour.ActualWidth,h=tour.ActualHeight;
    var places=new[]{new Point(tour.Left,tour.Top),new Point(screen.Right-w,screen.Bottom-h),new Point(screen.Left,screen.Bottom-h),new Point(screen.Right-w,screen.Top),new Point(screen.Left,screen.Top)};
    var best=places.OrderBy(p=>{var o=Rect.Intersect(spot,new Rect(p.X,p.Y,w,h));return o.IsEmpty?0:o.Width*o.Height;}).First();
    tour.Left=best.X;tour.Top=best.Y;
    var layer=AdornerLayer.GetAdornerLayer(e);if(layer==null)return false;
    ring=new Ring(e);layer.Add(ring);ring.BeginAnimation(UIElement.OpacityProperty,new DoubleAnimation(1,0.2,TimeSpan.FromMilliseconds(450)){AutoReverse=true,RepeatBehavior=new RepeatBehavior(6)});
    ringEnd=new DispatcherTimer{Interval=TimeSpan.FromSeconds(5.4)};ringEnd.Tick+=(s,x)=>{ringEnd.Stop();DropRing();};ringEnd.Start();return true;
 }
 void DropRing(){
    if(ring==null)return;var layer=AdornerLayer.GetAdornerLayer(ring.AdornedElement);if(layer!=null)layer.Remove(ring);ring=null;
 }
}
}
