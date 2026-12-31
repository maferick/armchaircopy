# Guide

How to work with Armchair Copy, from the first start to a contact in the log. In the program it is in the menu at the top right.

**The first time you transmit,** use a dummy load and low power.

## The first start

- Fill in your **call sign** and your **locator**. Without a call sign nothing is sent or reported. Six characters are best for distances; four are sent.
- Choose **where the sound comes from**. *ShackPatch* brings it from another PC. A *recording device* is the interface or the sound card of your radio on this PC.
- Click **Start listening**. Nothing goes out: sending is off at every start.
- **Is the radio connected to this PC?** Click **Get Hamlib**, and the program can set its frequency. This can wait.

No radio at hand? Choose **Listen to an example** in the menu. You then see a busy band.

## The screen

- **At the top:** the mode, the band, the time in UTC, and a bar that fills up during each period. A period of FT8 takes 15 seconds, and one of FT4 takes 7.5. The other modes are behind **Slow**.
- **The waterfall** shows the band. Each signal is a stripe. The red mark is the place where you send. While you send it stands still. In Settings, Look you can let it go on. Drag the grip under it to make it taller or lower; a double click there puts the usual height back.
- **The list** opens with **All messages**: everything that was heard, with the newest at the bottom. Green calls CQ, and orange is for you. **Calling now** shows only the stations that you can answer. **Near you** shows what is said at the place that you listen to. **Contacts** shows whom you worked and called. In Settings, Look you choose which list the program opens with.
- **On the right:** the switch for sending with the loudness, and your contact. The large button is always the next thing to do.
- **For you**, below your contact, keeps every message to you and every message that you sent, with the newest at the bottom. Red is what you sent, orange is your contact, and blue is another station that calls you. A click on a line chooses that station. The lines stay until you click **Empty** or close the program.
- **At the bottom right:** how much the clock is off, and how loud the sound of the radio is. Green is good. When something is wrong, it says what.
- **Larger or smaller?** In Settings, Look you choose Compact, Normal, Larger or Largest.

## Listening

- Set the radio to **USB** (or USB data) and to the frequency at the top of the screen.
- Turn the sound of the radio up or down until **Sound** at the bottom right is green, such as Sound -18 dB.
- Messages appear at the end of each period. Nothing after a minute? Look at "When something goes wrong" below.
- **The list holds still** while you move the mouse over it, so that you click the station that you meant. New messages wait, and come as soon as the mouse is away or lies still.
- **A sound when somebody calls you:** turn it on in Settings, Listening. It is off at first. It never goes to the device that you chose for sending. Is your radio on this PC in another way? Then check there that the sound does not go to it.

**Deep decode** is an experiment for very weak stations in FT8. Turn it on and off with the tick at the bottom left of the main screen, whenever you like. The same tick is in Settings, Listening. The program then looks at each period a second time, and adds what it finds below the others, with a small clock in front. An answer to such a message can go out one round later. Late messages do not go to PSK Reporter or to other programs.

## Answering a station

1. Click a message of the station: a green one, or an orange one if it calls you. The keys up and down work too. Under **Calling now** each station is there once, and those that call you are at the top.
2. Click **Answer**, or press Enter.
3. If sending is off, click **Turn sending on**. The block at the top right is red as long as sending is on.

The station is called until it answers or until you click **Stop calling**, also while it is in contact with somebody else. When it is not heard for 5 minutes, the calling stops by itself. Do you want to call a fixed number of times? Choose that in Settings, Contacts, at **Call a station**.

The rest goes by itself: your report, their report, and the greeting. The list on the right shows how far you are. Click a line there to send that message next. **Stop after this contact** turns sending off when it is finished, only this time.

**Does somebody else call you meanwhile?** That station is blue under **For you**. Click **Answer** there, and it is answered as soon as your contact is done. Click once more to take that back.

**Is the CQ not for you?** Some stations ask for a part of the world, such as CQ DX or CQ NA. If that is probably not you, the program asks before it answers. You can answer anyway. For CQ POTA or CQ SOTA it does not ask: everybody may answer those. In Settings, Contacts you can turn this question off.

**Who is it?** Next to the call sign it says whether you worked this station before. **Page** opens its page on a website for radio amateurs in your browser, and only when you click it. In Settings, Other programs you choose which website.

