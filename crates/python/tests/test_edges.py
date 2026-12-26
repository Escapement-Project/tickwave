import made
import numpy as np
import pytest

import tickwave

DECODERS = sorted((made.TESTDATA / "decoders").glob("*.tickwave"))
CLOCK = made.TESTDATA / "charts/clock.tickwave"


def check(rec, channel, changes):
    """Every edge and every stretch that isn't known, as a VCD has them."""
    read = rec.edges(channel)
    rises, falls = made.edges_of(changes)
    assert read.rises.tolist() == rises
    assert read.falls.tolist() == falls
    assert read.ticks.tolist() == sorted(rises + falls)
    assert read.unknown.tolist() == made.unknown_of(changes, rec.length)
    ticks = np.array([t for t, _ in changes])
    after = [{"0": 0, "1": 1, "x": -1}[value] for _, value in changes]
    assert read.level_at(ticks).tolist() == after
    assert read.level_before(ticks[1:]).tolist() == after[:-1]


@pytest.mark.parametrize("path", [*DECODERS, CLOCK], ids=lambda p: p.stem)
def test_edges_and_levels_are_the_vcds(path, tmp_path):
    made.tickwave("export", path, "-o", tmp_path / "a.vcd")
    rec = tickwave.open(path)
    signals = made.read_vcd(tmp_path / "a.vcd", made.rate(path))
    assert [c.name for c in rec.channels] == list(signals)
    for channel, changes in signals.items():
        check(rec, channel, changes)


def test_edges_are_those_sigrok_reads_from_its_own_session(capture):
    rec = tickwave.open(capture("import/demo-logic.sr"))
    signals = made.read_vcd(made.TESTDATA / "import/demo-logic.vcd", rec.ticks_per_second)
    for channel, changes in signals.items():
        read = rec.edges(channel)
        assert (read.rises.tolist(), read.falls.tolist()) == made.edges_of(changes)
        assert read.first == int(changes[0][1])


def test_a_gap_makes_no_edge(energy, tmp_path):
    made.tickwave("export", energy.path, "-o", tmp_path / "a.vcd")
    signals = made.read_vcd(tmp_path / "a.vcd", energy.ticks_per_second)
    assert "x" in [value for _, value in signals["DIO0"]]
    read = energy.edges("DIO0")
    # The VCD can't hold the pulse at tick 0, up and down on one tick.
    assert (read.rises[0], read.falls[0]) == (0, 0)
    assert read.level_at(0) == 0
    for name in ("range", "under_range"):
        check(energy, name, signals[name])
    ups, downs = made.edges_of(signals["DIO0"])
    assert (read.rises.tolist()[1:], read.falls.tolist()[1:]) == (ups, downs)
    assert read.unknown.tolist() == [[960_000, 1_008_000]]


def test_a_million_edges(tmp_path):
    rng = np.random.default_rng(1)
    ticks = np.cumsum(rng.integers(1, 40, 1_000_001))
    made.write_vcd(tmp_path / "a.vcd", {"CLK": (1, ticks)})
    made.tickwave("convert", "vcd", tmp_path / "a.vcd", "-o", tmp_path / "a.tickwave")
    read = tickwave.open(tmp_path / "a.tickwave").edges("CLK")
    assert (read.ticks.dtype, read.first) == (np.int64, 1)
    np.testing.assert_array_equal(read.ticks, ticks)
    np.testing.assert_array_equal(read.falls, ticks[0::2])
    np.testing.assert_array_equal(read.rises, ticks[1::2])
    # Out of order, so that no answer is next to the one before it.
    asked = rng.permutation(read.ticks[:-1])
    np.testing.assert_array_equal(
        read.level_at(asked), 1 - np.searchsorted(ticks, asked, "right") % 2
    )
    np.testing.assert_array_equal(read.level_before(asked), 1 - np.searchsorted(ticks, asked) % 2)


@pytest.fixture(scope="module")
def short(tmp_path_factory):
    """A recording of 300 ticks with edges on neighbouring ticks and a stretch from 100 to 140 that
    isn't known, and its levels tick by tick."""
    changes = {
        5: "1",
        6: "0",
        7: "1",
        50: "0",
        90: "1",
        100: "x",
        140: "0",
        141: "1",
        200: "0",
        299: "1",
    }
    path = tmp_path_factory.mktemp("short")
    lines = "".join(f"#{t} {value}!\n" for t, value in changes.items())
    (path / "a.vcd").write_text(
        f"$timescale 1 ns $end $var wire 1 ! D $end $enddefinitions $end\n#0 0!\n{lines}#300\n"
    )
    made.tickwave("convert", "vcd", path / "a.vcd", "-o", path / "a.tickwave")
    rec = tickwave.open(path / "a.tickwave")
    return rec, made.Levels([(0, "0"), *changes.items()], rec.length)


