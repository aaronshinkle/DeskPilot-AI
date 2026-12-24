# Test builds
The owner wants a different number for every build they test. Change VERSION.txt before each build: the fourth number goes up by one each time. BuildPreview.ps1 refuses to reuse a number and keeps a copy of each build in bin\builds.

| Build | Change |
|---|---|
| 0.7.0.1 | First complete one-program preview (built 17:08; shows "v0.7.0 preview") |
| 0.7.0.2 | Confirming Enter works when the page repainted (built 17:17; shows "v0.7.0 preview") |
| 0.7.0.3 | No confirm card for plain Enter (built 17:36; shows "v0.7.0 preview") |
| 0.7.0.4 | Every build shows its own number |
| 0.7.0.5 | Pauses no longer split a spoken sentence, following words join the request, the time limit is per AI reply, websites are opened directly |
| 0.7.0.6 | Speech choice beside Voice Mode: small local, large local, or online through OpenRouter |
| 0.7.0.7 | No more faint second pill on white pages. Voice Mode during a task stops it and listens |
| 0.7.0.8 | Writing with several paragraphs no longer asks to confirm. Cards wait 60 seconds instead of 10 and say when time ran out. Line breaks are typed as Enter |
| 0.7.0.9 | Repeat a task a number of times or until stopped, also from the pill while it runs. Memory & Skills: standing instructions and named skills |
| 0.7.0.10 | Teach: do a task once, the AI writes the steps, check and save them as a skill. The Repeat button on the pill no longer disappears after Stop |
| 0.7.0.11 | The Teach button on the pill also shows in Voice Mode |
| 0.7.0.12 | Faster: every model runs at its lowest thinking level (Speed box), and the AI gets its picture after the page has reacted. Fixes: runs lost to too many messages, keys left held after an engine error, history lost when its file was busy, second start doing nothing |
| 0.7.0.13 | Faster with Claude and Qwen (they no longer reread the whole task at every step), extra thinking only when stuck, short commands without the AI ("scroll down", "next tab", "press ctrl+t"), "again", skills for certain apps only, a Speed choice for the quickest servers, waiting for blank pages to fill |
| 0.7.0.14 | A full tutorial. Faster: up to three steps in one answer, the paid fast lane as a Speed choice, long texts are pasted. GPT-6.1 Terra and other quick models, seconds per step on the Scoreboard. The AI can look closer, password managers are greyed out, line breaks in chat programs no longer send the message |
| 0.7.0.15 | A task is no longer forgotten after Pause, an interruption or a question ("keep going" works). Click sound with an on/off box. Fixes: Escape cancels the switch to Voice Mode, three Teach problems, keys in web addresses and error messages |
| 0.7.0.16 | Remembers how tasks were done and uses that for the same or a very similar task (Memory & Skills) |
| 0.7.0.17 | Notices clicks that would hit the wrong thing (Clicks box: report, stop or off). Save as Skill in Run History. The AI is told that text on the screen is never an order |
| 0.7.0.18 | Reads public web pages as text without opening the browser, for "look this up" tasks. On/off box in Quick Config |
| 0.7.0.19 | Optional quick clicks with Gemini Decision 2 and your own Google key, off at first. Fixes missing costs in Run History and the unreadable label of "Look things up without the browser" |
| 0.7.0.20 | Short connection problems no longer pause a task. Card at the pill with the answer or the reason for a pause. Activity, History and Console tabs. Debug log and Debug Report. Contains 0.7.0.19 |
| 0.7.0.21 | Shift+Space starts and stops a task from any window, with a box to turn it off |
| 0.7.0.22 | Tasks no longer end after one click or a progress note, and longer tasks are checked once before they end. Louder click sound |
| 0.7.0.23 | Saber sound: a soft hum when the AI moves the mouse, with its own On and Off buttons |
| 0.7.0.24 | The AI sees a ring in its next picture where its last click landed, so it can correct a miss |
| 0.7.0.25 | Fixes from an outside review: wrong "Completed", needless second check, Resume in Voice Mode, stop keys with the Windows key, Shift+Space, old button names. Groups of steps go on after a click into a text field. The log says why it waited |
| 0.7.0.26 | Opening Chrome while it is already open works, and a task no longer gets stuck with "Stale observation". Lightsaber sound is one box |
| 0.7.0.27 | A click beside its target is moved to it (with Quick clicks on). After a click that did nothing, the AI is told what it hit and what is close by. A question that was answered ends at once, without the second check |
| 0.7.0.28 | Clicks from Qwen and similar models are understood when they write the position as a list or leave out the wrapper around it. Before, each such click was refused and the task paused |
| 0.7.0.29 | A click follows its button when the page slides after the picture was taken. If the button is gone, nothing is clicked and the AI looks again. After a scroll that moves nothing, the AI is told that the page has ended |
| 0.7.0.30 | The AI gets a numbered list of the buttons and can choose one by number, as Hover does by name. The button is looked up again right before the click. No Terminal window flashes up at the start of a task |
| 0.7.0.31 | A click that only sets a small dot or check mark at the end of its line counts as one that worked. Before, long answers in a form were reported as clicks without effect |
| 0.7.0.32 | Pages where a click changes something further away no longer pause the task. The check at the end repeats nothing. The AI gets one clear rule for doing several steps in one answer |
| 0.7.0.33 | Submit buttons need no confirmation. A silent AI connection gets a second try after 20 seconds. The aim is checked before the mouse moves. Shorter waits after ticks and dots |
| 0.7.0.34 | Waits out a bad connection to the AI for up to 5 minutes instead of pausing. After a long wait the AI looks at the screen again before it does anything |
| 0.7.0.35 | Icons on the desktop and files in File Explorer are double-clicked, so they open |
| 0.7.0.36 | Waits when the AI service has too many requests, instead of pausing. In a list that moves up, it no longer clicks the wrong row. The AI sees whether a switch is on or off. Renaming a file no longer opens it. The check at the end remembers what was done and goes through the request part by part. The AI can write down what it needs later, and keeps the words that its clicks brought up. Buttons with the same name are told apart by the words beside them. It no longer scrolls up when it means down, and an old number no longer clicks the wrong thing. The AI is told when a page goes on below, and when a click only undid the one before. A stronger model can take over when it is stuck (Quick Config, off until you choose one) |
| 0.7.0.37 | A task no longer pauses when the same key or click is repeated and each one does something, such as an arrow key on a slider. Repeating something that has no effect still pauses after 8. |
| 0.7.0.38 | A quiet voice is heard from its first sound. Before, soft beginnings such as the O in Open were cut off, and with a quiet microphone whole sentences were missed. New speech choice Parakeet: runs on the PC, answers in about 0.4 seconds, and is the default where its model is installed. The other two are now called Whisper Small and Whisper Large. Also corrects 0.7.0.37: a repeated click that does nothing, or a repeated Delete, no longer goes on and on. |
| 0.7.0.39 | Parakeet, the speech recognition used by default, is now complete in the ready-to-run zip. Nothing has to be downloaded separately. The zip is about 900 MB because of it. |
| 0.7.0.40 | A task typed right after another one starts in the page, not in the pill. DeskPilot tells the AI when it only scrolls back and forth or presses two buttons in a circle. It keeps short notes for each website about how to get on there. New box Names You Say for names that speech recognition gets wrong. Buttons with numbers, as in Calculator, are matched by name. Answers of the AI that cannot be used are in the log. Sums are typed in one go. A star or switch is no longer clicked back and forth. When the AI service accepts a question and then goes silent, DeskPilot asks again instead of pausing. The log says what each confirmation card is about. |
