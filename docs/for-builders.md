# For who builds it

**The tests with radios need Hamlib, unzipped in this folder.** The program itself gets it with a button (`src/radio/fetched.rs`): one fixed
version, with the sums of the zip file and of what is in it. To try another version, change those. The test of that is
`ARMCHAIR_HAMLIB_ZIP=real cargo test --release --test program hamlib -- --ignored`. Without Hamlib they fail, unless `ARMCHAIR_NO_HAMLIB=1` is set to leave them out.

**Five tests need [recordings that are not here](../test-material/wsjtx-samples/WHERE-FROM.md).** `python tools/samples.py` gets them. Without them those tests fail, unless `ARMCHAIR_NO_SAMPLES=1` is set.
The other tests make their own recordings.

`cargo build --release --locked`, `cargo test`, and `cargo test -p with-shackpatch both_ways` for
the test with ShackPatch (two minutes). `python tools/build.py` makes the program to hand out. `--pictures <folder>`
draws the screens and `--measure <WAV file>` measures the speed, both without a window.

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
`src/engine.rs`). Its messages need a score of 10, the others 6. `--deeper` after the `decode` example shows them, and `--limit=0.5`
stops it after half a second. With the same recordings and no limit, every run gives the same, on any number of threads (`in_turn` in `later.rs`).
Another decoder can take its place: provide `LookAgain` in `src/decoder/mod.rs` and name it in `best_again`. It gets the sound, the
ordinary messages and a question that says when to stop, and hands over messages as soon as it has them. What it handed over stays when it
is stopped. The path of the phase is worked out with a few shapes in place of a table of 79 by 79 numbers, which is some three times as
fast. The test `the_short_way_to_the_path_gives_the_same` compares the two.

## A new version

Put the number in `Cargo.toml`, let `cargo build` put it in `Cargo.lock`, and commit. Then push a tag with that number, such as
`v0.1.0`. GitHub tests and builds the program and makes a **draft** on the Releases page. Look at it and publish it yourself: until then
nobody sees it. Hamlib is not on GitHub's PC, so the tests with radios are left out there on purpose (`ARMCHAIR_NO_HAMLIB=1`). Run them here first.

## Speed

Measured on a fast PC (Ryzen 7 9800X3D) without opening the window, so without the graphics card. No other
program was measured.

| | |
|---|---|
| Start of the program to its first screen | 0.04 s |
| Decoding one busy period | 0.2 s, on six threads |
| The deep decode of such a period | 0.3 to 0.5 s more, on six threads |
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
A program that wants to understand the others has to use the same numbers and the same lists. Those are here. The files with
names that end in `.f90`, `.cpp`, `.hpp` or `.c` are all from that source:

| What | Where it is from |
|---|---|
| The messages of FT8 and FT4 | the article in QEX (Franke, Somerville and Taylor, 2020), and `packjt77.f90` |
| The two code tables of FT8 and FT4, `own/tables.rs` | files that the makers published with that article. They come with ft8_lib |
| The sections of Field Day and the states of FT Roundup, `packing.rs` | the lists `csec` and `cmult` in `packjt77.f90` |
| The messages of JT65, JT9 and JT4, `packing72.rs` | the article about JT65 (Taylor, QEX 2005). What came later: `packjt.f90` |
| The prefixes of JT65 | the list in that article. HK0, KC4 and E5: `pfx.f90` |
| The error correction of JT65 | the same article, and Franke and Taylor, QEX 2016, for the idea of how to read it |
| WSPR and JT4 | the descriptions by Andy Talbot, G4JNT. Long call signs in WSPR: `wsprd_utils.c` and `nhash.c` |
| The known tones of JT9 | the user guide of that program |
| The usual frequencies, `places.rs` | `FrequencyList.cpp` |
| Talking to other programs, and to WSPRnet | `NetworkMessage.hpp` and `wsprnet.cpp` |
| Expeditions: how the turns go, and the code that proves who it is | the guides, and `foxgen.f90`, `otpgenerator.cpp` and `FoxVerifier.cpp` |
| Expected messages from stations that were heard before, `own/memory.rs` | the idea is from `ft8_a7.f90`. The code and the way of judging are our own |
| The report in a contest, `contest.rs` | the strength in dB and 36, divided by 6, between 2 and 9: as in `mainwindow.cpp`. FT8 does not ask for it |
| The deep decode | our own study of how weak an FT8 signal can be. The way to follow the phase is known as expectation propagation (Minka, 2001). Nothing of it is from that source |
| The quick tanh in `own/repair.rs` | the longer formula that stands in `fast_tanh` of ft8_lib as a comment. ft8_lib itself uses a shorter one |

**Numbers that are the same in that source, though the protocol does not ask for them.** They are choices, in the decoder of FT8 and FT4.
We learned them by reading, and they work well:

| | |
|---|---|
| Rounds of the error correction | at most 30. It also stops after 5 without getting better. That source has such a rule too, but only from round 10 on and while more than 15 checks are wrong. Ours has no such conditions |
| The second way of repairing | starts from the sums of the first 3 rounds, and turns over one or two of the surest bits (order 2) |
| Looking for signals | 4 steps in time for each symbol, 2 in frequency for each tone |
| How good a place is, `find.rs` | the known tone against the other six, and the largest of "all groups" and "all but the first". Of the whole decoder this is the nearest to that source (`sync8.f90`): the same quantity, in different code. "All but the last" and "one alone" are our own |
| The exact time | FT4: a whole group of known tones added up in phase. FT8: each tone by itself |
| Too few known tones right: do not go on | the idea. The limits are our own |
| Listening to more than one tone at a time | blocks of 1, 2 and 3 tones in FT8, and 1, 2 and 4 in FT4 |
| What counts as noise there | the value that 40 % of the places stay under |
| Cutting out one signal of FT8 | from 192000 points to 3200, from 1.5 tones below to 8.5 above, with soft edges of 100 |
| Samples of a tone after that | 32, in FT4 too |
| The names A1, A2 and A4 in `own/texts.rs` | for the characters that a call sign can have, as in `packjt77.f90` |
| The slow modes, `slow/find.rs` | also 4 steps in time for each symbol, 2 in frequency for each tone, and as noise the value that 40 % stay under |

## Licences

Used directly: ft8_lib for making messages (MIT), shackpatch (MIT), eframe/egui (MIT or Apache 2.0), cpal
(Apache 2.0), rustfft (MIT or Apache 2.0), the list of countries by AD1C (MIT), and the letters Barlow (OFL 1.1). [All others](../THIRD-PARTY-NOTICES.md); none
asks more than to be named, except audio_thread_priority (MPL 2.0), which is unchanged. Hamlib is not part of the
program: its rigctld (GPL) runs as a program of its own. Some tests use recordings
under the GPL 3. Those are not in this repository.
