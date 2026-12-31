# escapement-tickwave-decoders

These are tickwave's reference protocol decoders, written against `escapement-tickwave-decode`'s
contract alone, as a decoder loaded at run time would be.

| Decoder | Reads | Decodes |
|---|---|---|
| `swd` | SWCLK and SWDIO | Serial Wire Debug transfers: request, acknowledge, data and parity, and their bits; who drives SWDIO; each transfer's parts; WAIT, FAULT, a missing or invalid acknowledge and wrong data parity; each run of WAITs to one request |
| `jtag` | TCK, TMS, TDI and TDO, or cJTAG's output | the TAP controller's states and paths, and the IR and DR scans with their TDI and TDO bits; with `chain` set, each TAP's part of a scan |
| `cjtag` | TCKC and TMSC | IEEE 1149.7: escapes, control levels and commands, Check Packets, scan formats and the OScan1, 2, 5 and 6 Scan Packets, and the clocks JTAG reads from them; who drives TMSC; each JTAG bit's frame and its TDO packet |
| `jtag-dp` | JTAG's TAP parts | Arm's JTAG Debug Port: its instruction, and each DPACC and APACC access as a transfer |
| `adiv5` | SWD's or JTAG-DP's transfers | ADIv5 DP and AP register accesses, each AP's registers named by the class its IDR gives |
| `mem-ap` | ADIv5's accesses | MEM-AP memory accesses: the address, size and bytes each moved, single, packed, wide or banked; a read's bytes are its text |
| `swd-sessions` | SWD's transfers | SWD's sessions: their transfers by acknowledge and their clocks; groups of transfers by kind and typical data period; stretched data periods; each error numbered among its session's |
| `uart` | one direction of a UART's line | each byte with its start, data, parity and stop bits; framing errors, wrong parity, breaks and glitches; the rate the line is read at, as given or measured from its bytes, and the rate it runs at where that differs |
| `i2c` | SCL and SDA | I2C transfers: the address, of 7 or 10 bits, the direction and each byte with its acknowledge, and their bits; who should drive SDA; addresses nobody answers and written bytes refused; where SCL is held low; pulses too short to count |
| `smbus` | I2C's transfers | SMBus messages by protocol, with each one's command, data and packet error code; whether the code is right; what refuses a message; alerts and host notifications; clock lows past the time-out and clocks stretched for too long |
| `can` | a CAN bus on one line, as a transceiver gives it | classic CAN and CAN FD frames: identifier, format, length, data, CRC and acknowledge, their bits with the stuffed ones marked, and each data byte; stuff and form errors, a wrong CRC and a missing acknowledge; error and overload flags |
| `spi` | SCK, a select or none, and 1 to 8 data lines | SPI transactions with the words on MOSI and on MISO, or on several lines together, and their bits; bits left over, short clocks and pauses inside a word; the clock mode, as given or measured from the data |
| `flash` | SPI's transactions | a serial NOR flash's commands, each with its address, its data and what a status it reads says; how long the flash is busy; commands it ignores, and programs past a page's end |
| `clock` | any clock line | a clock's sessions, its bursts grouped by median period with each group's share, and an example run of each group |

So the stacks are SWD, ADIv5 and MEM-AP; JTAG, JTAG-DP, ADIv5 and MEM-AP; and cJTAG with the same
stack on its JTAG. SWD's sessions stack on SWD beside ADIv5, SMBus stacks on I2C, and a serial
flash on SPI. The clock reads any channel, I2C and SPI a whole bus, CAN one line, and a UART one line,
so a port's two directions are two analyses side by side. Nothing here stacks on the clock, the UART
or CAN.
Each module's doc says what its decoder follows and what it leaves unknown, with the reason.

## SWD's parts, paint, errors and runs of WAITs

Rise k of SWCLK samples bit k of a transfer, counted from its request's start bit, and bit k is on
SWDIO from rise k − 1 to rise k. A transfer takes SWCLK's rate over its whole span, as the
sessions' transfer does. Its parts are items of their own, each over the rises it takes, from the
first's tick to one past the last's, and anchored at its first rise. Each declares a measure on
SWCLK too. Whatever reads the recording takes a measure as an inset reads an annotation's
`measure`:

| Part | Rises (one turnaround cycle) | Measure |
| --- | --- | --- |
| `request` | 0 to 7 | rate |
| `ack`, the turnaround and acknowledge | 8 to 11 | rate |
| `ack-check` in a read, `turnaround` in a write | the longer of the periods after rises 11 and 12; the later where they are equal | period |
| `data`, the data and parity | a read's 12 to 44, a write's 13 to 45 | rate |

The `ack` part holds the transfer's acknowledge as its field `ack`, named as the transfer names it:
"Turnaround and acknowledge: WAIT". A data part says in its label that its clock changes within the
word where one of the word's periods inside the quartile fences a measure keeps is over 1.5 times
another.

The fields' drivers say who drives SWDIO. The probe drives it until rise 7, nobody through the
turnaround, and the target from then until the rise that samples its last bit: a read's parity,
otherwise the acknowledge's last. Nobody drives it again until the probe takes it back: at SWDIO's
first change after that rise, where the change comes before SWCLK falls after the rise that ends
the turnaround, and otherwise at that rise. The probe drives it from then on.

