# The score: the same 15 tasks for every version

A version is better when it finishes more tasks, not when it feels better. This folder runs 15 small tasks through a copy of DeskPilot AI and counts what came of them. The idea of a fixed set of tasks with points comes from OSWorld and NVIDIA's NOCA. These tasks are our own, so the numbers cannot be compared with theirs.

    Score.ps1 -App <folder with DeskPilotAI.exe> -Out <folder for the results> [-Model id] [-Rounds 2] [-Only form,codes]
    Report.ps1 -Out <folder for the results>

Give every version the same `-Out`. Runs that are already in `results.csv` are skipped, so a stopped series goes on where it was.

## Before you start

- Use a copy of the program folder. `gui-state.json`, `learned.json` and `logs` in it are replaced or deleted before each task.
- It moves the mouse for about 20 minutes per round pair and uses the AI key of this PC.
- It begins only when nobody was at the PC for two minutes, and stops for good as soon as a person touches mouse or keyboard.
- When a window that has nothing to do with the task comes to the front, the program is ended and the run counts as it stands.
- Do not compile or run other heavy work at the same time. It makes the times worse.

## The tasks

| Task | What it tries | Points |
|---|---|---|
| course | Open and mark 8 sections on a page that slides | 8 |
| form | 5 pages with 3 choices each; stop before part 2 | 15 |
| submit | 8 questions with Submit | 8 |
| shop | One exact item out of 24 | 1 |
| switches | Change 6 of 14 switches, 1 more is right already | 6 |
| codes | Remember 7 codes from 7 rooms and type them in at the end | 7 |
| date | A day three months ahead and a time | 3 |
| table | A question whose answer is far down a table | 1 |
| typing | Fill 7 fields from a card | 7 |
| inbox | Archive 4 messages, star 1, leave the others | 5 |
| many | One request with 7 parts, some far down the page | 7 |
| mixer | A slider, a counter and a list | 3 |
| calc | Calculate in the Calculator app | 1 |
| files | Rename, make a folder, move a file in File Explorer | 3 |
| largest | A question about a folder | 1 |

The pages count their own points (`pages.html`). A task is done when it has all of them. For switches and inbox, a wrong change takes a point away.

## Reading the result

The faults of 0.7.0.35 in these tasks were studied and mended in 0.7.0.36, so 0.7.0.36 had an advantage here that it does not have on a website nobody has tried. The gain on this list is an upper limit.

With `DESKPILOT_NAMES=1` in the environment, the log also has the words of the page that the AI got with its picture. Only for these practice pages: never set it for real work, because it writes what is on the screen into the log.

AI models do not do the same thing twice. With two rounds, a difference of one or two tasks says nothing. Look at the log of a run (`<version>-<model>-<task>-<round>.log`) before you conclude anything.
