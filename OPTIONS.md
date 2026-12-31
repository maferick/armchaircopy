# Which options are here, and which are not

This is every option of WSJT-X 2.7.0, and what Armchair Copy does with it. *There* is always that program, and *here* is Armchair Copy. Its version 3 has many more buttons and settings. Those are not in this list, and not counted.

**247 of the 308 options are in.** Another 4 have no meaning here.

| State | Options | Meaning |
|---|---|---|
| Built | 247 | It is in the program |
| Not yet | 17 | It is not there yet |
| Not applicable | 4 | It has no meaning in this program |
| Left out | 44 | We chose not to have it. The reason is named |

Built means that it is in the program. The tests use recordings, a simulated radio, and stand-ins for the other programs and websites.

The modes FT8, FT4, JT65, JT9, JT4 and WSPR are here. FST4, FST4W, Q65 and MSK144 are not. To speak with others in them, a program needs long tables of numbers that are only published in the source there, and its licence does not fit ours.

One line is one option. Buttons that together choose one thing are one line. The list was made from the source there (of 4 February 2025) and the user guide, and `tools/options.py` checks that no button, field or menu item is forgotten.

## Settings, General

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| My Call | Your call sign | Built | Settings, Your station |
| My Grid | Your locator | Built | Settings, Your station |
| AutoGrid | Another program, such as one with a GPS, may change your locator | Built | Settings, Other programs, with "They may ask for something" |
| IARU Region | Your part of the world, for the right frequencies | Built | Settings, Your station |
| Message generation for type 2 callsigns | Which messages carry the whole of a call sign like PJ4/K1ABC | Left out | One way that works is chosen for you: such a call sign goes in every message, without a locator |
| Font | The letters of the program | Built | Settings, Look: three sizes. The kind of letter stays the same |
| Decoded Text Font | The letters of the messages | Built | Settings, Look: their size |
| Blank line between decoding periods | A line between the periods in the list | Built | Settings, Look |
| Display distance in miles | Miles instead of kilometres | Built | Settings, Look |
| Highlight DX Grid in message | Marks the locator of the station of now in every message | Built | Settings, Look |
| Highlight DX Call in message | Marks the call sign of the station of now in every message | Built | Settings, Look |
| Show principal prefix instead of country name | PA instead of Netherlands | Built | Settings, Look |
| Start new period decodes at top | The newest messages at the top | Built | Settings, Look |
| Tx messages to Rx frequency window | Your own messages between those you hear | Built | Always so |
| Show DXCC, grid and worked-before status | Shows the country, and what is new for you | Built | Settings, Look and What is new |
| Decode after EME delay | Waits longer, for a signal that came by the moon | Built | Always so in JT65 and JT4 |
| Tx watchdog | Sending goes off when nobody touched the program for some minutes | Built | Settings, Sending |
| Enable VHF and submode features | Shows what JT4, JT65 and Q65 need on VHF | Built | Main screen, the button for the slow modes: always there |
| Single decode | Looks for one signal instead of all | Built | Settings, Listening, Slow modes: only look near the place where you listen |
| Allow Tx frequency changes while transmitting | The dial may change while a message goes out | Left out | On purpose: a change of band stops the message first, so that nothing goes out on the wrong band |
| Monitor off at startup | Does not listen until you say so | Built | Settings, Listening |
| Monitor returns to last used frequency | Sets the radio to the frequency of last time | Built | Settings, Radio |
| Alternate F1-F6 bindings | F1 to F6 choose your messages, as in contest programs | Built | Settings, Contacts |
| Disable Tx after sending 73 | Sending goes off after each contact | Built | Settings, Sending. For one time: the tick with your contact on the main screen |
| CW ID after 73 | Your call sign in Morse after each contact | Built | Settings, Sending |
| Periodic CW ID interval | Your call sign in Morse every so many minutes | Built | Settings, Sending |
| Double-click on call sets Tx enable | A double-click on a station also turns sending on | Built | Settings, Sending |
| Calling CQ forces Call 1st | Goes back to "answer the first one" with each CQ | Left out | Not needed: your choice stays as you made it |