An acknowledge other than OK is an item over rises 0 to 11, of kind `wait`, `fault`, `no-ack` (the
line left high) or `bad-ack` (any other pattern, its bits written most significant first). An
OK transfer whose data parity is wrong has a `parity` item over its data and parity.

A transfer that a gap or the recording's end cuts has no item. Nor does anything its bits look like,
since they are its own.

A transfer is emitted at its last rise, or where the target drove last, once SWCLK falls or SWDIO
changes after it. So a recording still being written shows its last transfer where the clock stops.
Two kinds wait longer:

- One that reads out of what may be a selection sequence waits until the sequence ends or turns out
  not to be one. No transfer between a probe and a target reads so.
- Where the recording starts or a gap ends, a transfer may be under way, and its bits can read as
  another's. So a first transfer that begins in the 52 rises from there, the longest transfer's, waits
  for two more to follow it in step. Of the ways to read those rises, the decoder takes the first
  whose transfers follow each other with only low bits between, all with a valid acknowledge and
  parity. A first transfer that only low bits come before needs no valid acknowledge or parity, and
  after eight low bits or a line reset it doesn't wait. Where the recording ends or a gap begins
  before two follow, the decoder takes what the bits it has say best, and a longer recording can give
  other transfers there.

Bits alone can't always tell, so a capture that starts inside a transfer still shows a false one now
and then.

A probe that clocks with SWDIO high between transfers, which the protocol doesn't have, gives none
that follow in step. A capture of one can then begin with a wrong transfer though it starts between
two: in a model with two high bits between transfers, 2 to 6% did.

A transfer retries the one before it where that one was a WAIT to the same request, and its link
`retry of` names it. A run of WAITs is the WAIT'd transfers linked so, an item of kind `wait-run` in
a row of its own, "WAIT runs", under the errors. It starts at its first WAIT'd transfer's anchor,
the rise that samples its request's start bit. A retry with any other acknowledge ends it at that
retry's anchor. Where the next transfer is another request, the run ends at its last WAIT'd
transfer's end. Its fields are its request (`dir`, `port`, `a`); `waits`, how many WAITs it holds;
`lasted`, its span's length as text for its labels, in the unit its size takes; and `then`, the
retry's acknowledge, or "not retried". Its links name its first WAIT'd transfer (`first`) and the
retry that ended it (`retry`). Each WAIT, and each WAIT'd transfer, links to its run (`run`). Its
label reads "Read AP 0x0C: 3 WAIT in 2.4 µs, then OK".

A gap in the recording ends a run open, and so does the recording's end: the run closes incomplete
at its last WAIT'd transfer's end, holding the WAITs seen but neither `lasted` nor `then`. No
transfer after a gap is taken as a retry. A run may have begun before its first WAIT where that WAIT
is the first transfer since the decoder's start or a gap. Then its `waits` and `lasted` are unknown,
with that reason, and its label keeps its request and what ended it: "Read AP 0x0C: WAIT run, then
OK".

## cJTAG's frames and paint

A frame is the packets of a Scan Packet that has a TDO element, a packet being one period of
TCKC. It carries one JTAG bit, but for the Scan Packet before a Check Packet, which doesn't advance
the TAP. That is three packets in OScan1, in a Shift state in OScan2, and outside one in
OScan5; two in a Shift state in OScan5 and OScan6, or three for OScan6's first there, which
carries a PAD element. A packet of TMS alone, as OScan2 and OScan6 send outside Shift, has no TDO
element and is no frame.

| Kind | Span | Anchor | Measure on TCKC |
| --- | --- | --- | --- |
| `frame` | its first element's rise to the rise after its TDO element | where its first element is read | duration |
| `tdo`, its TDO packet | its TDO element's rise to the same rise | where its TDO element is read | period |

Each span takes the rise it ends at, so a duration runs rise to rise, and a frame meets the next
on that rise's tick. A frame and its TDO packet end at the next rise of TCKC, or incomplete at a
gap or the recording's end. A frame's label is its count of packets, and its duration comes from
its measure.

A Scan Packet's elements say who drives TMSC, each over its stretch to the fall after its rise.
Inside a burst the stretch starts at the fall before the rise; after a pause, where the element's
cell does, no more than four high phases before the rise. The probe drives every element but the
TDO element, which the target drives where the TDO Bit Drive Policy says so. IEEE 1149.7 lets the
probe drive OScan6's PAD element to either level or leave TMSC undriven (25.4.1.4), and the wire
shows no difference: the setting `pad` says which. A packet whose TDO element runs shorter, from
fall to fall, than the setting `tdo_at_least` names no driver for any of its elements: the target
can't have driven TDO in that time.

## A UART's bytes, start bits and rate

`uart` reads one line in the format its settings give: 5 to 9 data bits, a parity bit or none, and
1, 1.5 or 2 stop bits. A bit is an exact fraction of the recording's ticks, and each place in a
frame is counted from its start bit's fall and rounded down once. Each bit is sampled at its middle,
and 1.5 stop bits at the first's middle and half a bit before they end. The level at a sample is the
one after every edge at or before that tick. Nothing inside a frame moves its samples. Levels here
are those of a line that idles high; with `inverted` set, each is the other way up.

