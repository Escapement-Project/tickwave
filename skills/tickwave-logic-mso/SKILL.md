---
name: tickwave-logic-mso
description: Get captures from a Saleae logic analyser (Logic MSO, Logic 8, Logic Pro) into tickwave recordings, from a script that uses Saleae's automation API (the logic2-automation or saleae.automation Python package), from a saved .sal file, or from a raw data export. Use it when writing or changing a script that captures with Logic 2, when somebody has a .sal file or a Saleae export folder to be looked at, or before exporting a capture to CSV to read it with numpy.
license: MIT OR Apache-2.0
---

# From a Saleae analyser to a recording

A `.tickwave` recording has exact ticks, the channels' names and where nothing was recorded. It opens in a viewer, and as numpy arrays in Python. Go straight to one. A script that parses a CSV export has to do all of that again.

## From a script

It takes the `tickwave` Python package, which isn't on PyPI: a wheel is with each release on <https://github.com/Escapement-Project/tickwave/releases>. Saleae's server has to run on the same machine as the script.

**Only one program has the analyser.** Whichever opens first takes every Saleae device, and the next one finds none. If Logic 2's window is open, it may be somebody's session: ask before you close it.

```python
import tickwave.saleae

with manager.start_capture(device_id=mso, device_configuration=device,
                           capture_configuration=trigger) as capture:
    start_what_is_measured()
    capture.wait()
    capture.save_capture("/full/path/boot.sal")
    rec = tickwave.saleae.record(capture, device, "boot.tickwave")
```

- **`wait()` is for a timed or a triggered capture.** A manual one ends with `stop()`, and never takes both. Give `wait()` a timeout, or it waits for ever for a trigger that doesn't come.
- **One `Manager` for all captures of a run.** Each launch has the analyser look for its probes again.
- **Save the `.sal` first.** The capture is gone once the `with` ends, and an error inside ends it.
- **Name the channels in the device configuration.** The recording takes those names. One recorded both ways has its digital half as `VDD_digital`.
- **Set `probe_attenuation`.** It's 1.0 unless you do, and with a 10x probe every voltage is then a tenth.
- **An MSO's scope inputs above 25 MS/s** need an analog trigger.
- **Then ask `rec`:** `rec.edges("CLK").rises`, `rec.samples("VDD").values`, `rec.periods("CLK")`, `rec.items("swd/transfer", recipe="swd")`. Times are whole ticks, and `rec.seconds(ticks)` turns them into seconds. `help(tickwave.Recording)` has the rest.
- **Look at the first capture before you take a hundred:** `tickwave look boot.tickwave` says what each channel does. A channel that never moves is often a wrong pin or a wrong threshold.

## From a `.sal`

Only Saleae's software reads the samples in a `.sal`, so it's loaded through the same API. Name the channels you want. To see which it holds, look in the zip that it is: `meta.json` has them, though Saleae doesn't document how.

```python
from saleae.automation import DigitalInstrumentChannel

channels = {DigitalInstrumentChannel(2, 0): "SWCLK", DigitalInstrumentChannel(2, 1): "SWDIO"}
with manager.load_capture("/full/path/boot.sal") as capture:
    rec = tickwave.saleae.record(capture, channels, "boot.tickwave")
```

Ports count from 0 here and from 1 in file names: `DigitalInstrumentChannel(2, 0)` is `digital_3_0.bin` in an export.

That's for a Logic MSO. For a Logic 8 or a Logic Pro, give a `LogicDeviceConfiguration` with the channels and the `digital_sample_rate` it was captured at, which their export doesn't say.

## From an export

`tickwave convert saleae export/ --channel digital_0=CLK --channel analog_1=VDD -o boot.tickwave` reads the folder of a raw data export in the binary format. For a Logic 8 or a Logic Pro give `--rate 50M` too, the rate it was captured at. Their export doesn't say it, and it's worked out from the edges otherwise. `tickwave verify boot.tickwave --against export/` checks it, edge by edge.

## What to watch for

- **An MSO's two digital ports start some milliseconds apart.** Through `tickwave.saleae` each channel keeps all that its port recorded, and `unknown` covers the time before the later one began. Don't read that as a low level: `level_at` gives -1 there.
- **An export starts every file at the latest start among them,** so one of both ports loses the beginning of the earlier. Prefer `tickwave.saleae` there.
- **Lost samples are gaps, not levels.** `rec.edges(...).unknown` has them. Don't measure across one. Only an MSO's digital channels say where they are.
- **A pulse shorter than the sample period** may not be there at all, and no edge is known better than to a sample period. For timing to a few nanoseconds take a scope input rather than a digital probe, and its edges by `rec.edges("CLK", low=0.8, high=2.0)`.
- **An oddity that lines up with another channel's edges** is often the analyser's ground lead, not the board. Try it with a shorter one before you report it.
- **Disk:** the raw export lies beside the recording while it's converted, at 4 bytes a sample: 4 GB for a second of one input at 1 GS/s.
