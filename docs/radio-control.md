# Sending, and the radio

**No radio was ever connected to this program.** What is here was tried with ShackPatch inside one PC, and with
Hamlib's pretend radio. The list at the end is for the station.

## Two ways to the transmitter

| | Sound | What makes the radio transmit | Frequency |
|---|---|---|---|
| **Through ShackPatch**, when the radio is on another PC | a line "FT8 to send" | what ShackPatch uses there now, such as VOX | turn the knob, and pick the band here |
| **On this PC** | the playback device that you pick | VOX, a command, or the wire RTS or DTR | read and set by the program |

With ShackPatch there are two switches: sending here, and the transmitter there. Both are off at the start. This
program cannot arm the other one, and there is no message on the network that could.

rigctld, the program of Hamlib, has no password. So it only listens inside this PC, and a radio on another PC cannot be
tuned from here. That would need a new part in ShackPatch, with a switch of its own.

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
  second, small process stands in between. It makes the radio receive when the program is gone, when it cannot be sure,
  and in any case after 13.5 seconds.
- If the whole PC stops, or the cable falls out, nothing can tell the radio. **Set the radio's own time limit for
  transmitting.**

## At the station

PA0BWL holds the licence and is at the radio for every one of these.

| To try | How |
|---|---|
| Only the right device gets the sound | with the radio off |
| Reading and setting the frequency | with sending off |
| Opening the port does not make the radio transmit | into a dummy load: Windows may move RTS or DTR for a moment |
| The radio transmits in time, and lets go | into a dummy load, with a watch |
| The level: clean, and without the radio's ALC working | into a dummy load, lowest power |
| Turning sending off halfway a message | into a dummy load |
| Ending the program in Task Manager, and pulling the network cable, halfway a message | into a dummy load |
| The start of the message is on time | another receiver nearby: look at DT there |
| Others can read us | a station that agreed to help, before calling CQ |
