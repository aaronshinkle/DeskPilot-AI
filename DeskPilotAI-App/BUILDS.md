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
