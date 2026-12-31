# For who builds it

**The tests with radios need Hamlib, unzipped in this folder.** The program itself gets it with a button (`src/radio/fetched.rs`): one fixed
version, with the sums of the zip file and of what is in it. To try another version, change those. The test of that is
`ARMCHAIR_HAMLIB_ZIP=real cargo test --release --test program hamlib -- --ignored`. Without Hamlib they fail, unless `ARMCHAIR_NO_HAMLIB=1` is set to leave them out.

**Five tests need [recordings that are not here](../test-material/wsjtx-samples/WHERE-FROM.md).** `python tools/samples.py` gets them. Without them those tests fail, unless `ARMCHAIR_NO_SAMPLES=1` is set.
The other tests make their own recordings.

`cargo build --release --locked`, `cargo test`, and `cargo test -p with-shackpatch both_ways` for
the test with ShackPatch (two minutes). `python tools/build.py` makes the program to hand out. `--pictures <folder>`
draws the screens (with `--pictures-size 0.84` as in Compact) and `--measure <WAV file>` measures the speed, both without a window.
`python tools/installer.py` makes the installer from `tools/installer.iss`, the check sums, and the text of the release page. It needs Inno Setup 6.

`python tools/options.py` makes [the list of options](../OPTIONS.md), and `python tools/notices.py` the list of other
people's work. `python tools/graphs.py` makes the graphs of [the page about the decoder](decoder.md). All have `--check`.

**The Dutch texts** are in `src/gui/dutch.txt`, the English line above the Dutch one. `python tools/words.py --check`
and a test that draws every screen in Dutch say which ones are missing. Names of countries, and the window of Windows
for picking a file, stay English. A language is one more such file, and a guide.

**Another mode** comes in at one place, `src/mode.rs` for its times and `src/decoder/mod.rs` for its decoder. A decoder gets
the sound of one period and gives lines of text.

**The slow modes** have their own decoders in `src/decoder/slow`, and their bits are in `src/packing72.rs`. They look for the
known tones, listen in more than one way, and only believe a message that is far more likely than chance. `cargo run
--release --example weak -- JT65A -26 -24` measures how weak a signal may be. **FST4, Q65 and MSK144** are missing for a reason:
their code tables are only published in the source of WSJT-X, under the GPL.

**The decoder of FT8 and FT4** is in `src/decoder/own`. What differs between the two is in `shape.rs` there.
`cargo run --release --example decode -- *.wav` shows what is in recordings, with `--mode=FT4` for FT4, and with
`--ft8lib` what ft8_lib finds. Contests and expeditions: the bits are in
`src/packing.rs`, the rules in `src/contest.rs` and `src/fox.rs`.
The exact place of an FT8 message is where the known tones are strongest, each divided by how loud it is at that moment plus 0.1 of the
average (`find.rs`). From the second round on, the place of every station that was just taken out is tried once more (`mod.rs`). The
expensive repair needs 8 right known tones: with 7 it takes a fifth longer, and that cost a slow PC more than it won.

**The deep decode** (`later.rs`, `deep.rs` and `repeat.rs` there) gets what the ordinary look left of a period. It follows the phase of a signal
through the whole message, and adds up periods of a station that repeats itself. It has a memory and threads of its own, at a low priority, so
the ordinary messages stay the same. It tries 1200 places in the band, the likeliest first, in rounds until nothing new is found, and
looks again where it took a station out. It stops after 8 seconds or when the next period has to be decoded (`LOOKS_FOR` in
`src/engine.rs`). Its messages need a score of 10, the others 6. What only the short list of the ordinary look gives (`choose.rs`) needs 14, and in both 6 more than the next one on the list. In both, `own/exists.rs` takes 14 off for a call sign or a locator that cannot be, and the deep decode 31 more for one at sea.
What is expected from a station that was heard before (`recall` in `own/mod.rs`) needs 10 for the whole message, and also 8 for all but the sender, 10 if it is a call to the user, and in
FT4 7 for both. What comes after both call signs has to fit better than it costs (`besides_the_sender`).
The deep decode has four more guards against wrong messages, and they belong together: in our study the wrong ones came back without the first, the third or the fourth.
Kinds that are seldom sent cost 3 to 14 more (`seldom` in `later.rs`). What only the deeper repair finds (`search_with_check` in `repair.rs`) costs 7 more. In a sum of
periods the same luck counts once (`evidence_together` in `deep.rs`), and the period of now has to show something of the message itself (`SAID_NOW`).
`--deeper` after the `decode` example shows them, and `--limit=0.5`
stops it after half a second. With the same recordings and no limit, every run gives the same, on any number of threads (`in_turn` in `later.rs`).
Another decoder can take its place: provide `LookAgain` in `src/decoder/mod.rs` and name it in `best_again`. It gets the sound, the
ordinary messages and a question that says when to stop, and hands over messages as soon as it has them. What it handed over stays when it
is stopped. The path of the phase is worked out with a few shapes in place of a table of 79 by 79 numbers, which is some three times as
fast. The test `the_short_way_to_the_path_gives_the_same` compares the two.

