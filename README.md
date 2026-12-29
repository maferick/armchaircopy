# Armchair Copy

A program for FT8, FT4, JT65, JT9, JT4 and WSPR on Windows, made for PA0BWL. It shows who is calling, keeps a contact going
by itself, and writes it in the log. The sound of the radio comes straight from [ShackPatch](https://github.com/maferick/shackpatch), so no
virtual cable is needed. *(Hams call a signal "armchair copy" when it is so clear that you can lean back and listen.)*

**It has never been used on the air.** Everything that transmits was only tried with a pretend radio.

![The main screen: who is calling, and one button to answer](screenshots/main.png)

All pictures are made with pretend stations and a made-up locator, so the distances are odd. More:
[first start](screenshots/first-start.png), [in contact](screenshots/contact-sending-on.png),
[all messages](screenshots/all-messages.png), [clock warning](screenshots/clock-warning.png), [the log](screenshots/log.png),
[JT65](screenshots/jt65.png), [WSPR](screenshots/wspr.png),
[searching the settings](screenshots/settings-search.png), [the radio](screenshots/settings-radio.png), and
[everything else](screenshots).

It speaks English and [Dutch](screenshots/main-dutch.png). The [guide](docs/guide.md) ([in het Nederlands](docs/gids.md)) is also in its menu.

## Install

1. Go to the [Releases page](https://github.com/maferick/armchaircopy/releases) and download `armchaircopy.exe`. That one file is the
   whole program. *(Nothing there yet? Then the first version is not out.)*
2. Make a folder for it, for example `Armchair Copy` in your Documents, and put the file in there.
3. Double-click it. The first time, Windows may say **"Windows protected your PC"**. That is because we did not buy a signature.
   Click **More info**, and then **Run anyway**.

You need Windows 11, or 10 (not tried). The settings and the log come in the same folder. **To remove the program**, delete that folder. Save
`armchaircopy-log.adi` first: that is your log.

## Start

1. Fill in your call sign and your locator, and choose where the sound comes from. For ShackPatch: click **Add a PC** there, type its
   code here, and draw a cord there from the radio to this program.
2. No radio at hand? The menu has an example of a busy band; it comes from the internet when you click it.
3. Click a station in the list, then **Answer**. Nothing goes out before you turn sending on.

**To transmit through ShackPatch**, choose that in Settings. Then draw a cord in ShackPatch from "FT8 to send" to the
transmitter, and arm it there. This program cannot arm it. **To let it set the frequency** of a radio on this PC, it
needs Hamlib, a free library. Is that missing or damaged? Then the first start and Settings, Radio have
[a button](screenshots/settings-hamlib.png) that gets it and checks it. [More about the radio](docs/radio-control.md).

## Coming from WSJT-X?

**246 of the 307 options are in.** [The whole list](OPTIONS.md) says where each one is. The
daily ones are on the main screen; the others are in Settings, with a field that also knows the words of WSJT-X, such as
"watchdog". Nearly all its keys work here too.

- **Your log:** take it over from the menu at the top right. The old file stays as it is.
- **GridTracker, JTAlert and Log4OM** should find this program without a change. That was only tried with a pretend one.
- **PSK Reporter** is off until you turn it on.
- **Two radios:** a second copy of the program gets its own settings and shares the log.

**Contests and expeditions** are in: [a contest with its score](screenshots/contest.png),
[calling an expedition](screenshots/expedition-call.png) (Hound) and [being one](screenshots/expedition-be.png) (Fox).
**But not SuperFox**, which many expeditions use now: you would see nothing of them. Keep WSJT-X for those.

**The slow modes** are behind [one button](screenshots/slow-modes.png): [JT65](screenshots/jt65.png), JT9 and JT4, in all their widths, and
[WSPR](screenshots/wspr.png) with its reports, power and band hopping.

**Not here:** FST4, FST4W, Q65, MSK144, the fast kinds of JT9, and everything that follows the moon (Echo, Doppler). For those you
still need WSJT-X too.

## What we do differently, and why

| WSJT-X (from its own guide and window files) | Here | |
|---|---|---|
| The main window has parts for all its modes: 97 buttons, boxes and displays in its file | Only what a contact needs, and one large button for what to do now | [picture](screenshots/main.png) |
| The main window lists all messages. *Active Stations* is a window of its own | It starts with a list of only those you can answer: country, distance, strength, and what is new | [picture](screenshots/main.png) |
| Eleven modes, each with its own fields on the main window | FT8 and FT4 have a button. The slow modes share one, and WSPR has [a screen of its own](screenshots/wspr.png) | [picture](screenshots/jt65.png) |
| *Enable Tx* goes off after each contact | Sending stays on until you turn it off, or are away for ten minutes. A red block shows it on every screen | [picture](screenshots/contact-sending-on.png) |
| You confirm each contact for the log in a window | It is in the log by itself, and the screen says so. A form first is a setting | [picture](screenshots/log.png) |
| Setting the clock right is on your checklist | It checks the clock, warns, and does not send when it is wrong | [picture](screenshots/clock-warning.png) |
| 135 controls on eight settings pages, without a search | Two questions at the first start and one that can wait, and later a search over all pages | [picture](screenshots/settings-search.png) |
| Each period is decoded before the answer has to go out | The same, and as an experiment that you can turn on, a second look for very weak FT8 messages. They get a small clock | [picture](screenshots/deep-messages.png) |
| With one setting on, a click in another program can start sending | Another program can choose a station or stop sending, but never turn sending on | [picture](screenshots/settings-programs.png) |

Keys: up and down choose, **Enter** answers, **C** calls CQ, **Esc** stops at once, **S** is the switch for sending.
Only ideas so far: a sound when somebody calls you, larger steps for the waterfall.

## The decoder

![Messages read in the same 38 busy periods: WSJT-X 3.0.2 normal 1093, its newer mode 1188, Armchair Copy 0.1.0 1234, 0.3 1302, 0.3 with the deep decode 1370](docs/graph-messages.svg)

This is our own count, on our own recordings of one busy band, and not on the air. [How it works](docs/decoder.md) tells how a message is read, what helped, and what did not.
It also says where WSJT-X is better.

## What was tried, and what was not

- **Tried:** the window, on a test PC with Windows 11 over a remote desktop: opening, clicking, typing and the example. Reading messages, with
  recordings. The deep decode (an experiment, off by default) too, on one fast PC. Whole contacts between copies of this program. The
  radio, with pretend radios.
- **Not tried:** anything on the air. The deep decode with live sound or on a slow PC. A real radio, sound device or graphics card. ShackPatch on another PC. The real GridTracker,
  JTAlert, Log4OM, PSK Reporter and WSPRnet.

In our recordings it reads more FT8 and FT4 messages than WSJT-X does. [All tests, with the numbers](docs/tested.md).

## Licence

The program is under the [MIT licence](LICENSE). It is written from the published descriptions of these modes and after
reading WSJT-X, without its code. A few lists that every such program needs are the same.
[Whose work is in it](THIRD-PARTY-NOTICES.md), and [where things come from, speed and building](docs/for-builders.md).
