# The decoders' synthetic fixtures

Recordings for the reference decoders' expected output (`crates/decoders/tests/expected.rs`), for
the decoders no committed capture exercises. The tests' encoders write them, and they are
committed, so the expected output is pinned to these inputs. A change to an encoder leaves them as
they are.

| File | What it holds | Decoders |
| --- | --- | --- |
| `jtag-dap.tickwave` | TCK, TMS, TDI and TDO at a 1 µs period: a chain of a DAP with a 4-bit IR, nearest TDO, and a 6-bit TAP. The DAP's IDCODE, then accesses through JTAG-DP: a DP write, an AP's IDR read whose result comes back a scan later, a WAIT, then a memory read with CSW and TAR written and DRW read. (`crates/decoders/tests/common/jtag_wire.rs`, `dap_session_then(memory_read)`, its times ten times longer.) | `jtag`, `jtag-dp`, `adiv5`, `mem-ap` |
| `cjtag.tickwave` | TCKC and TMSC: two cJTAG OScan1 sessions, each from its own activation, with IDCODE through IR and DR and a 256-bit DR scan. (`crates/decoders/tests/common/cjtag_wire.rs`, `synth_with(&[], 2)`, its times three times longer.) | `cjtag`, and `jtag` on it |
| `swd-wait-runs.tickwave` | SWCLK and SWDIO at a 1 µs period: runs of WAITs to one request. One the recording starts in, one of three that a retry ends OK, one a FAULT ends, one not retried, one of 40 that several of the record's checkpoints fall inside, and one the recording ends in. (`crates/decoders/tests/expected.rs`, `wait_runs`, through `crates/decoders/tests/common/mod.rs`'s `bits` and `wires`.) | `swd` |
| `uart.tickwave` | Two UART lines. TX at 115,200 baud, 8N1: text back to back, the recording starting inside a byte of it, then after an idle more text, a break that begins inside a byte, a glitch, a byte a 50 µs gap cuts, longer text, bytes above ASCII, and a byte the recording ends in. RX at 57,600 baud, 7O2 and inverted: text, a wrong parity bit, a framing error, longer text, and a break the recording ends in. (`crates/decoders/tests/expected.rs`, `uart_lines`, through `crates/decoders/tests/common/uart_wire.rs`.) | `uart` |
| `i2c.tickwave` | SCL and SDA at 400 kHz: a recording that starts inside a read; a memory's text read back after its place is written; a clock held for 80 µs; an address nobody answers; a written byte refused; a 10-bit address written and read; a general call; a START byte; a START and STOP with nothing between; a byte a STOP cuts; chatter as SCL rises, and a glitch on SDA; a byte a 30 µs gap cuts; longer text; and a byte whose clock is held as the recording ends. (`crates/decoders/tests/expected.rs`, `i2c_bus`, through `crates/decoders/tests/common/i2c_wire.rs`.) | `i2c` |
| `smbus.tickwave` | SCL and SDA at 100 kHz: a battery that sends packet error codes, and a sensor that sends none. A recording that starts inside a word's read; the battery's charge and its name, a block; a wrong code; a byte refused; an address nobody answers; a Quick Command; an alert answered, and one nobody has; a notification to the host; a write of no protocol; a clock stretched past 10 ms in a byte and 25 ms in its message; a time-out; the bus left free with no STOP; each other protocol; the address resolution protocol's first command; and a read that the recording ends in. (`crates/decoders/tests/expected.rs`, `smbus`, through `crates/decoders/tests/common/i2c_wire.rs`.) | `smbus`, and `i2c` under it |
| `can.tickwave` | A CAN bus at 500 kbit/s, and 2 Mbit/s in CAN FD data: a frame the recording starts in; classic, remote and FD frames with 11-bit and 29-bit identifiers; a frame an error flag ends; an overload flag; a frame no node acknowledges; one a 5 µs gap cuts; classic and FD frames of each length; and one the recording ends in. (`crates/decoders/tests/expected.rs`, `can_bus`, through `crates/decoders/tests/common/can_wire.rs`.) | `can` |
| `spi.tickwave` | SCK, CS, MOSI, MISO, IO2 and IO3 at 1 MHz, a flash in mode 0: a recording that starts inside a read; its JEDEC ID; a select with no clock; its status; text read on one line, then on four with its address on one line and on four; a byte the select's end cuts; a clock that pauses inside a byte, and one too short; bytes a 3 µs gap cuts; a page written on four lines; longer text; and a read the recording ends in. (`crates/decoders/tests/expected.rs`, `spi_bus`, through `crates/decoders/tests/common/spi_wire.rs`.) | `spi` |
| `flash.tickwave` | SCK, CS, MOSI, MISO, IO2 and IO3 at 10 MHz, a serial flash in mode 0: released from power-down; its JEDEC ID and SFDP; an erase, with its status read until it's done; a page written past its end; one written with no Write Enable; a long read on one line, and one on four; an erase whose select ends inside a byte, and the same one whole; a read while the status said busy; a read with a 4-byte address; and a write the recording ends in. (`crates/decoders/tests/expected.rs`, `flash_bus`, through `crates/decoders/tests/common/spi_wire.rs`.) | `flash`, and `spi` under it |

Each is long enough for a decode record's pass to read it in several steps, so the record takes
checkpoints between them.

To write them again:

```sh
TICKWAVE_FIXTURES=write cargo test -p escapement-tickwave-decoders --features recipe --test expected the_synthetic_fixtures
```

Their content ids change only where their bytes do. Writing them again with a change then needs the
expected output written again too: `TICKWAVE_EXPECTED=overwrite`, as DECODING.md's "Writing a
decoder" says.
