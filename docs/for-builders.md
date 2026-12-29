# For who builds it

`cargo build --release --locked`, `cargo test`, and `cargo test -p with-shackpatch both_ways` for
the test with ShackPatch (two minutes). `python tools/build.py` makes the program to hand out. `--pictures <folder>`
draws the screens and `--measure <WAV file>` measures the speed, both without a window.

`python tools/options.py` makes [the list of options](../OPTIONS.md), and `python tools/notices.py` the list of other
people's work. Both have `--check`.

**The Dutch texts** are in `src/gui/dutch.txt`, the English line above the Dutch one. `python tools/words.py --check`
and a test that draws every screen in Dutch say which ones are missing. Names of countries, and the window of Windows
for picking a file, stay English. A language is one more such file, and a guide.

**Another mode** comes in at one place, `src/mode.rs` for its times and `src/decoder/mod.rs` for its decoder. A decoder gets
the sound of one period and gives lines of text.

**The slow modes** have their own decoders in `src/decoder/slow`, and their bits are in `src/packing72.rs`. They look for the
known tones, listen in more than one way, and only believe a message that is far more likely than chance. `cargo run
--release --example weak -- JT65A -26 -24` measures how weak a signal may be. **FST4, Q65 and MSK144** are missing for a reason:
their code tables are only published inside WSJT-X, under the GPL.

**The decoder of FT8 and FT4** is in `src/decoder/own`. What differs between the two is in `shape.rs` there.
`cargo run --release --example decode -- *.wav` shows what is in recordings, with `--mode=FT4` for FT4, and with
`--ft8lib` what ft8_lib finds. Contests and expeditions: the bits are in
`src/packing.rs`, the rules in `src/contest.rs` and `src/fox.rs`.

## Speed

Measured on a fast PC (Ryzen 7 9800X3D) without opening the window, so without the graphics card. WSJT-X
was not measured.

| | |
|---|---|
| Start of the program to its first screen | 0.04 s |
| Decoding one busy period | 0.3 s, on eight threads |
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

## Licences

The slow modes were written from the articles about JT65 (Taylor, QEX 2005; Franke and Taylor, QEX 2016) and the
descriptions of WSPR and JT4 by Andy Talbot, G4JNT. The decoder of FT8 and FT4 is our own. It was written after reading how WSJT-X does it, without taking over its code. Its two
code tables come from the files that the makers of FT8 published with their article.

Used directly: ft8_lib for making messages (MIT), shackpatch (MIT), eframe/egui (MIT or Apache 2.0), cpal
(Apache 2.0), rustfft (MIT or Apache 2.0), the list of countries by AD1C (MIT), and the letters Barlow (OFL 1.1). [All others](../THIRD-PARTY-NOTICES.md); none
asks more than to be named, except audio_thread_priority (MPL 2.0), which is unchanged. Hamlib is not part of the
program: its rigctld (GPL) runs as a program of its own. The samples in `test-material` are from the WSJT-X project
(GPL 3), only for tests.
