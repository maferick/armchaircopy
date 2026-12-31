# How the decoder works

In fifteen seconds of noise there can be fifty FT8 messages, many of them too weak to hear. This page shows how the program finds them, what made it better, and what did not.

## Ours next to the others

![Messages read on the same recordings, by the reference program, ft8_lib, Armchair Copy, and the same with the deep decode. Busy 20 m 1188, 731, 1304, 1394. Live 40 m 2015, 988, 2278, 2487. Live 20 m 1226, 654, 1426, 1634. Quiet 30 m 113, 72, 113, 134. FT4 contest night 1529, 880, 2224](graph-others.svg)

| | Reference program | ft8_lib | Armchair Copy | With the deep decode |
|---|--:|--:|--:|--:|
| **Messages read** | | | | |
| FT8, busy 20 m, 38 periods | 1188 | 731 | **1304** | **1394** |
| FT8, live 40 m, 41 periods | 2015 | 988 | **2278** | **2487** |
| FT8, live 20 m, 30 periods | 1226 | 654 | **1426** | **1634** |
| FT8, quiet 30 m, 53 periods | 113 | 72 | 113 | **134** |
| FT8, 45 recordings that were kept apart | 1091 | 737 | **1147** | **1257** |
| FT4, contest night, 240 periods | 1529 | 880 | **2224** | |
| FT4, 40 m, 40 periods | 187 | 151 | **216** | |
| **Half of the steady signals are read at** | | | | |
| FT8 | -21.5 dB | -19.2 dB | **-21.6 dB** | **-23.1 dB** |
| FT4 | -17.8 dB | -14.8 dB | **-18.1 dB** | |
| **Time for a busy period** | 0.18 s | **0.11 s** | 0.21 s | 0.95 s |

- **Reference program** is what we call **WSJT-X** here, by the makers of FT8. We ran version 3.0.2 and its 3.3 beta at the deepest setting, in the normal and in the newer mode. The table has the most that any of these read. The time is that of the beta in its newer mode.
- **ft8_lib** is a small library by Kārlis Goba, YL3JG, that also fits on a microcontroller. We used it as it was on 23 August 2025 (commit `9fec6ca`), with 300 places and 40 rounds of repair, where its own example has 140 and 25. It looked at the sound four times, a quarter of a step apart. With one look, as in its example, it reads 703 messages in the busy periods and takes 0.03 s.
- **The deep decode** is an experiment that you can turn on in the settings. It is for FT8.

## How a message is read

An FT8 message is a row of 79 tones, each one of eight pitches. 21 of them are always the same, so that a receiver can find the message.

1. **Find the places.** Look through the whole band for spots where those known tones may be. That gives a list of places to try.
2. **Set the time and the pitch.** Shift each place a little until the known tones are at their clearest.
3. **Listen to the tones.** For every tone, work out how likely each of the eight pitches is.
4. **Repair the errors.** More is sent than the message needs. With that extra, wrong tones can be put right.
5. **Believe it or not.** Weigh how well the message fits the sound against how likely it is to be chance. A call sign that no country gives out, or a locator at sea, makes it doubt.
6. **Take it out and look again.** Remove the station from the sound. Often there is a weaker one underneath.

## How far under the noise

![Half of the messages are read at: ft8_lib -19.2 dB, reference program normal -21.2, its newer mode -21.5, our trial -21.3, our trial with the deep way -22.6, Armchair Copy -21.6, with the deep decode -23.1. Calculated limit: -23.8 sent once, -26.8 twice, -28.5 three times](graph-strength.svg)

**No receiver can read half of the messages of a steady signal below about -23.8 dB**, however clever it is. That is calculated from how FT8 is made, for one sending, and good to about 0.5 dB.

- **What the dB are:** the ones that FT8 programs show, the signal against the noise in 2500 Hz. One dB weaker is as if the other station sent with a fifth less power.
- **The trial** is a separate program in which we tried ideas first. The newer mode of the reference program and our ordinary decode are level here.
- **The deep decode** leaves 0.7 dB to the limit. Part of it is lost because each tone is cut into separate yes-or-no bits, which the error repair needs.
- **Sent more than once?** Then the sendings can be added up, and the limit goes down to about -26.8 dB for two and -28.5 dB for three.
- **On a real band** a signal fades, and all of this is about 2 dB worse.

