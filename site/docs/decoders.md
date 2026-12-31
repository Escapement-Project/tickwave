# The decoders

A decoder reads a bus from a capture, the file your logic analyser saved, and writes what the bus
carried under the signal. These are the ones tickwave has:

| Decoder | What it reads | What you have to tell it | What goes on top |
|---|---|---|---|
| [SWD](#swd) | SWCLK and SWDIO | nothing | ADIv5, SWD sessions |
| [ADIv5](#registers-and-memory) | SWD's or JTAG-DP's transfers | nothing | MEM-AP |
| [MEM-AP](#registers-and-memory) | ADIv5's register accesses | nothing | |
| [SWD sessions](#a-summary-of-each-session) | SWD's transfers | nothing | |
| [JTAG](#jtag) | TCK, TMS, TDI, and TDO if you have it | how long each TAP's instruction register is, for what goes on top | JTAG-DP |
| [JTAG-DP](#jtag) | JTAG's scans | which TAP is the debug port, if there are several | ADIv5 |
| [cJTAG](#cjtag) | TCKC and TMSC | nothing | JTAG |
| [UART](#uart) | one line, so add one for each direction | the baud rate, or to measure it, and the format | |
| [I2C](#i2c) | SCL and SDA | nothing | SMBus |
| [SMBus](#smbus) | I2C's transfers | nothing, until a message could be two things | |
| [SPI](#spi) | SCK, the data lines, and CS if you have it | nothing, unless CS is high when it's on | Serial flash |
| [Serial flash](#serial-flash) | SPI's transactions | nothing, unless it was set to 4-byte addresses before the capture began | |
| [CAN](#can) | the line from the transceiver to its controller | the bit rate, and for CAN FD the data rate | |
| [Clock](#a-clock) | any digital channel | nothing | |

To add one, press + Row under the last row's name in the viewer, and type its name. In [the
app](native-viewer.md#where-things-are), it's under Decoders. [Adding a decoder](viewer.md#adding-a-decoder)
goes through the form. If your channels have the names in the table, the form starts on them. Each
decoder gets a track with a few rows, and a row called bits takes the others apart.

I2C, SMBus, SPI, serial flash and CAN are written from their documents, and haven't been tried on a
real bus yet. If one reads yours wrong, please [send the
capture](https://github.com/Escapement-Project/tickwave/issues).

`tickwave decoders` prints the list, and `tickwave decoders uart` every setting the UART one takes.
[Decoding a recording](converter.md#decoding-a-recording) says how to run them from a script.

## My decoder shows nothing

First press Home and look at the whole capture. A track shades the places where it found something,
and a click on the shading zooms in there. If the track is empty all the way along:

1. **Click the track's name.** The form that opens says so if two inputs are on one channel, or if a
   channel has no edges. It lists every digital channel with its number of edges, and a clock should
   have the most. Decoders can't read analog channels, so those aren't in the list.
2. **Look for a shaded stretch at the end of the track.** The decoder stopped there. Point at the
   shading, and it says why. If that isn't something you can set right, please [report
   it](https://github.com/Escapement-Project/tickwave/issues) with the recording.
3. **Check the one thing that decoder needs:**

| Decoder | If it shows nothing, or nonsense |
|---|---|
| SWD | SWCLK and SWDIO may be the wrong way round |
| ADIv5, MEM-AP | the capture may start after the debugger connected. See [Registers and memory](#registers-and-memory) |
| JTAG-DP | [the IR lengths](#jtag) don't fit the chain, or TDO wasn't captured |
| cJTAG | the capture has to hold [the start of the session](#cjtag) |
| UART | [the baud rate](#measuring-the-baud-rate), the format, or a line that idles low |
| I2C | SCL and SDA may be the wrong way round. Nothing shows before the first START |
| SPI | the select. If CS is high while the device is selected, tick Select is active high |
| CAN | the bit rate, or the wrong line of the bus. See [CAN](#can) |

If the capture has glitches, set "Ignore pulses under". Make it longer than they last, and shorter
than half a clock period or half a bit: `50 ns` drops a glitch of one sample from a capture at 32
MHz. The trace still shows them. I2C has [a setting of its own](#short-pulses-on-an-i2c-bus) for it.

## SWD

Choose "SWD, ADIv5, MEM-AP" to go all the way from the wire to the memory accesses, or SWD for the
transfers alone. Leave the settings as they are.

- **transfers** gives each request with its answer, such as "Read DP 0x00: OK, 0x6BA02477". DP is
  the debug port, AP an access port behind it, and the number the register's address.
- **parts** and **after ack** take a transfer apart, so you can see how long each piece took.
- **errors** says when an answer wasn't OK.
- **WAIT runs** joins the retries of one request: "Read AP 0x0C: 3 WAIT in 45 µs, then OK".

What the errors mean:

- **"WAIT"** The chip wasn't ready, so the debugger has to ask again. A few are normal. A lot of
  them cost time.
- **"FAULT"** An earlier access failed, and the debug port refuses more until the debugger clears
  the error. Look at what came before the first one.
- **"No acknowledge"** SWDIO stayed high where the answer should be, so nobody answered. Check that
  the chip has power and isn't held in reset.
- **"Invalid acknowledge"** and **"Read data parity wrong"** The bits don't make sense. If they come
  in the middle of a session, look at the signal, or slow the clock.

The bits alone don't always say where a transfer starts. If the capture begins inside one, the first
transfer or two can be wrong, so don't trust an error there. A transfer that a gap or the end of the
recording cuts isn't shown.

The settings are for a capture that starts after the debugger changed how the link works. Turnaround
cycles is 1 unless the debugger set more, and Overrun detection is off unless it turned it on. If
the capture has a line reset, or the write that changes them, the decoder follows it by itself.

### Registers and memory

ADIv5 gives each access its register's name: "DP read DPIDR 0x6BA02477". Over SWD, what an AP read
returns comes with the next read, and ADIv5 puts the two together.

MEM-AP goes on to the memory behind it: "read 0xE000EDF0 DHCSR = 02040000". It has names for the
main debug registers of a Cortex-M. Press MEM-AP at the foot of the view and choose lines in its
list's dropdown for the bytes that were read, joined up: a string or a log in the chip's memory
reads as text.

Both need the start of the session. The debugger says once which access port and which registers it
means, by writing SELECT, and may not say it again for a long time. If your capture starts after
that, ADIv5 can't name the AP's registers, and MEM-AP shows nothing before the next SELECT write. So
start the capture first, then connect the debugger.

An AP's registers get names once the debugger has read its ID register, the IDR. If that was before
the capture, they show by address, as in "AP write 0x00 0x00190008". You can type the ID into the
setting "APs' IDRs", starting with AP 0's.

### A summary of each session

Once SWD is in the view, add "SWD sessions on SWD" to see how a whole session went: "175 transfers,
159 OK, 16 WAIT; read data 1.0 MHz, write data 1.0 MHz". A session ends at a pause of more than 20
ms.

- **groups** sorts the transfers by how fast their data ran: "127 reads whose data periods are
  mostly 1000 ns".
- **transfers** gives each transfer with its group, and numbers the errors: "WAIT to a read DP 0x0C
  (1 of 16)".
- **data** marks each bit of data that took longer than its group's usual, as when a probe pauses in
  the middle of a word. Data stretch is how much longer counts, 4 ns by default.

## JTAG

Choose "JTAG, JTAG-DP, ADIv5, MEM-AP" for an Arm chip's debug port, or JTAG for the scans alone.

- **scans** has a box for each IR or DR scan. Select one for its length and its bits on TDI and TDO.
- **states** follows the TAP controller, from TMS.
- **TAPs** gives each TAP its part of a scan, such as "TAP 0 IR 0A".

![JTAG and JTAG-DP, both open, under TCK, TMS, TDI and TDO. JTAG's row goes IR, DR, IR, DR, and the states row names Shift-IR and Shift-DR under them. In the TAPs row each IR scan is cut into two parts, the second "IR 3F", and each DR scan is "TAP 0 DR 0000000007". Under them JTAG-DP says "Read AP 0x0C: OK, 0x24770011", over both DR scans](img/decoders/jtag-day.webp)

That's two devices on one chain, a debug port and one that's kept out of the way with an instruction
of all ones. The debug port's answer comes in the scan after the one that asked for it, so the box in
JTAG-DP goes over both.

A TAP is one device on the chain. JTAG sends a scan through all of them, so to cut it up the decoder
has to know how long each one's instruction register is. You give it those under IR lengths,
starting from the TAP nearest TDO. The form starts with a single TAP of 4 bits, which is an Arm
debug port alone. If JTAG-DP is empty, and an IR scan you select says that "its length differs from
the chain's", your chain has more on it:

1. It gives the scan's length too, which is all the TAPs' together. If it's 10 and the debug
   port has 4, the others have 6 between them.
2. Find each one's length in the chip's reference manual or its BSDL file, and type them in. You
   have the order right when the debug port's instructions make sense: 0A or 0B for an access, 0E
   for its ID.
3. In JTAG-DP's settings, "DP's TAP" is the debug port's place in that list, counting from 0.

JTAG-DP then shows transfers as SWD has them, and [ADIv5 and MEM-AP](#registers-and-memory) read
them the same way.

If you didn't capture TDO, choose none for it. You still get the scans and the instructions, but the
chip's answers are on TDO, so ADIv5 shows next to nothing.

If the capture starts in the middle, the state shows as "?" until TMS makes it certain. The TAPs'
parts start after the next IR scan.

The decoder works out which edge of TCK to read TDO at from the IR scans. If TDO's bits look shifted
by one, set "TDO read at" yourself.

### cJTAG

cJTAG puts JTAG on two wires, TCKC and TMSC. Choose "cJTAG, JTAG, JTAG-DP, ADIv5, MEM-AP" to go all
the way up. Its [IR lengths](#jtag) work as JTAG's do.

- **format** says how the bits are packed, such as "OScan1, sampled at TCKC rise".
- **control** and **commands** show how the probe set that up.
- **packets** has what went over the wire, **frames** the packets that make up one JTAG bit, and
  **TDO packets** the one of those with the chip's answer.

The wires don't say how the bits are packed after the start, so the capture has to include the
beginning of the session, where the probe activates the link. Without it you get nothing until the
next reset.

It reads the formats OScan1, 2, 5 and 6. Any other cuts the item short, which gives the reason once
you select it, and the decoder carries on after the next reset. If your chip takes the link offline
at a reset, set "After a reset" to offline. The other settings only change who it says drives TMSC.

## UART

A UART's line has no clock beside it, so you have to say how fast it runs, or have that measured.
One decoder reads one line. For both directions you add two, each with its own track and settings.

1. Press + Row and type `uart`. "UART, both directions" adds the two, on the channels named
   TX and RX. If yours have other names, choose them in the form.
2. Type the line's Baud rate, which starts at 115,200, or tick Measure the baud rate.
3. The format starts at 8 data bits, no parity and 1 stop bit. Change what your line does
   differently. If it idles low, as it does at an RS-232 connector, tick Inverted line.
4. Press Put it on.

Here TX is partway through a line of text, and RX answers "ok?", then "go on":

![Two UARTs, on TX and RX, both open. Each one's row has its bytes, and under it are the wire, the rate, "115,200 baud, given", the errors and the bits. TX's bytes spell "and a tab", from 0x61 'a' to 0x62 'b'. RX's are 0x6F 'o' and 0x6B 'k', then one whose stop bit is low, which says "Framing" in red. The line idles after it, and then says "go on"](img/decoders/uart-day.webp)

- **rate** says what the bytes are read at. Its box covers the first 32 bytes, so look for it where
  the line starts talking, and again after a gap.
- **bytes** gives each byte in hex, with its character.
- **errors** has what went wrong, below.

If the rate is a little off, the bytes still read, and the rate row says what the line runs at:
"112,500 baud, given; line runs at 115,200". If it's more than a few percent off, they don't, and
you get errors in place of text.

- **"Framing error"** The stop bit is low. If there are many, the rate or the format is likely
  wrong.
- **"Parity wrong"** The parity bit doesn't fit the data.
- **"Break"** The line was held low through a whole byte, stop bit and all. Its box says for how
  long. Where a break starts inside a byte, you get both.
- **"Glitch"** The line went low for less than half a bit, too short to start a byte.

### Measuring the baud rate

Tick Measure the baud rate, and the decoder works it out from the line's first bytes. The rate row
then says "115,200 baud, measured", and the rate you typed isn't used.

Set the format first, because the rate has to fit it. It takes at least eight good bytes in a row,
and ordinary text will do. The same byte over and over can fit several rates, so type the rate for a
line like that.

It's measured once, at the start. If the line changes its rate later, the bytes after that are read
at the old one. In a long recording, a stretch far in shows no bytes until the decoder has got
there.

If it can't be measured, the rate row says "No usable baud rate: bytes not decoded". Select that
box, and it says why:

- **"too little of the line comes before a gap or the recording's end to measure it"** Type the
  rate.
- **"no one rate fits the line in this format"** Check the data bits, the parity and the stop bits,
  or type the rate.
- **"the line has fewer than 4 ticks a bit"** A tick is the smallest step of time the recording can
  tell apart, and here it's too coarse for a line this fast. Capture it at a higher sample rate, or
  type the baud rate, which works down to 2 ticks a bit.

You can also find the rate by hand. Point at the shortest pulse on the line. If that's a single bit,
its 1/width is the baud rate.

### Reading the text

Press UART at the foot of the view, and its list has the text in lines, each with the time it starts
at. Each direction has an entry of its own there. Press As text in the list's head, and you can
click a character to select its byte. A byte you shouldn't trust is underlined.

The row has the text too. Zoom out until its bytes are too narrow to read, and each line is one box.

### The first bytes are outlined

![A UART open at the start of a capture. In its row the first seven bytes and the eight after them, "sending" and a space, are outlined in orange, and the seventh is underlined in red for its error, which the errors row calls "Framing error". The line then idles, and the bytes after that, "boot", have a plain outline](img/decoders/uart-marked-day.webp)

This capture started while the line was already talking. The decoder takes the first fall it sees
for a start bit, but that one was in the middle of a byte. So seven bytes came out wrong before it
fell into step.

"sending" is right. But nothing on the wire shows where the wrong ones end, so every byte is
outlined until the line has been idle for the best part of a byte. After that, the next fall can
only be a start bit. Select an outlined byte, and it says that its start "may be a data bit".

The same happens after a gap in the recording, a break or a framing error. A line that never pauses
can stay outlined all along, though its text may well be right. To avoid it, start the capture
before the line starts talking.

## I2C

One decoder reads the whole bus. SCL is its clock, so there's no rate to set. Choose I2C, check that
SCL and SDA are on the right channels, and press Put it on.

Here, on a made-up bus, a controller reads two bytes from a sensor's register, and the sensor keeps
it waiting for the first:

![I2C open over its wires. Its row holds "Write 0x48, 1 byte: 0x00" and, right after it, "Read 0x48, 2 bytes: 0x19 0x80". In the bytes row the first has the address and 0x00, and the second the address, then "0x19, ACK" and 0x80. SCL stays low through most of the 0x19, and the notes row says "SCL held low" there](img/decoders/i2c-day.webp)

- **transfers** has a box from each START to its STOP or the next START, so reading a register takes
  two. The controller writes the register's number, here 0x00, then sends another START and reads.
  Select the first box, and the last cell on its card says "repeated START".
- **bytes** gives the address, then each data byte with its acknowledge, ACK or NACK.
- **notes** says where something went wrong, or may have.

Two things look wrong and aren't:

- **The address may be half of what your datasheet says.** This sensor answers to 0x48. A datasheet
  that counts the direction bit in gives it as 0x90 to write and 0x91 to read.
- **The last byte of a read says NACK**, as 0x80 does here. That's how the controller tells the
  device to stop sending (UM10204, the I2C specification, section 3.1.6).

If the transfers row fills with short boxes that say "?", SCL and SDA are the wrong way round. If
the capture starts partway through a transfer, nothing shows until the next START.

For the text, press I2C at the foot of the view and choose lines in its list's dropdown. The bytes
written and the bytes read are together there, in the order they went by. So text read from a memory
comes after the place it was read from: `\x00hello from 0x50\n`.

The lines don't show who pulls SDA low. If the sidecar, the text file of notes and decoders beside a
recording, gives the roles `controller` and `device` a [look](../../ANNOTATIONS.md#roles), SDA is
drawn in the look of whoever should be driving it.

### What the I2C notes mean

A little later on the same bus, one address gets no answer, and then a device turns down a byte:

![I2C over two writes that went wrong, both in red: "No answer from 0x2C", and "Write 0x50, 2 bytes: 0x10 0xEE: Byte refused", whose last byte is "0xEE, NACK". The notes row marks where each went wrong. Over the second mark, a thin line stands under a pulse on SCL too short to have a width here](img/decoders/i2c-notes-day.webp)

- **"No answer from 0x2C"** Nobody acknowledged the address. Check it against the datasheet, then
  check that the device has power and is out of reset. If it answers elsewhere in the capture, it
  may just have been busy. A controller that scans the bus gets this at every address nobody has.
- **"Byte refused"** The device answered to its address, then didn't acknowledge a byte written to
  it. The first byte is often a register's number, so the device may have no such register. If it's
  a later one, count how many the device takes in one write.
- **"SCL held low"** The clock stayed low inside a transfer for 50 µs or longer. A device can do
  that while it gets its answer ready (clock stretching: UM10204, section 3.1.9), but a controller
  that pauses looks the same. If the datasheet doesn't mention stretching, look at the controller
  first. If the note runs to the recording's end, the bus may have hung.
- **"Short pulses ignored"** A line changed and changed back too fast to count, so the decoder read
  the bus as if it hadn't. Double-click the note to go to the pulses, then zoom out to see what's
  around them. If they're right at an edge, the line rises too slowly, so look at its pull-up
  (UM10204, section 7.1). If they're anywhere else, look for another channel that switches at the
  same moment.

To go through a long capture, select a note and [step to the next of its
kind](viewer.md#stepping-through-items).

If your devices are meant to stretch the clock, set "Clock held for" to the longest they should
take, and only a longer wait gets a note.

### Short pulses on an I2C bus

A level has to last 50 ns to count, because Fast-mode devices filter out anything shorter (UM10204,
section 6.1). The pulse in the figure lasts 20 ns. If it counted, it would be a clock too many, and
the byte the device refused, 0xEE, would read as 0xF7, acknowledged.

The setting "Ignore pulses shorter than" is that time. If a line chatters for longer as it changes,
raise it, but keep it under the bus's shortest clock pulse. A Standard-mode device needn't have the
filter, so it may see pulses that the decoder passes over. Type `0 ns` to have every edge count.

## SMBus

SMBus is I2C with rules on top, and batteries, power supplies and board sensors often speak it. The
decoder reads I2C's transfers, so a register read shows as one message in place of two transfers.

Choose "I2C, SMBus", or if I2C is in the view already, "SMBus on I2C". Leave the settings as they
are to begin with.

- **messages** names each message's protocol, its device and its command, then what it moves: "Read
  Word 0x0B, command 0x0D: 0x005F".
- **parts** takes the message apart: the command, a block's count, the data and the packet error
  code (PEC).
- **notes** says where a code is wrong and where the clock is low for too long.

A message that says "Not SMBus" fits no protocol. If most of them do, the bus is likely plain I2C,
so read the transfers.

### When a message could be two things

Nothing on the wire names a protocol. A device's address, a command and two more bytes can be a
Write Word, or a Write Byte with a PEC, so the message says both: "0x48, command 0x04: 0x10 0x27, as
Write Word or Write Byte with PEC". Two settings tell the decoder which it is:

- **Packet error codes** says whose messages end in a PEC: none, all, or those of the devices you
  list. Look for "PEC" or "packet error checking" in the device's datasheet. Or select a message,
  and it says whether its last byte would be right as a PEC. If it's right in message after
  message, that device sends them.
- **Block commands** says which commands move a block, whose first byte is its count. List each as
  the device's address and the command: `0x0B20` is command 0x20 of device 0x0B.

They only choose where a message could be either, so they can't hide what the wire does show.

Some messages stay open whatever you set. If a device refuses a byte, the controller stops there,
and what it meant to send doesn't show: "0x48, command 0x99: Send Byte or a longer message cut
short". If the capture starts with a read, that may be the end of a message that began before it.

### What the SMBus notes mean

- **"Wrong PEC"** The code doesn't match the bytes before it. Select the code, and it gives
  what it should be. If every message of a device has the note, it may send no codes at all, so
  check the setting. If a few do, look for a glitch in those messages.
- **"Clock low past the time-out"** SCL stayed low for over 25 ms, after which devices may let go of
  the bus and wait for a new START (SMBus 3.3.1, section 4.2.2).
- **"Clock stretched by …"** The clock's long lows add up to over 10 ms in one byte, the most a
  controller may add, or over 25 ms in one message, the most a device may (sections 4.2.3 and
  4.2.4). The lines don't show who holds the clock, so the note names the limit and nobody.

The last two are worked out from the I2C decoder's "SCL held low" notes. If you raise its "Clock
held for", the shorter lows no longer count.

## SPI

One decoder reads the whole bus, both directions at once, and flash on 4 or 8 data lines too.

1. Press + Row and type `spi`.
2. Check that SCK, CS, MOSI and MISO are on the right channels. If you captured one direction only,
   leave the other at none. A three-wire bus's one data line goes on MOSI.
3. Data lines starts at 2, 4 or 8, as many as the recording has channels for. MOSI is IO0, and MISO
   is IO1.
4. Press Put it on. Leave the settings as they are to begin with.

![SPI's form. SCK and CS are on their channels, Data lines is at 4, and "MOSI, IO0", "MISO, IO1", IO2 and IO3 are on IO0 to IO3. Under them are the settings Mode, Lines used together, Bits in a word, Least significant bit first and Select is active high, each at its default](img/decoders/spi-form-day.webp)

Here, on a made-up bus, a controller reads a flash's ID, then text from it:

![SPI open over its wires, SCK, CS and four data lines. Its row holds "0x9F, 4 bytes" and the start of "0x03, 22 bytes". Under the first, the MOSI row has 0x9F and three times 0x00, and the MISO row 0x00, 0xEF, 0x40 and 0x18. The mode row says "Mode 0, measured", and the bits of MOSI and MISO have a row each at the bottom](img/decoders/spi-day.webp)

- **transactions** has a box for each time the select is on. It gives the first byte sent, which on
  most devices is the command or the register, and how many bytes went by.
- **MOSI** and **MISO** give each line's bytes. SPI always sends on both, so while the controller
  sends its command, MISO's byte means nothing, and while the device answers, MOSI's doesn't.
- **notes** says "3 bits left over" where the select ends inside a byte, and "Short clock" or "Clock
  paused" at a clock that's too short or late.
- **mode** says which clock mode the bus is read in.
- **MOSI bits** and **MISO bits** take each byte apart.

For the text, press SPI at the foot of the view. MOSI's bytes and MISO's are apart: choose one in
its list's dropdown, such as "lines of miso". If your words have another size than 8 bits, there's
no text.

**Without CS**, leave it at none. A pause of 8 clocks then ends one run of bytes and begins the
next. If the capture starts partway through a run, its bytes are outlined up to the first pause, as
they may begin in the middle of one.

**The clock mode** is something you needn't know. The decoder sees where the data changes, and reads
it at the other edge of the clock. The row says "Mode 0, measured", or "assumed" where the data
changed too little to tell. If you choose a mode yourself and the data fits another, it says so:
"Mode 1, given; the data fits mode 0".

### Flash on 4 or 8 lines

A flash that uses 4 or 8 lines still takes its command on one, and nothing on the bus says where it
changes over. The decoder goes by IO2 and the lines after it, because a controller holds them still
until it uses them. From the byte in which one moves, bytes are read on all the lines:

![SPI over a read on four lines. Its row says "0xEB, 23 bytes". The MOSI row has 0xEB alone over eight clocks, then bytes a quarter as long, each on 4 lines. In the bits row, those show one hex digit a clock, and the MISO row is empty under them](img/decoders/spi-wide-day.webp)

If that gets it wrong, change Lines used together:

- **flash commands** goes by the first byte as well. Choose it for a dual read, which uses MOSI and
  MISO alone and so looks like ordinary SPI, or if the lines are pulled up, because then blank data
  (0xFF) moves none of them. It knows the usual commands of serial flash. Another kind of device's
  first byte may happen to be one of them, so choose it for flash only.
- **always** reads every byte on all the lines, for a device that never sends on one.

A command's dummy clocks show as bytes, because the lines don't say which clocks those are. The
bytes that came on several lines have a text of their own, "lines of wide".

[The decoder for serial flash](#serial-flash) knows how many dummy clocks each command has, and leaves
them out of the data.

## Serial flash

Most of the flash chips beside a microcontroller take the same commands over SPI. This decoder names
them, and gives each one's address and data.

Choose "SPI, Flash", or if SPI is in the view already, "Serial flash on SPI". If your flash uses 4
lines, set SPI's Lines used together to flash commands. "SPI, Flash" has it that way already.

![SPI's row, and the flash's rows opened under it. "Page Program 0x012FE0, 54 bytes" ends, "Read Status: 0x03, busy" comes twice and "Read Status: 0x00, ready" once, and a second Page Program follows. The busy row says "Busy 27.5 µs to 41.25 µs". The notes say that the first program went past the page's end, and "No Write Enable" under the second, which is marked red](img/decoders/flash-day.webp)

- **commands** has a box for each time the select is on.
- **parts** has its address, its dummy clocks and its data, up to 32 bytes at a time. The data says
  which address it's from.
- **busy** starts where a program or an erase ends. The flash gives no signal when it's done, so the row
  goes by the status your firmware read: "Busy 127 µs to 158.75 µs" is from the last read that said busy
  to the first that didn't. If nothing asked again, it says "Busy over 6.75 µs".
- **notes** says why the flash ignored a command, and where a write went somewhere else than its address
  says.

### Addresses that look wrong

A flash takes addresses of 3 or 4 bytes, and a command switches between them. If that came before the
capture began, the decoder can't know it. The first erase shows it, but what came before stays wrong. Set
Addresses to 4 bytes.

### What the flash's notes mean

- **Ignored: no Write Enable before it.** Each program and each erase needs a Write Enable of its own.
- **Ignored: its select doesn't end with its last byte.** CS went high in the middle of a byte, or too
  late.
- **Sent though the last status said busy.** A busy flash ignores nearly everything. It may have been
  done by then: firmware that asks once and then waits a fixed time gets this note after each write. If
  you know that yours waits long enough, tell the viewer to expect these.
- **Past the page's end.** The bytes that don't fit go to the start of the same page. This one isn't an
  error, as some drivers mean to do it.

### If a name is another maker's

The commands are from one part by Winbond and one by Macronix. Nearly all makers share them, but a few
bytes mean different things: 0x15 is named Read Status 3, as Winbond has it, and reads the configuration
register on a Macronix part. If reads come out shifted by a byte or two, your flash is set to another
number of dummy clocks than it starts with.

## CAN

The decoder reads the line between a CAN transceiver and its controller, on the transceiver's RXD
pin. That line is high while the bus is idle. If you captured CANH alone, it's low then, so tick
Inverted line.

Set the bus's Bit rate, which starts at 500,000. A wrong one gives no data, and often nothing but
faults. For CAN FD, set CAN FD data rate too, which starts at 2,000,000.

- **frames** gives each frame's identifier, its length and its data: "0x123 [5] 68 65 6C 6C 6F".
  Select one for its CRC and whether anybody acknowledged it.
- **data** has the data bytes. Choose lines in CAN's list, and they're joined up as text.
- **faults** says what is wrong with a frame.
- **flags** has the error flag a node sends after a fault, and overload flags.
- **bits** has the frame's bits, with the stuffed ones marked.

![CAN's row over its wire and its other rows. On the left a frame breaks off: it's outlined in orange and says "0x123 data: stuff error" in red. Its faults row says "stuff error", and its flags row "Error flag". After a pause the frame comes again, and says "0x123 [5] 68 65 6C 6C 6F"](img/decoders/can-day.webp)

Here a node found a fault and broke the frame off, so the sender sent it again.

What the faults mean:

- **"no acknowledge"** No other node took the frame. There may be no other on the bus, or none at
  this bit rate.
- **"stuff error"** Six bits in a row were the same, where the sender should have changed the level
  after five. A node that finds a fault breaks the frame off that way, and the flags row then has
  its error flag.
- **"form error"** and **"CRC wrong"** The frame doesn't hold together. If they're everywhere, check
  the bit rates.
- **"a later format than CAN FD"** The decoder reads classic CAN and CAN FD, and this is neither.

The two sample points start at 75% of a bit, and needn't be exact. If frames you know are good show
faults, set them to what the bus's nodes use.

A capture that starts inside a frame shows nothing until the bus has been idle, or a whole frame has
come through right. The decoder can't say which node sent a frame, because the line doesn't.

## A clock

This one reads no protocol. Put it on any clock to see how fast it ran, and how evenly.

- **sessions** gives the periods it ran at, and the share of each: "Bursts at 1000 ns 98%, 1073 ns
  2% of the periods".
- **examples** has a typical run of each, to zoom in on.

A burst ends at a gap of 5 µs. If your clock is slower than 200 kHz, each of its periods counts as a
gap, and all you get is "Clock session". Raise Gap between bursts to a few of its periods.

## A decoder somebody else built

If your bus isn't in the table, somebody may have written a decoder for it. It comes as a WASM
module, a file that ends in `.wasm`:

1. Press + Row, and then A decoder from a module… under the list.
2. Choose the file. Its decoders are now at the top of the list, each with the name of whoever made
   it in front, such as `example/one-wire`.
3. Add one as you'd add any other.

They're there for every recording you open, until you close the app or reload the page. Then you
load the file again. If a recording names a decoder you don't have, the others still decode, and a
line under the plot says which one is missing. Load its module, and that one decodes too.

A module is somebody else's program, so it only gets the signals or items it reads. It can't open
files or use the network, and if it never comes back, tickwave stops it and the other decoders go
on.

On the command line, `tickwave decode --module one_wire.wasm` takes one. So do `render`, `chart`,
`annotations check` and `merge`. `tickwave decoders --module one_wire.wasm` lists the decoders in it.
`tickwave open capture.tickwave --module one_wire.wasm` opens the viewer with them loaded, so you don't
have to choose the file.
[Decoders from WASM modules](../../DECODING.md#decoders-from-wasm-modules) says how to write your own.

## Where next

- [Reading a bus](viewer.md#reading-a-bus): the tracks, the lists, and finding a value.
- [Decoding a recording](converter.md#decoding-a-recording): the same decoders from the command
  line.
- [Decoding](../../DECODING.md): how a decoder works, and how to write one.
