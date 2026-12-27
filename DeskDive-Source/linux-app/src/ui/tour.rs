//! The tutorial. It opens each time DeskPilot starts until the person switches that off.
use super::*;

struct Page {
    group: &'static str,
    title: &'static str,
    text: &'static str,
}

const fn page(group: &'static str, title: &'static str, text: &'static str) -> Page {
    Page { group, title, text }
}

/// "# " a heading, "* " a point, "! " a warning, "> " an example task, "|a|b|" a table row.
const PAGES: &[Page] = &[
    page("START HERE", "Welcome to DeskPilot AI", "\
DeskPilot AI uses your mouse and keyboard to do tasks for you. You say what you want in plain English, typed or spoken, and it works in the programs and websites on your computer.
# How it works
1. It takes a picture of your screen.
2. It sends the picture and your task to an AI model, which decides on the next step.
3. DeskPilot does that step: a click, some typing, a scroll.
4. It looks again, and repeats this until the task is done.
# How to use this tutorial
* Read it in order, or pick a chapter on the left. Chapters you have read get a check mark.
* **Show me where** points at the real button in the main window.
* **Use** puts an example task in the Task Prompt box. Nothing runs until you click Run Task.
* It opens each time DeskPilot starts until you click **Don't show on startup**. The **Tour** button at the top of the main window always brings it back."),
    page("START HERE", "Connect an AI service", "\
DeskPilot needs an AI model to think for it. The models run at a company such as OpenRouter, OpenAI or Google, and an **API key** is your password to that company.
# The easy way: one OpenRouter key
1. Click **API Keys** and find OpenRouter.
2. Sign up on its website, add a little credit and create a key.
3. Paste the key into the API Keys window and save it.
One OpenRouter key works for every model in the list. You can also use keys from the other companies in that window.
# What is there already
When it opens, DeskPilot looks for Codex, Ollama, Claude Code and saved keys. **API Keys** shows what it can use. Claude always needs an Anthropic API key, because a Claude plan may not be used by other programs.
# With Ollama, free and private
Models in Ollama run on your own computer, and no picture leaves it. DeskPilot can use those that see pictures and use tools. They are slower and make more mistakes than the big ones.
# With a ChatGPT plan instead
Install OpenAI's Codex program and run **codex login** once in a terminal. Then open **API Keys** and click **Use my ChatGPT plan**. No key is needed. Tasks then count towards the same limit as your work in Codex.
# Good to know
* You pay the AI company for what you use. DeskPilot itself charges nothing.
* Set a spending limit on the company's website. It protects you if a task runs longer than you expected.
* The key is stored in a file on this computer and is only sent to the company it belongs to.
! Treat a key like a password. Never put it in a task, in a skill or in a message to anyone."),
    page("START HERE", "Your first task", "\
1. Click in the **Task Prompt** box and type what you want.
2. Click **Run Task** or press Enter. Shift+Enter starts a new line.
3. Take your hand off the mouse and watch. The small bar at the top of the screen, called the pill, shows what is happening.
4. Every step shows in the **Activity** tab at the bottom. When it is done, the answer appears in a small card at the pill.
# Try one of these
> Take a screenshot and describe what is currently on my screen.
> Open the text editor and type: Hello from DeskPilot AI.
> Open the web browser and search for today's weather forecast.
The first one only looks at the screen, so it is the safest way to check that your key works.
# If it asks you something
Sometimes the AI needs you, for example at a sign-in page. A card at the pill then says **Your turn**. Do that part yourself and click **Ready**, and it looks at the screen and goes on. **Skip** goes on without that part, **Stop** leaves it."),
    page("START HERE", "How to stop it", "\
Learn this before you give it anything important. Each of these ends the task:
|Stop button|On the pill, and in the main window|
|Shift+Space|The easy one. Works in any window: press Shift, then Space. The same keys also start a task|
|Escape|Works in any window while a task runs|
|Ctrl+Alt+Shift+Escape|The emergency stop. It works in any window|
# Pause instead
**Pause** on the pill holds the task. **Resume** carries on.
# Moving the mouse does not stop it
You can move or click the mouse while a task runs and it carries on. But you share one mouse and one keyboard with it, so it goes better when you leave them alone.
! Stopping does not undo what was already done. A message that was sent stays sent."),
    page("EVERY DAY", "Writing tasks that work", "\
The AI sees only your screen and your words. A few details make a big difference.
# Four things to say
* **Where:** name the program or website. \"In Firefox\", \"in the spreadsheet\", \"on wikipedia.org\".
* **What:** give the exact text, names, dates and numbers.
* **When it is done:** \"stop when the search results are showing\".
* **What not to do:** \"do not send it\", \"do not buy anything\".
# Compare
|Too vague|Check my email|
|Better|Open Gmail in Firefox and list the senders and subjects of the five newest messages. Do not open or delete anything.|
|Too vague|Make a list|
|Better|Open the text editor, type a grocery list with milk, eggs and bread, one per line, and leave the window open.|
# More tips
* Open the program or page first if it is hard to find.
* Break a very long job into parts. Each part is quicker, cheaper and easier to check.
* If something goes wrong twice, say how to do it: \"use the search box at the top\".
* If you write the same thing in every task, put it in Memory & Skills instead.
> Open the text editor, type a grocery list with milk, eggs and bread, one per line, and leave the window open."),
    page("EVERY DAY", "The pill", "\
The pill is the small bar at the top of your screen. It stays on top of everything, and you can drag it anywhere. The AI never sees it. Buttons appear only when they make sense.
# When nothing is running
|Pencil|Opens a small box. Type a task and press Enter|
|Teach|Watches you do a task once and turns it into a skill|
|Round arrow|Does the typed task, or your last one, over and over until you stop it|
|Microphone|Speak a task instead|
# While a task runs
|Pencil|Changes the task while it is running|
|Pause|Holds the task. Resume carries on|
|Round arrow|Keeps repeating this task. Click again to stop after this round|
|Stop|Ends the task now|
# The card
Answers and problems show in a card under the pill. An answer goes away by itself. A question or a problem stays until you close it.
# In Voice Mode
The moving bar shows how loud it hears you. The microphone turns listening off and on. With a **slashed circle**, it does not listen."),
    page("EVERY DAY", "Voice Mode", "\
1. Click **Voice Mode**, or the microphone on the pill, or press Ctrl+Alt+Space in any window.
2. Wait until it says Listening. Begin with what to do: open, go to, find, search for, click, write, show me. To ask anything else, say \"DeskPilot\" first.
3. Pause when you are finished. It starts after about a second and a half of silence.
# What understands you
|Online|Sends your voice to OpenRouter and costs a little. Needs an OpenRouter key|
|Parakeet|Your voice stays on this computer. It answers in about half a second and is good with names. English only|
|Small, Large|Whisper, also on this computer. Small is often wrong with names, Large is slower|
All three came with DeskPilot. Nothing has to be downloaded.
# Names it gets wrong
Write them under **Memory & Skills**, Names You Say. When it hears something very similar, it writes the name from there.
Voice Mode needs the program **arecord**, which is in the package alsa-utils.
# Good to know
* Switching to Voice Mode during a typed task stops that task and starts listening.
* **Text Only** turns the microphone off right away.
* Say website names clearly, with the ending: \"go to wikipedia dot org\".
* You can add to a task or correct it while it runs, and refer to what you asked before: \"keep going\", \"no, the other one\".
* Other talk in the room is ignored. A card at the pill then shows what was heard, and **Do it** there takes it as an instruction.
* **Undo that** takes back what it just typed or scrolled. A click cannot be taken back that way.
* If it is about to do the wrong thing, say **don't** or **wait**. It holds the next click until you have finished your sentence.
* Untick **Speak replies** if you don't want answers read aloud."),
    page("EVERY DAY", "Instant commands", "\
Some short commands don't need the AI. DeskPilot does them at once, and they are free. Type or say one **on its own**:
|scroll down, scroll up|Also \"scroll down 10\"|
|page down, page up|A bigger jump|
|next tab, previous tab, new tab|In your browser|
|go back, go forward, refresh|In your browser|
|zoom in, zoom out, find|In your browser|
|open https://...|Opens a full web address|
|press ctrl+s|Presses any keys you name|
|again|Repeats your last typed task|
# Good to know
* The browser commands need the browser to be the window you used last.
* Shortcuts that close things, such as Ctrl+W and Alt+F4, are not done this way, because they can lose your work.
* \"Scroll down and click the first link\" is two things, so it goes to the AI as a normal task."),
    page("SPEED AND COST", "Choosing a model", "\
The model is the AI that does the thinking. It decides how fast, how careful and how expensive a task is. Click one of the quick buttons, or choose from the list and click **Apply Model**.
# Where to start
|Gemini 3.8 Flash|The default, and the best tested with DeskPilot|
|GPT-6.1 Terra|Made for speed|
|DeepSeek Flash|Very cheap and quick|
|Claude Opus 5.6, GPT-6.3 Astra|For hard tasks. They cost much more|
# Reading the prices
New models at OpenRouter are added to the list by themselves, marked as new and not tried yet.
\"$1/$5\" means one dollar per million tokens it reads and five per million it writes. A token is a piece of a word. Every step sends a picture, so reading is most of the cost.
# Which one is best for you?
Do the same task with two models, then open the **Scoreboard**. It shows how many clicks landed, the seconds per step and the average cost."),
    page("SPEED AND COST", "Making it faster", "\
Most of the waiting is the model thinking before each step. The **Speed** box controls that, for every model.
|Fastest|The least thinking the model allows. Start here|
|Fastest + fast lane|Also asks for the paid fast lane, where there is one. It can cost about double|
|Balanced|Thinks a little. Try it if a model makes careless mistakes|
|Careful|The model decides. The slowest|
With the two fastest settings, the AI may also send several steps at once, such as click a box, type, press Enter. DeskPilot still checks each step before it does the next one.
# What else helps
* Choose a fast model. This matters more than anything else.
* Give the web address, so it does not have to search.
* Use the instant commands for scrolling and tabs.
* Close pop-ups and cookie notices first, so the AI does not have to.
* **Look things up without the browser** lets the AI read public pages as text.
* With a Google Gemini key, try **Quick clicks**.
# When the model does not answer
Under **If no answer** you can choose a backup. It goes on with the task when your model does not answer three times in a row. It is off until you pick one, because it has its own price."),
    page("SPEED AND COST", "What it costs", "\
You pay the AI company for each step. A short task with a small model usually costs a few cents or less. A long task with a top model can cost dollars.
# Keep it low
* Use a small model for simple work, and a high-end one only when needed.
* Say when the task is finished, so it does not keep going.
* **Repeat costs the full price every round.** Try one round first and look at its cost.
* Every skill you save goes along with each task, so delete the ones you don't use.
# Where to look
The **History** tab shows about what each run cost, and the Scoreboard the average for each model. These are estimates. The real bill is on the company's website."),
    page("DO MORE", "Memory and skills", "\
By itself the AI forgets everything when a task ends. **Memory & Skills** gives it what it should know.
# Remembered tasks
This works by itself. When a task of several steps is done, the AI notes the quickest way to do it again. Ask for the same or a very similar task later, and it gets that note. The notes stay on this computer. If one is wrong, delete it in Memory & Skills, or turn all of it off there.
* It also keeps short notes about websites that did not work as expected, for example that Next needs every section opened first. They are listed there as **Website** and its name.
# Standing instructions
Things that are true for every task. For example:
* Always use Firefox.
* Never send an email. Leave it as a draft.
# Skills
A skill is a name plus steps. Write it once, then ask for it by name: \"do my morning setup\". Write the steps the way you would explain them to a new coworker.
# Skill files
**Export** saves a skill as a SKILL.md file, a plain text form that other AI programs use as well. **Import** reads one. **Open Folder** shows the skills folder: put a folder with a SKILL.md file in it, and the skill is used when your task names it or fits its description.
! Only use skill files that you trust, and read them first. The AI follows their steps.
! These notes are sent to the AI service with your tasks. Never put passwords, card numbers or other secrets in them."),
    page("DO MORE", "Teach it by showing", "\
Instead of writing a skill, you can do the task once and let the AI write it.
1. Click **Teach**, here or on the pill.
2. Do the task at a normal speed. DeskPilot watches your clicks and shortcuts.
3. Click **Pause** before anything private, and again to go on.
4. Click **Done**. The AI writes the steps.
5. Read them. Lines that start with **CHECK:** are questions for you. Fix what is wrong, then save.
# What is recorded
* A picture of the screen at each click and shortcut. When you click Done, these go to your AI service. They are never saved on this computer.
* That you typed, but never which keys. Typed text can still be seen in a picture.
* Password manager programs are greyed out. Web pages are not.
Cancel throws everything away."),
    page("DO MORE", "Repeating a task", "\
For a job that has to be done many times, such as handling a list one line at a time.
1. Write the task for **one** round: \"Take the next unread row in the sheet and copy it into the form.\"
2. Choose how many times next to **Repeat**, or type a number.
3. Choose a wait between rounds if the page needs time.
4. Click **Run Task**.
# It ends by itself when
* the number is reached,
* the AI says there is nothing left to do,
* it needs you, or
* three rounds in a row fail.
Stop, Shift+Space, Escape and the emergency keys end all of it.
! Watch the first two or three rounds. A small mistake that is repeated 100 times is a big one."),
    page("DO MORE", "Tasks at a set time", "\
Let DeskPilot do something by itself, for example every weekday at 8.
1. Click **Schedule**.
2. Write the task, or name a skill: \"do my morning setup\".
3. Tick the days, type the time and click **Add**.
# When the time comes
* A card at the pill counts down 10 seconds. **Skip** leaves it out for today.
* DeskPilot must be open, and the computer on and unlocked. Nothing runs in the background.
* If another task runs, the screen is locked or you are typing a task, it waits up to 30 minutes. After that it is left out for the day, and the console says so.
! It uses your mouse and keyboard at that time, and costs as much as any other task. Try the task by hand first."),
    page("DO MORE", "Presets, earlier tasks, history", "\
# Presets
The buttons under the prompt box hold tasks you use often. Click one to put it in the box. **+ Save Prompt** makes one from what is in the box now. Hold Ctrl and click to run it at once. Right-click a preset to move or remove it. **Edit Presets** changes them all.
# Earlier tasks
**Earlier tasks** above the prompt box lists your last 20. Click one to use it again.
# History
The **History** tab keeps your runs: what you asked, the steps, the result, the time and the cost. Click one to see it in full.
* **Load Prompt** puts the task back in the box so you can improve it.
* **Run Again** does it once more.
* **Play** shows the run again, one picture for each second. The pictures stay on this computer. Untick **Record replays** to turn them off.
* **Save as Skill** turns a run that worked into steps you can check, name and use again."),
    page("STAY SAFE", "Your privacy", "\
# What leaves this computer
* **Pictures of your screen** go to the AI company you chose, for every step of a task. Anything visible can be in them.
* Your task, your standing instructions and your skills.
* Your voice, but only with Online speech.
# What stays here
* Run history, the debug log and settings.
* Your keys, except when they are sent to the company they belong to.
# Before you start a task
* Close or minimize windows the AI does not need, such as banking or medical pages.
* Password managers like KeePassXC, Bitwarden and 1Password are covered with a grey area. This works for the **programs**, not for a password manager inside your browser.
* Type passwords yourself. Never write one in a task."),
    page("STAY SAFE", "What it does without asking", "\
DeskPilot is set up to work without interrupting you, so it asks very little.
|It does not ask|Clicking, typing, pressing Enter, opening programs and websites|
|It usually asks|Delete, Ctrl+Enter, Alt+F4, typed system commands, and buttons such as Send or Buy|
It asks before it presses a button that buys, pays, orders, sends or deletes, and before one that gives a website your account, such as **Continue as** or **Sign in with Google**. The card under the pill then shows **Confirm** and **Cancel**. You have 60 seconds. After that, the step is not done.
! Enter can send a message or a form, and DeskPilot does not ask first. If something must not be sent, say so: \"type the reply but do not send it\".
# Use your own judgment for
* Money, orders and bank accounts.
* Deleting or overwriting files.
* Messages to other people. Ask for a draft and send it yourself.
* Statements you have to confirm personally, tests, and \"I am not a robot\" checks. Do these yourself.
AI models make mistakes. Stay nearby, and check the result."),
    page("HELP", "When something goes wrong", "\
|Nothing happens|Look at the **Activity** tab. Red and yellow lines say what went wrong. Then click **Doctor Check**|
|Problem with the key or credit|Open **API Keys** and save the key again. Check your credit on the company's website|
|It is slow|Set Speed to Fastest and try another small model|
|Clicks miss|Maximize the window and set the page zoom to 100% or more. Close and open the browser once, so that it tells DeskPilot the names of its buttons. Try another model and compare on the Scoreboard|
|It stops too early|Say more clearly when the task is finished, for example: until the results page|
|It goes round in circles|Stop it. Say which button or box to use, or set Speed to Balanced|
|It hears the wrong words|Choose Parakeet in the Speech list, or add the name under Memory & Skills, Names You Say|
|It does not hear you|Check that the microphone is not muted, and read the line under the Speech box|
|It cannot click at all|DeskPilot needs an X11 session. On the sign-in screen, choose one that does not say Wayland|
# Asking someone for help
**Debug Report** saves the story of the last run in one file, with a guide for the AI that reads it. Give that file to any AI and ask what went wrong. Read it first: it contains your tasks and the AI's answers, but no keys."),
    page("HELP", "Keys at a glance", "\
|Enter|Run the task|
|Shift+Enter|New line in the prompt box|
|Shift+Space|Stop the task. When nothing runs: start what you typed, or open the box to type. In Voice Mode: start listening|
|Escape|Stop the task|
|Ctrl+Alt+Shift+Escape|Emergency stop, from any window|
|Ctrl+Alt+Space|Speak a task, from any window|
# Your first half hour
1. Run the screenshot task to check your key.
2. Press Shift+Space during a task once, so you know how stopping feels.
3. Try a task on a website you know.
4. Do the same task with a second model and look at the Scoreboard.
5. Write one standing instruction.
6. Teach it one thing you do every day.
> Open the web browser, go to wikipedia.org and tell me the title of today's featured article.
> List the application windows that are currently open."),
];

/// The part of the window that a page is about.
fn place(title: &str) -> Option<&'static str> {
    Some(match title {
        "Connect an AI service" => "keys",
        "Your first task" | "Writing tasks that work" | "Instant commands" => "task",
        "How to stop it" => "stop",
        "The pill" => "pill",
        "Voice Mode" => "voice",
        "Choosing a model" => "model",
        "Making it faster" => "speed",
        "What it costs" => "usage",
        "Memory and skills" => "skills",
        "Teach it by showing" => "teach",
        "Repeating a task" => "repeat",
        "Tasks at a set time" => "schedule",
        "Presets, earlier tasks, history" => "presets",
        "When something goes wrong" => "doctor",
        _ => return None,
    })
}

/// Text with **strong** parts.
fn marked(ui: &mut egui::Ui, text: &str, color: Color32, strong: Color32) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    for (n, part) in text.split("**").enumerate() {
        let color = if n % 2 == 1 { strong } else { color };
        let format = egui::TextFormat { font_id: egui::FontId::proportional(13.5), color, ..Default::default() };
        job.append(part, 0.0, format);
    }
    ui.label(job);
}

impl DeskPilotApp {
    pub(super) fn render_tour(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.model.tour_open {
            return;
        }
        let here = self.model.tour_page.min(PAGES.len() - 1);
        let (mut go, mut open, mut used, mut show) = (here, true, None, None);
        egui::Window::new("Tutorial")
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .collapsible(false)
            .auto_sized()
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(690.0);
                let body = Vec2::new(690.0, 450.0);
                ui.allocate_ui_with_layout(body, Layout::left_to_right(Align::Min), |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(200.0);
                        ScrollArea::vertical().id_salt("tour-list").max_height(440.0).show(ui, |ui| {
                            let mut group = "";
                            for (n, page) in PAGES.iter().enumerate() {
                                if page.group != group {
                                    group = page.group;
                                    ui.add_space(6.0);
                                    ui.label(RichText::new(group).size(10.5).strong().color(p.accent));
                                }
                                let read = if self.model.tour_read.contains(&n) { "✔ " } else { "" };
                                let text = RichText::new(format!("{read}{}", page.title)).size(12.0);
                                if ui.selectable_label(n == here, text).clicked() {
                                    go = n;
                                }
                            }
                        });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(460.0);
                        ScrollArea::vertical().id_salt(("tour", here)).max_height(440.0).min_scrolled_height(440.0).show(ui, |ui| {
                            ui.set_width(448.0);
                            let page = &PAGES[here];
                            ui.label(RichText::new(page.title).size(19.0).strong().color(p.text_primary));
                            ui.add_space(6.0);
                            for line in page.text.lines() {
                                if let Some(task) = tour_line(ui, p, line) {
                                    used = Some(task);
                                }
                                ui.add_space(3.0);
                            }
                        });
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.add_enabled(here > 0, egui::Button::new("Back")).clicked() {
                        go = here - 1;
                    }
                    let last = here + 1 == PAGES.len();
                    if ui.button(if last { "Finish" } else { "Next" }).clicked() {
                        self.model.tour_read.insert(here);
                        if last {
                            self.model.tour_open = false;
                        } else {
                            go = here + 1;
                        }
                    }
                    ui.label(RichText::new(format!("{} of {}", here + 1, PAGES.len())).color(p.text_muted));
                    if let Some(name) = place(PAGES[here].title)
                        && ui.button("Show me where").on_hover_text("Points at it in the main window").clicked()
                    {
                        show = Some(name);
                    }
                    let mut always = self.model.state.flag("tour", true);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let text = if always { "Don't show on startup" } else { "Show on startup" };
                        if ui.button(text).clicked() {
                            always = !always;
                            self.model.state.data.insert("tour".into(), always.into());
                            self.model.tour_open = always;
                            self.model.save_state();
                        }
                    });
                });
            });
        if go != here {
            self.model.tour_page = go;
            self.model.tour_read.insert(here);
            self.model.save_state();
        }
        if let Some(task) = used {
            self.model.prompt = task.into();
            self.model.tour_open = false;
        }
        if let Some(name) = show {
            self.point_at(name);
        }
        if !open {
            self.model.tour_open = false;
            self.model.save_state();
        }
    }
}

/// Returns the example task when it should be used.
fn tour_line<'a>(ui: &mut egui::Ui, p: &Palette, line: &'a str) -> Option<&'a str> {
    let mut used = None;
    if let Some(head) = line.strip_prefix("# ") {
        ui.add_space(6.0);
        ui.label(RichText::new(head).size(13.5).strong().color(p.accent));
    } else if let Some(point) = line.strip_prefix("* ") {
        ui.horizontal_top(|ui| {
            ui.label(RichText::new("•").strong().color(p.accent));
            ui.vertical(|ui| marked(ui, point, p.text_body, p.text_primary));
        });
    } else if let Some(warning) = line.strip_prefix("! ") {
        let frame = Frame::new().stroke(Stroke::new(1.0_f32, p.warn)).corner_radius(CornerRadius::same(8));
        frame.inner_margin(Margin::same(8)).show(ui, |ui| marked(ui, warning, p.warn, p.warn));
    } else if let Some(task) = line.strip_prefix("> ") {
        let frame = Frame::new().fill(p.input).corner_radius(CornerRadius::same(8));
        frame.inner_margin(Margin::same(8)).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                if ui.button("Use").on_hover_text("Close the tutorial and put this task in the Task Prompt box").clicked() {
                    used = Some(task);
                }
                ui.vertical(|ui| marked(ui, task, p.text_primary, p.text_primary));
            });
        });
    } else if line.starts_with('|') {
        ui.horizontal_top(|ui| {
            for (n, cell) in line.trim_matches('|').split('|').enumerate() {
                ui.vertical(|ui| {
                    if n == 0 {
                        ui.set_width(140.0);
                    }
                    let color = if n == 0 { p.text_primary } else { p.text_body };
                    marked(ui, cell, color, p.text_primary);
                });
            }
        });
    } else {
        marked(ui, line, p.text_body, p.text_primary);
    }
    used
}

#[cfg(test)]
pub(super) const COUNT: usize = PAGES.len();