## Settings, Radio

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Rig | The model of your radio | Built | Settings, Radio, with a field to search in some 300 models |
| Poll Interval | How often to ask the radio for its frequency | Built | Settings, Radio |
| Serial Port, or Network Server | Where the radio is connected | Built | Settings, Radio |
| Baud Rate | The speed of that port | Built | Settings, Radio |
| Data Bits | Detail of the port | Built | Settings, Radio, The cable |
| Stop Bits | Detail of the port | Built | Settings, Radio, The cable |
| Handshake | Detail of the port | Built | Settings, Radio, The cable |
| Force Control Lines, DTR | Keeps this wire on or off, for an interface that needs it | Built | Settings, Radio, The cable |
| Force Control Lines, RTS | The same for the other wire | Built | Settings, Radio, The cable |
| PTT Method | What makes the radio transmit: its VOX, a command, or a wire | Built | Settings, Radio |
| PTT Port | The port with that wire | Built | Settings, Radio |
| Transmit Audio Source | Whether the radio takes the sound from its rear or its front | Built | Settings, Radio |
| Mode | Sets the radio to USB, or USB data | Built | Settings, Radio |
| Split Operation | Keeps your tones where the radio sends them cleanly | Built | Settings, Radio |
| Test CAT | Tries the link with the radio | Built | Settings, Radio |
| Test PTT | Makes the radio transmit for a moment | Built | Settings, Radio. For one second, and only with sending on |
| Hamlib 64-bit or 32-bit | Which kind of Hamlib to use | Not applicable | This program is only made for Windows with 64 bits |
| Update Hamlib | Downloads Hamlib | Built | Settings, Radio, and the first start: a button when it is missing or damaged. Always the version that was tried here |
| Revert Update | Goes back to the older Hamlib | Left out | Not needed: a newer one only comes when you put it next to the program yourself |

## Settings, Audio

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Input | The device that the sound of the radio comes from | Built | Settings, Listening. Or ShackPatch |
| Input channel | Left, right, or both | Built | Settings, Listening |
| Output | The device that your sound goes to | Built | Settings, Sending. Or ShackPatch |
| Output channel | Left, right, or both | Built | Settings, Sending |
| Save Directory | The folder for recordings | Built | Settings, Listening |
| AzEl Directory | The folder for the direction of the moon | Left out | It is for the moon, and this program does not know where the moon is |
| Remember power settings by band, Transmit | Another loudness for each band | Built | Settings, Sending |
| Remember power settings by band, Tune | The same for the tone for tuning | Built | Settings, Sending |

## Settings, Tx Macros

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Add | Keeps a text of your own | Built | Settings, Contacts |
| Delete | Takes it out again | Built | Settings, Contacts |
| Drag a line up or down | The order of your texts | Built | Settings, Contacts, with two arrows |

## Settings, Reporting

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Prompt me to log QSO | Shows a form after each contact | Built | Settings, Log |
| Log automatically | Each contact goes in the log by itself | Built | Settings, Log. Not only in contests |
| Convert mode to RTTY | For logging programs that do not know FT8 | Built | Settings, Log |
| dB reports to comments | The reports also in the comment | Built | Settings, Log |
| Clear DX call and grid after logging | Empties the fields after a contact | Built | Always so |
| Op Call | Who is at the radio, if that is not you | Built | Settings, Your station |
| Enable PSK Reporter Spotting | Tells a website with a map which stations you hear | Built | Settings, Other programs. Off until you turn it on |
| Use TCP/IP connection | A steadier way to reach that website | Built | Settings, Other programs |
| UDP Server | Where GridTracker, JTAlert or Log4OM listens | Built | Settings, Other programs |
| UDP Server port number | The number of its port | Built | Settings, Other programs |
| Outgoing interfaces | Which network a message to a group of programs takes | Built | Settings, Other programs, when the address is one of a group |
| Multicast TTL | How many networks such a message may cross | Built | Settings, Other programs |
| Accept UDP requests | Those programs may ask for something, such as answering a station | Built | Settings, Other programs. They can never turn sending on |
| Notify on accepted UDP request | The taskbar blinks when they do | Built | Settings, Other programs |
| Accepted UDP request restores window | The window comes to the front | Built | Settings, Other programs |
| Enable logged contact ADIF broadcast | Each contact also goes to a logging program | Built | Settings, Other programs |
| N1MM Server name | Where that program is | Built | Settings, Other programs |
| N1MM Server port number | The number of its port | Built | Settings, Other programs |

