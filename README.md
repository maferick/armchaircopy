# Armchair Copy

A program for FT8, FT4, JT65, JT9, JT4 and WSPR on Windows, made for PA0BWL. It shows who is calling, keeps a contact going by itself, and
writes it in the log. The sound of the radio comes straight from [ShackPatch](https://github.com/maferick/shackpatch), so no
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

## Start

1. Put `armchaircopy.exe` in a folder of its own and open it. The settings and the log come next to it.
2. Fill in your locator, and choose where the sound comes from. For ShackPatch: click **Add a PC** there, type its
   code here, and draw a cord there from the radio to this program.
3. No radio at hand? The menu has an example of a busy band; it comes from the internet when you click it.
4. Click a station in the list, then **Answer**. Nothing goes out before you turn sending on.

**To transmit through ShackPatch**, choose that in Settings. Then draw a cord in ShackPatch from "FT8 to send" to the
transmitter, and arm it there. This program cannot arm it. **To let it set the frequency** of a radio on this PC,
unzip [Hamlib](https://github.com/Hamlib/Hamlib/releases) next to the program. [More about the radio](docs/radio-control.md).

## Coming from WSJT-X?

**245 of the 307 options are in.** [The whole list](OPTIONS.md) says where each one is. The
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
| 135 controls on eight settings pages, without a search | Two questions at the first start, and later a search over all pages | [picture](screenshots/settings-search.png) |
| With one setting on, a click in another program can start sending | Another program can choose a station or stop sending, but never turn sending on | [picture](screenshots/settings-programs.png) |

Keys: up and down choose, **Enter** answers, **C** calls CQ, **Esc** stops at once, **S** is the switch for sending.
Only ideas so far: a sound when somebody calls you, larger steps for the waterfall.

## What is proven, and what is not

| | |
|---|---|
| **Proven inside one PC**, with ShackPatch's own code (0.6.2) on the other side | Joining with a code, encryption, and a recording that comes in as a line: every message that the decoder finds in the file. Our own message comes out at ShackPatch's transmitter: silent while that is safe, readable when armed, silent at once when stopped. In that test the recording and the output are pretend sound devices. |
| **Proven with Hamlib's pretend radio** | Setting and following the frequency, transmitting only during a message, and moving the radio for a clean signal (split). If the program crashes, a guard makes the radio receive again (within 0.05 s in the test). Nothing transmits longer than a message in that mode takes, and one second. In WSPR the radio changed band in every period. |
| **Proven with pretend programs** on the same PC | The network messages of WSJT-X, written from its description. A click in another program picks a station and leaves sending off. Reports for PSK Reporter: none from a recording, none of sound from before a change of band, and none before you turn it on. The same for WSPRnet, with a pretend website. |
| **Measured with recordings** | Every mode has a decoder of its own. FT8, in 38 periods of a busy band, one after the other: 1234 messages. WSJT-X 3.0.2 found 1093 in our trial, and 1181 in its newer way of decoding. FT4, in 240 periods of a contest night: 2118, and WSJT-X 1529. WSJT-X is still a little better at one very weak, steady signal in FT4. The slow modes, with steady made-up signals in noise: JT65A reads 95 of 100 messages at -25 dB, JT4A 95 at -26, JT9A 97 at -26 and WSPR 85 at -31. That is as weak as the guide of WSJT-X says for its own, or weaker. A real signal fades, and then it is less. Never with a radio, or on a slow PC. |
| **Proven between copies of this program** | Whole contacts in each kind of contest, and an expedition with three callers until everybody is in every log. Whole contacts in JT65, JT9 and JT4 too, also when a message is lost. The messages come back from sound as they went in, also five at once, and in all widths of the slow modes. Never against WSJT-X itself. |
| **Not tried** | The real GridTracker, JTAlert, Log4OM, PSK Reporter and WSPRnet. Contacts by the moon. The window on a real screen; keys, clicks and typing were only tried without one. The windows of Windows for opening and saving files. Starting a second copy with its button. Two PCs with a network between them. Any real sound device, radio, serial port or interface. |

ShackPatch itself was **not changed**: its network code can be used as a library as it is. This program counts there
as one PC, and a station has room for six.

## Licence

The program is under the [MIT licence](LICENSE). It is written from the published descriptions of these modes, and has no
code of WSJT-X. [Whose work is in it](THIRD-PARTY-NOTICES.md),
and [speed, building and licences](docs/for-builders.md).
