"""Makes OPTIONS.md: every option of WSJT-X 2.7.0, and what this program does with it.

    python tools/options.py                       write the file
    python tools/options.py --check [SOURCE]      fail if the file is not up to date

With SOURCE, the folder with its source, it also fails if one of the buttons, boxes, fields or menu
items in its windows (*.ui) is not in the table below, or is in it twice.

One line is one option. Four round buttons that choose one thing are one line, and so is a label with its field.
"""

import sys
import xml.etree.ElementTree as ET
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "OPTIONS.md"

B, P, N, L = "built", "not yet", "not applicable", "left out"

# The steps after this version.
S3 = "not yet: it belongs to FST4, Q65 or MSK144, and their tables are only published there"
MOON = "for the moon, and this program does not know where the moon is"

# One line each: the names in the source | the name on the screen | what it does | state | where it is, when, or why.
# A window begins with "#". A name after "+" is not a control in a .ui file, so it is not checked.
TABLE = f"""
# Settings, General | Configuration.ui
callsign_line_edit | My Call | Your call sign | {B} | Settings, Your station
grid_line_edit | My Grid | Your locator | {B} | Settings, Your station
use_dynamic_grid | AutoGrid | Another program, such as one with a GPS, may change your locator | {B} | Settings, Other programs, with "They may ask for something"
region_combo_box | IARU Region | Your part of the world, for the right frequencies | {B} | Settings, Your station
type_2_msg_gen_combo_box | Message generation for type 2 callsigns | Which messages carry the whole of a call sign like PJ4/K1ABC | {L} | One way that works is chosen for you: such a call sign goes in every message, without a locator
font_push_button | Font | The letters of the program | {B} | Settings, Look: three sizes. The kind of letter stays the same
decoded_text_font_push_button | Decoded Text Font | The letters of the messages | {B} | Settings, Look: their size
insert_blank_check_box | Blank line between decoding periods | A line between the periods in the list | {B} | Settings, Look
miles_check_box | Display distance in miles | Miles instead of kilometres | {B} | Settings, Look
cbHighlightDXgrid | Highlight DX Grid in message | Marks the locator of the station of now in every message | {B} | Settings, Look
cbHighlightDXcall | Highlight DX Call in message | Marks the call sign of the station of now in every message | {B} | Settings, Look
ppfx_check_box | Show principal prefix instead of country name | PA instead of Netherlands | {B} | Settings, Look
decodes_from_top_check_box | Start new period decodes at top | The newest messages at the top | {B} | Settings, Look
TX_messages_check_box | Tx messages to Rx frequency window | Your own messages between those you hear | {B} | Always so
DXCC_check_box | Show DXCC, grid and worked-before status | Shows the country, and what is new for you | {B} | Settings, Look and What is new
decode_at_52s_check_box | Decode after EME delay | Waits longer, for a signal that came by the moon | {B} | Always so in JT65 and JT4
tx_watchdog_spin_box | Tx watchdog | Sending goes off when nobody touched the program for some minutes | {B} | Settings, Sending
enable_VHF_features_check_box | Enable VHF and submode features | Shows what JT4, JT65 and Q65 need on VHF | {B} | Main screen, the button for the slow modes: always there
single_decode_check_box | Single decode | Looks for one signal instead of all | {B} | Settings, Listening, Slow modes: only look near the place where you listen
tx_QSY_check_box | Allow Tx frequency changes while transmitting | The dial may change while a message goes out | {L} | On purpose: a change of band stops the message first, so that nothing goes out on the wrong band
monitor_off_check_box | Monitor off at startup | Does not listen until you say so | {B} | Settings, Listening
monitor_last_used_check_box | Monitor returns to last used frequency | Sets the radio to the frequency of last time | {B} | Settings, Radio
alternate_bindings_check_box | Alternate F1-F6 bindings | F1 to F6 choose your messages, as in contest programs | {B} | Settings, Contacts
disable_TX_on_73_check_box | Disable Tx after sending 73 | Sending goes off after each contact | {B} | Settings, Sending. For one time: the tick with your contact on the main screen
CW_id_after_73_check_box | CW ID after 73 | Your call sign in Morse after each contact | {B} | Settings, Sending
CW_id_interval_spin_box | Periodic CW ID interval | Your call sign in Morse every so many minutes | {B} | Settings, Sending
quick_call_check_box | Double-click on call sets Tx enable | A double-click on a station also turns sending on | {B} | Settings, Sending
force_call_1st_check_box | Calling CQ forces Call 1st | Goes back to "answer the first one" with each CQ | {L} | Not needed: your choice stays as you made it

# Settings, Radio | Configuration.ui
rig_combo_box | Rig | The model of your radio | {B} | Settings, Radio, with a field to search in some 300 models
CAT_poll_interval_spin_box | Poll Interval | How often to ask the radio for its frequency | {B} | Settings, Radio
CAT_port_combo_box | Serial Port, or Network Server | Where the radio is connected | {B} | Settings, Radio
CAT_serial_baud_combo_box | Baud Rate | The speed of that port | {B} | Settings, Radio
CAT_default_bit_radio_button CAT_7_bit_radio_button CAT_8_bit_radio_button | Data Bits | Detail of the port | {B} | Settings, Radio, The cable
CAT_default_stop_bit_radio_button CAT_one_stop_bit_radio_button CAT_two_stop_bit_radio_button | Stop Bits | Detail of the port | {B} | Settings, Radio, The cable
CAT_handshake_default_radio_button CAT_handshake_none_radio_button CAT_handshake_xon_radio_button CAT_handshake_hardware_radio_button | Handshake | Detail of the port | {B} | Settings, Radio, The cable
force_DTR_combo_box | Force Control Lines, DTR | Keeps this wire on or off, for an interface that needs it | {B} | Settings, Radio, The cable
force_RTS_combo_box | Force Control Lines, RTS | The same for the other wire | {B} | Settings, Radio, The cable
PTT_VOX_radio_button PTT_CAT_radio_button PTT_DTR_radio_button PTT_RTS_radio_button | PTT Method | What makes the radio transmit: its VOX, a command, or a wire | {B} | Settings, Radio
PTT_port_combo_box | PTT Port | The port with that wire | {B} | Settings, Radio
TX_source_data_radio_button TX_source_mic_radio_button | Transmit Audio Source | Whether the radio takes the sound from its rear or its front | {B} | Settings, Radio
mode_none_radio_button mode_USB_radio_button mode_data_radio_button | Mode | Sets the radio to USB, or USB data | {B} | Settings, Radio
split_none_radio_button split_rig_radio_button split_emulate_radio_button | Split Operation | Keeps your tones where the radio sends them cleanly | {B} | Settings, Radio
test_CAT_push_button | Test CAT | Tries the link with the radio | {B} | Settings, Radio
test_PTT_push_button | Test PTT | Makes the radio transmit for a moment | {B} | Settings, Radio. For one second, and only with sending on
rbHamlib64 rbHamlib32 | Hamlib 64-bit or 32-bit | Which kind of Hamlib to use | {N} | This program is only made for Windows with 64 bits
hamlib_download_button | Update Hamlib | Downloads Hamlib | {B} | Settings, Radio, and the first start: a button when it is missing or damaged. Always the version that was tried here
revert_update_button | Revert Update | Goes back to the older Hamlib | {L} | Not needed: a newer one only comes when you put it next to the program yourself

# Settings, Audio | Configuration.ui
sound_input_combo_box | Input | The device that the sound of the radio comes from | {B} | Settings, Listening. Or ShackPatch
sound_input_channel_combo_box | Input channel | Left, right, or both | {B} | Settings, Listening
sound_output_combo_box | Output | The device that your sound goes to | {B} | Settings, Sending. Or ShackPatch
sound_output_channel_combo_box | Output channel | Left, right, or both | {B} | Settings, Sending
save_path_select_push_button | Save Directory | The folder for recordings | {B} | Settings, Listening
azel_path_select_push_button | AzEl Directory | The folder for the direction of the moon | {L} | It is {MOON}
checkBoxPwrBandTxMemory | Remember power settings by band, Transmit | Another loudness for each band | {B} | Settings, Sending
checkBoxPwrBandTuneMemory | Remember power settings by band, Tune | The same for the tone for tuning | {B} | Settings, Sending

# Settings, Tx Macros | Configuration.ui
add_macro_line_edit add_macro_push_button | Add | Keeps a text of your own | {B} | Settings, Contacts
delete_macro_push_button | Delete | Takes it out again | {B} | Settings, Contacts
+drag | Drag a line up or down | The order of your texts | {B} | Settings, Contacts, with two arrows

# Settings, Reporting | Configuration.ui
prompt_to_log_check_box | Prompt me to log QSO | Shows a form after each contact | {B} | Settings, Log
cbAutoLog | Log automatically | Each contact goes in the log by itself | {B} | Settings, Log. Not only in contests
log_as_RTTY_check_box | Convert mode to RTTY | For logging programs that do not know FT8 | {B} | Settings, Log
report_in_comments_check_box | dB reports to comments | The reports also in the comment | {B} | Settings, Log
clear_DX_check_box | Clear DX call and grid after logging | Empties the fields after a contact | {B} | Always so
opCallEntry | Op Call | Who is at the radio, if that is not you | {B} | Settings, Your station
psk_reporter_check_box | Enable PSK Reporter Spotting | Tells a website with a map which stations you hear | {B} | Settings, Other programs. Off until you turn it on
psk_reporter_tcpip_check_box | Use TCP/IP connection | A steadier way to reach that website | {B} | Settings, Other programs
udp_server_line_edit | UDP Server | Where GridTracker, JTAlert or Log4OM listens | {B} | Settings, Other programs
udp_server_port_spin_box | UDP Server port number | The number of its port | {B} | Settings, Other programs
udp_interfaces_combo_box | Outgoing interfaces | Which network a message to a group of programs takes | {B} | Settings, Other programs, when the address is one of a group
udp_TTL_spin_box | Multicast TTL | How many networks such a message may cross | {B} | Settings, Other programs
accept_udp_requests_check_box | Accept UDP requests | Those programs may ask for something, such as answering a station | {B} | Settings, Other programs. They can never turn sending on
udpWindowToFront | Notify on accepted UDP request | The taskbar blinks when they do | {B} | Settings, Other programs
udpWindowRestore | Accepted UDP request restores window | The window comes to the front | {B} | Settings, Other programs
enable_n1mm_broadcast_check_box | Enable logged contact ADIF broadcast | Each contact also goes to a logging program | {B} | Settings, Other programs
n1mm_server_name_line_edit | N1MM Server name | Where that program is | {B} | Settings, Other programs
n1mm_server_port_spin_box | N1MM Server port number | The number of its port | {B} | Settings, Other programs

# Settings, Frequencies | Configuration.ui
calibration_slope_ppm_spin_box | Frequency Calibration, Slope | How far the dial of the radio is off, in parts per million | {B} | Settings, Frequencies
calibration_intercept_spin_box | Frequency Calibration, Intercept | How far it is off, in Hz | {B} | Settings, Frequencies
+insert | Working Frequencies: Insert | Adds a frequency for a mode | {B} | Settings, Frequencies
+delete | Working Frequencies: Delete | Takes one out | {B} | Settings, Frequencies
+region | Working Frequencies: IARU Region | Shows it only in your part of the world | {B} | Settings, Frequencies
+description | Working Frequencies: Description | Your note with it | {B} | Settings, Frequencies
+preferred | Working Frequencies: Preferred | The first choice on a band | {B} | Settings, Frequencies
+dates | Working Frequencies: Start and End | Shows it only for some days, as for an expedition | {B} | Settings, Frequencies, the button with the calendar
+reset | Working Frequencies: Reset | Back to the usual list | {B} | Settings, Frequencies
+files | Working Frequencies: Load, Merge, Save as | Keeps the list in a file, or takes one over | {B} | Settings, Frequencies, under the list. In the kind of file that both programs read (.qrg.json)
+offset | Station Information: Offset | How much a transverter moves the frequency | {B} | Settings, Frequencies
+antenna | Station Information: Antenna Description | Your antenna on each band | {B} | Settings, Frequencies

# Settings, Colors | Configuration.ui
highlighting_list_view | Decode Highlighting | Which messages get a colour, which colour, and what goes first | {B} | Settings, What is new: the same 16 kinds, and one for who is already in your log
+foreground | Foreground color | A colour for the letters too | {L} | On purpose: letters stay black or white, so they can always be read
reset_highlighting_to_defaults_push_button | Reset Highlighting | Back to the usual colours | {B} | Settings, What is new
highlight_by_mode_check_box | Highlight by Mode | Counts FT8 and FT4 apart | {B} | Settings, What is new
only_fields_check_box | Only grid Fields sought | Only the first two letters of a locator count | {B} | Settings, What is new
include_WAE_check_box | Include extra WAE entities | Also countries that only count for European awards | {B} | Settings, What is new
highlight_73_check_box | Highlight also messages with 73 or RR73 | Also marks stations that end a contact | {B} | Settings, What is new
rescan_log_push_button | Rescan ADIF Log | Reads the log file again | {B} | In the menu
CTY_download_button | Download Latest CTY.dat | Gets the newest list of countries | {B} | Settings, What is new
LotW_CSV_fetch_push_button | Fetch Now | Gets the list of users of Logbook of the World | {B} | Settings, What is new
LotW_CSV_URL_line_edit | Users CSV file URL | Where that list is | {L} | It is always the same address, so it is in the program
LotW_days_since_upload_spin_box | Age of last upload less than | Leaves out users who were away for long | {B} | Settings, What is new

# Settings, Advanced | Configuration.ui
sbTxDelay | Tx Delay | The time between switching the radio and the sound | {B} | Settings, Radio
sbDegrade | Degrade S/N of .wav file | Adds noise to a recording, to test the decoder | {L} | Only for makers of decoders
sbBandwidth | Receiver bandwidth | Goes with the one above | {L} | Only for makers of decoders
cbx2ToneSpacing | Tone spacing x 2 | For special transmitters on long wave | {L} | FT8 sent like this can only be read by a special receiver
cbx4ToneSpacing | Tone spacing x 4 | The same, four times | {L} | The same
rbLowSidelobes rbMaxSensitivity | Waterfall spectra | Fewer false lines, or weaker signals, in the waterfall | {L} | One good choice is built in
sbNtrials | Random erasure patterns | How hard the JT65 decoder tries | {B} | Settings, Listening: how hard to look
sbAggressive | Aggressive decoding level | How far the JT65 decoder may guess | {L} | Fixed: a message has to be far more likely than chance
cbTwoPass | Two-pass decoding | Looks for JT65 signals below others | {B} | Always so, in all modes
rbNA_VHF_Contest | NA VHF Contest | Contest with locators instead of reports | {B} | Settings, Contest, expedition
rbWW_DIGI | WW Digi Contest | The same | {B} | Settings, Contest, expedition
rbARRL_Digi | ARRL Digi Contest | The same | {B} | Settings, Contest, expedition
cbContestName Contest_Name | CQ with individual contest name | Another word in your CQ than TEST | {B} | Next to "Call CQ"
rbEU_VHF_Contest | EU VHF Contest | Contest with a report, a number and a long locator | {B} | Settings, Contest, expedition
rbField_Day Field_Day_Exchange | ARRL Field Day | Contest with the class and the section of a station | {B} | Settings, Contest, expedition
rbRTTY_Roundup RTTY_Exchange | FT Roundup | Contest with a state or a number | {B} | Settings, Contest, expedition
rbFox | Fox | You are the rare station that answers many at once | {B} | The menu, and Settings, Contest, expedition
rbHound | Hound | You call such a station | {B} | The menu, and Settings, Contest, expedition
cbSuperFox | SuperFox mode | The newer signal for the same | {L} | How it corrects errors is only written down in the source there, and its licence does not let us use that here. To send it as an expedition also takes a key from its makers. **Use another program for an expedition with SuperFox**
cbOTP OTPSeed sbOTPinterval | OTP | A code that shows that a Fox is real | {B} | Settings, Contest, expedition
cbShowOTP OTPUrl | Show OTP messages | Checks that code, over the internet | {B} | Settings, Contest, expedition. Off until you turn it on. The codes themselves are always in the list
rbQ65pileup | Q65 Pileup | A short contact in Q65 | {P} | {S3}
configuration_dialog_button_box | OK, Cancel | Keeps or forgets what you changed | {L} | Not needed: every change works at once, and wrong text is not taken

# Main window, messages | mainwindow.ui
decodedTextBrowser | Band Activity | All messages | {B} | Main screen, "All messages". The program opens with it, unless you choose another list in Settings, Look
decodedTextBrowser2 | Rx Frequency | Messages at the place where you listen, and those of your contact | {B} | Main screen, "Near you"
+doubleclick | Double-click on a message | Starts a contact with that station | {B} | Main screen
+rightclick | Right-click on the lists | More to do, such as Erase | {B} | Main screen, and copying a message
cbCQonly | CQ only | Only stations that call CQ | {B} | Main screen
EraseButton | Erase | Empties the lists | {B} | In the menu
DecodeButton | Decode | Decodes the last period again | {B} | In the menu
monitorButton | Monitor | Starts listening | {B} | Bottom of the main screen
stopButton | Stop | Stops listening | {B} | The same button
logQSOButton | Log QSO | Puts the contact in the log | {B} | In the menu
autoButton | Enable Tx | Sending on or off | {B} | Main screen, always in the same place
stopTxButton | Halt Tx | Stops at once | {B} | Main screen, and the Esc key
tuneButton | Tune | A steady tone, for tuning | {B} | Main screen. It stops by itself after 12 seconds
cbMenus | Menus | Hides the menus, for more room | {N} | There is no row of menus to hide
+progress | Progress bar | How far the period is | {B} | Main screen, at the top
+status | Status bar | What the program does, and what you send | {B} | Main screen, at the bottom and in the panel at the right
+wd | Watchdog countdown | How long until sending goes off by itself | {B} | Main screen, in the last three minutes

# Main window, frequency and level | mainwindow.ui
bandComboBox | Band list | Another band or frequency. You can also type one | {B} | Main screen
readFreq | The round light | Shows if the link with the radio works | {B} | Bottom of the main screen
signal_meter_widget | Level meter | How loud the sound of the radio is | {B} | Bottom of the main screen
outAttenuation | Pwr | How loud your sound is | {B} | Main screen, at the right
dxCallEntry | DX Call | The station that you want to call | {B} | Main screen, Call a station
dxGridEntry | DX Grid | Its locator | {B} | Taken from its messages, or from your log
+azimuth | Az and distance | Where to turn the antenna, and how far it is | {B} | Main screen, with the contact
lookupButton | Lookup | Finds the locator of a station from before | {B} | By itself, from the messages of today and your log
addButton | Add | Keeps the locator of a station | {B} | By itself, with each contact in the log
+clock | Date and time | The time that all stations use | {B} | Main screen, at the top, with a check of your clock

# Main window, how you work | mainwindow.ui
TxFreqSpinBox | Tx Hz | Your place in the waterfall | {B} | Main screen
RxFreqSpinBox | Rx Hz | Where you listen | {B} | Click in the waterfall, or Settings, Sending
pbR2T | Tx to Rx frequency | Sends where you listen | {B} | Right button in the waterfall
pbT2R | Rx to Tx frequency | Listens where you send | {B} | Right button in the waterfall
cbHoldTxFreq | Hold Tx Freq | You stay at your place, whoever you answer | {B} | Main screen, the lock
rptSpinBox | Report | The report that you give | {B} | Main screen, with the contact
txFirstCheckBox | Tx even/1st | Which half of the periods is yours | {B} | Settings, Contacts, and keys. After a click on a station it is always right
cbAutoSeq | Auto Seq | Goes on by itself when the other station answers | {B} | Settings, Contacts. There a CQ of yours also goes on after a contact, and a station that you call is called until you stop
respondComboBox | CQ: None, First, Max Dist | Who gets an answer after your CQ | {B} | Next to "Call CQ". The strongest instead of the first
pbBestSP | Best S+P | Answers a new country or call sign by itself | {L} | On purpose: you choose whom you answer. New ones do get a colour
sbSerialNumber | Tx serial number | The number of your contact in a contest | {B} | Settings, Contest, expedition. It goes up by itself
sbCQTxFreq cbCQTx | Tx CQ | Calls CQ on one frequency and works on another | {P} | {S3}. It is for MSK144
ft8Button | FT8 | Goes to FT8 | {B} | Main screen
ft4Button | FT4 | Goes to FT4 | {B} | Main screen
houndButton | H | Goes to Hound | {B} | The menu, under Contest or expedition
msk144Button | MSK | Goes to MSK144 | {P} | {S3}
q65Button | Q65 | Goes to Q65 | {P} | {S3}
jt65Button | JT65 | Goes to JT65 | {B} | Main screen, the button for the slow modes

# Main window, your messages | mainwindow.ui
genStdMsgsPushButton | Generate Std Msgs | Makes the usual messages for a contact | {B} | By itself
txrb1 txrb2 txrb3 txrb4 txrb5 txrb6 | Next | Which message goes out in the next period | {B} | Main screen: click on a message
txb1 txb2 txb3 txb4 txb5 txb6 | Now | The same, but at once | {B} | Alt+1 to Alt+6
tx1 tx2 tx3 tx4 tx6 | Tx 1 to 4 and Tx 6, the text | Changing the usual messages by hand | {L} | They are always right by themselves. For another text there is "Send a text"
tx5 | Tx 5 | A text of your own, at most 13 characters | {B} | Main screen, Send a text
+rrr | Double-click on Tx 4 | RR73 instead of RRR | {B} | Settings, Contacts
+tx1 | Double-click on Tx 1 | Answers with a report, without your locator | {B} | Settings, Contacts

# Main window, for Fox | mainwindow.ui
houndQueueTextBrowser comboBoxHoundSort sbNlist | List of callers | Who calls you, and in what order | {B} | The main screen of the Fox. It can be in seven orders
foxTxListTextBrowser sbNslots | List of contacts | How many you answer at once | {B} | On the right, as the Fox. One to five at once
comboBoxCQ | CQ choice | Which CQ a Fox sends | {B} | On the right, as the Fox: everybody, a continent or a digit. "Come to this frequency" is not there: use a text of your own
cbMoreCQs | More CQs | A CQ between the other messages | {B} | Settings, Contest, expedition
pbFreeText cbSendMsg | Free Text, Send msg | A text from a Fox | {B} | Settings, Contest, expedition, and "Send a text"
cbWorkDupes | Allow Dupes | Works a station twice | {B} | Settings, Contest, expedition
pbFoxReset | Reset | Empties those lists | {B} | The button "Stop, and forget who was next"
cbRxAll | Rx All Freqs | A Hound hears the other Hounds too | {B} | Settings, Contest, expedition

# Main window, for other modes | mainwindow.ui
sbSubmode | Submode | A wider or narrower kind of the same mode | {B} | Main screen, the button for the slow modes
sbTR | T/R | How long a period is | {P} | {S3}. The other modes have one length
sbFtol | F Tol | How far around your place to look | {B} | Settings, Listening, Slow modes
syncSpinBox | Sync | How sure the decoder has to be | {L} | Fixed: a message has to be far more likely than chance
sbMaxDrift | Max Drift | For signals that move | {P} | {S3}
sbNB | NB | Takes out clicks from the noise | {P} | {S3}
sbF_Low sbF_High | F Low, F High | Which part to look in | {P} | {S3}
cbShMsgs cbTx6 | Sh, Tx6 | Very short messages | {L} | Two-tone messages, only used {MOON}. The report OOO is read, and can be sent as a text of your own
cbFast9 | Fast | The fast kinds of JT9 | {L} | The slow kinds of JT9 are here. The fast ones need another decoder, and few people use them
cbSWL | SWL | Shows the short messages of others | {P} | {S3}
ClrAvgButton | Clear Avg | Begins again with adding up periods | {B} | The menu, Clean up, and Settings, Listening, Slow modes
sbEchoAvg | Echo Avg | How many echoes to add up | {L} | It is {MOON}
measure_check_box | Measure | Keeps numbers for calibration | {B} | Settings, Frequencies
WSPRfreqSpinBox sbFST4W_RxFreq sbFST4W_FTol sbTR_FST4W | WSPR and FST4W frequencies | Where WSPR sends and listens | {B} | Main screen: your place in the waterfall. For FST4W it is not here
sbTxPercent RoundRobin pbTxNext | Tx Pct, Round Robin, Tx Next | How often WSPR sends | {B} | Main screen, in WSPR. Taking turns with others (Round Robin) is only for FST4W, and not here
band_hopping_schedule_push_button | Band Hopping Schedule | WSPR on another band at each time of day | {B} | Settings, Sending, WSPR: another band in every period. One list for the whole day, and not one for each part of it
cbUploadWSPR_Spots | Upload spots | Tells WSPRnet what you hear | {B} | Settings, Other programs, WSPRnet. Off until you turn it on
WSPR_prefer_type_1_check_box cbNoOwnCall TxPowerComboBox | WSPR messages | What is in a WSPR message | {B} | Main screen, in WSPR, and Settings, Sending

# Menu File | mainwindow.ui
actionOpen | Open | Decodes a recording | {B} | In the menu, or drop the file on the window
actionOpen_next_in_directory | Open next in directory | The next recording in the folder | {B} | In the menu
actionDecode_remaining_files_in_directory | Decode remaining files in directory | All other recordings in the folder | {B} | In the menu
actionDelete_all_wav_files_in_SaveDir | Delete all *.wav files in SaveDir | Deletes your recordings | {B} | In the menu, Clean up. Only recordings that the program made
actionErase_ALL_TXT | Erase ALL.TXT | Deletes the text file with all messages | {B} | In the menu, Clean up
actionErase_wsjtx_log_adi | Erase wsjtx_log.adi | Begins a new log | {B} | In the menu, Clean up. The old one is kept
actionErase_WSPR_hashtable | Erase WSPR hashtable | Forgets call signs in WSPR | {B} | The menu, Clean up: forget what was heard before
actionErase_list_of_Q65_callers | Erase list of Q65 callers | Forgets callers in Q65 | {P} | {S3}
reset_cabrillo_log_action | Reset Cabrillo log | Begins a new contest log | {B} | Settings, Contest, expedition: "Begin a new contest". Nothing goes out of the log
actionExport_Cabrillo_log | Export Cabrillo log | Makes the file to send in after a contest | {B} | Log, during a contest
actionOpen_log_directory | Open log directory | Opens the folder with your files | {B} | In the menu
actionSettings | Settings | Opens the settings | {B} | In the menu, with a field to search in all of them
actionExit | Exit | Closes the program | {B} | The cross of the window

# Menu Configurations | no .ui file
+switch | Switch To | Another set of settings, for example for portable | {B} | In the menu, and Settings, Your station
+clone | Clone | Makes a copy of a set | {B} | Settings, Your station
+cloneinto | Clone Into | Copies the settings of now into another set | {B} | Settings, Your station
+resetset | Reset | Puts a set back as at the first start | {B} | Settings, Your station
+rename | Rename | Another name for a set | {B} | Settings, Your station
+deleteset | Delete | Deletes a set | {B} | Settings, Your station

# Menu View | mainwindow.ui
actionWide_Waterfall | Waterfall | Shows the waterfall | {B} | Always on the main screen
actionActiveStations | Active Stations | A list of stations that you can call now | {B} | Main screen, "Calling now"
actionColors | Color highlighting scheme | Shows what the colours mean | {B} | Settings, What is new. The message itself tells it too
actionSWL_Mode | SWL Mode | Hides everything but the messages | {L} | The buttons take little room here
contest_log_action | Contest log | The log of a contest | {B} | Log: the count of the contest is above it
fox_log_action | Fox log | The log of a Fox | {B} | Log. Contacts as Fox are marked in the file
actionAstronomical_data | Astronomical data | Where the moon and the sun are | {L} | It is {MOON}
actionMessage_averaging | Message averaging | Which periods were added up | {L} | Periods are added up by themselves. There is nothing to choose, so there is no window for it
actionEcho_Graph | Echo Graph | A picture of your echoes from the moon | {L} | It is {MOON}
actionFast_Graph | Fast Graph | A picture of very short signals | {P} | {S3}
actionQSYMessage_Creator | Message Creator | Makes short codes, such as "call me on 40 m" | {L} | Only some programs understand those codes. "Send a text" works for everybody
actionQSY_Monitor | QSY Monitor | Shows such codes | {L} | The same
actionEnable_QSY_Popups | Enable Message Popups | Shows such a code in a window | {L} | The same

# Menu Mode | mainwindow.ui
actionFT8 | FT8 | The mode that nearly everybody uses | {B} | Main screen
actionFT4 | FT4 | Twice as fast, for contests | {B} | Main screen
actionFST4 | FST4 | For long wave | {P} | {S3}
actionFST4W | FST4W | For long wave, without contacts | {P} | {S3}
actionJT4 | JT4 | For very high bands | {B} | Main screen, the button for the slow modes
actionJT9 | JT9 | Slow and narrow | {B} | Main screen, the button for the slow modes
actionJT65 | JT65 | For contacts by the moon | {B} | Main screen, the button for the slow modes
actionQ65 | Q65 | For difficult paths on VHF | {P} | {S3}
actionMSK144 | MSK144 | For contacts by falling stars | {P} | {S3}
actionWSPR | WSPR | Shows how far a very weak signal goes | {B} | Main screen, the button for the slow modes
actionEcho | Echo | Hears your own echo from the moon | {L} | It is {MOON}
actionFreqCal | FreqCal | Measures how far the dial of the radio is off | {B} | Settings, Frequencies: one station at a time

# Menu Decode | mainwindow.ui
actionQuickDecode actionMediumDecode actionDeepestDecode | Fast, Normal, Deep | How hard to look for messages | {B} | Settings, Listening
actionEnable_AP_FT8 | Enable AP | Uses what is known of your contact to read weaker answers | {B} | Always so in FT8 and FT4, without a switch
actionEnable_AP_DXcall | Enable AP for DX Call | The same, with the call sign of the other station | {B} | Always so in FT8 and FT4
actionEnable_AP_JT65 | Enable AP (JT65) | The same for JT65 | {B} | Always so in JT65, JT9 and JT4
actionInclude_averaging actionAuto_Clear_Avg | Averaging | Adds up periods for a very weak signal | {B} | Always so in JT65, JT9 and JT4
actionInclude_correlation | Enable deep search | Compares with call signs that are known | {B} | Always so in JT65, JT9 and JT4, with the call signs that were heard before

# Menu Save | mainwindow.ui
actionNone actionSave_decoded actionSave_all | None, Save decoded, Save all | Which periods to keep as a recording | {B} | Settings, Listening
actionDon_t_split_ALL_TXT actionSplit_ALL_TXT_yearly actionSplit_ALL_TXT_monthly actionDisable_writing_of_ALL_TXT | ALL.TXT | A text file with all messages, one for each year or month | {B} | Settings, Log

# Menu Tools | mainwindow.ui
actionMeasure_reference_spectrum actionErase_reference_spectrum | Reference spectrum | Measures your receiver, for an even waterfall | {L} | "Make the noise even" does that without measuring
actionMeasure_phase_response view_phase_response_action | Phase response, Equalization tools | Makes up for the filter of a radio, for MSK144 | {P} | {S3}
actionFrequency_calibration actionSolve_FreqCal | Frequency calibration | Finds the numbers for calibration | {B} | Settings, Frequencies

# Menu Help | mainwindow.ui
actionKeyboard_shortcuts | Keyboard shortcuts | A list of the keys | {B} | Settings, This program, or F1. The keys are the same as there
actionSpecial_mouse_commands | Special mouse commands | What the mouse can do | {B} | The same list
actionAbout actionCopyright_Notice okButton | About, Copyright notice | The version and the licence | {B} | Settings, This program
actionOnline_User_Guide actionLocal_User_Guide | User Guide | How everything works | {B} | The menu, Guide. It is in the program itself, in two languages
actionRelease_Notes | Release Notes | What is new | {B} | Settings, This program, Newer versions: opens the page of this version in your browser
download_samples_action | Download Samples | Gets recordings to try the program with | {B} | The menu, Listen to an example: one of FT8 and one of FT4
actionShort_list_of_add_on_prefixes_and_suffixes | Type 1 prefixes and suffixes | For call signs in JT65 and older | {B} | Not a list to look at: type the call sign as it is, and the program sends it in the right way
actionFT8_DXpedition_Mode_User_Guide actionSuperFox_User_Guide actionQSG_FST4 actionQSG_Q65 actionQSG_X250_M3 actionQuick_Start_Guide_to_WSJT_X_2_7_and_QMAP | Other guides | Papers about that program itself | {N} | They are about another program

# Waterfall window | widegraph.ui
widePlot | Waterfall | What is on the band. A click sets your place | {B} | Main screen
bppSpinBox | Bins/Pixel | Zooms in or out | {B} | Settings, Look: from and to
fStartSpinBox | Start | Where the picture begins | {B} | Settings, Look
waterfallAvgSpinBox | N Avg | How fast it runs | {B} | Settings, Look
paletteComboBox | Palette | Its colours | {B} | Settings, Look: four sets of colours
adjust_palette_push_button | Adjust | Colours that you made yourself | {L} | Four good sets are enough
cbFlatten | Flatten | Makes the noise even | {B} | Settings, Look
cbRef | Ref Spec | Uses the measured spectrum of your receiver | {L} | "Make the noise even" does that without measuring
gainSlider | Waterfall gain | Contrast | {B} | Settings, Look
zeroSlider | Waterfall zero | Brightness | {B} | Settings, Look
spec2dComboBox | Current, Cumulative | A line with the strength, of now or of a while | {B} | Settings, Look
gain2dSlider zero2dSlider | Spectrum gain and zero | The size of that line | {L} | It fits by itself
sbPercent2dPlot | Spec | How much room that line gets | {L} | It is drawn over the waterfall, and takes no room
smoSpinBox | Smooth | Makes that line smoother | {L} | For one graph of JT4, that is not here
fSplitSpinBox | Split | Where JT65 ends and JT9 begins | {L} | JT65 and JT9 are looked for one at a time
cbControls | Controls | Hides the buttons of the waterfall | {N} | There are none in the way

# Log QSO window | logqso.ui
call | Call | The other station | {B} | The form for the log
start_date_time end_date_time | Start, End | When the contact was | {B} | The form for the log
mode band | Mode, Band | Where it was | {B} | Filled in, not to be changed
sent rcvd | Rpt Sent, Rpt Rcvd | The reports | {B} | The form for the log
grid | Grid | Their locator | {B} | The form for the log
name | Name | Their name | {B} | The form for the log
txPower | Tx power | Your power | {B} | The form for the log
comments | Comments | Your comment | {B} | The form for the log
loggedOperator | Operator | Who was at the radio | {B} | The form for the log
exchSent exchRcvd | Exch sent, Exch rcvd | What you gave and got in a contest | {B} | The form for the log
comboBoxPropMode | Prop Mode | How the signal travelled | {B} | The form for the log
cbTxPower cbComments cbPropMode | Retain | The same again next time | {B} | Settings, Log, Always in the log
buttonBox | OK, Cancel | Puts it in the log or not | {B} | The form for the log

# Active Stations window | activeStations.ui
RecentStationsPlainTextEdit | The list | Stations, with distance. A click answers | {B} | Main screen, "Calling now"
cbReadyOnly | Ready only | Only stations that you can call now | {B} | That is what "Calling now" shows
cbWantedOnly | Wanted only | Only stations that are new for you | {B} | The tick "Only new" above that list
sbMaxAge sbMaxRecent | Max age, Max number | How long a station stays in the list | {L} | A station goes when it stops calling
score rate bandChanges | Score, Rate, Band changes | How you do in a contest | {B} | Log, during a contest. NA VHF is not counted

# Contest windows | CabrilloLogWindow.ui and ExportCabrillo.ui
nQSO_lineEdit | Number of contacts | How many contacts in the contest | {B} | Log, during a contest
location_line_edit contest_line_edit call_line_edit category_op_line_edit category_xmtr_line_edit category_pwr_line_edit category_assisted_line_edit category_band_line_edit claimed_line_edit operators_line_edit club_line_edit name_line_edit addr_1_line_edit addr_2_line_edit | Export Cabrillo, 14 fields | What the makers of a contest want to know of you | {B} | Settings, Contest, expedition

# Windows for other modes | astro.ui, messageaveraging.ui, fastgraph.ui, echograph.ui
rbFullTrack rbOwnEcho rbConstFreqOnMoon rbOnDxEcho rbCallDx rbNoDoppler cbDopplerTracking | Doppler tracking | Follows a signal that came by the moon | {L} | It is {MOON}
sbRIT cbDither | RIT, Dither | Details of the same | {L} | It is {MOON}
msgAvgPlainTextEdit | Message averaging | Which periods were added up | {L} | Periods are added up by themselves
fastPlot greenZeroSlider pbAutoLevel | Fast Graph | A picture of very short signals, with its sliders | {P} | {S3}
echoPlot binsPerPixelSpinBox cbBaseline smoothSpinBox pbColors | Echo Graph | A picture of echoes, with its sliders | {L} | It is {MOON}

# Message windows | QSYMessage.ui, QSYMessageCreator.ui, qsymonitor.ui
yesButton noButton | Reply Yes or No | Answers a short code | {L} | Only some programs understand those codes
QSYMessageCreator | Message Creator, 82 buttons | Makes a code for a band, a mode or a remark | {L} | The same
QSYMonitorTextBrowser clearButton | QSY Monitor | Shows those codes | {L} | The same

# Keys and more | no .ui file
+keys | Keys | 35 keys, for people who like them | {B} | Settings, This program, Keys
+udp | Network messages | So that GridTracker, JTAlert and Log4OM understand this program | {B} | Settings, Other programs
+languages | Other languages | The texts of the screens, in nine languages besides English | {B} | Settings, Look, and at the first start: English and Dutch. Dutch is not there, and those nine are not here
+rigname | --rig-name | Two copies of the program at once, for two radios | {B} | Settings, This program, or start it with the same --rig-name. Both use one log
"""