## Settings, Frequencies

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Frequency Calibration, Slope | How far the dial of the radio is off, in parts per million | Built | Settings, Frequencies |
| Frequency Calibration, Intercept | How far it is off, in Hz | Built | Settings, Frequencies |
| Working Frequencies: Insert | Adds a frequency for a mode | Built | Settings, Frequencies |
| Working Frequencies: Delete | Takes one out | Built | Settings, Frequencies |
| Working Frequencies: IARU Region | Shows it only in your part of the world | Built | Settings, Frequencies |
| Working Frequencies: Description | Your note with it | Built | Settings, Frequencies |
| Working Frequencies: Preferred | The first choice on a band | Built | Settings, Frequencies |
| Working Frequencies: Start and End | Shows it only for some days, as for an expedition | Built | Settings, Frequencies, the button with the calendar |
| Working Frequencies: Reset | Back to the usual list | Built | Settings, Frequencies |
| Working Frequencies: Load, Merge, Save as | Keeps the list in a file, or takes one over | Built | Settings, Frequencies, under the list. In the kind of file that both programs read (.qrg.json) |
| Station Information: Offset | How much a transverter moves the frequency | Built | Settings, Frequencies |
| Station Information: Antenna Description | Your antenna on each band | Built | Settings, Frequencies |

## Settings, Colors

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Decode Highlighting | Which messages get a colour, which colour, and what goes first | Built | Settings, What is new: the same 16 kinds, and one for who is already in your log |
| Foreground color | A colour for the letters too | Left out | On purpose: letters stay black or white, so they can always be read |
| Reset Highlighting | Back to the usual colours | Built | Settings, What is new |
| Highlight by Mode | Counts FT8 and FT4 apart | Built | Settings, What is new |
| Only grid Fields sought | Only the first two letters of a locator count | Built | Settings, What is new |
| Include extra WAE entities | Also countries that only count for European awards | Built | Settings, What is new |
| Highlight also messages with 73 or RR73 | Also marks stations that end a contact | Built | Settings, What is new |
| Rescan ADIF Log | Reads the log file again | Built | In the menu |
| Download Latest CTY.dat | Gets the newest list of countries | Built | Settings, What is new |
| Fetch Now | Gets the list of users of Logbook of the World | Built | Settings, What is new |
| Users CSV file URL | Where that list is | Left out | It is always the same address, so it is in the program |
| Age of last upload less than | Leaves out users who were away for long | Built | Settings, What is new |

## Settings, Advanced

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Tx Delay | The time between switching the radio and the sound | Built | Settings, Radio |
| Degrade S/N of .wav file | Adds noise to a recording, to test the decoder | Left out | Only for makers of decoders |
| Receiver bandwidth | Goes with the one above | Left out | Only for makers of decoders |
| Tone spacing x 2 | For special transmitters on long wave | Left out | FT8 sent like this can only be read by a special receiver |
| Tone spacing x 4 | The same, four times | Left out | The same |
| Waterfall spectra | Fewer false lines, or weaker signals, in the waterfall | Left out | One good choice is built in |
| Random erasure patterns | How hard the JT65 decoder tries | Built | Settings, Listening: how hard to look |
| Aggressive decoding level | How far the JT65 decoder may guess | Left out | Fixed: a message has to be far more likely than chance |
| Two-pass decoding | Looks for JT65 signals below others | Built | Always so, in all modes |
| NA VHF Contest | Contest with locators instead of reports | Built | Settings, Contest, expedition |
| WW Digi Contest | The same | Built | Settings, Contest, expedition |
| ARRL Digi Contest | The same | Built | Settings, Contest, expedition |
| CQ with individual contest name | Another word in your CQ than TEST | Built | Next to "Call CQ" |
| EU VHF Contest | Contest with a report, a number and a long locator | Built | Settings, Contest, expedition |
| ARRL Field Day | Contest with the class and the section of a station | Built | Settings, Contest, expedition |
| FT Roundup | Contest with a state or a number | Built | Settings, Contest, expedition |
| Fox | You are the rare station that answers many at once | Built | The menu, and Settings, Contest, expedition |
| Hound | You call such a station | Built | The menu, and Settings, Contest, expedition |
| SuperFox mode | The newer signal for the same | Left out | How it corrects errors is only written down in the source there, and its licence does not let us use that here. To send it as an expedition also takes a key from its makers. **Use another program for an expedition with SuperFox** |
| OTP | A code that shows that a Fox is real | Built | Settings, Contest, expedition |
| Show OTP messages | Checks that code, over the internet | Built | Settings, Contest, expedition. Off until you turn it on. The codes themselves are always in the list |
| Q65 Pileup | A short contact in Q65 | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| OK, Cancel | Keeps or forgets what you changed | Left out | Not needed: every change works at once, and wrong text is not taken |

