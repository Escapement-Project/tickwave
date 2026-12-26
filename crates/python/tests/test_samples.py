import json
import struct
import zipfile
from fractions import Fraction
from math import floor

import made
import numpy as np
import pytest

import tickwave


def test_samples_are_the_sessions_own(capture):
    with zipfile.ZipFile(made.TESTDATA / "import/demo-mixed.sr") as z:
        parts = [z.read(f"analog-1-14-{part}") for part in (1, 2, 3)]
    stored = np.frombuffer(b"".join(parts), "<f4")
    rec = tickwave.open(capture("import/demo-mixed.sr"))
    read = rec.samples("A1")
    assert read.values.dtype == np.float32
    np.testing.assert_array_equal(read.values, stored)
    assert (read.first, read.step, read.unknown.tolist()) == (0, 1, [])
    np.testing.assert_array_equal(read.ticks, np.arange(len(stored)))
    assert read.ticks.dtype == np.int64


def test_samples_are_the_saleae_exports_own(capture):
    raw = (made.TESTDATA / "saleae/swd50-cut/analog_0.bin").read_bytes()
    count = struct.unpack_from("<Q", raw, 56)[0]
    rec = tickwave.open(capture("saleae/swd50-cut", analog_0="A"))
    np.testing.assert_allclose(
        rec.samples("A").values, np.frombuffer(raw, "<f4", count, 64), atol=1e-6
    )


def energy_codes(i):
    """Sample `i`'s millivolts and nanoamperes, as `examples/energy.rs` works them out."""
    step = i // 50 % 4
    return 3300 - 5 * step + i % 3, 1_000_000 + 250_000 * step + i * 7919 % 1000


def energy_ticks():
    return [
        first + k * 960
        for first, n in ((0, 1000), (1_008_000, 800), (2_000_000, 800))
        for k in range(n)
    ]


def test_lost_samples_and_a_pause(energy):
    codes = [energy_codes(i) for i in range(2600)]
    read = energy.samples("V")
    assert read.values.tolist() == [v / 1000 for v, _ in codes]
    assert read.ticks.tolist() == energy_ticks()
    assert (read.first, read.step) == (None, None)
    # 50 samples lost, a pause of the probe's own, and nothing recorded after the last.
    lost, pause, after = [960_000, 1_008_000], [1_776_000, 2_000_000], [2_768_000, 2_880_000]
    assert read.unknown.tolist() == [lost, pause, after]
    assert energy.samples("V", 1_000_000, 1_010_000).unknown.tolist() == [[1_000_000, 1_008_000]]


def test_even_samples_say_so_on_either_side_of_a_loss(energy):
    before, after = energy.samples("V", 0, 960_001), energy.samples("V", 1_000_000, 1_776_000)
    assert (before.first, before.step, len(before.values)) == (0, 960, 1000)
    assert (after.first, after.step, len(after.values)) == (1_008_000, 960, 800)
    assert energy.samples("V", 959_000, 1_008_001).step is None


def test_a_channel_worked_out_from_others(energy):
    codes = [energy_codes(i) for i in range(2600)]
    read = energy.samples("P")
    assert read.values.dtype == np.float64
    assert read.values.tolist() == [v * i / 1e12 for v, i in codes]
    assert read.ticks.tolist() == energy_ticks()
    np.testing.assert_array_equal(read.unknown, energy.samples("V").unknown)
    assert energy.channels[-1].name == "P"
    assert (energy.channels[-1].kind, energy.channels[-1].unit) == ("analog", "W")


def test_samples_between_ticks(example):
    rec = tickwave.open(example("phased") / "phased.tickwave")
    # As `examples/phased.rs` says: every 5/2 ticks from 100.75, then after a break from 140.25.
    places = [Fraction(403, 4) + k * Fraction(5, 2) for k in range(10)]
    places += [Fraction(561, 4) + k * Fraction(5, 2) for k in range(10)]
    read = rec.samples("A")
    assert read.ticks.tolist() == [floor(p) for p in places]
    assert read.first is None
    part = rec.samples("A", 0, 130)
    assert (part.first, part.step) == (Fraction(403, 4), Fraction(5, 2))
    even = rec.samples("B")
    assert (even.first, even.step) == (100, Fraction(5, 2))
    assert isinstance(even.first, int)
    assert even.ticks.tolist() == [floor(even.first + k * even.step) for k in range(20)]


