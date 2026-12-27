# DeskPilot AI: where we are, and how it compares with Hover

Version 0.7.0.68, 27 December 2026. The short sheet. How everything works is in `HANDOFF.md`, finding a fault is in `DEBUGGING.md`.

## In short

- **DeskPilot does several things that we found in neither Hover:** learning by watching you, repeating a task, and a replay of every run. It has also done real tasks on this PC. Hover A calls itself early, and Hover B calls Windows experimental.
- **It is not proven to be better at finishing tasks.** Nobody has run the same tasks through both programs.
- **One gap matters most: speed per click.** The fix for it is built in but switched off, because it needs a Google key.

Two programs are called Hover. **A** is `aceparam/hover`, version 0.2. **B** is `promptadvisers/hover`, version 0.9. We read their code and documents. We did not run them, so what is said about them comes from their own pages.

## What works today

Checked in the owner's own runs on 22 December:

- Typed and spoken tasks in Chrome, with replays, history, and a log that says why a run ended
- Shift+Space stops a task
- A lost connection was retried, and the task went on

Built and passing the automatic tests, but not yet judged in real use: the check at the end of a task, Teach, saved skills, repeating, remembered tasks, quick clicks, reading web pages without the browser, and the ring that shows the AI where its last click landed.

## Compared with Hover on Windows

| | DeskPilot | Hover A | Hover B |
|---|---|---|---|
| State on Windows | Preview; used by the owner | Early; used by its owner | Experimental; typing not verified |
| Time for one click | About 3.3 s | Not measured | 0.4 s in a small test on a Mac |
| Finds buttons by | A numbered list of names together with the picture (since 0.7.0.30) | Name first, then the picture | Name, chosen by a small fast AI |
| Speech recognized on this PC | Yes, three choices, or online | Yes, English | No, online voice |
| Repeats a task, learns by watching you | Yes | Not found | Not found |
| Remembers how a task was done | Yes | Not found | Yes, after two successes |
| Replay of every run | Yes | Not found; can record the screen | Not found |
| Limit on steps | None | 40 rounds per task | 12 per task |
| Installer | No, a zip file | Yes, not signed | Yes, not signed |
| Phone, pictures, Gmail and Calendar | No | No | Yes |

DeskPilot's 3.3 seconds is the middle value of 39 answers from Gemini 3.8 Flash today: 2.5 s of waiting for the AI and 0.7 s for the action. DeepSeek V4.1 Flash took 3.8 s, and one answer in ten took more than 17 s.

## What is left to be as good or better

In this order:

1. **Time quick clicks.** Built in 0.7.0.19. On since 0.7.0.25 on the Windows PC. The log of that day holds one real request to Google (18:47:13, "Submit" after a scroll): the key worked, the answer came in under 0.4 s, but it was "no control clearly fits", so nothing was clicked and the main AI clicked the button 2.7 s later. Since 0.7.0.30 the main AI picks from a numbered list, so Google is asked only for a button that is named and not in the list yet. A small Google AI picks the button, for about $0.0002 a click by Google's price list. Needs a Google AI Studio key; a Gemini Pro subscription is not one. It is the only item that could bring the time per click near Hover B.
2. **Compare with Hover itself.** Since 0.7.0.36 there is a fixed test of 15 tasks with points (`score/`), for our own versions. Run five of them in Hover A as well. Without this nobody can say which is better.
3. **Start thinking at the first pause in speech.** Hover A gains about half a second per spoken request. Medium job. Requests that are thrown away still cost a little.
4. **Set Clicks to refuse wrong ones.** Already built. Today it only warns. Look at the CLICK lines of the twenty tasks first; if the warnings are right, switch it.
5. **Click by name: done in 0.7.0.30,** without the setting the owner keeps off. See below.
6. **An installer, and a signature.** Needed before other people use it. A signature costs money every year.