## Main window, messages

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Band Activity | All messages | Built | Main screen, "All messages". The program opens with it, unless you choose another list in Settings, Look |
| Rx Frequency | Messages at the place where you listen, and those of your contact | Built | Main screen, "Near you" |
| Double-click on a message | Starts a contact with that station | Built | Main screen |
| Right-click on the lists | More to do, such as Erase | Built | Main screen, and copying a message |
| CQ only | Only stations that call CQ | Built | Main screen |
| Erase | Empties the lists | Built | In the menu |
| Decode | Decodes the last period again | Built | In the menu |
| Monitor | Starts listening | Built | Bottom of the main screen |
| Stop | Stops listening | Built | The same button |
| Log QSO | Puts the contact in the log | Built | In the menu |
| Enable Tx | Sending on or off | Built | Main screen, always in the same place |
| Halt Tx | Stops at once | Built | Main screen, and the Esc key |
| Tune | A steady tone, for tuning | Built | Main screen. It stops by itself after 12 seconds |
| Menus | Hides the menus, for more room | Not applicable | There is no row of menus to hide |
| Progress bar | How far the period is | Built | Main screen, at the top |
| Status bar | What the program does, and what you send | Built | Main screen, at the bottom and in the panel at the right |
| Watchdog countdown | How long until sending goes off by itself | Built | Main screen, in the last three minutes |

## Main window, frequency and level

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Band list | Another band or frequency. You can also type one | Built | Main screen |
| The round light | Shows if the link with the radio works | Built | Bottom of the main screen |
| Level meter | How loud the sound of the radio is | Built | Bottom of the main screen |
| Pwr | How loud your sound is | Built | Main screen, at the right |
| DX Call | The station that you want to call | Built | Main screen, Call a station |
| DX Grid | Its locator | Built | Taken from its messages, or from your log |
| Az and distance | Where to turn the antenna, and how far it is | Built | Main screen, with the contact |
| Lookup | Finds the locator of a station from before | Built | By itself, from the messages of today and your log |
| Add | Keeps the locator of a station | Built | By itself, with each contact in the log |
| Date and time | The time that all stations use | Built | Main screen, at the top, with a check of your clock |

## Main window, how you work

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Tx Hz | Your place in the waterfall | Built | Main screen |
| Rx Hz | Where you listen | Built | Click in the waterfall, or Settings, Sending |
| Tx to Rx frequency | Sends where you listen | Built | Right button in the waterfall |
| Rx to Tx frequency | Listens where you send | Built | Right button in the waterfall |
| Hold Tx Freq | You stay at your place, whoever you answer | Built | Main screen, the lock |
| Report | The report that you give | Built | Main screen, with the contact |
| Tx even/1st | Which half of the periods is yours | Built | Settings, Contacts, and keys. After a click on a station it is always right |
| Auto Seq | Goes on by itself when the other station answers | Built | Settings, Contacts. There a CQ of yours also goes on after a contact, and a station that you call is called until you stop |
| CQ: None, First, Max Dist | Who gets an answer after your CQ | Built | Next to "Call CQ". The strongest instead of the first |
| Best S+P | Answers a new country or call sign by itself | Left out | On purpose: you choose whom you answer. New ones do get a colour |
| Tx serial number | The number of your contact in a contest | Built | Settings, Contest, expedition. It goes up by itself |
| Tx CQ | Calls CQ on one frequency and works on another | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there. It is for MSK144 |
| FT8 | Goes to FT8 | Built | Main screen |
| FT4 | Goes to FT4 | Built | Main screen |
| H | Goes to Hound | Built | The menu, under Contest or expedition |
| MSK | Goes to MSK144 | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| Q65 | Goes to Q65 | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| JT65 | Goes to JT65 | Built | Main screen, the button for the slow modes |

