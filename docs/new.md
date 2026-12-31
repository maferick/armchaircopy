# What is new

## Version 0.6.1

**A station that you choose is called until you stop.** The call goes out in every period of yours until the station answers, also while it is
in contact with somebody else: the panel on the right then says with whom. When the station is not heard for 5 minutes, the calling stops by itself.
[See it](../screenshots/calling-on.png). In Settings, Contacts you can choose a number of times instead.

**Who is already in your log has a colour**, a quiet grey. You can change it or turn it off in Settings, What is new.

## Version 0.6.0

**Steer your station from another PC.** The PC with the radio does the work, and a laptop somewhere else is its screen: the
waterfall, the lists, the log and the Contacts are those of the station. You answer, call CQ, change the band and stop as always. It
works in your home network, and through a VPN that you have.

- It is off until you turn it on at the station, in Settings, **Remote control**. There you also choose whether a remote may turn sending on.
- The laptop joins once with a code. After that it is one click: **Steer**.
- From the laptop you can also change a few settings of the station, such as the loudness and how a contact goes.
- A stop from either PC counts at once. When the line drops, the station turns sending off by itself after 15 seconds. You can set that from 5 to 60.
- Both PCs need this version.

[How to set it up](guide.md#steering-from-another-pc), and [what keeps it safe](radio-control.md#steering-from-another-pc).

**For you: your contact and your callers stay on the screen.** The panel on the right keeps every message to you and every message that you
sent, while the band runs on in the big list. Somebody else who calls you during a contact is blue there, with a button **Answer**: that station
is answered as soon as your contact is done. Without a contact it is answered at once. The lines go when you click **Empty**.
[See it](../screenshots/for-you.png).

**The waterfall is taller, and you choose how tall.** Drag the grip under it. A double click puts the usual height back.

**The loudness is always at hand**, in the block at the top right where you turn sending on and off.

**The clock and the sound are numbers now**, at the bottom right, such as Clock +0.1 s and Sound -18 dB. Green is good.

**A fourth size, Compact**, in Settings, Look: everything a little smaller, so [more fits on the screen](../screenshots/main-compact.png). The larger sizes fit in a small window too: what matters least there becomes shorter or moves to a line of its own.

**The CQ goes on after a contact.** When somebody answered your CQ and the contact is in the log, the same CQ goes out again.
You can turn that off in Settings, Contacts.

**The station that you chose is let go** when a contact begins, and when it is not heard any more. After a contact you see a clean panel, with **Call CQ**.

**Sending stays on when you turn it on.** Once in a while, on a busy PC, it went off again at once, with the note that nobody had used the program for 10 minutes.

## Version 0.5.4

**No wrong call sign filled in.** When a weak station called somebody whom the program had not heard, it could show a call sign that it did
know in that place, and now and then your own. Now it first listens for proof of who is called. Real calls to you are read as before,
except a few of the very weakest.

## Version 0.5.3

**Weaker stations are read, in FT8 and FT4.** A station may be 0.4 dB weaker than before. You notice it most in FT4: in 240
periods of a contest night the program read 2238 messages, and before 2122. There is nothing to set.

## Version 0.5.2

**The strength of a signal is right on a busy band.** Stations there were shown much too weak, some at -39 dB, and very loud ones a few
dB too weak. The report that you send is that number, so it is right now too.

**What you send goes out whole.** A CQ with a long special call sign, such as CQ PA100BWL, has the call sign in it. Call signs that begin
with 3DA0 or 3X arrive as they are. And a text of two words with a call sign, such as PA0BWL QRP, goes out just as you typed it.

**More is shown.** Stations whose call sign begins with CQ, such as CQ9T, and reports weaker than -30 dB. A line of nonsense with an
impossible call sign is rarer.

## Version 0.5.1

**A new list, Contacts**, shows whom you worked and whom you called, with the newest at the top. Each line says how it went: in your
log, not finished, or no answer. Type a part of a call sign to find a station. A click on a line shows what went back and forth, and if
you hear that station now, you can answer it right there. Your log stays as it was, with only the contacts that you made. The list has
a file of its own, `armchaircopy-contacts.db`.

**The waterfall stands still while you send**, so you still see what was there.

**The deep decode has a tick on the main screen**, at the bottom left, so you can turn it on and off while you operate. It is the same
setting as in Settings, Listening.

**Settings, Look has a new part, The main screen.** There you choose whether the waterfall goes on while you send, whether the tick for
the deep decode is there, and which list the program opens with.

The guide and the screens are shorter: they say what a button or a setting does, and leave it at that. This is in English and in Dutch.

## Version 0.5.0

There is an installer now, and the program can update itself. The decoder is the same as in 0.4.1.

- `armchaircopy-setup.exe` puts the program in the Start menu, and needs no administrator. If you remove it later, Windows asks whether
  your settings and your log should go too. The single file `armchaircopy.exe` is still there if you would rather not install anything.
- Once a day the program looks on GitHub for a newer version, and tells you at the top of the screen. Nothing is fetched until you
  click **Update**, and it does not update during a contact or while sending is on. You can turn the looking off in Settings, This program.
- The program has an icon, in the Start menu and in its folder.

Coming from 0.4.1 or older? That version cannot update itself, so you do this one by hand. Close it, run the installer, and choose the
folder where the old one is. Your settings and your log stay.

A download is checked before it is put in place, and a broken or changed one is thrown away. [What that check can and cannot do](../SECURITY.md#what-an-update-checks).
If a new version does not start on your PC, the old one comes back by itself.

## Version 0.4.1

Version 0.4.0 was never published, so what was made for it is here too.

**It reads more very weak messages**, with the deep decode. That is an experiment in FT8 that you turn on in Settings, Listening.

| Recordings | Before | Now |
|---|---|---|
| 38 busy periods | 1370 | **1396** |
| 41 of live 40 m | 2441 | **2481** |
| 30 of live 20 m | 1570 | **1636** |
| 53 of quiet 30 m | 130 | **132** |
| 45 others that were kept apart | 1235 | **1252** |

It does that by mending messages with more damage, and by adding up the two call signs of a conversation over several periods.
It also makes fewer mistakes: in 316 recordings played backwards, where anything it reads is wrong, it gave 3 messages before and
none now.

It costs time. On a fast PC the deep decode took 0.3 to 0.6 second more for a period, and now 0.6 to 1 second. On one core of that PC,
one full period went from 2.2 to 3.1 seconds.

Without the deep decode you see the same messages as before.

**The program opens with all messages.** In Settings, Look you can choose another list. The keys up and down now choose a message there too.

**Also new, first made for 0.4.0:**

1. **A sound when somebody calls you**, if you turn it on. It never goes to the device that you chose for sending.
2. **The list holds still** while you move the mouse over it, so that you click the station that you meant.
3. **Stop after this contact:** one click on the main screen.
4. **A question first** when a CQ is for others, such as CQ DX or CQ NA. You can answer anyway, or turn the question off.
5. **Whether you worked a station before**, with a button for its page in your browser.
6. **Who hears me:** a button that opens the map of PSK Reporter in your browser.
7. **A strange call sign or locator is doubted.** If it cannot exist, it takes more to believe the message.

How all of this was tested is in the [test notes](tested.md).