| Kind | Row | Span | Anchor | Parent |
| --- | --- | --- | --- | --- |
| `rate`, a summary kind | rate | from the first fall of a stretch to the end of its 32nd byte, break or glitch, or to the stretch's end where that comes first. Where no rate reads the line, from that fall to the stretch's end | that fall | none |
| `byte` | bytes | from its start bit's fall to its last stop bit's end, or to the next byte's start where that comes sooner | that fall | none |
| `framing`, `parity` | errors | its byte's | its byte's | its byte |
| `break` | errors | from the line's fall to its rise | that fall, or where input begins if the line is low already | none |
| `glitch` | errors | from the line's fall to its rise | that fall | none |

A stretch is the input from the recording's start, or a gap's end, to the next gap or the
recording's end. A gap or the recording's end cuts whatever it interrupts.

A byte's fields:

- `start` holds no value. It's known where the byte surely begins at a start bit, and unknown where
  it may begin at a data bit (below).
- `data` is the data bits, the lowest eight of nine, whichever end the line sends first. It's the
  byte's text. The bits themselves are the sequence `data`, in the order the line has them.
- `char` is the data as an ASCII character, a control character by its escape. A byte above 0x7F, or
  one whose ninth bit is set, has none.
- `bit 9` is the highest of nine data bits. No other format has it.
- `parity` is `ok` or `wrong`, in a format with a parity bit.
- `stop` is `ok`, or `wrong` where any sample of its stop bits is low.

`data`, `parity` and `stop` are unknown where a gap or the recording's end comes before their last
bit is sampled. The byte is complete once its last stop bit is sampled, though the input may end
before the bit does. A break's field `lasted` is its span's length as text for its label. It's
unknown where the break had begun before the input did, and a break that a gap or the recording's
end cuts has none.

A byte has one error at most: `framing` where `stop` is wrong, and otherwise `parity` where `parity`
is. A low from a fall through the last stop bit's sample is a break, and no byte begins at that
fall. Where the break begins inside a byte, that byte is emitted as well, its `stop` wrong, and the
break stands for its framing error. So a byte that ends with the line low is emitted only once the
line rises or the low is long enough for a break. A low that has ended by the start bit's middle is
a glitch, and begins no byte.

### How a start bit is proven

A fall while no frame is under way begins one, though where input begins inside a byte, that fall
may be a data bit's. It's surely a start bit's in two cases:

- the line was high before it for more than the format's data and parity bits less half a bit: 7½
  bits for 8N1, 8½ for 8E1. The longest high that a fall ends inside a frame is half a bit shorter;
- the frame before it began at a proven start bit, and its stop bits held.

Every other byte's `start` is unknown. So the bytes are marked from where input begins, and after a
gap, a break or a framing error, until the line has been high for that long. A wrong parity bit or a
glitch leaves the proof as it was. A high that long inside a frame proves nothing of the next one,
since it shows that the frame under way began at a data bit.

### The rate, given or measured

A `rate` item says what its stretch is read at: `baud`, the rate as text, and `from`, `given` or
`measured`. A rate given reads every byte while it's off the line's own by less than half a bit over
the frame up to its last sample, less a tick. That's 4.1 % for 8N1 at 8.68 ticks a bit, and 2.1 % at
3⅓.

Under a rate given, `runs at` is the line's own rate, where that differs. It's taken from the bytes
the item covers whose start is proven and which have no error, by the last fall inside each. It's
there only where the difference is more than rounding edges to ticks can make. Falls are timed
against falls, so a line that rises slower than it falls doesn't move it. Both it and a measured
rate are rounded to the last digit those edges can tell. A framing error in a byte whose start is
proven leaves it out: at that far from the line's own rate, other bytes can be misread with no error
to show for it.

With `measure` on, the setting `baud` isn't used, and the rate comes from the line. A low lasts a
whole number of bits, so each low, over each number of bits a frame allows, may give the bit. The
edges are framed by each of them. A frame holds where its start, parity and stop bits are as they
should be and every edge in it lies near a border between bits. A bit fits where the latest eight
frames or more all hold, five of them or more with a fall inside. It's taken where it alone fits,
its latest frames are at least half of all it tried, and no bit a whole number of times as long
holds for half the frames it tries.

The edges are held until they give a rate, and then read from the first of them. Each try reads the
latest 192 edges. The first try comes at the 192nd edge and the next every 96 after it, with one
more at a gap or the recording's end over what's held, where that's 16 edges or more. A stretch that
ends without a rate isn't read, and measuring starts again after the gap. After 16 tries in all it
gives up for the rest of the recording. Once measured, the rate holds to the recording's end,
through any gap, so a rate that changes later isn't followed.

Where no rate reads the line, the `rate` item covers the whole stretch, its `bytes` is
`not decoded`, no byte is emitted, and `baud` is unknown with the reason:

| Reason | When |
| --- | --- |
| the recording doesn't say how long a tick is | whether the rate is given or measured |
| the line has fewer than 4 ticks a bit | with `measure` on, where only a bit that short fits. In fewer, an edge anywhere lies near a border |
| no one rate fits the line in this format | with `measure` on, where none or several do |
| too little of the line comes before a gap or the recording's end | with `measure` on, where fewer than 192 edges came and gave no rate |
| it is measured from the recording's start, which the decode hasn't reached here yet | with `measure` on, in a window ahead of the pass |