## Steering from another PC

It is in `src/remote`: `host.rs` is the station and `guest.rs` the remote. The remote shows a second `Engine` that never runs. It is filled with
what the station sends (`picture.rs`), and every click on it becomes an `Act` (`act.rs`) that goes to the station. Which settings a remote can
change is in a list there. A setting that is on no list stays at the station.

**What a remote may change** is decided at the station, for every command again (`may` in `host.rs`):

- What belongs to the station alone is refused, and so is what is more than somebody can type there. The limits of the settings pages
  (`LONGEST_TEXT`, `MOST_MACROS`, `MOST_PLACES`) count for a remote too. A command is at most 128 KB.
- Without the tick for sending, and while sending is on, everything is refused that can change what goes out, or where. So also the list of
  frequencies, because a WSPR beacon that hops takes the next one from it, and the number of the next contact in a contest. A short list in
  `act.rs` (`HARMLESS`) says which settings stay free. The remote does not reset the timer that turns sending off when nobody is there either.

**What stops when it leaves.** The station remembers what a remote began: the CQ or the contact, a text, who comes next, a beacon, the callers
that it put in the line of a Fox. When the remote leaves, in any way, all of that stops, as with Esc. Sending goes off if the remote turned it
on, and always after silence. What somebody at the station began goes on.

**Why UDP, and not TCP.** Over a VPN a packet can get lost or take seconds. TCP then holds up everything behind the lost one, so "stop" would
wait for a piece of the waterfall, and nobody could tell a slow line from a dead one. With UDP every packet stands on its own. Four times a second the remote
sends "I am here", with the time of the station that it saw last, and a stop that is under way is in every one of them, ten times a second. The
station counts the silence from that time, so a line that only works in one direction, or brings only old packets, is silent too. What
has to come over whole (the screen, the log, the waterfall and the commands) goes through pipes of our own (`pipe.rs`), each on its own,
which send a lost piece again. A packet carries at most 1000 bytes of them, so it fits through a VPN.

**On a slow line** the remote measures the way there and back while it gets its key, and both sides wait that long before they send something again.
A key that was just made is kept as long as the first word through it can still be on its way. With 2 seconds in each direction the whole screen is there
after about 13 seconds: three times there and back.

**Finding each other:** on the home network by a broadcast, port 47040. Through a VPN only the typed address is used, and nothing depends on a broadcast. Joining and
locking come from ShackPatch's library, used as it is. The station keeps the name and the id that belong to the exchange that the library found good,
and nothing that others on the network send meanwhile changes that. What can be read without the key is only "who is there" and the answer to that, with the name and the
version of the station.