## Main window, your messages

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Generate Std Msgs | Makes the usual messages for a contact | Built | By itself |
| Next | Which message goes out in the next period | Built | Main screen: click on a message |
| Now | The same, but at once | Built | Alt+1 to Alt+6 |
| Tx 1 to 4 and Tx 6, the text | Changing the usual messages by hand | Left out | They are always right by themselves. For another text there is "Send a text" |
| Tx 5 | A text of your own, at most 13 characters | Built | Main screen, Send a text |
| Double-click on Tx 4 | RR73 instead of RRR | Built | Settings, Contacts |
| Double-click on Tx 1 | Answers with a report, without your locator | Built | Settings, Contacts |

## Main window, for Fox

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| List of callers | Who calls you, and in what order | Built | The main screen of the Fox. It can be in seven orders |
| List of contacts | How many you answer at once | Built | On the right, as the Fox. One to five at once |
| CQ choice | Which CQ a Fox sends | Built | On the right, as the Fox: everybody, a continent or a digit. "Come to this frequency" is not there: use a text of your own |
| More CQs | A CQ between the other messages | Built | Settings, Contest, expedition |
| Free Text, Send msg | A text from a Fox | Built | Settings, Contest, expedition, and "Send a text" |
| Allow Dupes | Works a station twice | Built | Settings, Contest, expedition |
| Reset | Empties those lists | Built | The button "Stop, and forget who was next" |
| Rx All Freqs | A Hound hears the other Hounds too | Built | Settings, Contest, expedition |

## Main window, for other modes

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Submode | A wider or narrower kind of the same mode | Built | Main screen, the button for the slow modes |
| T/R | How long a period is | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there. The other modes have one length |
| F Tol | How far around your place to look | Built | Settings, Listening, Slow modes |
| Sync | How sure the decoder has to be | Left out | Fixed: a message has to be far more likely than chance |
| Max Drift | For signals that move | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| NB | Takes out clicks from the noise | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| F Low, F High | Which part to look in | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| Sh, Tx6 | Very short messages | Left out | Two-tone messages, only used for the moon, and this program does not know where the moon is. The report OOO is read, and can be sent as a text of your own |
| Fast | The fast kinds of JT9 | Left out | The slow kinds of JT9 are here. The fast ones need another decoder, and few people use them |
| SWL | Shows the short messages of others | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| Clear Avg | Begins again with adding up periods | Built | The menu, Clean up, and Settings, Listening, Slow modes |
| Echo Avg | How many echoes to add up | Left out | It is for the moon, and this program does not know where the moon is |
| Measure | Keeps numbers for calibration | Built | Settings, Frequencies |
| WSPR and FST4W frequencies | Where WSPR sends and listens | Built | Main screen: your place in the waterfall. For FST4W it is not here |
| Tx Pct, Round Robin, Tx Next | How often WSPR sends | Built | Main screen, in WSPR. Taking turns with others (Round Robin) is only for FST4W, and not here |
| Band Hopping Schedule | WSPR on another band at each time of day | Built | Settings, Sending, WSPR: another band in every period. One list for the whole day, and not one for each part of it |
| Upload spots | Tells WSPRnet what you hear | Built | Settings, Other programs, WSPRnet. Off until you turn it on |
| WSPR messages | What is in a WSPR message | Built | Main screen, in WSPR, and Settings, Sending |

## Menu File

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Open | Decodes a recording | Built | In the menu, or drop the file on the window |
| Open next in directory | The next recording in the folder | Built | In the menu |
| Decode remaining files in directory | All other recordings in the folder | Built | In the menu |
| Delete all *.wav files in SaveDir | Deletes your recordings | Built | In the menu, Clean up. Only recordings that the program made |
| Erase ALL.TXT | Deletes the text file with all messages | Built | In the menu, Clean up |
| Erase wsjtx_log.adi | Begins a new log | Built | In the menu, Clean up. The old one is kept |
| Erase WSPR hashtable | Forgets call signs in WSPR | Built | The menu, Clean up: forget what was heard before |
| Erase list of Q65 callers | Forgets callers in Q65 | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| Reset Cabrillo log | Begins a new contest log | Built | Settings, Contest, expedition: "Begin a new contest". Nothing goes out of the log |
| Export Cabrillo log | Makes the file to send in after a contest | Built | Log, during a contest |
| Open log directory | Opens the folder with your files | Built | In the menu |
| Settings | Opens the settings | Built | In the menu, with a field to search in all of them |
| Exit | Closes the program | Built | The cross of the window |

