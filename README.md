# Armchair Copy

A program for FT8, FT4, JT65, JT9, JT4 and WSPR on Windows, made for PA0BWL. It shows who is calling, keeps a contact going
by itself, and writes it in the log. The sound of the radio comes straight from [ShackPatch](https://github.com/maferick/shackpatch), so no
virtual cable is needed. *(Hams call a signal "armchair copy" when it is so clear that you can lean back and listen.)*

This is a young program. So far it has only listened, to live FT8 that ShackPatch brought in. It has not been connected to a real
radio yet, and nobody has made a contact with it on the air. [Where it stands](#where-it-stands) says more.

![The main screen: every message, and one button to answer](screenshots/main.png)

The stations in the pictures are made up, and so is the locator, which is why the distances are odd. More:
[first start](screenshots/first-start.png), [in contact](screenshots/contact-sending-on.png),
[only who is calling](screenshots/calling-now.png), [clock warning](screenshots/clock-warning.png), [the log](screenshots/log.png),
[JT65](screenshots/jt65.png), [WSPR](screenshots/wspr.png),
[searching the settings](screenshots/settings-search.png), [the radio](screenshots/settings-radio.png), and
[everything else](screenshots).

It speaks English and [Dutch](screenshots/main-dutch.png). The [guide](docs/guide.md) ([in het Nederlands](docs/gids.md)) is also in its menu. [What is new](docs/new.md) in this version.

## Install

1. Go to the [Releases page](https://github.com/maferick/armchaircopy/releases) and download **`armchaircopy-setup.exe`**.
2. Double-click it. Windows may say **"Windows protected your PC"**, because we did not buy a signature. Click **More info**, and
   then **Run anyway**.
3. Click through the questions. It needs no administrator, and installs only for you. The program is then in the Start menu.

**Would you rather not install anything?** Download `armchaircopy.exe`. That one file is the whole program. Put it in a folder of its own, for
example in your Documents, and double-click it there. Windows may give the same warning.

**A newer version:** the program looks once a day on GitHub, and says so at the top. [One click on Update](screenshots/new-version.png)
fetches it, checks it and starts it. It never does that by itself, nor during a contact. You can turn the looking off in Settings, This
program. Version 0.4.1 and older cannot do this: get the new one by hand once, and put it in the same folder.

**To remove it:** Windows Settings, Apps. It asks first whether your settings and your log may go too, and keeps them if you say No. Do you have the
single file? Then delete its folder, but save `armchaircopy-log.adi` first: that is your log.

You need Windows 11. Windows 10 should work too, but we have not run it there. The settings and the log are in the folder of the program.

## Start

1. Fill in your call sign and your locator, and choose where the sound comes from. For ShackPatch: click **Add a PC** there, type its
   code here, and draw a cord there from the radio to this program.
2. No radio at hand? The menu has an example of a busy band; it comes from the internet when you click it.
3. Click a station in the list, then **Answer**. Nothing goes out before you turn sending on.

**To transmit through ShackPatch**, choose that in Settings. Then draw a cord in ShackPatch from "FT8 to send" to the
transmitter, and arm it there. This program cannot arm it. **To let it set the frequency** of a radio on this PC, it
needs Hamlib, a free library. Is that missing or damaged? Then the first start and Settings, Radio have
[a button](screenshots/settings-hamlib.png) that gets it and checks it. [More about the radio](docs/radio-control.md).

## Coming from another FT8 program?

**247 of the 308 options of WSJT-X 2.7 are in.** What its version 3 added was not counted. [The whole list](OPTIONS.md) says where each one is. The
daily ones are on the main screen; the others are in Settings, with a field that also knows the words used there, such as
"watchdog". Nearly all the keys from there work here too.

- **Your log:** take it over from the menu at the top right. The old file stays as it is.
- **GridTracker, JTAlert and Log4OM** should find this program without a change. We have not had them next to it yet, so tell us if one does not.
- **PSK Reporter** is off until you turn it on.
- **Two radios:** a second copy of the program gets its own settings and shares the log.

**Contests and expeditions** are in: [a contest with its score](screenshots/contest.png),
[calling an expedition](screenshots/expedition-call.png) (Hound) and [being one](screenshots/expedition-be.png) (Fox).
**But not SuperFox**, which many expeditions use now: you would see nothing of them. Keep your other program for those.

**The slow modes** are behind [one button](screenshots/slow-modes.png): [JT65](screenshots/jt65.png), JT9 and JT4, in all their widths, and
[WSPR](screenshots/wspr.png) with its reports, power and band hopping.

**Not here:** FST4, FST4W, Q65, MSK144, the fast kinds of JT9, and everything that follows the moon (Echo, Doppler). For those you
still need your other program too.

## What it is like to use

- **One screen with only what a contact needs**, and [one large button](screenshots/main.png) for what to do now.
- **It opens with [every message](screenshots/main.png)**, with colours for a CQ, for you, and for what is new. [Another list](screenshots/calling-now.png) has only those
  you can answer. You choose which one it opens with.
- **FT8 and FT4 have a button.** The slow modes [share one](screenshots/jt65.png), and WSPR has [a screen of its own](screenshots/wspr.png).
- **Sending stays on** until you turn it off, or are away for ten minutes. [A red block](screenshots/contact-sending-on.png) shows it on every screen.
- **A contact is in [the log](screenshots/log.png) by itself**, and the screen says so. A form first is a setting.
- **A sound when somebody calls you**, if you [turn it on](screenshots/settings-bell.png). It never goes to the device that you chose for sending.
- **It checks the clock**, [warns](screenshots/clock-warning.png), and does not send when it is wrong.
- **Two questions at the first start**, and one that can wait. Later there is [a search](screenshots/settings-search.png) over all settings.
- **You see the messages before you have to answer.** As an experiment that you can turn on, it looks a second time for very weak FT8 messages. Those get [a small clock](screenshots/deep-messages.png).
- **Another program can choose a station or stop sending**, but [never turn sending on](screenshots/settings-programs.png).

Keys: up and down choose, **Enter** answers, **C** calls CQ, **Esc** stops at once, **S** is the switch for sending.
Only an idea so far: larger steps for the waterfall.

## Where it stands

Armchair Copy is new, and most of what it can do has only run on our own desk.

Reading messages is the part we trust most. We measured it on hundreds of recordings of busy and quiet bands, and it read live FT8
from a web receiver, brought in by ShackPatch from another PC. The numbers and graphs are on [the page about the decoder](docs/decoder.md).

Sending is the part to be careful with. Copies of the program made whole contacts with each other, and the radio control was run
against simulated Icom, Yaesu, Kenwood and Elecraft radios. But no real radio has been connected, and nothing has gone out on the
air. Sending is off until you turn it on. Keep an eye on your radio the first time you do.

The installer and the update were run on a PC with Windows 11. The update used a stand-in for GitHub, because 0.5.0 is the first
version that can update. If a new version does not start on your PC, the old one comes back by itself.

Still on our list: a first contact on the air, Windows 10, a slow PC with the deep decode on, and GridTracker, JTAlert, Log4OM,
PSK Reporter and WSPRnet next to it. The [test notes](docs/tested.md) have all the details.

## Licence

The program is under the [MIT licence](LICENSE). It is written from the published descriptions of these modes and after
reading WSJT-X, without its code. A few lists that every such program needs are the same.
Did you find a weakness in it? [How to tell it](SECURITY.md).
[Whose work is in it](THIRD-PARTY-NOTICES.md), and [where things come from, speed and building](docs/for-builders.md).