def test_a_window_reads_as_that_much_of_the_whole(example, energy):
    phased = tickwave.open(example("phased") / "phased.tickwave")
    ends = [
        (phased, "A", [0, 99, 100, 101, 103, 104, 123, 124, 125, 139, 140, 141, 142, 162, 163, 400])
    ]
    ends += [
        (energy, c, [0, 1, 959, 960, 961, 959_040, 960_000, 1_008_000, 1_008_001, 2_880_000])
        for c in "IP"
    ]
    for rec, channel, at in ends:
        whole = rec.samples(channel)
        for start in at:
            for stop in (t for t in at if t >= start):
                read = rec.samples(channel, start, stop)
                inside = (whole.ticks >= start) & (whole.ticks < stop)
                np.testing.assert_array_equal(read.ticks, whole.ticks[inside])
                np.testing.assert_array_equal(read.values, whole.values[inside])
                cut = [[max(a, start), min(b, stop)] for a, b in whole.unknown.tolist()]
                assert read.unknown.tolist() == [[a, b] for a, b in cut if a < b]


def test_samples_that_share_a_tick(tmp_path):
    values = np.arange(1_100_000, dtype="<f4")
    made.write_sr(tmp_path / "a.sr", "A", values, 1_000_000)
    made.tickwave("convert", "sigrok", tmp_path / "a.sr", "-o", tmp_path / "a.tickwave")
    a = tmp_path / "a.tickwave"
    # B is A half as fast again, on A's ticks: every other one of them has two samples.
    made.tickwave(
        "merge",
        a,
        a,
        "--channel=1:A",
        "--channel=2:A=B",
        "--stretch=2=2/3",
        "-o",
        tmp_path / "b.tickwave",
    )
    rec = tickwave.open(tmp_path / "b.tickwave")
    read = rec.samples("B")
    assert (read.first, read.step) == (0, Fraction(2, 3))
    np.testing.assert_array_equal(read.values, values)
    np.testing.assert_array_equal(read.ticks, np.arange(len(values)) * 2 // 3)
    assert rec.samples("B", 1, 4).values.tolist() == [2, 3, 4, 5]


def test_one_tick_an_empty_window_and_one_past_the_end(energy):
    read = energy.samples("V", 960, 961)
    assert (read.values.tolist(), read.first, read.step) == ([3.301], 960, 960)
    for start, stop, unknown in (
        (961, 1920, []),
        (960, 960, []),
        (9_000_000, 9_000_010, [[9_000_000, 9_000_010]]),
    ):
        read = energy.samples("V", start, stop)
        assert (len(read.values), len(read.ticks), read.first, read.step) == (0, 0, None, None)
        assert read.unknown.tolist() == unknown
        assert read.unknown.shape == (len(unknown), 2)


def test_gaps_and_breaks_by_the_thousand(example):
    # `lists.json` has what the example wrote the recording with.
    folder = example("paged")
    written = json.loads((folder / "lists.json").read_text())
    rec = tickwave.open(folder / "lists.tickwave")
    read = rec.samples("A")
    ticks = [100 + 250 * run + 10 * k for run in range(10_001) for k in range(20)]
    assert read.ticks.tolist() == ticks
    assert read.values.tolist() == [1000 + n % 97 for n in range(len(ticks))]
    # Every fifth break is a pause, and unknown as the losses are.
    ends = [[ticks[index - 1] + 10, tick] for index, tick, _ in written["breaks"]]
    assert read.unknown.tolist() == [[0, 100], *ends, [ticks[-1] + 10, rec.length]]
    levels = rec.edges("D")
    assert levels.ticks.tolist() == written["edges"]
    assert levels.unknown.tolist() == [[start, stop] for start, stop, _ in written["gaps"]]
    after = [int(level) for _, _, level in written["gaps"]]
    assert levels.level_at(levels.unknown[:, 1]).tolist() == after


def test_arrays_are_the_scripts_own(energy):
    energy.samples("V").values[:] = 0
    assert energy.samples("V").values[0] == 3.3


def test_only_analog_channels_have_samples(energy):
    with pytest.raises(ValueError, match="range is digital, and this reads analog channels"):
        energy.samples("range")
