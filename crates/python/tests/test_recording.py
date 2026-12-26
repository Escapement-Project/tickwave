import collections
import pathlib
import shutil
import struct
import sys
import threading
import time
import traceback
from fractions import Fraction
from math import floor

import made
import numpy as np
import pytest

import tickwave

UART = made.TESTDATA / "decoders/uart.tickwave"


def test_facts_are_the_ones_info_gives(example, energy):
    for rec in (energy, tickwave.open(UART), tickwave.open(example("paged") / "lists.tickwave")):
        header = made.info(rec.path)["header"]
        assert rec.title == header.get("title")
        assert rec.content_id == header["content_id"]
        assert rec.length == header["length"]
        assert rec.ticks_per_second == Fraction(*header["timebase"])
        assert isinstance(rec.ticks_per_second, Fraction)
        stated = header["channels"] + header.get("derived", [])
        assert [c.name for c in rec.channels] == [c["name"] for c in stated]
        assert [c.kind for c in rec.channels] == [c.get("kind", "analog") for c in stated]
        assert [c.unit for c in rec.channels] == [c.get("unit", "") for c in stated]


def test_known_is_the_span_a_channel_was_recorded_over(energy, example):
    known = {c.name: c.known for c in energy.channels}
    assert known["V"] == known["P"] == (0, 2_768_000)
    assert known["range"] == (0, 2_880_000)
    late = tickwave.open(example("gaps") / "leading-gap.tickwave")
    assert [c.known for c in late.channels] == [(300_000, 1_000_000), (0, 1_000_000)]


def test_seconds_are_the_nearest_floats(energy):
    ticks = np.random.default_rng(3).integers(-(2**52), 2**52, 1000)
    read = energy.seconds(ticks)
    assert read.dtype == np.float64
    assert read.tolist() == [float(Fraction(int(t)) / energy.ticks_per_second) for t in ticks]
    assert [energy.seconds(int(t)) for t in ticks] == read.tolist()
    assert isinstance(energy.seconds(7), float)
    assert energy.seconds(ticks.reshape(500, 2)[::2]).tolist() == read.reshape(500, 2)[::2].tolist()
    assert energy.seconds([]).tolist() == []
    assert energy.seconds(Fraction(96, 5)) == pytest.approx(2e-7)
    assert energy.seconds([0.5, 1.5]).tolist() == pytest.approx([0.5 / 96e6, 1.5 / 96e6])
    assert tickwave.open(UART).seconds(24_329_862) == 0.024329862


def test_source_start_is_the_time_the_capture_gave(capture, energy):
    for folder, stem in (
        ("swd50-cut", "analog_0"),
        ("session50-cut", "analog_0"),
        ("identify-swd", "digital_3_0"),
    ):
        raw = (made.TESTDATA / "saleae" / folder / f"{stem}.bin").read_bytes()
        # A Logic MSO's files: an analog one's begin is after its chunk count, a digital one's after
        # its first level and rate too.
        begin = struct.unpack_from("<d", raw, 24 if stem[0] == "a" else 36)[0]
        rec = tickwave.open(capture(f"saleae/{folder}", **{stem: "A"}))
        assert rec.source_start("A") == pytest.approx(begin, abs=1e-12), folder
    assert tickwave.open(capture("saleae/swd50-cut", analog_0="A")).source_start("A") < 0
    assert energy.source_start("V") is None


@pytest.fixture(scope="module")
def two_clocks(tmp_path_factory):
    """Two captures at rates with nothing in common, B moved 5000 ticks later, on one axis: the
    faster one's, since no tick both have is long enough to count in."""
    path = tmp_path_factory.mktemp("clocks")
    rng = np.random.default_rng(4)
    a, b = rng.normal(size=20_000).astype("<f4"), rng.normal(size=7_000).astype("<f4")
    for name, samples, rate in (("a", a, 1_000_000_000), ("b", b, 333_333_337)):
        made.write_sr(path / f"{name}.sr", name.upper(), samples, rate)
        made.tickwave("convert", "sigrok", path / f"{name}.sr", "-o", path / f"{name}.tickwave")
    out = path / "both.tickwave"
    made.tickwave("merge", path / "a.tickwave", path / "b.tickwave", "--align", "2=5000", "-o", out)
    return tickwave.open(out), a, b