def test_a_window_reads_as_that_much_of_the_whole(short):
    rec, levels = short
    whole = rec.edges("D")
    starts = [0, 1, 5, 6, 7, 50, 99, 100, 101, 139, 140, 141, 200, 298, 299, 300, 310]
    for start in starts:
        for stop in (s for s in starts if s >= start):
            read = rec.edges("D", start, stop)
            inside = [t for t in whole.ticks.tolist() if start <= t < stop]
            assert read.ticks.tolist() == inside, (start, stop)
            assert sorted([*read.rises, *read.falls]) == inside
            assert set(read.rises) <= set(whole.rises)
            asked = np.arange(start - 2, stop + 3)
            at = [levels.at(t) if start <= t < stop else -1 for t in asked]
            some = start < min(stop, rec.length)
            before = [levels.before(t) if some and start <= t <= stop else -1 for t in asked]
            assert read.level_at(asked).tolist() == at, (start, stop)
            assert read.level_before(asked).tolist() == before, (start, stop)
            unknown = [t for from_, to in read.unknown.tolist() for t in range(from_, to)]
            assert unknown == [t for t in range(start, stop) if levels.at(t) == -1], (start, stop)


def test_first_is_the_level_before_an_edge_at_the_start(short):
    rec, _ = short
    assert [rec.edges("D", t).first for t in (0, 5, 6, 100, 140, 141, 300)] == [
        0,
        0,
        1,
        -1,
        0,
        0,
        -1,
    ]


def test_one_tick(short):
    rec, _ = short
    read = rec.edges("D", 5, 6)
    assert (read.ticks.tolist(), read.first, read.unknown.tolist()) == ([5], 0, [])
    assert (read.level_before(5), read.level_at(5)) == (0, 1)


def test_an_empty_window(short):
    rec, _ = short
    read = rec.edges("D", 50, 50)
    assert (len(read.ticks), len(read.rises), len(read.falls), read.first) == (0, 0, 0, -1)
    assert read.unknown.shape == (0, 2)


def test_a_window_past_the_end_and_one_from_before_the_start(short):
    rec, _ = short
    read = rec.edges("D", 1000, 2000)
    assert (len(read.ticks), read.first, read.unknown.tolist()) == (0, -1, [[1000, 2000]])
    read = rec.edges("D", -10, 6)
    assert (read.ticks.tolist(), read.first, read.unknown.tolist()) == ([5], -1, [[-10, 0]])
    assert read.level_at([-1, 0]).tolist() == [-1, 0]
    assert rec.edges("D", 290, 400).unknown.tolist() == [[300, 400]]


def test_levels_answer_in_the_shape_they_were_asked_in(short):
    read = short[0].edges("D")
    assert read.level_at(7) == 1 and isinstance(read.level_at(7), int)
    assert read.level_at(np.int64(7)) == 1
    assert read.level_at([[7, 50], [100, 299]]).tolist() == [[1, 0], [-1, 1]]
    assert read.level_at(np.array([50, 0, 7, 9], np.uint8)[::2]).tolist() == [0, 1]
    assert read.level_at([]).shape == (0,)
    assert read.level_at(np.array([7])).dtype == np.int8
    for wrong in (1.5, [0.5], np.array([7.0]), "7", 2**70):
        with pytest.raises(TypeError):
            read.level_at(wrong)


@pytest.mark.parametrize("width", [8, 16, 32, 64])
def test_levels_take_ticks_of_every_width(short, width):
    read = short[0].edges("D")
    for kind in (f"int{width}", f"uint{width}"):
        ticks = np.array([[7, 50], [99, 0]], kind)
        assert read.level_at(ticks).tolist() == [[1, 0], [1, 0]]
        assert read.level_before(ticks).tolist() == [[0, 1], [1, -1]]
        assert read.level_at(ticks.dtype.type(7)) == 1


def test_a_tick_past_an_int64_is_an_error_that_says_so(short):
    """Taken for an int64 it would be one before the recording, with no level."""
    read = short[0].edges("D")
    last = 2**63 - 1
    assert read.level_at(np.array([7, last], np.uint64)).tolist() == [1, -1]
    for ask in (read.level_at, read.level_before):
        for ticks in (last + 1, np.uint64(last + 1), np.array([7, last + 1], np.uint64)):
            with pytest.raises(ValueError, match=f"tick {last + 1} is past {last}, the last"):
                ask(ticks)


def test_arrays_are_the_scripts_own(short):
    rec, _ = short
    mine = rec.edges("D").ticks
    mine[:] = 0
    assert rec.edges("D").ticks[0] == 5
