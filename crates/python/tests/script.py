"""What a script does with a recording of SWCLK and SWDIO. test_stub.py has the type checkers read
it, and runs it."""

import sys
from fractions import Fraction
from typing import assert_type

import numpy as np
from numpy.typing import NDArray

import tickwave

Ticks = NDArray[np.int64]

rec = tickwave.open(sys.argv[1])
clk, dio = rec.edges("SWCLK"), rec.edges("SWDIO")
bits = dio.level_before(clk.rises)  # SWDIO as each SWCLK rise samples it
print(len(bits), "bits,", np.count_nonzero(bits), "of them high")
reads = rec.items("swd/transfer", recipe="swd")
print(len(reads), "transfers,", len(rec.items("swd/parity", recipe="swd")), "parity errors")

assert_type(bits, NDArray[np.int8])
assert_type(reads.start, Ticks)
assert_type(reads.label, NDArray[np.str_])
assert_type(clk.rises, Ticks)
assert_type(rec.seconds(clk.rises), NDArray[np.float64])
assert_type(rec.seconds(np.int64(7)), float)
assert_type(rec.seconds([1, 2]), NDArray[np.float64])
assert_type(rec.ticks_per_second, Fraction)
for lost, found in dio.unknown.tolist():
    print("lost for", rec.seconds(found - lost), "s")

swdio = rec.edges("SWDIO", clk.rises[0], "1 ms")
if swdio.first == 1 and swdio.level_at(5) != -1:
    print("high at first")

periods = rec.periods("SWCLK")
if periods.mean is not None:
    print("a mean of", rec.seconds(periods.mean) * 1e9, "ns over", periods.count)

for channel in rec.channels:
    if channel.kind == "analog":
        volts = rec.samples(channel.name, stop=channel.known[1])
        if volts.step is not None:
            assert_type(rec.seconds(volts.step), float)
        assert_type(volts.ticks, Ticks)
        print(volts.values.max(), channel.unit)

for note in rec.annotations:
    assert_type(note.end, int | None)
if "reset" in rec.annotations:
    print(rec.annotations["reset"].start)
waits = rec.items("transfer", "1 ms", recipe=["swd", "adiv5"])["ack"] == "WAIT"
print(np.count_nonzero(waits), "of them told to wait")
if len(sys.argv) > 2:
    rec = tickwave.convert(sys.argv[2], "b.tickwave", {"digital_0": "SWCLK", "digital_1": "SWDIO"})
try:
    rec.edges("SWO")
except tickwave.NotFound as e:
    print(e)