def test_a_merge_of_two_clocks(two_clocks):
    rec, a, b = two_clocks
    assert rec.ticks_per_second == 10**9
    step = Fraction(10**9, 333_333_337)
    first, second = rec.samples("A"), rec.samples("B")
    assert (first.first, first.step, second.first, second.step) == (0, 1, 5000, step)
    np.testing.assert_array_equal(second.values, b)
    assert second.ticks.tolist() == [5000 + floor(k * step) for k in range(len(b))]
    assert second.unknown[0].tolist() == [0, 5000]
    assert first.unknown.tolist() == [[len(a), rec.length]]
    # Each channel's own capture's time at the merge's tick 0.
    assert rec.source_start("A") is None or rec.source_start("A") == 0


def test_the_merged_capture_that_moved_began_before_its_tick_0(capture, tmp_path):
    """Two exports that began 2 us before their trigger and 29 ms after it, the first moved."""
    paths = [
        capture(f"saleae/{f}", analog_0=n) for f, n in (("swd50-cut", "A"), ("session50-cut", "B"))
    ]
    alone = [tickwave.open(p).source_start(c) for p, c in zip(paths, "AB")]
    made.tickwave("merge", *paths, "--align", "1=1000", "-o", tmp_path / "m.tickwave")
    rec = tickwave.open(tmp_path / "m.tickwave")
    moved = float(1000 / rec.ticks_per_second)
    assert rec.source_start("A") == pytest.approx(alone[0] - moved, abs=1e-12)
    assert rec.source_start("B") == pytest.approx(alone[1], abs=1e-12)


def test_times_read_as_the_commands_read_them(energy):
    whole = energy.edges("range")
    for text, tick in (
        ("5 ms", 480_000),
        ("0.005s", 480_000),
        ("480000", 480_000),
        ("5000us", 480_000),
    ):
        assert energy.edges("range", text).ticks.tolist() == whole.ticks.tolist()
        assert energy.edges("range", None, text).ticks.tolist() == []
        assert energy.edges("range", text, tick + 1).ticks.tolist() == [tick]
    assert len(energy.samples("V", np.int64(0), "1 ms").values) == 100


@pytest.mark.parametrize(
    "wrong, error, says",
    [
        ("1 parsec", ValueError, 'start: "1 parsec": neither ticks nor a time with a unit'),
        ("99999999999999999999 s", ValueError, "out of range"),
        (2**70, ValueError, "out of range"),
        (1.5, TypeError, "a tick is a whole number"),
        (9_000_000, ValueError, "ends before it starts: start is tick 9000000, stop tick 5"),
    ],
)
def test_an_end_that_says_nothing_is_refused(energy, wrong, error, says):
    for read in (energy.edges, energy.periods):
        with pytest.raises(error, match=says):
            read("range", wrong, 5)
    with pytest.raises(error, match=says):
        energy.samples("V", wrong, 5)


def test_a_name_that_is_not_there(energy):
    for read in (energy.edges, energy.samples, energy.periods, energy.source_start):
        with pytest.raises(
            tickwave.NotFound, match='no channel "SWCLK"; the recording has .*"V", "I", "range"'
        ) as e:
            read("SWCLK")
    assert issubclass(tickwave.NotFound, KeyError)
    # A `KeyError` prints the `repr` of its text.
    printed = traceback.format_exception_only(e.value)[-1]
    assert 'NotFound: no channel "SWCLK"; the recording has' in printed


def test_a_channel_a_later_version_wrote(example):
    rec = tickwave.open(example("unavailable") / "unavailable.tickwave")
    channels = {c.name: c for c in rec.channels}
    assert (channels["V"].kind, channels["V"].known) == ("unavailable", (0, 0))
    for read, name in (
        (rec.samples, "V"),
        (rec.edges, "E"),
        (rec.periods, "E"),
        (rec.source_start, "P"),
    ):
        with pytest.raises(ValueError, match=f"channel {name} is unavailable to this reader"):
            read(name)
    # The rest of it still reads: S is I less J.
    difference = rec.samples("I").values - rec.samples("J").values
    np.testing.assert_allclose(rec.samples("S").values, difference, atol=1e-12)


def test_path_is_as_it_was_given(monkeypatch):
    monkeypatch.chdir(made.TESTDATA)
    assert tickwave.open("decoders/uart.tickwave").path == pathlib.Path("decoders/uart.tickwave")
    assert tickwave.open(UART).path == UART