A rate given that leaves fewer than 2 ticks a bit is refused, since in fewer not even the exact rate
is sure to read. The decoder stops where its input begins, and says how long a bit is: "at 3,000,000
baud a bit is 1.33 ticks long, and reading one takes 2, so capture faster".

A line that repeats a few values can fit several rates. 0x55 over and over is a square wave, and so
is 0x1C three times as fast. A line of nothing but 0x00 or 0xFF has no fall inside a frame, so it
never measures. A line of one value, sent at few ticks a bit, can now and then measure wrong. And a
line in another format measures right only where its frames are as long: 7E1 reads as 8N1 with the
parity bit as the highest data bit, and 8E1 doesn't measure as 8N1 at all.

A window decoded ahead of the pass at a rate given starts without context, so its bytes are marked
until the line idles in it. It holds a `rate` item only for a stretch that begins after a gap in it.

## I2C's transfers, notes and short pulses

`i2c` reads a bus as NXP's specification describes it (UM10204 Rev. 7.0). A transfer runs from a
START to the STOP or the next START. So reading a register is two transfers, a write of its number
and a read, and the first says it ended in a repeated START.

| Kind | Row | Span | Anchor | Parent |
| --- | --- | --- | --- | --- |
| `transfer` | transfers | from its START to what ends it | its START | none |
| `address`, `byte` | bytes | from SCL's fall before the first bit to its fall after the acknowledge, or to what cuts it short | the rise that reads the first bit | its transfer |
| `no-answer`, `refused` | notes | its byte's | its byte's | its transfer |
| `held` | notes | SCL's low, from its fall to its rise | that fall | its transfer |
| `short-pulses` | notes | from the first pulse to the end of the last | where the first begins | its transfer |

A transfer's fields:

- `address`, or `10-bit address`, and `direction`. A 10-bit read sends only the address's two high
  bits, so its address is the one written just before it, with no STOP and no other address between.
  Without one, it's unknown.
- `reserved` names what the specification reserves the address for, such as a general call or a
  START byte.
- `moved` is how many data bytes it has and the first eight, as text for its label: "Write 0x50, 3
  bytes: 0x00 0x12 0x34".
- `ended by` is `STOP` or `repeated START`. It has none where a gap or the recording's end cuts it.

An `address` item is one byte: the address and direction, or a 10-bit address's low bits. A `byte`
holds its `data`, its `ack` and its `place` among the transfer's data bytes, from 1. Their bits are
sequences. Where a START, a STOP, a gap or the recording's end comes before the ninth bit, the byte
keeps the bits it has and says which came. Short of eight bits, its value is unknown. A bit counts
once SCL has fallen after it, because until then its clock may be a START's or a STOP's.

`no-answer` marks an address nobody acknowledges, and `refused` a written byte the device doesn't. A
byte the controller reads and doesn't acknowledge has no note: that's how a read ends. Neither has
an address that the specification lets nobody acknowledge: a START byte, a CBUS address and a
high-speed controller code. `held` marks SCL low inside a transfer for as long as the setting
`held`. It doesn't say who holds it, because a device that needs time and a controller that pauses
look the same.

The fields' drivers say who should drive SDA by the protocol. The lines don't show who does, so a
device that pulls SDA low out of turn is painted as the controller's. The controller drives the
START and the STOP, addresses, the data it writes and the acknowledge of what it reads. The device
drives the data it sends and every other acknowledge.

Nothing is decoded before the first START, or after a gap until the next one, because nothing says
where a byte begins.

### Which edges count

A slow edge can cross the threshold several times, and a clock line that does so adds bits. So a
line's level counts only once the line has held it for the setting `pulse`, and from the edge it
began at. That holds for both lines, before a START, a STOP or a bit is read from any edge. 50 ns,
the default, is what the specification has fast-mode devices ignore. No mode has a clock pulse that
short.

Shorter pulses are passed over. Inside a transfer a `short-pulses` note says where, one for each run
of them that no edge that counts parts. The recording still shows every edge. A byte's rate is
measured on those, so one with a short pulse on SCL can read a rate above the bus's.

Where both lines change at one tick, SDA changed while SCL was low. A setting of `0 ns` counts every
edge, and so does any recording whose ticks are as long as the setting.

### What it leaves out

- Lost arbitration: two controllers that collide read as the one that wins.
- Ultra Fast-mode, which has no acknowledge. Its bytes read as refused.
- What a device's registers mean. SMBus's commands, packet checks and time-outs are `smbus`'s.

A byte in which the lines change more than 65,536 times is cut there with its transfer, and says so.

## SMBus's messages, packet checks and time-outs

`smbus` reads I2C's transfers as messages of the System Management Bus specification, version 3.3.1.
We have no recording of a real SMBus, so everything here rests on that specification and on made-up
wires. A message is a write, a read, or a write and a read of the same device joined by a repeated
START.

| Kind | Row | Span | Anchor | Parent |
| --- | --- | --- | --- | --- |
| `message` | messages | from its START to its STOP | its START | none |
| `command`, `count`, `data`, `block`, `device`, `pec` | parts | the bytes it is | the rise that reads its first bit | its message |
| `wrong-pec` | notes | the packet error code's | the code's | its message |
| `timeout` | notes | SCL's low, from its fall to its rise | that fall | none |
| `byte-extended` | notes | a byte with its acknowledge, or the low between a message's last byte and what follows | where it begins | none |
| `extended` | notes | its message's | its message's START | none |