**Esc** stops at once, also halfway a message. **S** turns sending on or off.

## Calling CQ yourself

1. Look in the waterfall for an empty place, and click there. You then send there.
2. Click **Call CQ**. With **CQ for** you can ask for a part of the world, such as DX or EU.
3. Whoever answers is taken by itself. In Settings, Contacts you choose who that is when there are more.
4. After that contact the CQ goes on by itself, until you click **Stop calling** or press Escape. The tick for that is in Settings, Contacts: **After a contact the CQ goes on**.

Sending goes off when nobody touched the program for ten minutes.

## The log

A complete contact goes in the log by itself. To add a name or change the times first, choose **Show a form first** in Settings, Log.

The log is the file `armchaircopy-log.adi`, next to the program. Other logging programs can read it. **Take over another log** in the menu adds the contacts of WSJT-X, so that the program knows whom you worked before.

**Looking for a station from before?** Click **Contacts** above the list on the main screen. It shows whom you worked and whom you called, also when nobody answered, with the newest at the top. Type a part of the call sign to find a station. A click on a line shows what went back and forth. If you hear that station now, you can answer it right there. This list has a file of its own, `armchaircopy-contacts.db`, so your log has only the contacts that you made.

## What is new for you

The program compares each station with your log, and colours what is new, such as a country. A station that is already in your log for this band is grey. In Settings, **What is new** you choose what counts. With **Only new**, above the list **Calling now**, you see only those stations, and whoever calls you.

## Frequencies

Click the band at the top to choose another one. In Settings, Frequencies you can change the list, and give a place a first and a last day, as for an expedition. You can also save the list, or open the one of somebody else.

## Transmitting

Choose in Settings, Sending where your sound goes:

- **Practice:** nothing goes out. Good for getting to know the program.
- **ShackPatch:** the sound goes to the PC with the radio. The transmitter there has a switch of its own.
- **A playback device on this PC:** the interface of your radio. In Settings, Radio you choose what makes the radio transmit.

Set the power so that the ALC of the radio does not work. **Tone** gives a steady tone for tuning. **When the dial of the radio is off**, you can measure it in Settings, Frequencies, with a station that is exactly right. Also set the time limit for transmitting in the radio itself, for the case that the PC stops.

## Contests and expeditions

Choose them in the menu, under **Contest or expedition**. An orange name at the top then says that you do not make normal contacts. Click it for the settings.

**In a contest** the program sends what the contest asks for, counts your contacts, and gives them a number. Before you begin, fill in what you send, such as `1D DX`, and click **Begin a new contest**. Your score is above the log. There you also save the file for the makers of the contest. Look at it before you send it, and read their rules: they decide how it counts.

**Hound** is for calling an expedition that answers several stations at once:

1. Go to the frequency of the expedition. That is never the normal one.
2. Click the expedition when it calls CQ, or type its call sign under **Call a station**. You call above 1000 Hz.
3. When it answers, your report goes out in its place. With its RR73 the contact is in your log.

After five calls the program stops, and you click again. **Do you see nothing at all?** Many expeditions use SuperFox. This program cannot read that. Use another program for those.

**Fox** is for being that expedition. Choose another frequency than the normal one, click **Begin with CQ**, and pick who is answered. With more answers at once each one is weaker.

## The slow modes

Click **Slow** at the top for JT65, JT9, JT4 and WSPR. They read weaker signals than FT8, but need a minute or two for each message. Few people use them, so look at the right frequency and be patient.

**Set less power than for FT8.** One message in JT65, JT9 or JT4 takes 47 to 49 seconds, and in WSPR nearly two minutes, at full strength all the time. Not every radio can take that. A time limit in the radio has to be longer than that too.

**JT65, JT9 and JT4** work as FT8 does: click a station, or call CQ. A contact ends with RRR and 73. In the menu under **Slow** you choose how far the tones are apart: **A** on short wave, a wider one on VHF and by the moon. Both stations need the same one. A message that is too weak to read is added to its next ones, until it can be read.

**WSPR** has no contacts. Your station now and then sends its call sign, locator and power, and lists whom it hears:

1. Fill in your power. Everybody sees it, so it has to be right.
2. Turn sending on. The program sends in one of five periods, or in as many as you choose. Chance decides which.
3. Look at wsprnet.org to see who heard you. In Settings, Other programs you can report there whom you hear.

Sending in WSPR goes off when nobody touched the program for an hour. With a radio that is linked, the program can take another band in every period. Only choose bands that your antenna is made for.

## A newer version

- Once a day the program looks on GitHub whether there is a newer version. If so, a line at the top says it, but never during a contact.
- **See what is new** opens the page of that version in your browser. **Later** hides the line until the next start.
- **Update** fetches the new version, checks it and starts it. Your settings and your log stay. Turn sending off first.
- Does the new version not start? Then the old one is back after about a minute.
- On some USB sticks and network folders it cannot update itself. It says so, and a button opens the page to fetch the new one from.
- In Settings, This program you can turn this off, or look right now. Only GitHub is asked. It sees your internet address and not your call sign.

## Steering from another PC

The PC with the radio is the station. Another PC, such as a laptop on the couch, can be its screen. Both have Armchair Copy, with the same version.

1. **On the station:** Settings, Remote control. Tick **Allow remote control of this PC**. May the laptop also turn sending on? Then tick that too.
2. Click **Add a remote** there. A code of six digits appears. It is good for two minutes.
3. **On the laptop:** Settings, Remote control. Choose the station, type the code and click **Join**. Windows may ask whether the program can use your network: say yes.
4. Click **Steer** with the name of the station. From now on that one click is enough, or let it begin when the program starts.

You now have the screen of the station, with its waterfall, lists, log and Contacts. Answer, call CQ, change the band and stop as always. A bar at the top says which PC you steer. Click **Stop steering** to go back to your own. The CQ or the contact that you began from the laptop stops then.

- **Through a VPN:** choose **At this address** on the laptop, and type the address that the station shows on the same page. The VPN itself is not in this program.
- **At the station** everything goes on working. Its screen says who steers it, and **Stop remote control** ends that at once.
- **The line drops?** The laptop says so and tries again. It greys out what it cannot do. The station turns sending off by itself after 15 seconds without the laptop. At the station you can set that from 5 to 60 seconds.
- **Settings on the laptop:** a label next to every heading says what it changes. With the name of the station, it changes the station: the loudness, how a contact goes, contests and expeditions, the frequencies, and how hard to look for messages. **Only this PC** is for the laptop itself: its colours, language, keys, and the sound when somebody calls.
- **Only at the station** you set the radio and its sound, your call sign, the safety, other programs, updates and remote control itself.
- One PC steers at a time. With **Remove** at the station a laptop is out at once, and needs a new code to come back.

## Two radios

In Settings, This program you can make a **copy for a second radio**. It opens in a window of its own, with its own radio, sound and settings. Both copies use the same log.

## Other programs

GridTracker, JTAlert and Log4OM can listen along. Switch that on in Settings, Other programs. If they do not see this program, fill in the name WSJT-X there. They can choose a station if you allow it, but they can never turn sending on.

## When something goes wrong

- **No device in the list:** plug in the cable of the radio or its interface, and click **Look again**. Still nothing? See in the sound settings of Windows whether it is turned off.
- **No sound:** choose the device again in Settings, Listening. Is ShackPatch running on the other PC?
- **The sound is silent:** turn up the radio, or the level of the device in Windows.
- **Sound is good, but no messages:** is the radio on USB and on the right frequency? Then look at the clock.
- **The clock is wrong:** these modes need a clock that is right within a second. Let Windows set it: Settings, Time and language, Date and time, Sync now.
- **Nobody answers you:** look for an empty place in the waterfall, and try again there. Click **Who hears me** below the contact: your browser then opens the map of PSK Reporter, with the stations that heard you in the last hour. It takes some minutes before a station is on it.
- **"Look at the radio" at the top:** the radio does not say that it receives, or does not answer. Go to the radio now, and make it receive by hand or switch it off.
- **The laptop does not find the station:** is **Allow remote control of this PC** on at the station, and is the VPN on? Ask Windows there too: Settings, Privacy and security, Windows Security, Firewall, Allow an app. Armchair Copy has to be allowed for the network that you use.
- **You cannot find something:** use the search at the top of the settings. It also knows the English words that you may know from another program, such as "watchdog".