Done since the first sheet: the ring that shows the AI where its last click landed (0.7.0.24), and twelve faults that another AI found in a review (0.7.0.25, `HANDOFF.md` section 5m). 0.7.0.26 repairs opening a program that is already open (section 5n). 0.7.0.27 corrects clicks that land beside their target and ends a question once it is answered (section 5o). 0.7.0.28 understands the way Qwen writes its clicks (section 5p).

**The model matters most right now.** The same weather task on the same day: GPT-6.1 Terra answered after 42 seconds, DeepSeek V4.1 Flash gave up with 13 of 24 clicks missing.

0.7.0.29 makes clicks follow a page that slides after the picture was taken (`HANDOFF.md` section 5q).

**0.7.0.30 against 0.7.0.29,** on a practice page that counts clicks, two rounds with Gemini 3.8 Flash: the new version needed 36 and 33 seconds and hit with all 32 clicks. The old one needed 90 and 49 seconds; of its 50 clicks 13 hit nothing and 2 a wrong button. This is one page that we built ourselves, not a comparison with Hover itself. Details and limits: `HANDOFF.md` section 5r.

The owner then ran 0.7.0.30 on the course website that had given the most trouble and found it much better. The pictures of the shorter run showed no missed button. 0.7.0.31 repairs what that run brought up: clicks on long answers were reported as without effect although they worked (section 5s).

0.7.0.32: tasks no longer pause on pages where a click changes something further away, and the check at the end no longer makes the AI do the work again. Several steps per answer are more regular now, but that made forms only a little faster (section 5t).

0.7.0.33: Submit buttons need no confirmation any more; buying, sending and deleting still do. A connection to the AI that hangs gets a second try. The points of a second review that held were fixed; the others are listed with the reason (section 5u).

0.7.0.34: a bad connection no longer pauses the task right away. DeskPilot keeps trying for up to 5 minutes, shows "Reconnecting", and looks at the screen again before it goes on (section 5v).

0.7.0.35: icons on the desktop and files in File Explorer open now. Before, they were clicked only once (section 5w).

0.7.0.36: a fixed test of 15 tasks, two rounds each with GPT-6 Luna. The new version finished 28 of 30, 0.7.0.35 finished 17. All 30 together took 847 seconds instead of 1,444. The faults were found on these same tasks, so expect less on other pages. Some ideas are from NVIDIA NOCA (section 5x).

0.7.0.37: the same key or click may be repeated as long as it does something, for example an arrow key on a slider. Before, the task paused after eight (section 5y).

0.7.0.38: a quiet voice is heard from its first sound; before, three of six sentences by the owner were not noticed at all. Speech is recognized by NVIDIA's Parakeet, which takes about 0.4 seconds per sentence (section 5z). It also corrects 0.7.0.37, which let useless clicks and the Delete key repeat too often.

0.7.0.40: a task typed right after another one starts in the page and not in the pill. The AI is told when it only scrolls back and forth or presses two buttons in a circle. DeskPilot keeps short notes for each website about how to get on there. You can list names that speech recognition gets wrong (section 5aa).

0.7.0.41: a search through the whole program for faults. About 15 small ones are fixed, none was serious (section 5ab).

0.7.0.43: clearer voice task boundaries, spoken repeat, same-control click warnings and stop diagnostics.

0.7.0.68: clicks of one answer follow each other sooner, one source for Windows and Linux (HANDOFF.md, section 5aw).

0.7.0.67: tables on web pages are read and their rows can be clicked by number, several entries are read with one answer, shorter waits (HANDOFF.md, section 5av).

0.7.0.66: a confirmation counts although something moves on the page, and the faults that two outside reviews found (HANDOFF.md, section 5au).

0.7.0.65: shorter waits after clicks, half hidden rows, calendar events, and six safety fixes from an outside review (HANDOFF.md, section 5at).

