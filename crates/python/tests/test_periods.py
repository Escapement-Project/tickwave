import json
import re
import zipfile
from fractions import Fraction

import made
import numpy as np
import pytest

import tickwave


def running(periods):
    """The mean of those Tukey's fences keep, by ANNOTATIONS.md's "Measures"."""
    p, n = np.sort(periods), len(periods)
    low, high = p[(n - 1) // 4], p[-(-3 * (n - 1) // 4)]
    reach = 1.5 * max(high - low, 1)
    return p[(p >= low - reach) & (p <= high + reach)].mean()


def test_periods_are_the_rises_apart(energy):
    for name, channel in (("smbus", "SCL"), ("uart", "RX"), ("cjtag", "TCKC")):
        rec = tickwave.open(made.TESTDATA / f"decoders/{name}.tickwave")
        periods = np.diff(rec.edges(channel).rises)
        read = rec.periods(channel)
        assert (read.count, read.least, read.most) == (len(periods), periods.min(), periods.max())
        assert read.mean == pytest.approx(running(periods))
        assert isinstance(read.least, int)


def test_a_period_has_a_high_time_and_one_speed_or_more():
    """Held to `tickwave measure`, which has them by the same names or as a pulse's median."""
    speeds = set()
    for name, channel in (
        ("smbus", "SCL"),
        ("spi", "SCK"),
        ("cjtag", "TCKC"),
        ("i2c", "SCL"),
        ("uart", "RX"),
    ):
        path = made.TESTDATA / f"decoders/{name}.tickwave"
        rec = tickwave.open(path)
        half = f"{rec.length // 3}..{rec.length // 2}"
        for window in (f"0..{rec.length}", half):
            start, stop = map(int, window.split(".."))

            def measured(*what):
                out = made.tickwave("measure", path, "--window", window, "--json", *what)
                return json.loads(out.splitlines()[1])

            high = measured(f"{channel}:fall", "--after", f"{channel}:rise")
            read = rec.periods(channel, start, stop - 1)
            assert read.high == high["median"]
            assert read.mixed == measured(channel)["mixed"]
            speeds.add(read.mixed)
        pulses = [f - r for r, f in zip_pulses(rec.edges(channel))]
        assert rec.periods(channel).high == sorted(pulses)[(len(pulses) - 1) // 2]
    assert speeds == {False, True}


def zip_pulses(edges):
    """Each rise with the fall after it, but where a gap lies between."""
    ticks, falls = edges.ticks.tolist(), set(edges.falls.tolist())
    gaps = edges.unknown.tolist()
    for a, b in zip(ticks, ticks[1:], strict=False):
        if a not in falls and b in falls and not any(a < lost <= b for lost, _ in gaps):
            yield a, b


def test_no_period_runs_across_a_gap():
    rec = tickwave.open(made.TESTDATA / "decoders/i2c.tickwave")
    edges = rec.edges("SCL")
    [[lost, found]] = edges.unknown.tolist()
    sides = [np.diff(edges.rises[edges.rises < lost]), np.diff(edges.rises[edges.rises >= found])]
    read = rec.periods("SCL")
    assert read.count == len(sides[0]) + len(sides[1]) == len(edges.rises) - 2
    assert read.most == max(s.max() for s in sides)


def test_the_figures_are_the_ones_an_inset_states():
    """`tickwave decode --json` gives each item its measure in an inset's words."""
    stated = 0
    for name, channel in (
        ("charts/clock", "CLK"),
        ("decoders/i2c", "SCL"),
        ("decoders/spi", "SCK"),
    ):
        path = made.TESTDATA / f"{name}.tickwave"
        rec = tickwave.open(path)
        lines = made.tickwave(
            "decode", path, "-d", f"clock:clock={channel},pause=1 ms", "--json"
        ).splitlines()
        for item in filter(lambda item: item["measure"], map(json.loads, lines)):
            text = item["measure"]["text"].replace("\u00a0", " ")
            rate, unit, kept, count = re.fullmatch(
                rf"{channel} ([\d.]+) ([kM]?)Hz mean of (?:(\d+) of )?(\d+) periods", text
            ).groups()
            # A measure leaves out an edge at its end, which a selection keeps.
            read = rec.periods(channel, item["start"], item["end"] - 1)
            assert read.count == int(count), text
            assert kept is None or read.most > 1.4 * read.mean, text
            hertz = {"": 1, "k": 10**3, "M": 10**6}[unit]
            shown = float(rec.ticks_per_second) / read.mean / hertz
            assert f"{shown:.{len(rate.partition('.')[2])}f}" == rate, text
            stated += 1
    assert stated >= 6


def test_an_edge_at_stop_ends_a_period():
    rec = tickwave.open(made.TESTDATA / "decoders/spi.tickwave")
    rises = rec.edges("SCK").rises
    assert rec.periods("SCK", rises[0], rises[1]).count == 1
    assert rec.periods("SCK", rises[0], rises[1] - 1).count == 0
    assert rec.periods("SCK", rises[0] + 1, rises[2]).count == 1
    fall = rec.edges("SCK").falls[0]
    assert rec.periods("SCK", rises[0], fall).high == fall - rises[0]
    assert rec.periods("SCK", rises[0], fall - 1).high is None


def test_no_period_has_no_figures(energy):
    rec = tickwave.open(made.TESTDATA / "decoders/spi.tickwave")
    for span in ((5, 5), (rec.length + 1, rec.length + 10), (0, 1)):
        read = rec.periods("SCK", *span)
        assert (read.count, read.mean, read.least, read.most) == (0, None, None, None)
        assert (read.high, read.mixed) == (None, False)
    with pytest.raises(ValueError, match="V is analog, and this reads digital channels"):
        energy.periods("V")


def test_a_period_of_a_slower_clock_is_exact(tmp_path):
    """A merge onto a faster axis, whose ticks the slower capture's don't fall on."""
    for name, rate in (("a", 1_000_000_000), ("b", 400_000_009)):
        levels = np.tile(np.array([0, 0, 1], np.uint8), 500)
        with zipfile.ZipFile(tmp_path / f"{name}.sr", "w") as z:
            z.writestr("version", "2")
            z.writestr(
                "metadata",
                f"[device 1]\ncapturefile=logic-1\ntotal probes=1\nsamplerate={rate} Hz\n"
                f"total analog=0\nprobe1={name.upper()}\nunitsize=1\n",
            )
            z.writestr("logic-1-1", levels.tobytes())
        made.tickwave(
            "convert", "sigrok", tmp_path / f"{name}.sr", "-o", tmp_path / f"{name}.tickwave"
        )
    made.tickwave(
        "merge", tmp_path / "a.tickwave", tmp_path / "b.tickwave", "-o", tmp_path / "m.tickwave"
    )
    rec = tickwave.open(tmp_path / "m.tickwave")
    read = rec.periods("B")
    assert read.least == read.most == 3 * Fraction(10**9, 400_000_009)
    assert read.mean == pytest.approx(float(read.least))
    assert read.high == Fraction(10**9, 400_000_009)
    # Each edge is at the tick at or before it, so the ticks alone say 7 or 8.
    assert set(np.diff(rec.edges("B").rises)) == {7, 8}
