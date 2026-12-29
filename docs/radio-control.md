# Sending, and the radio

**No radio was ever connected to this program.** What is here was tried with ShackPatch inside one PC, and with
pretend radios of Icom, Yaesu, Kenwood and Elecraft types. The list at the end is for the station.

## Two ways to the transmitter

| | Sound | What makes the radio transmit | Frequency |
|---|---|---|---|
| **Through ShackPatch**, when the radio is on another PC | a line "FT8 to send" | what ShackPatch uses there now, such as VOX | turn the knob, and pick the band here |
| **On this PC** | the playback device that you pick | VOX, a command, or the wire RTS or DTR | read and set by the program |

With ShackPatch there are two switches: sending here, and the transmitter there. Both are off at the start. This
program cannot arm the other one, and there is no message on the network that could.

rigctld, the program of Hamlib, has no password. So it only listens inside this PC, and a radio on another PC cannot be
tuned from here. That would need a new part in ShackPatch, with a switch of its own.

## Getting Hamlib

The program looks whether Hamlib is next to it, in a folder whose name begins with "hamlib", and whether it is whole. If not, there is a
button, **Get Hamlib**. It fetches version 4.7.2 from its makers on GitHub, only when you click. The file has to be exactly the one that
this program was tried with, or it is not kept. No internet on that PC? Unzip `hamlib-w64-4.7.2.zip` next to the program yourself.
A newer version next to it is used too, but was not tried.

## Tones and split

A radio sends tones between 1500 and 2000 Hz cleanest. With lower tones its overtones can go out as well. Settings,
Radio can keep your tones there: the radio moves up or down during your message, by its own split or by the program. It
comes back after each message, also when the program stops halfway. With VOX this is not possible.

## What keeps it safe

- Sending is off at every start and is never saved. It goes off after ten minutes without a click or key, when the link
  or device fails, when the clock is wrong, and when you choose another way out.
- Off means off at once, also halfway a message.
- The playback device is never chosen by the program: with VOX, every sound on the interface goes on the air.
- rigctld leaves a radio transmitting when the program that uses it crashes. That was seen with version 4.7.2. So a
  second, small process stands in between: the guard. It makes the radio receive when the program is gone, when it cannot
  be sure, and in any case one second after the longest message of the mode.
- **"Stop" is not believed at once.** A radio can miss the command. The guard asks the radio itself whether it receives, twice,
  and goes on telling it until that is so. If it does not work, the screen says "The radio may still be transmitting".
- Setting the mode leaves the filter of the radio as it is.
- **Extra radio checks (experimental)**, in Settings, Radio, Small things, are on at the start. They look whether the radio
  really went to a new frequency, and tell it up to three times. During a message they ask the radio something twice a second.
  In the tests, a radio that went silent was noticed in 2 to 3 seconds; without the checks only after the message.
  Turn them off if your radio does odd things while it transmits.
- A new message right after a stop, for example when you change it, begins at once. If the radio has to move first, or does not
  stop, the guard finishes the stop before it.
- If a radio said before whether it transmits, and now refuses to say, that counts as "not sure", and it is told to stop again.
- If you make the radio transmit by hand, with its microphone or a key, sending goes off here, also without the extra checks.
- If the whole PC stops, or the cable falls out, nothing can tell the radio. **Set the radio's own time limit for
  transmitting.**

## An Elecraft K3 with a microHAM 2

**Not tried with a real one.** The K3 part comes from its manual and a pretend K3. The microHAM part is general: its boxes differ,
and the names in its program can too. Do this with a dummy load, at the lowest power.

**In the microHAM program (Router), which has to stay open:**

1. Choose the K3, and the same speed as in the K3 at `CONFIG:RS232`.
2. Give the radio control a COM port, and PTT another one, with RTS. Write down both numbers.

**On the K3:**

1. Choose the mode `DATA A`. For sound at the back, set `MAIN:MIC SEL` to `LINE IN`.
2. Leave `CONFIG:PTT-KEY` at `OFF-OFF` when the microHAM box itself switches the K3. That is so when its PTT wire goes to the
   K3. Only for RTS on the K3's own serial cable it has to be `RTS-OFF`.
3. Turn VOX off.

**In Armchair Copy:** go to **Settings, Radio**. Is Hamlib not there yet, click **Get Hamlib** first.

| Where | Choose |
|---|---|
| Your radio, *Radio* | Elecraft K3 (or K3S) |
| *Port* and *Speed* | the port for radio control, and that same speed |
| **Test the link** | it should say on which frequency the radio is |
| The cable, *DTR* and *RTS* | Always off |
| What makes the radio transmit | **RTS**, *On port*: the port for PTT |
| Mode and tones, *Set the radio to* | Leave it. That is quickest, and you chose DATA A yourself |

Then choose the sound device of the box in **Settings, Listening** and **Settings, Sending**. Turn sending on, and click
**Test transmitting**: the K3 transmits for one second.

**Why RTS and not "A command"?** A wire is on or off, so no stop can get lost, and it should drop when the program ends (not tried
with a real port). We found no time limit for transmitting in the manual of the K3. If RTS does not work, "A command" works too, with the
guard as above.

**A Kenwood** may take the sound of the microphone with "A command". Then set *Sound comes in at* to **The rear**.

## At the station

PA0BWL holds the licence and is at the radio for every one of these.

| To try | How |
|---|---|
| Only the right device gets the sound | with the radio off |
| Reading and setting the frequency | with sending off |
| Setting the mode leaves the filter alone | look at the filter of the radio before and after |
| Opening the port does not make the radio transmit | into a dummy load: Windows may move RTS or DTR for a moment |
| The radio transmits in time, and lets go | into a dummy load, with a watch |
| The level: clean, and without the radio's ALC working | into a dummy load, lowest power |
| Turning sending off halfway a message | into a dummy load |
| Ending the program in Task Manager, and pulling the network cable, halfway a message | into a dummy load |
| The start of the message is on time | another receiver nearby: look at DT there |
| Others can read us | a station that agreed to help, before calling CQ |