0.7.0.64: sliders with their value, disabled controls, switches with a name, ticked boxes out of sight, longer circles, tick boxes with "send" do not ask any more (HANDOFF.md, section 5as).

0.7.0.62: clickable things without a real button are listed, clicks inside the enlarged picture, Ctrl and Shift with a click, a way out of circles, no waiting for dead answers (HANDOFF.md, section 5ar).

0.7.0.61: ignored words are shown at the pill, the page after Enter is waited for, tables in one step, a second look at circles, a press through Windows, and a held mouse that follows (HANDOFF.md, section 5aq).

0.7.0.59: the final check looks at the whole page, and moving screens are known again at the next level (HANDOFF.md, section 5ap).

0.7.0.58: a last look before every press and drop, better on moving screens, longer drags (HANDOFF.md, section 5ao).

0.7.0.57: holds the mouse button and keys, a background look and picture memory while things move, no Exit by a wrong number, and the 13 benchmark scores (HANDOFF.md, section 5an). 0.7.0.56 was only a test build.

0.7.0.55: three ways in which a task stopped too early are fixed (HANDOFF.md, section 5am).

0.7.0.54: steps are no longer refused after a wait. Do not use 0.7.0.53.

0.7.0.53: pictures of what moved, control numbers from 101 (section 5am).

0.7.0.52: can hear what the PC plays, when turned on (section 5al).

0.7.0.51: waits less for the screen, also while a video plays, and undoes typing and scrolling (section 5ak).

0.7.0.50: hears the first words, resumes and changes the volume at once (section 5aj).

0.7.0.49: pauses a video when told, holds a click while the user takes something back, asks before sharing the account (section 5ai).

0.7.0.48: finds the AIs on the PC, zoom and window actions, SKILL.md files, a schedule, the Your turn card, a backup model (section 5ah).

0.7.0.47: listens while it works, no needless second clicks, does only what was asked (section 5ag).

0.7.0.46: buttons that buy, pay, order, send or delete ask first again, and each click takes less of DeskPilot's own time (section 5af).

0.7.0.45: ChatGPT plan as a choice of AI, talk in the room is ignored, two more things ask first, programs and folders open without the AI (section 5ae).

0.7.0.44: stopping a spoken task no longer restarts the program, and "stop what you're doing" stops it by voice (section 5ad).

0.7.0.42: a task starts up to about 0.4 seconds sooner, and its first picture is taken only when the page is in front (section 5ac).

The waits after each action were measured and left as they are: they are short, and most of each step is the AI's answer (section 5ac).

## Hover has it, and we leave it out

- Stopping when you move the mouse, a card before every action, and a limit on steps: the owner does not want them.
- Phone companion, picture studio, Gmail and Calendar: not part of controlling the PC.

## Known weak spots

- **The AI model matters more than the program.** A slow or careless model makes DeskPilot look slow or careless.
- After a longer task DeskPilot asks once whether anything was missed. A real model did repeat everything at that point in a trial. 0.7.0.32 tells it not to, and two trials since then were fine. Still watch for a form that is sent twice.
- A small test on 23 December: GPT-6.1 Terra got 8 of 8 practice runs right, GPT-6 Luna 7 of 9, and one of Luna's two failures was a frozen connection. Terra costs about ten times as much for each word.
- Unusual names are still misheard now and then, also by Parakeet.
- Nobody has started it on a second PC yet.
- Linux is at 0.8.0.10 and has the features of Windows 0.7.0.35, not those of 0.7.0.36. Another Claude continues it on the owner's Linux computer.

## For whoever continues

- App: `DeskPilotAI-App` (C#). Engine: `DeskDive-Source` (Rust). Both on the branch `feature/one-program`. The source zip next to this file has both.
- Read `HANDOFF.md` sections 1 to 3 to build and test, section 6 for what must not change, section 12a for the Hover details.
- Every build that is tested gets a new number and a new folder. Nothing goes to GitHub without the owner's yes.
