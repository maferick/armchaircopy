# What is new

## Version 0.5.0

1. **An installer.** `armchaircopy-setup.exe` puts the program in the Start menu, and needs no administrator. Windows can remove it again, and
   your log stays unless you say otherwise. The single file `armchaircopy.exe` is still there for who does not want to install.
2. **The program can update itself.** It looks once a day on GitHub whether there is a newer version, and says so at the top. Only when you click **Update** it
   fetches it, checks it and starts it. Never during a contact, and never while sending is on. In Settings, This program you can turn the looking off.
3. **The program has an icon** in the Start menu and in its folder.

**Do you have version 0.4.1 or older?** That one cannot update itself. Close it, get the new one by hand once, and choose the folder
where the old one is. Then your settings and your log stay.

**How safe is an update?** It catches a broken or changed download. It does not help when somebody gets into the GitHub account of this project.
[More about that](../SECURITY.md#what-an-update-checks).

**Not tried:** an update from the real GitHub, because that needs two published versions. It was tried with a pretend one inside
the PC, in tests and in a real window. So was the way back when a new version does not start. The installer was tried on Windows 11. The decoder did not change.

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