A message's fields:

- `address`, and `protocol`, by the specification's names (6.5): "Read Word". A host notification
  (6.5.9) and an alert's answer (A.2) are named by the addresses they go to. What fits no protocol is
  `Not SMBus`, such as a write of six bytes after a command that aren't a block.
- `could be`, the protocols it fits, where `protocol` isn't known.
- `command`, the first byte written. A Send Byte's only byte is given as one. Where a gap or the
  recording's end cuts the message, it has no item of its own: what follows could still make the
  message `Not SMBus`, which has no command.
- `written` and `read`, its values, whose low byte is sent first; `direction`, a Quick Command's bit;
  `from`, the device that an alert or a notification is from; and `moved`, any of those as text for
  its label, or how long its blocks are.
- `PEC`, whether its packet error code is `right`, `wrong` or there's `none`. A wrong code's item says
  what it should be.
- `refused`, what a device didn't acknowledge first: its address, the command, data, or its address
  again for the read.

A block's bytes come up to 32 to an item, as text where all of them are printable.

### What the wire can't settle

No byte says which protocol a message follows. It's told by how many bytes go each way, and some
lengths fit more than one:

- The last byte may be a packet error code or data. A Write Byte and a Send Byte with a code are both
  two bytes. The setting `pec` says which devices send codes.
- The first byte moved may be a block's count or data. A Write Word whose low byte is 1 looks like a
  block of one byte. The setting `blocks` says which commands move blocks.

Until a setting says, the message names each protocol it fits: "0x0B, command 0x10: Write Byte or
Send Byte with PEC". Its field `last byte` says whether that byte would be right as a code. That
settles nothing: a code may be wrong, and one byte in 256 is right by chance. A setting chooses only
between protocols the message fits. So a Read Word with a code is read as one with `pec` at `none`,
since three bytes read after a command fit nothing else. The address resolution protocol's messages,
to 0x61, always have a code (6.6.3).

The protocol is unknown too where more of the message may be missing, and `could be` names what's
there as well:

- a device refuses a byte, or SCL is held past the time-out in the last byte or before the STOP: the
  controller may have stopped there;
- the message begins with a read, and nothing shows the bus free before it: it may be the end of a
  message that began before the recording, or in a gap. After any STOP this no longer holds;
- a gap or the recording's end cuts it;
- both lines stay high for over 50 µs, which leaves the bus free (5.1.3) with no STOP.

### Time-outs and stretched clocks

These are measured on SCL's lows, which I2C hands on as its `held` notes. So `held` has to stay well
under 25 ms, as its default is, for them to be found.

- `timeout`: one low longer than 25 ms, from which a device may let go of the bus (4.2.2).
- `extended`: the lows of a message add up to over 25 ms, the most a target may add (4.2.4).
- `byte-extended`: the lows of one byte add up to over 10 ms, the most a controller may add (4.2.3).

The last two count each low for what it lasts past 100 µs, a clock's period at the lowest rate, and
leave out a time-out's. So they're a little short, never long. The lines don't show who holds SCL,
so neither note says who is at fault.

A recording with ticks longer than 50 µs is refused: that's half a period of the slowest clock, so
it shows neither the clock nor a bus left free.

### What it leaves out

- What a device's registers mean, the address resolution protocol's commands among them.
- Lows between messages, and those that I2C's `held` hides.
- A bus left free after a low shorter than `held`. I2C doesn't say when SCL rose before a START, so
  the two transfers read as one message.
- A clock high for over 50 µs inside a byte.

## SPI's transactions, words and lines

`spi` reads each time a select is on as a transaction, and the words each line carries in it. SPI has
no specification of its own. What a bus's parts do here is from their documents, named in the
module's doc, and no capture of a real bus has been read with it.

| Kind | Row | Span | Anchor | Parent |
| --- | --- | --- | --- | --- |
| `transaction` | transactions | from its select's start to its end; with no select, from a run's first clock to its last | where it starts | none |
| `mosi`, `wide` | MOSI | from its first bit's launch to its last clock's end | the edge that samples its first bit | its transaction |
| `miso` | MISO | the same | the same | its transaction |
| `left-over` | notes | from the first bit left over to what cuts it | its first bit's launch | its transaction |
| `odd-clock` | notes | the clock's level | where that starts | its transaction |
| `mode` | mode | the first transaction read in it | where that starts | none |

A word's `data` is a field of 8 bits, or `sized data` where the setting `bits` gives another size, in
whole bytes. `place` counts the words of its transaction from 1. `wide` is a word on several lines,
whose `lines` says how many. Its bits are one hex digit a clock, the first line's bit the lowest.
Fields name who drives a line, `controller` for MOSI and `device` for MISO; nothing says who drives a
wide word, so it names nobody.

### The mode

Modes 0 and 3 sample at the clock's rise, and 1 and 2 at its fall. With `mode` at `measured`, the
edge comes from the data: a line that changes at one edge is sampled at the other. The controller's
line decides, by its first 16 changes. A device answers late, so its line counts only where the
controller's never changes. Where neither says, the rise is assumed, and the `mode` item says so. The
clock's level as the select turns on gives the rest. The mode is measured where the input begins and
again after a gap. So a pass over a recording cut short may measure another mode than one over the
whole.

### Without a select