`tests/remote.rs` has two programs and the line between them, on 127.0.0.1. Each test names the rule of
[the list](radio-control.md#steering-from-another-pc) that it is about.

## A new version

Put the number in `Cargo.toml`, let `cargo build` put it in `Cargo.lock`, write what is new in `docs/new.md`, and commit. Then push a tag with that number, such as
`v0.1.0`. GitHub tests and builds the program and its installer, and makes a **draft** on the Releases page. To see first whether that works, start
the same workflow by hand on the Actions page: then there is no draft. Look at it and publish it yourself: until then
nobody sees it. Hamlib is not on GitHub's PC, so the tests with radios are left out there on purpose (`ARMCHAIR_NO_HAMLIB=1`). Run them here first.

**Publish it as the latest one, and not as a pre-release.** Every program out there finds it within a day. It needs `armchaircopy.exe` and
`SHA256SUMS.txt` with these names, so never take one of them away or change it afterwards.

## How it updates itself

The top of `src/update/mod.rs` tells the steps. It goes the same way for the installed program and for the single file: the program itself is
replaced, and the installer has no part in it. What it protects against and what not is in [SECURITY.md](../SECURITY.md#what-an-update-checks).
`tests/update.rs` has a pretend GitHub, and its programs go the same way as the real one, through `src/start.rs`. Only the window is pretended.

**To try it by hand in a real window** you need two trial builds: `python tools/build.py --trial`, and once more with a higher number in `Cargo.toml`. Run
`python tools/pretend_release.py` with the newer one, and start the older one, in a folder of its own, with `--update-server http://127.0.0.1:8123`.
Only a trial build knows that option (the feature `trial`), says so in Settings, and takes only other trial builds. The published program fetches
from the releases of this project and nowhere else, and `tools/installer.py` and a test refuse one that does not.

## Speed

Measured on a fast PC (Ryzen 7 9800X3D) without opening the window, so without the graphics card. No other
program was measured.

| | |
|---|---|
| Start of the program to its first screen | 0.04 s |
| Decoding one busy period | 0.2 s |
| The deep decode of such a period | 0.6 to 1.3 s more, on six threads |
| Messages on the screen | 0.5 s *before* the period ends |
| Processor, waiting / listening and decoding | 0.2 % / 5 % of one core |
| Making one screen, normally / while decoding | 0.6 ms / 0.9 ms, at most 8 ms |

**How often the screen is drawn.** Five times a second when nothing comes in, ten times with sound. A PC without a graphics
card draws with its processor, and there one screen can take 0.1 s of it. The program notices that and goes slower: once a
second when nothing comes in, in step with the clock, and with sound never more than a quarter of one core. On other PCs
nothing changes. With `--measure <WAV file> --drawing-costs 115`, which acts as such a PC:

| | Before | Now |
|---|---|---|
| Waiting, no sound | 58 % of one core | 15 % |
| Listening and decoding | 98 % | 37 % |

## Where things come from

The code is our own. It was written from the articles, and after reading the source of WSJT-X, without taking over its code.
A program that wants to understand the others has to use the same numbers and the same lists. We first read many of these in that source, such
as the sections, the states and the frequencies. Later we looked up where each thing was published, and compared. The table names that publication.
What we found nowhere else is [below the table](#only-in-the-source-of-wsjt-x). Most of the articles are on [the website of the makers](https://wsjt.sourceforge.io/refs.html).

| What | Where it is published |
|---|---|
| The messages of FT8 and FT4 | Franke, Somerville and Taylor, "The FT4 and FT8 Communication Protocols", QEX, July 2020, and the files that they published with it |
| The two code tables of FT8 and FT4, `own/tables.rs` | those files. They come with ft8_lib |
| The names A1, A2 and A4 in `own/texts.rs`, for the characters of a call sign | `std_call_to_c28.f90`, one of those files |
| Listening to blocks of 1, 2 and 3 tones in FT8, and of 1, 2 and 4 in FT4 | the same article |
| The sections of Field Day, `packing.rs` | the names: the list of the ARRL. The order: `arrl_rac_sections.txt`, one of those files. 81 of our 86 are the same there |
| The states and provinces of FT Roundup | `states_provinces.txt`, one of those files: the first 65 of our 72 |
| The messages of JT65, JT9 and JT4, `packing72.rs` | what fits in one, and in how many bits: Taylor, "The JT65 Communications Protocol", QEX, September 2005. How a call sign and a locator become a number: Andy Talbot, G4JNT, "The WSPR Coding Process", and for a text his "The JT4 Coding Process". CQ with two letters, sent as a call sign with E9: the user guide of the makers |
| The prefixes of JT65 | the list at the end of the article of 2005: 336 of our 339, in the same order |
| The error correction of JT65 | the same article, and Franke and Taylor, QEX 2016, for the idea of how to read it |
| WSPR | Andy Talbot, G4JNT, "The WSPR Coding Process", 2009. The number for a long call sign is made with `lookup3.c` by Bob Jenkins, 2006, which is free for any use |
| JT4, and the known tones of JT9 | Andy Talbot, G4JNT, "The JT4 Coding Process" and "The JT9 Coding Process" |
| The usual frequencies of FT8, JT65, JT9 and WSPR from 160 to 6 m, `places.rs` | Taylor, Franke and Somerville, "Work the World with WSJT-X, Part 1", QST, October 2017, table 1. All 40 are the same |
| Other frequencies there, in MHz | FT4 on 30, 17, 15, 12, 10, 6 and 2 m: "The FT4 Protocol for Digital Contesting", 2019. FT4 on 3.575, or 3.568 in Region 3: K1JT to the list of the developers, 29 April 2019. FT8 on 70.154: the release notes of the makers, 2022. FT8 on 50.323: the UK Six Metre Group. JT65 on 144.120: the article of 2005. JT65 on 432.065 and 1296.065: K1JT, "Recommended Procedures for Random Digital EME". JT4 on those two is our own choice: where JT65 is used for the same |
| Frequencies there that amateur radio bodies name too, in MHz | FT8 on 5.357: Radio Amateurs of Canada (RAC), on its page about 60 m. FT8 on 144.174: the band plans of RAC, the WIA (Australia) and NZART (New Zealand). FT4 on 7.0475 and 14.080: the WIA. JT65 on 50.276, and WSPR on 0.136 and 0.4742: IARU Region 3 and the WIA. WSPR on 144.489: IARU Region 3, RAC, the WIA and NZART. WSPR on 432.300: only NZART, which does not say if that is the dial or the signal. WSPR on 70.091: IARU Region 1 and the RSGB printed it for WSPR beacons, as the frequency of the signal, and the handbook of today no longer has it. Our 70.091 is the dial, so the signal is 1.5 kHz higher. Most of these bodies are in Regions 2 and 3: the VHF handbook of Region 1 names none of these modes now. Who was first, we do not know |
| Fox and Hound: how the turns go, `fox.rs` | K1JT, "FT8 DXpedition Mode User Guide", 2018. How often a CQ goes out in between is our own choice |
| The code that proves who a Fox is | how it is made: RFC 6238 |
| Expected messages from stations that were heard before, `own/memory.rs` | the idea is in the user guide of the makers, as "a7". The code and the way of judging are our own |
| The second way of repairing, `own/repair.rs` | the method: Fossorier and Lin, IEEE Transactions on Information Theory 41(5), 1995 |
| The check sum as a part of that repair, `own/repair.rs` | the idea: Zhou and Lentmaier, "Improving short-length LDPC codes with a CRC and iterative ordered statistic decoding", 2019 |
| The short list, `own/choose.rs` | a list from rough numbers, and a choice that needs no phase: Xhemrishi, Coşkun, Liva, Östman and Durisi, "List decoding of short codes for communication over unknown fading channels", 2019. Weighing the best against the others: Forney, 1968, as Sauter, Matuz and Liva describe it in "Error detection strategies for CRC-concatenated polar codes under successive cancellation list decoding", 2023 |
| The deep decode | our own study of how weak an FT8 signal can be. The way to follow the phase is known as expectation propagation (Minka, 2001) |
| The quick tanh in `own/repair.rs` | the longer formula that stands in `fast_tanh` of ft8_lib as a comment. ft8_lib itself uses a shorter one |
| Which locator squares have land, and how far each country goes, `own/exists.rs` | worked out by `tools/land.py` from the maps of [Natural Earth](https://www.naturalearthdata.com), which are in the public domain, and from the middle of each country in cty.dat |
| The file with the log | [ADIF](https://adif.org) |
| The file with the Contacts list, `history.rs` | [SQLite](https://sqlite.org), built into the program |

### Only in the source of WSJT-X

For these we found no other source. Some also stand in other programs or in lists on the internet, but those took them from there, or do not say
where they have them from. We learned them by reading [that source](https://github.com/WSJTX/wsjtx) (GPL 3). The names of its files are behind them.

**Lists, numbers and formats:**

| | |
|---|---|
| Frequencies, in MHz | JT65 on 70.102. JT9 on 0.136, 0.4742 and 70.104. WSPR on 1296.500. Also the marks for one part of the world only: the band plans mostly agree with those, but the marks are from this list (`FrequencyList.cpp`) |
| Sections of Field Day | the numbers of PE and NB, and that GH, NS and TER came in the place of GTA, MAR and NT (`packjt77.f90`) |
| States and provinces | the numbers of DR, FR, GD, GR, OV, ZH and ZL, and X01 to X99 (`packjt77.f90`) |
| Prefixes and suffixes of JT65 | HK0 in the place of HK0A, KC4, E5, and the suffix /A (`pfx.f90`) |
| The messages of JT65, JT9 and JT4 | the numbers that stand for CQ, QRZ, DE, the reports, RRR and 73, and for a long call sign. CQ DX as CQ9DX (`packjt.f90`) |
| Call signs that begin with 3DA0 or 3X | the shorter way to write them in JT65, JT9 and JT4 (`packjt.f90`). In FT8 and FT4 they go out as a whole call sign, and the shorter way is only read |
| Reports of -31 to -50 in FT8 and FT4 | written as +70 to +51 (`packjt77.f90`) |
| A long call sign in WSPR | where its bits go, and that its number starts from 146 and keeps 15 bits (`wsprd_utils.c` and `nhash.c`) |
| The report in a contest | the strength in dB and 36, divided by 6, between 2 and 9 (`mainwindow.cpp`). FT8 does not ask for it |
| The code of a Fox | how it travels, and where it is checked (`otpgenerator.cpp` and `FoxVerifier.cpp`) |
| Talking to other programs | all of it. This is known as the WSJT-X UDP protocol, and `NetworkMessage.hpp` is its only description |
| Sending to WSPRnet | all of it (`wsprnet.cpp`) |
| Two kinds of file | a line of `ALL.TXT`, and the list of frequencies `.qrg.json` |

**Choices in the decoder.** The modes do not ask for these, but they work well. The first ones are for FT8 and FT4:

| | |
|---|---|
| Rounds of the error correction | at most 30 (`decode174_91.f90`). It also stops after 5 without getting better. There is such a rule there too, but only from round 10 on and while more than 15 checks are wrong. Ours has no such conditions |
| The second way of repairing | starts from the sums of the first 3 rounds, and turns over one or two of the surest bits (order 2) |
| Looking for signals | 4 steps in time for each symbol, 2 in frequency for each tone |
| How good a place is, `find.rs` | the known tone against the other six, and the largest of "all groups" and "all but the first" (`sync8.f90`). Of the whole decoder this is the nearest to that source: the same quantity, in different code. "All but the last" and "one alone" are our own |
| The exact time | FT4: a whole group of known tones added up in phase. FT8: each tone by itself |
| Too few known tones right: do not go on | the idea (`ft8b.f90`). The limits are our own |
| What counts as noise there | the value that 40 % of the places stay under (`sync8.f90`) |
| Cutting out one signal of FT8 | from 192000 points to 3200, from 1.5 tones below to 8.5 above, with soft edges of 100 (`ft8_downsample.f90`) |
| Samples of a tone after that | 32, in FT4 too |
| The slow modes, `slow/find.rs` | also 4 steps in time for each symbol, 2 in frequency for each tone, and as noise the value that 40 % stay under |

## Licences

Used directly: ft8_lib for making the tones (MIT), shackpatch (MIT), eframe/egui (MIT or Apache 2.0), cpal
(Apache 2.0), rustfft (MIT or Apache 2.0), the list of countries by AD1C (MIT), and the letters Barlow (OFL 1.1). [All others](../THIRD-PARTY-NOTICES.md); none
asks more than to be named, except audio_thread_priority (MPL 2.0), which is unchanged. Hamlib is not part of the
program: its rigctld (GPL) runs as a program of its own. Some tests use recordings
under the GPL 3. Those are not in this repository.