## What each step won

![Messages read in the same 38 busy periods: ft8_lib 731, reference program (3.0.2) normal 1093, its newer mode 1188, Armchair Copy 0.1.0 1234, 0.3 1302, 0.3 with the deep decode 1370, 0.4.1 with it 1396, 0.5.4 1304, 0.5.4 with it 1394](graph-messages.svg)

*Newer mode* is a setting of the reference program that uses more of the processor. Its 3.3 beta read 1093 and 1181.

### The first decoder

| Step | What it won |
|---|---|
| Listening for stations whose clock is 2.5 seconds or more off | 42 messages that the reference program does not look for |
| Several guesses of the exact time and pitch | 62 messages |
| Three ideas of how the signal fades | 33 messages |
| Reading messages that the operator changes while they are being sent | 1215 became 1234, in the 38 busy periods |

The first three were counted in the trial, which read 1480 messages in 54 recordings.

### A fairer eye for time and pitch

A short loud crackle used to count as much as all the rest. Now each piece is weighed by how loud it is there. The program also looks again where a station was taken out.

| | Before | With the fairer eye |
|---|--:|--:|
| The 38 busy periods | 1234 | **1302** |
| The 45 kept apart | 1119 | **1144** |

### A short list (since version 0.5.3)

The error repair works with rough numbers, one for each bit. It used to hand over one message, and if that was not the right one, the station was missed. Now it hands over the best few of which the check sum is right, and everything that was heard decides:

- how well each message fits the tones, and whether it fits as well as the right one should
- whether its call signs are known
- whether the best one stands clearly above the next

In some messages a call sign is only a short number that several stations share. From the list such a message is only taken when that station was heard more than once. All this comes last, after all that the program did before.

| | Before | With the list |
|---|--:|--:|
| Half of the steady FT8 signals are read at | -21.2 dB | **-21.6 dB** |
| The same with the deep decode | -23.0 dB | **-23.1 dB** |
| Half of the steady FT4 signals are read at | -17.7 dB | **-18.1 dB** |
| FT4, 240 periods of a contest night | 2122 | **2238** |
| FT8, the 38 busy periods, and with the deep decode | 1302, 1396 | **1308, 1398** |
| FT8, 41 periods of live 40 m | 2268, 2481 | **2285, 2496** |
| FT8, 30 periods of live 20 m | 1419, 1636 | **1435, 1641** |
| FT8, 45 recordings that were kept apart | 1144, 1252 | **1147, 1257** |

In FT4 at -17 dB, with 400 steady made-up signals, ours went from 78.2 to 88.0%. The reference program read 82.8%.

## The deep decode

It looks a second time, at what the ordinary decode left over.

| | Without it | With it |
|---|--:|--:|
| The 38 busy periods | 1304 | **1394** |
| Live 40 m | 2278 | **2487** |
| Live 20 m | 1426 | **1634** |
| Quiet 30 m | 113 | **134** |
| The 45 kept apart | 1147 | **1257** |

- **Follow the phase.** A tone is a wave, and the phase is where that wave is in its swing. Who follows it through the whole message can add up all 79 tones as one.
- **Add up repeats.** A station that calls three times says the same thing three times. In the trial, a made-up station at -25 dB was never read from one sending. After three, 67% was.
- **The call signs only** (since version 0.4.1). In a conversation the messages change, but the two call signs stay. So those are added up too. In made-up conversations the third message was read in 192 of 360 cases, and now in 268.
- **A deeper repair** (since version 0.4.1). It dares to turn over four doubtful bits in place of two, but only where the check sum comes out right. It guesses more, so it also asks for more proof: for kinds of messages that are seldom sent, and when only the deeper way finds the message.

## Speed

The time for one busy period on a fast PC, with everybody on the same recordings:

| | One thread | Several threads |
|---|--:|--:|
| Reference program 3.0.2, normal mode | 1.88 s | |
| Reference program 3.0.2, newer mode | 3.23 s | 0.97 s |
| Reference program 3.3 beta, normal mode | 0.63 s | |
| Reference program 3.3 beta, newer mode | 0.59 s | 0.18 s |
| ft8_lib, four looks | 0.11 s | |
| ft8_lib, one look | 0.03 s | |
| Armchair Copy | 0.69 s | 0.21 s |
| Armchair Copy with the deep decode | | 0.95 s |

- **Several** is 12 for the reference program and 8 for ours.
- **On one thread** ours stops at 0.7 second. It read 1296 of the 1304 messages by then.
- **ft8_lib does not measure how strong a signal is.** We do that for it, which takes 0.42 s more and is not in the table.
- **The deep decode** starts after the ordinary messages are on the screen, and takes 0.6 to 1.3 seconds more. The likeliest places go first, so a slow PC misses only the last few. In the trial it went from 4.3 to 0.52 second for a busy period, with the same 1281 messages.
- **The same answer every time.** Several parts of the processor work at once. Which one is first makes no difference.

## Wrong messages

In sound played backwards, and in plain noise, every message is wrong.

| | Periods played backwards | Lines | Periods of noise | Lines |
|---|--:|--:|--:|--:|
| ft8_lib | 1308 | **0** | 600 | **0** |
| Armchair Copy, with the deep decode for FT8 | 1308 | **0** | 2080 | **0** |

In the 62 recordings of the trial, played backwards, the reference program had 3 in its normal mode and none in its newer mode. The trial had none.

- **Evidence.** The program judges a message by its evidence, and not by a list of rules.
- **Can it exist?** (since version 0.4.0) By chance a call sign mostly does not fit its locator, and for real stations it nearly always does. So the program checks that, with a small map of the land. In 316 periods played backwards the deep decode gave 3 wrong messages with the check, and 4 without. In 162 real periods it cost no message that could be real. With the extra proof that the deeper repair asks for, those 3 are gone too.
- **Who is being called?** (since version 0.5.4) A station that was heard before is expected again, and the program compares what it hears with everything that station is likely to say. But the station's own call sign fits every one of those guesses. If it calls somebody who was not heard, the right message is not among them, and a wrong one could win. Now the rest of the message needs proof of its own, without the call sign of the sender, and most of all when it is a call to you.

| Who is being called? | Before | Now |
|---|--:|--:|
| Wrong lines in 21,600 made-up turns of that kind | 320 | **2** |
| Messages in the 38 busy periods | 1308 | 1304 |
| Messages in the 45 kept apart | 1147 | 1147 |

## What did not help

| We tried | What came of it |
|---|---|
| Going back and forth between listening and error repair, in the ordinary decode | At most 3 messages more. In the deep decode it does help |
| Simply calculating more | 4 to 10 messages more, for up to twice the time |
| A ready-made library for the sums that split sound into tones (Fourier) | It does the same sums, so it finds no more messages. The program does use one |
| 1000 places to try instead of 500, and seven rounds instead of five | In the ordinary decode: 1303 became 1321 in a copy of the program, but it took a quarter longer. Together with the deep decode: 1370 became 1372, and 2437 became 2432 on another band. That was before version 0.4.0. Left out |
| Reading two overlapping stations together | 1281 became 1291 in the trial, about 1%, and it was slow. On a crowded band 5 in 100 messages is the most that any way could win. Left out |
| Taking strong stations out more cleanly | Two ideas, and neither gave anything |
| A stricter limit against wrong messages | We took one for the deep decode: it costs 0.3% of the messages. Still stricter does not help, because some wrong ones look very sure |
| A lower limit again, now that the program checks whether a call sign and locator can exist | Nothing more in 162 real periods, 2 more in the 45 kept apart, and twice as many wrong ones in sound played backwards. That was before the deeper repair. Left out |

Two ideas we left alone: a small neural network in the error repair, from which we expect little, and two receivers or antennas together, which may help with fading.

## Why messages are still missed