## Menu Configurations

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Switch To | Another set of settings, for example for portable | Built | In the menu, and Settings, Your station |
| Clone | Makes a copy of a set | Built | Settings, Your station |
| Clone Into | Copies the settings of now into another set | Built | Settings, Your station |
| Reset | Puts a set back as at the first start | Built | Settings, Your station |
| Rename | Another name for a set | Built | Settings, Your station |
| Delete | Deletes a set | Built | Settings, Your station |

## Menu View

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Waterfall | Shows the waterfall | Built | Always on the main screen |
| Active Stations | A list of stations that you can call now | Built | Main screen, "Calling now" |
| Color highlighting scheme | Shows what the colours mean | Built | Settings, What is new. The message itself tells it too |
| SWL Mode | Hides everything but the messages | Left out | The buttons take little room here |
| Contest log | The log of a contest | Built | Log: the count of the contest is above it |
| Fox log | The log of a Fox | Built | Log. Contacts as Fox are marked in the file |
| Astronomical data | Where the moon and the sun are | Left out | It is for the moon, and this program does not know where the moon is |
| Message averaging | Which periods were added up | Left out | Periods are added up by themselves. There is nothing to choose, so there is no window for it |
| Echo Graph | A picture of your echoes from the moon | Left out | It is for the moon, and this program does not know where the moon is |
| Fast Graph | A picture of very short signals | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| Message Creator | Makes short codes, such as "call me on 40 m" | Left out | Only some programs understand those codes. "Send a text" works for everybody |
| QSY Monitor | Shows such codes | Left out | The same |
| Enable Message Popups | Shows such a code in a window | Left out | The same |

## Menu Mode

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| FT8 | The mode that nearly everybody uses | Built | Main screen |
| FT4 | Twice as fast, for contests | Built | Main screen |
| FST4 | For long wave | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| FST4W | For long wave, without contacts | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| JT4 | For very high bands | Built | Main screen, the button for the slow modes |
| JT9 | Slow and narrow | Built | Main screen, the button for the slow modes |
| JT65 | For contacts by the moon | Built | Main screen, the button for the slow modes |
| Q65 | For difficult paths on VHF | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| MSK144 | For contacts by falling stars | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| WSPR | Shows how far a very weak signal goes | Built | Main screen, the button for the slow modes |
| Echo | Hears your own echo from the moon | Left out | It is for the moon, and this program does not know where the moon is |
| FreqCal | Measures how far the dial of the radio is off | Built | Settings, Frequencies: one station at a time |

## Menu Decode

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Fast, Normal, Deep | How hard to look for messages | Built | Settings, Listening |
| Enable AP | Uses what is known of your contact to read weaker answers | Built | Always so in FT8 and FT4, without a switch |
| Enable AP for DX Call | The same, with the call sign of the other station | Built | Always so in FT8 and FT4 |
| Enable AP (JT65) | The same for JT65 | Built | Always so in JT65, JT9 and JT4 |
| Averaging | Adds up periods for a very weak signal | Built | Always so in JT65, JT9 and JT4 |
| Enable deep search | Compares with call signs that are known | Built | Always so in JT65, JT9 and JT4, with the call signs that were heard before |

## Menu Save

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| None, Save decoded, Save all | Which periods to keep as a recording | Built | Settings, Listening |
| ALL.TXT | A text file with all messages, one for each year or month | Built | Settings, Log |

## Menu Tools

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Reference spectrum | Measures your receiver, for an even waterfall | Left out | "Make the noise even" does that without measuring |
| Phase response, Equalization tools | Makes up for the filter of a radio, for MSK144 | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| Frequency calibration | Finds the numbers for calibration | Built | Settings, Frequencies |

## Menu Help

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Keyboard shortcuts | A list of the keys | Built | Settings, This program, or F1. The keys are the same as there |
| Special mouse commands | What the mouse can do | Built | The same list |
| About, Copyright notice | The version and the licence | Built | Settings, This program |
| User Guide | How everything works | Built | The menu, Guide. It is in the program itself, in two languages |
| Release Notes | What is new | Built | Settings, This program, Newer versions: opens the page of this version in your browser |
| Download Samples | Gets recordings to try the program with | Built | The menu, Listen to an example: one of FT8 and one of FT4 |
| Type 1 prefixes and suffixes | For call signs in JT65 and older | Built | Not a list to look at: type the call sign as it is, and the program sends it in the right way |
| Other guides | Papers about that program itself | Not applicable | They are about another program |

