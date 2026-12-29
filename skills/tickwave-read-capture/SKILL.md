---
name: tickwave-read-capture
description: Work out what a logic analyser or oscilloscope capture shows, with the tickwave command. Use it when you're given a capture (.tickwave, .sr, .vcd, a Saleae export or a CSV of samples) and asked what is on each wire, why a bus or a board misbehaves, how fast a clock really runs, how long something takes after something else, what a UART, I2C, SPI, SWD, JTAG or CAN line says, or how two captures differ; or when somebody asks about what they have open in the tickwave viewer. Use it before writing a script that reads edges.
license: MIT OR Apache-2.0
---

# Reading a capture

The `tickwave` command answers most questions about a capture without a script. It reads a raw one as it is: a `.sr`, a `.vcd`, a CSV, or the folder of a Saleae export. If it isn't installed, it's on <https://github.com/Escapement-Project/tickwave/releases>.

1. **Begin with `tickwave look CAPTURE`,** and read all of it. It says what each channel does, what is unlike the rest, and which protocols the lines read as. `tickwave look GOOD --against BAD` says how two captures differ.
2. **Run the commands it prints under "Next".** They decode what it found, and they work as they stand.
3. **For anything else,** `tickwave help` lists the commands with an example of each. With `--json`, `look`, `edges`, `measure` and `decode` give their answers to a script.

If somebody asks about what they have open or selected in the viewer, `tickwave viewing` says what that is.