STATES = {
    B: "it is in the program",
    P: "it is not there yet",
    N: "it has no meaning in this program",
    L: "we chose not to have it. The reason is named",
}


def table():
    """The windows, each with its options."""
    windows = []
    for line in TABLE.strip().splitlines():
        if not line:
            continue
        cells = [c.strip() for c in line.split("|")]
        if line.startswith("#"):
            windows.append((cells[0][2:], cells[1], []))
            continue
        assert len(cells) == 5 and cells[3] in STATES and all(cells), line
        windows[-1][2].append(cells)
    return windows


def counts():
    options = [o for _, _, all in table() for o in all]
    return Counter(o[3] for o in options), len(options)


def text():
    n, total = counts()
    out = [
        "# Which options are here, and which are not",
        "",
        "This is every option of WSJT-X 2.7.0, and what Armchair Copy does with it. *There* is always that program, and *here* is Armchair Copy. "
        "Its version 3 has many more buttons and settings. Those are not in this list, and not counted.",
        "",
        f"**{n[B]} of the {total - n[N]} options are in.** Another {n[N]} have no meaning here.",
        "",
        "| State | Options | Meaning |",
        "|---|---|---|",
    ]
    out += [f"| {s.capitalize()} | {n[s]} | {what[0].upper() + what[1:]} |" for s, what in STATES.items()]
    out += [
        "",
        "Built means that it is in the program. The tests use recordings, a simulated radio, and stand-ins for the other programs and websites.",
        "",
        "The modes FT8, FT4, JT65, JT9, JT4 and WSPR are here. FST4, FST4W, Q65 and MSK144 are not. To speak with others in them, a program needs long "
        "tables of numbers that are only published in the source there, and its licence does not fit ours.",
        "",
        "One line is one option. Buttons that together choose one thing are one line. The list was made from the source there (of 4 February 2025) and the user guide, "
        "and `tools/options.py` checks that no button, field or menu item is forgotten.",
    ]
    for title, _, options in table():
        out += ["", f"## {title}", "", "| There | What it does | State | Here: where, when or why |", "|---|---|---|---|"]
        out += [f"| {o[1]} | {o[2]} | {o[3].capitalize()} | {o[4][0].upper() + o[4][1:]} |" for o in options]
    return "\n".join(out) + "\n"