A pause of 8 clocks ends a run of words. Words before the first such pause may begin anywhere, so
their `start` is unknown, and says why, unless the clock was quiet that long where the input begins.
A pause inside a word cuts it. What follows is a run of its own.

### Several data lines

The ports are a run of 2, 4 or 8, and the channels given say how many (DECODING.md, "The decoder").
`together` says which words come on all of them:

- `measured`: those from the word in which a line past MISO first moves, to the transaction's end. A
  move before the first clock doesn't count, and one after a word's last sample is the next word's. On
  two lines that's none, so dual reads need one of the others. So does blank data on lines pulled up.
- `flash commands`: those that the first byte says, by 15 commands of serial flash that use several
  lines and 12 that keep to one. A line that moves sooner is believed over a command for four. After
  any other byte it's as `measured`. It needs words of 8 bits.
- `always`: every one.

A word's bits have to come out even on the lines, so with several of them 9 bits are refused.

### What it leaves out

- Which clocks are dummy clocks: they come out as words.
- Reads that sample at both edges (DTR), and flash whose own command set comes on four lines without
  `always`.
- A command that means different things on different parts. 0x32 has an address of 2 bytes on the
  W25N01GV and of 3 on the W25Q128JV, and it's read as the second. Commands of a flash set to
  addresses of 4 bytes are read as if of 3, but for those with a number of their own.
- Several selects at once: each device's select is an analysis of its own.

## A serial flash's commands, busy times and notes

`flash` reads SPI's transactions as the commands of a serial NOR flash. The commands are from two parts'
documents, the W25Q128JV's, revision F, and the MX25U51245G's, revision 1.1. We have no capture of a real
flash, so nothing here has been tried on one. SPI has to read the lines as the flash does: give it
`together = "flash commands"` where reads come on several lines, as the preset does.

| Kind | Row | Span | Anchor | Parent |
| --- | --- | --- | --- | --- |
| `command` | commands | its transaction's | where that starts | none |
| `address`, `mode`, `dummy`, `data`, `status` | parts | the bytes it is | the edge that samples its first bit | its command |
| `busy` | busy | from the end of a program, an erase or a write of a status to the first status that says it's done | where it starts | none |
| `not-enabled`, `wrong-end`, `while-busy`, `wrapped` | notes | its command's | its command's | its command |

- **Which command.** The first byte says, and three of them stand for two commands: 0xAB, 0x35 and 0x38.
  Whether anything follows tells which. A byte that's no command here has its code and how many bytes
  follow.
- **Addresses** have 3 bytes until 0xB7 sets the flash to 4, or 4 by the command itself. A flash set to 4
  before the recording began reads wrong until its first erase, whose length shows it, unless the setting
  says so.
- **Dummy clocks** are counted by the command, as both parts have them at power-up. A flash set to others
  has its data begin too early or too late.
- **Busy** is what the reads of the status bound: `127 µs to 158.75 µs` is from the last that said busy
  to the first that didn't. Where nobody asks again before the next command, it ends there, incomplete,
  with how long it was busy at least.
- **The notes that are errors** are a write with no Write Enable before it, one whose select doesn't end
  with its last byte, and a command sent though the last status said busy. The flash ignores the first two.
  The third it may have taken, if it was done by then: a driver that asks once and then waits a fixed time
  has this note after each write. One that never asks has none. `wrapped` is no error, since some drivers mean it.
- **What makers disagree on** goes by what follows, where that tells. 0x15 is named `Read Status 3`, as
  Winbond has it. It reads Macronix's configuration register, and nothing on the wire says which.

Not read: commands on four lines at once, after 0x35 or 0x38 alone; continuous read, which has no command;
data on both edges of the clock, which `spi` doesn't read either; and NAND flash, whose commands have
other meanings.

## Summaries

`swd-sessions` and `clock` summarise many transfers or periods in a few items, whose fields are the
figures a script reads.

An SWD session is a run of transfers whose pauses are no longer than the setting `pause`, 20 ms by
default. Its label counts its transfers and their acknowledges and gives its clocks, as "1,000
transfers, 990 OK, 10 WAIT; read data 30.0 MHz, write data 50.0 MHz". Its fields `request`,
`read_data` and `write_data` are those clocks in MHz to a tenth, as an annotation's values are
written: each the median over the session's OK transfers of each one's mean period across the
phase. The request's phase is rises 0 to 7. A read's data runs from its data bit 1 to its parity,
and a write's over its 32 data bits, rises 13 to 44 in both. That leaves out the period in which
the probe checks a read's acknowledge, so a pause there moves nothing.

Within a session, an OK transfer joins the group of its kind and its typical data period, the
median of those 31 periods at the recording's resolution. Each has an item of its own, linked to
SWD's transfer, its group and its session, and labelled with SWD's label and its group: "Read DP
0x04: OK, 0x00000040 (one of 900 whose data periods are mostly 33 ns)". A data period at least
the setting `stretch` past its group's typical is a stretch, an item with a period measure on
SWCLK: "A read-data period of 6000 ns among mostly 100 ns ones; 10 of 900 reads have one". The
4 ns default is half a cycle of a 150 MHz probe clock, 3.3 ns, rounded up to the nanosecond: a
period counts once it runs closer to a cycle longer than to the typical. Each WAIT, FAULT, missing
or invalid acknowledge and wrong data parity has an item numbering it among the session's of its
kind, as "FAULT to a write DP 0x08 (1 of 1)". A count in a label shows once the group or session
it counts has closed.