def test_bytes_read_as_the_file_does():
    held = UART.read_bytes()
    once = sys.getrefcount(held)
    rec, file = tickwave.open(held), tickwave.open(UART)
    assert sys.getrefcount(held) == once + 1, "held, not copied"
    del held
    assert (rec.path, rec.content_id) == (None, file.content_id)
    np.testing.assert_array_equal(rec.edges("TX").ticks, file.edges("TX").ticks)


def test_a_file_that_does_not_open(tmp_path):
    with pytest.raises(FileNotFoundError) as e:
        tickwave.open(tmp_path / "none.tickwave")
    assert e.value.filename == str(tmp_path / "none.tickwave")
    with pytest.raises(TypeError):
        tickwave.open(5)
    with pytest.raises(ValueError, match="demo-mixed.sr: not a tickwave recording"):
        tickwave.open(made.TESTDATA / "import/demo-mixed.sr")


def reads(rec):
    """Every read there is, over all of `rec`."""
    rec.annotations
    for channel in rec.channels:
        channel.known
        if channel.kind == "digital":
            rec.edges(channel.name).falls
            rec.periods(channel.name)
        if channel.kind == "analog":
            rec.samples(channel.name).ticks
            rec.edges(channel.name, low=0, high=1)


@pytest.mark.filterwarnings("ignore:left out of the annotations")
def test_a_damaged_file_is_a_value_error(energy, example):
    """Cut everywhere, and with a byte changed everywhere: each either reads or is a ValueError. A
    crash or a panic would end the run, or be a RuntimeError."""
    whole = energy.path.read_bytes()
    with pytest.raises(ValueError, match="not a tickwave recording"):
        tickwave.open(b"")
    for end in range(0, len(whole), 97):
        with pytest.raises(ValueError):
            tickwave.open(whole[:end])
    refused = 0
    for at in range(0, len(whole), 13):
        for change in (0xFF, 0x01):
            damaged = bytearray(whole)
            damaged[at] ^= change
            try:
                reads(tickwave.open(bytes(damaged)))
            except ValueError:
                refused += 1
    assert refused > len(whole) // 13
    for crafted in sorted(example("craft").iterdir()):
        with pytest.raises(ValueError, match=crafted.name):
            reads(tickwave.open(crafted))


@pytest.mark.skipif("sys.platform == 'win32'", reason="Windows keeps an open file")
def test_a_recording_deleted_while_it_is_open(tmp_path):
    path = shutil.copy(UART, tmp_path / "a.tickwave")
    rec = tickwave.open(path)
    pathlib.Path(path).unlink()
    np.testing.assert_array_equal(rec.edges("TX").ticks, tickwave.open(UART).edges("TX").ticks)


@pytest.mark.skipif("sys.platform == 'win32'", reason="Windows doesn't cut an open file")
def test_a_recording_cut_while_it_is_open(tmp_path):
    path = shutil.copy(UART, tmp_path / "a.tickwave")
    rec = tickwave.open(path)
    with open(path, "r+b") as f:
        f.truncate(100)
    with pytest.raises(ValueError, match="a.tickwave"):
        rec.edges("TX")


@pytest.fixture(scope="module")
def long(example):
    """20,000,000 edges in 26 kB, of a real capture's size to read."""
    return example("burst") / "burst.tickwave"


def test_two_threads_read_one_recording(long):
    rec = tickwave.open(long)
    alone = rec.edges("D").ticks
    read, together = [None] * 4, threading.Barrier(4)

    def work(k):
        together.wait()
        read[k] = rec.edges("D").ticks if k % 2 else rec.edges("D", int(alone[k * 5_000_000])).ticks

    threads = [threading.Thread(target=work, args=(k,)) for k in range(4)]
    for t in threads:
        t.start()
    for t in threads:
        t.join(60)
    for k, ticks in enumerate(read):
        np.testing.assert_array_equal(ticks, alone if k % 2 else alone[k * 5_000_000 :])


def test_a_read_lets_other_threads_run(long):
    rec, spent = tickwave.open(long), []

    def work():
        started = time.perf_counter()
        # `deque` runs them with no step of Python's between, which would let the others in too.
        collections.deque(map(rec.edges, ["D"] * 10), maxlen=0)
        spent.append(time.perf_counter() - started)

    reader = threading.Thread(target=work)
    waited, last = 0.0, time.perf_counter()
    reader.start()
    while reader.is_alive():
        now = time.perf_counter()
        waited, last = max(waited, now - last), now
    waited = max(waited, time.perf_counter() - last)
    assert waited < spent[0] / 4
