# What is new

## Version 0.4.1

Version 0.4.0 was never published, so what was made for it is here too.

**It reads more very weak messages**, with the deep decode. That is an experiment in FT8 that you turn on in Settings, Listening.

| Recordings | Before | Now |
|---|---|---|
| 38 busy periods | 1370 | **1396** |
| 41 of live 40 m | 2441 | **2481** |
| 30 of live 20 m | 1570 | **1636** |
| 53 of quiet 30 m | 130 | **132** |
| 45 others that were kept apart | 1235 | **1252** |

- **How:** it mends messages with more damage, and it adds up the two call signs of a conversation over several periods.
- **Wrong messages:** in 316 periods played backwards, where every message is wrong, 3 before and none now. None in a test does not mean never.
- **What it costs:** 0.3 to 0.6 second more for a period became 0.6 to 1 second, on a fast PC. On one core of it, one full period went from 2.2 to 3.1 seconds.
- **Not solved:** now and then an old message is shown as new.
- **Not tried:** a slow PC, live sound for certain, and a radio.
- Without the deep decode you see the same messages as before.

**The program opens with all messages.** In Settings, Look you can choose another list. The keys up and down now choose a message there too.

**Also new, first made for 0.4.0:**

1. **A sound when somebody calls you**, if you turn it on. It never goes to the device that you chose for sending.
2. **The list holds still** while you move the mouse over it, so that you click the station that you meant.
3. **Stop after this contact:** one click on the main screen.
4. **A question first** when a CQ is for others, such as CQ DX or CQ NA. You can answer anyway, or turn the question off.
5. **Whether you worked a station before**, with a button for its page in your browser.
6. **Who hears me:** a button that opens the map of PSK Reporter in your browser.
7. **A strange call sign or locator is doubted.** If it cannot exist, it takes more to believe the message.

These were tried in tests and never by hand on a real station. [What was tried, and what was not](tested.md).