A clock session is a run of a channel's rises whose pauses are no longer than `pause`, 20 ms by
default. A gap of at least the setting `gap`, 5 us by default, ends a burst, and a burst of at
least 8 periods joins the group of its median period. The session's label gives the four largest
groups' shares of its periods, those of 1% or more: "Bursts at 33 ns 40%, 53 ns 20%, 100 ns 15%,
200 ns 15% of the periods". Each group of at least the setting `share`, a percent with up to 2
decimal places, 2% by default, has an example: the first run of 32 periods or more each at most
twice the group's period, up to 64 of them, among a burst's first 4,096 rises; else its longest
burst's first 64. Its label gives the group's most common lengths, "Bursts at 33 ns: 33 ns 90%, 53
ns 5%, 73 ns 3% of their 20,000 periods", and its measure the rate on the clock.

Periods are counted at the recording's resolution, and lengths within a tick of the most common
are counted together, written as their mean to the tick, in the digits one tick supports: 7 ticks of
96 MHz, 72.9 ns, as 70 ns. The most common length not yet counted takes the lengths a tick either
side of it, the shorter of two as common first. So a 33.3 ns clock read every nanosecond, 33 and 34
ns in turn, reads as 33 ns, and a 1000 ns clock that jitters by a tick as 1000 ns. Groups whose
medians are within a tick of each other are counted as one in the same way, weighted by their
periods, with the earliest example. A group is written as its most common lengths where those lie
within a tick of its bursts' median, and as that median otherwise: where bursts mix lengths, they
centre on none of them.

## Settings

Each setting gives what a decoder can't learn from a recording that starts partway through a
session, or a choice the wire leaves open. A recipe names each by its key, below, and a form shows
its label, "Turnaround cycles" for `turnaround`:

- `swd`: `turnaround`, one to four cycles, and `orundetect`, as they stand where the recording
  starts. Writes to DLCR and CTRL/STAT on the wire change both from there.
- `jtag`: `chain`, each TAP's IR length, the TAP nearest TDO first, to cut scans into each TAP's
  part. `tdo_edge`, the TCK edge TDO is read at: the rise, the fall after it, or whichever the IR
  scans' captures show, the default.
- `jtag-dp`: `tap`, the debug port's place in JTAG's chain.
- `adiv5`: `idr`, each AP's IDR where the recording starts, until an IDR read gives it.
- `cjtag`: `start_up`, whether a reset leaves the controller online or offline, and
  `assume_qualified`, whether the target drives TDO where the controller's counts aren't known.
  `tdo_at_least`, a time, is the least a TDO element runs from fall to fall for its packet to
  name drivers. 0, the default, takes every packet. For a TDO delay of n cycles of the probe's
  clock, give n − ½ cycles: a recording reads an n-cycle length a tick or two either side of it.
  8 cycles of 150 MHz, 53.3 ns, gives 50 ns, which keeps the 8-cycle packets a recording at 1 ns
  reads as 52 ns and drops the 7-cycle ones it reads as 46 or 47 ns. `burst_gap`, a time, is the
  longest low phase of TCKC inside a burst. 0, the default, takes a low phase no longer than four
  times the period before it. `pad` says who drives OScan6's PAD element: the probe, the default,
  as reference probes do, or nobody.
- `uart`: `baud`, the bits a second, from 1 to 1,000,000,000 with up to 2 decimal places, 115,200 by
  default; and `measure`, whether the rate is measured instead. `data`, 5 to 9 data bits; `parity`,
  `"none"`, `"even"`, `"odd"`, `"mark"` or `"space"`; and `stop`, `"1"`, `"1.5"` or `"2"`: 8N1 by
  default. `msb_first`, whether a byte's most significant bit comes first, and `inverted`, whether
  the line idles low.
- `i2c`: `pulse`, a time, the shortest a level lasts to count, 50 ns by default, and `held`, a time,
  how long SCL stays low before a note says so, 50 us by default.
- `smbus`: `pec`, whose messages end in a packet error code where the wire leaves that open:
  `"not said"`, the default, which names both ways, `"none"`, `"all"`, or `"listed"`, those of the
  devices in `pec_devices`, by 7-bit address. `blocks`, which commands move a block after its count:
  `"not said"`, the default, `"none"`, or `"listed"`, those in `block_commands`, each a device's
  address and a command, as `0x0B20` for command 0x20 of device 0x0B.
- `can`: `bitrate`, the bits a second, and `data_bitrate`, those of a CAN FD frame's data where it
  switches its rate, each from 1,000 to 20,000,000: 500,000 and 2,000,000 by default. `sample_point`
  and `data_sample_point`, how far into a bit the nodes sample it at each rate, from 50 to 90 percent,
  75 by default. `inverted`, whether the line idles low.
- `spi`: `mode`, `"measured"`, the default, or `"0"` to `"3"`; `together`, `"measured"`, the default,
  `"flash commands"` or `"always"`; `bits`, a word's, from 4 to 32 and 8 by default; `lsb_first`,
  whether a word's lowest bit comes first; and `active_high`, whether the select is high while it's
  on.
- `flash`: `address`, how long an address is: `"by the commands"`, the default, `"3 bytes"` or
  `"4 bytes"`; and `page`, how many bytes a page has, 256 by default.