## Waterfall window

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Waterfall | What is on the band. A click sets your place | Built | Main screen |
| Bins/Pixel | Zooms in or out | Built | Settings, Look: from and to |
| Start | Where the picture begins | Built | Settings, Look |
| N Avg | How fast it runs | Built | Settings, Look |
| Palette | Its colours | Built | Settings, Look: four sets of colours |
| Adjust | Colours that you made yourself | Left out | Four good sets are enough |
| Flatten | Makes the noise even | Built | Settings, Look |
| Ref Spec | Uses the measured spectrum of your receiver | Left out | "Make the noise even" does that without measuring |
| Waterfall gain | Contrast | Built | Settings, Look |
| Waterfall zero | Brightness | Built | Settings, Look |
| Current, Cumulative | A line with the strength, of now or of a while | Built | Settings, Look |
| Spectrum gain and zero | The size of that line | Left out | It fits by itself |
| Spec | How much room that line gets | Left out | It is drawn over the waterfall, and takes no room |
| Smooth | Makes that line smoother | Left out | For one graph of JT4, that is not here |
| Split | Where JT65 ends and JT9 begins | Left out | JT65 and JT9 are looked for one at a time |
| Controls | Hides the buttons of the waterfall | Not applicable | There are none in the way |

## Log QSO window

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Call | The other station | Built | The form for the log |
| Start, End | When the contact was | Built | The form for the log |
| Mode, Band | Where it was | Built | Filled in, not to be changed |
| Rpt Sent, Rpt Rcvd | The reports | Built | The form for the log |
| Grid | Their locator | Built | The form for the log |
| Name | Their name | Built | The form for the log |
| Tx power | Your power | Built | The form for the log |
| Comments | Your comment | Built | The form for the log |
| Operator | Who was at the radio | Built | The form for the log |
| Exch sent, Exch rcvd | What you gave and got in a contest | Built | The form for the log |
| Prop Mode | How the signal travelled | Built | The form for the log |
| Retain | The same again next time | Built | Settings, Log, Always in the log |
| OK, Cancel | Puts it in the log or not | Built | The form for the log |

## Active Stations window

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| The list | Stations, with distance. A click answers | Built | Main screen, "Calling now" |
| Ready only | Only stations that you can call now | Built | That is what "Calling now" shows |
| Wanted only | Only stations that are new for you | Built | The tick "Only new" above that list |
| Max age, Max number | How long a station stays in the list | Left out | A station goes when it stops calling |
| Score, Rate, Band changes | How you do in a contest | Built | Log, during a contest. NA VHF is not counted |

## Contest windows

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Number of contacts | How many contacts in the contest | Built | Log, during a contest |
| Export Cabrillo, 14 fields | What the makers of a contest want to know of you | Built | Settings, Contest, expedition |

## Windows for other modes

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Doppler tracking | Follows a signal that came by the moon | Left out | It is for the moon, and this program does not know where the moon is |
| RIT, Dither | Details of the same | Left out | It is for the moon, and this program does not know where the moon is |
| Message averaging | Which periods were added up | Left out | Periods are added up by themselves |
| Fast Graph | A picture of very short signals, with its sliders | Not yet | Not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there |
| Echo Graph | A picture of echoes, with its sliders | Left out | It is for the moon, and this program does not know where the moon is |

## Message windows

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Reply Yes or No | Answers a short code | Left out | Only some programs understand those codes |
| Message Creator, 82 buttons | Makes a code for a band, a mode or a remark | Left out | The same |
| QSY Monitor | Shows those codes | Left out | The same |

## Keys and more

| There | What it does | State | Here: where, when or why |
|---|---|---|---|
| Keys | 35 keys, for people who like them | Built | Settings, This program, Keys |
| Network messages | So that GridTracker, JTAlert and Log4OM understand this program | Built | Settings, Other programs |
| Other languages | The texts of the screens, in nine languages besides English | Built | Settings, Look, and at the first start: English and Dutch. Dutch is not there, and those nine are not here |
| --rig-name | Two copies of the program at once, for two radios | Built | Settings, This program, or start it with the same --rig-name. Both use one log |