![110 messages that the reference program read and ours missed, before the better eye for the place: place not on the list 30, time and pitch wrong 28, error repair failed 19, hardly any trace 11, changed or partly heard 8, under another missed station 7, not tried again 4, cannot tell 3](graph-missed.svg)

This was counted with version 0.2.0 and the deep decode off. More than half were looked for in the wrong place. The fairer eye came out of this, and the deep decode tries more places.

"Hardly any trace" is not always a miss: in one of them, at +13 dB, the reference program showed a CQ from its memory while the station was answering somebody.

## Where another program is better

- **The reference program is quicker.** The newer mode of its 3.3 beta takes 0.18 second for a busy period on several threads, and ours 0.21. On one thread it takes 0.59, and ours 0.69.
- **It is as good on a quiet band and with one steady signal.** On 30 m it read 113 messages, as many as our ordinary decode. Half of the steady FT8 signals it reads at -21.5 dB, and ours at -21.6.
- **ft8_lib is much smaller and quicker.** It needs 0.11 second on one thread, and 0.03 with one look.

## About these numbers

- The recordings are from a few places and bands, and the times are from one fast PC.
- Many settings were chosen on the same recordings that are counted here, which helps our numbers. The 45 that were kept apart were not used for that.
- [All tests, with more numbers](tested.md).

## Is this a copy of the WSJT-X decoder?

**It was not made as one, but we did learn from it.** The source of WSJT-X was read, to understand its method. The code here was then written by ourselves, and not copied or translated from it. Some lists and numbers do come from it, and they are named below.

- **What we worked from:** the article about FT8 and FT4 by Franke, Somerville and Taylor (QEX, 2020), the source of WSJT-X, and the source of ft8_lib. We also ran WSJT-X on the same recordings, to compare what both read. For the study behind the deep decode it was not opened again.
- **What is the same because FT8 is made that way:** the known tones by which a message is found, the code that repairs the errors, the check sum, and how a message is packed in 77 bits. Every FT8 program has to share those, or they could not read each other. The two tables of the repair code are files that the makers of FT8 published.
- **The steps are alike too.** Find, listen, repair, take out and look again is the known way to do this.
- **What is published elsewhere, and the same here:** most of the lists of contest sections, states and prefixes, and nearly all of the usual frequencies. We first read the sections, the states and the frequencies in the source, and compared them with the articles and the band plans later.
- **What we found only in the source of WSJT-X:** the newest names in those lists, a few frequencies, some numbers in the messages of the slow modes, and how it talks to other programs. In the decoder a few numbers are the same without FT8 asking for it, such as at most 30 rounds of error repair. We learned them by reading, and they work well. [Every list and number, with its source](for-builders.md#where-things-come-from).
- **What is in the program of somebody else:** a part of [ft8_lib](https://github.com/kgoba/ft8_lib), under its MIT licence and [with its notice](../THIRD-PARTY-NOTICES.md). It makes the tones of our own messages. Its decoder comes with it as a second one, but only our tests and a test tool use that. One small function in our decoder is taken from it as well.

This program is given out under the [MIT licence](../LICENSE), and WSJT-X under the GPL. **This is how we see it ourselves. It is not legal advice.**

### Compared routine by routine

On 29 December 2026 two independent readers laid the code of version 0.3.1 next to the source of WSJT-X 3.0.2 and of ft8_lib, routine by routine. **They found none that was copied, translated or closely paraphrased.**

- **Our own, without a counterpart there:** the deep decode, the second look, adding up repeats, the way tones become bits, the way a station is taken out, the list decoder of the slow modes, and judging a message by its evidence.
- **Taken over, and named in the list:** the one small function from ft8_lib, the lists, and choices such as how finely it looks for signals. The nearest thing to WSJT-X was the score by which a message is found: the same quantity, in different code.
- **What they could not say:** they did not read every file of WSJT-X in full. They compared only the final state of the code, and not with other programs such as JTDX and MSHV. They could not check the articles themselves.

## Whose work this stands on

FT8 and WSJT-X are the work of Joe Taylor K1JT, Steve Franke K9AN, Bill Somerville G4WJS and others. Without their published description there would be nothing to read here. ft8_lib is by Kārlis Goba YL3JG. Thank you.