- `swd-sessions` and `clock`: their times and `share`, as Summaries says.

A time is given with its unit, as `"50 ns"` or `"5 us"`, and binds to the nearest whole number of
the recording's ticks. I2C's two bind to the fewest ticks that last as long. The clock's `share` and
the UART's `baud` are each a whole number or a number with up to 2 decimal places, as `2` or
`45.45`, and CAN's sample points one with up to 1.

## State as data

SWD has output version 6 and state version 6, the clock 3 and 3, MEM-AP 2 and 2, SMBus and SPI 2 and 1, the
UART, CAN and the flash 1 and 1, and every other decoder here 3 and 2.

The host writes the type each decoder names as its `State`, in postcard's encoding, with maps in key
order. It holds each tick to 2^60 from 0 and each count to 2^62. A decoder's `restore` refuses only
what it would panic on, such as a turnaround outside 1 to 4 cycles, a scan's bits that don't fit its
length, or more zero-bit scans than cJTAG counts. SWD's holds the clock rises of the transfer under
way, and where known input starts, those of the few that say whether the first is one.

`swd-sessions`' `session` and `group` are summary kinds, and so are the clock's `session` and
`clock` and the UART's `rate`.

## Expected output

`tests/expected/` holds each decoder's output on the committed fixtures, at its versions, and
`tests/expected.rs` checks the decoders against it (DECODING.md, "Writing a decoder", says what it
holds and how to write it again). The fixtures and what they exercise:

| Fixture | Decoders |
| --- | --- |
| `web/fixtures/identify-swd.tickwave` | `swd`, `adiv5`, `mem-ap`, `swd-sessions`, and `clock` on SWCLK |
| `web/fixtures/identify-jtag.tickwave`, without TDO | `jtag`, and `clock` on TCK |
| `testdata/decoders/jtag-dap.tickwave` | `jtag` with TDO on a chain of two TAPs, `jtag-dp`, `adiv5` and `mem-ap` |
| `testdata/decoders/cjtag.tickwave` | `cjtag`, and `jtag` on it |
| `testdata/decoders/swd-wait-runs.tickwave` | `swd`'s runs of WAITs |
| `testdata/decoders/uart.tickwave` | `uart` on TX, at a rate given and measured, and on RX, an inverted 7O2 line |
| `testdata/decoders/i2c.tickwave` | `i2c`, as it comes and with every edge counting |
| `testdata/decoders/smbus.tickwave` | `smbus`, as it comes and told which device sends codes and which command moves a block, and `i2c` under it |
| `testdata/decoders/can.tickwave` | `can` |
| `testdata/decoders/spi.tickwave` | `spi` on four lines, measured and by the flash's commands, and MOSI with no select |
| `testdata/decoders/flash.tickwave` | `flash`, and `spi` under it by the flash's commands |

The clock's state isn't held, since the decode record takes no checkpoints of its chain.

## Recipes

With the `recipe` feature, `recipe::registry()` holds these decoders for a host binding a recipe
(`escapement-tickwave-decode`'s README describes recipes), and offers six of the recipes in
`recipes/` as presets. `swd.toml`, `jtag-adi.toml`, `cjtag-adi.toml`, `smbus.toml` and `flash.toml` are
each a whole stack.
`uart.toml` is two UARTs side by side, `uart-tx` on the channel TX and `uart-rx` on RX, both at the
settings' defaults. `jtag.toml` and `cjtag.toml` there are JTAG alone and cJTAG with JTAG, for a
chain the presets don't fit.

The JTAG presets take one Arm debug TAP with a 4-bit IR. A chain with more TAPs needs its own
`chain`, and JTAG-DP's `tap` the debug TAP's place in it.

## Checking against a recording

The examples run a stack over a recording and print what it decoded, to compare with another
implementation or check against what a standard guarantees:

```sh
cargo run --release -p escapement-tickwave-decoders --example swd_canon -- capture.tickwave
cargo run --release -p escapement-tickwave-decoders --example jtag_check -- capture.tickwave
cargo run --release -p escapement-tickwave-decoders --example cjtag_check -- capture.tickwave
```

- `swd_canon` and `jtag_canon` print counts and a digest of every item rendered by name, which
  doesn't depend on how operations are encoded.
- `jtag_check` checks JTAG where TDO is recorded against what IEEE 1149.1 guarantees: every IR
  scan captures a value whose two lowest bits are 01, and a DR scan after Test-Logic-Reset, before
  any IR scan, shifts out IDCODE or BYPASS.
- `cjtag_check` checks the JTAG that cJTAG feeds in the same way, and prints cJTAG's counts.
- `step_times`, `view_times`, `cjtag_seek` and `cjtag_window` time the host: a step, a decode
  view's forward pass on a worker, a seek through checkpoints, and a window decoded beside the
  pass.

The tests run every stack, the UART, I2C, CAN and SPI on seeded random wires and through the host,
and `fuzz/` has a target for each stack and one each for the UART, I2C with SMBus on it, CAN and SPI.
SPI's has a serial flash on it. I2C's, SMBus's, CAN's, SPI's and the flash's wires are all synthetic: their tests hold them to what the nodes, or a
controller and devices, were told to send. CAN rests on ISO 11898-1 alone, and has read no real bus.
