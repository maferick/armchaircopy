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

## Speed

Measured on a fast PC (Ryzen 7 9800X3D) without opening the window, so without the graphics card. WSJT-X
was not measured.

| | |
|---|---|
| Start of the program to its first screen | 0.04 s |
| Messages on the screen | 0.5 s *before* the period ends |
| Processor, waiting / listening and decoding | 0.2 % / 3 % of one core |
| Making one screen, normally / while decoding | 0.7 ms / 0.7 ms, at most 1.5 ms |

## Licences

Used directly: ft8_lib for decoding (MIT), shackpatch (MIT), eframe/egui (MIT or Apache 2.0), cpal
(Apache 2.0), rustfft (MIT or Apache 2.0), the list of countries by AD1C (MIT), and the letters Barlow (OFL 1.1). [All others](../THIRD-PARTY-NOTICES.md); none
asks more than to be named, except audio_thread_priority (MPL 2.0), which is unchanged. Hamlib is not part of the
program: its rigctld (GPL) runs as a program of its own. The samples in `test-material` are from the WSJT-X project
(GPL 3), only for tests.