# Only a frame, a line or a word on the screen.
NOT_A_CONTROL = set("QWidget QLabel QGroupBox QFrame QMainWindow QDialog QTabWidget QStackedWidget QMenuBar QStatusBar QMenu QSplitter QScrollArea Line".split())
TABLES = {"QTableView", "QListView"}


def check_with(source):
    """Every control in the windows there has to be in the table once."""
    ours = Counter(w for _, _, all in table() for o in all for w in o[0].split() if not w.startswith("+"))
    theirs = Counter()
    files = [source / "Configuration.ui", *sorted((source / "widgets").glob("*.ui"))]
    for f in files:
        root = ET.parse(f).getroot()
        if f.stem == "QSYMessageCreator":
            theirs[f.stem] += 1
            continue
        theirs.update(w.get("name") for w in root.iter("widget") if w.get("class") not in NOT_A_CONTROL | TABLES)
        # Actions that are in no menu can not be reached.
        in_a_menu = {a.get("name") for a in root.iter("addaction")}
        theirs.update(a.get("name") for a in root.iter("action") if a.get("name") in in_a_menu)
    # The same name in two windows: it is one line for both, or a word that is in both tables.
    missing = sorted(set(theirs) - set(ours))
    unknown = sorted(set(ours) - set(theirs))
    twice = sorted(w for w, n in ours.items() if n > theirs[w] > 0)
    shared = sorted(w for w, n in theirs.items() if n > ours[w] > 0)
    print(f"{sum(theirs.values())} controls and menu items in {len(files)} windows")
    if shared:
        print("in more than one window:", *shared)
    if missing or unknown or twice:
        sys.exit(f"missing: {missing}\nunknown: {unknown}\ntwice: {twice}")


def main():
    args = sys.argv[1:]
    n, total = counts()
    if "--check" in args:
        if OUT.read_text(encoding="utf-8") != text():
            sys.exit("OPTIONS.md is old. Run: python tools/options.py")
        readme = (ROOT / "README.md").read_text(encoding="utf-8")
        if f"{n[B]} of the {total - n[N]} options" not in readme:
            sys.exit(f"README.md does not say {n[B]} of the {total - n[N]} options")
        for a in args:
            if a != "--check":
                check_with(Path(a))
    else:
        OUT.write_text(text(), encoding="utf-8", newline="\n")
    print({**n}, "total", total)


if __name__ == "__main__":
    main()
