import made
import numpy as np
import pytest

import tickwave


def plainly(samples, low, high):
    """The edges of evenly known samples, and the level from each on, one sample at a time."""
    level, rises, falls, levels = -1, [], [], []
    for tick, value in samples:
        now = 1 if value >= high else 0 if value <= low else level
        if (level, now) == (0, 1):
            rises.append(tick)
        if (level, now) == (1, 0):
            falls.append(tick)
        level = now
        levels.append(level)
    return rises, falls, levels


@pytest.fixture(scope="module")
def noisy(tmp_path_factory):
    """400,000 samples of a slow wave with noise on it that crosses a single threshold many times.
    It begins between -0.5 and 0.5, where neither is reached yet, which D is worked out by."""
    path = tmp_path_factory.mktemp("noisy")
    n = 400_000
    wave = np.sin(np.arange(n) / 900) + np.random.default_rng(2).normal(0, 0.2, n)
    wave[:3] = [0.1, -0.2, 0.3]
    wave[1000] = np.nan
    made.write_sr(path / "a.sr", "A", wave, 1_000_000)
    digital = ["--digital", "D=A:-0.5..0.5"]
    made.tickwave("convert", "sigrok", path / "a.sr", "-o", path / "a.tickwave", *digital)
    rec = tickwave.open(path / "a.tickwave")
    return rec, list(enumerate(wave.astype(np.float32).tolist()))


@pytest.mark.parametrize("low, high", [(-0.5, 0.5), (0.0, 0.0), (0.4, 0.9), (-9.0, 9.0)])
def test_edges_are_where_the_samples_reach_a_threshold(noisy, low, high):
    rec, samples = noisy
    rises, falls, levels = plainly(samples, low, high)
    read = rec.edges("A", low=low, high=high)
    assert read.rises.tolist() == rises
    assert read.falls.tolist() == falls
    assert read.level_at(np.arange(rec.length)).tolist() == levels
    settled = next((t for t, level in enumerate(levels) if level != -1), rec.length)
    assert read.unknown.tolist() == ([[0, settled]] if settled else [])


def test_a_digital_channel_the_converter_works_out_has_the_same_edges(noisy):
    rec, _ = noisy
    stored, read = rec.edges("D"), rec.edges("A", low=-0.5, high=0.5)
    assert len(stored.ticks) and len(stored.unknown)
    np.testing.assert_array_equal(stored.ticks, read.ticks)
    np.testing.assert_array_equal(stored.unknown, read.unknown)
    everywhere = np.arange(rec.length)
    np.testing.assert_array_equal(stored.level_at(everywhere), read.level_at(everywhere))


def test_a_threshold_is_reached_at_its_own_value(tmp_path):
    made.write_sr(tmp_path / "a.sr", "A", [0, 1, 2, 3, 2, 1, 0, 3], 1000)
    made.tickwave("convert", "sigrok", tmp_path / "a.sr", "-o", tmp_path / "a.tickwave")
    read = tickwave.open(tmp_path / "a.tickwave").edges("A", low=1, high=3)
    assert (read.rises.tolist(), read.falls.tolist()) == ([3, 7], [5])
    # The first sample settles it, so it's known from the start, and that is no edge.
    assert (read.first, read.level_at(0), read.unknown.tolist()) == (0, 0, [])


def test_a_window_reads_as_that_much_of_the_whole(noisy):
    rec, _ = noisy
    whole = rec.edges("A", low=-0.5, high=0.5)
    ticks = whole.ticks
    windows = [(0, 1), (0, 5000), (1, 2), (300_000, 399_999)]
    windows += [(ticks[3], ticks[3] + 1), (ticks[3] + 1, ticks[4])]
    for start, stop in windows:
        read = rec.edges("A", start, stop, low=-0.5, high=0.5)
        assert read.ticks.tolist() == [t for t in ticks.tolist() if start <= t < stop]
        asked = np.arange(start, stop)
        np.testing.assert_array_equal(read.level_at(asked), whole.level_at(asked))
        assert read.first == whole.level_before(start)


def test_the_level_is_found_however_far_back_it_was_set(tmp_path):
    values = np.full(300_000, 0.5)
    values[10] = 1
    made.write_sr(tmp_path / "a.sr", "A", values, 1000)
    made.tickwave("convert", "sigrok", tmp_path / "a.sr", "-o", tmp_path / "a.tickwave")
    read = tickwave.open(tmp_path / "a.tickwave").edges("A", 299_000, low=0, high=1)
    assert (read.first, len(read.ticks), len(read.unknown)) == (1, 0, 0)


@pytest.mark.parametrize("low, high", [(1.1e-3, 1.6e-3), (0.5e-3, 1.6e-3)])
def test_nothing_is_carried_across_lost_samples(energy, low, high):
    # I steps between 1, 1.25, 1.5 and 1.75 mA every 50 samples, 960 ticks each. 50 samples were
    # lost before sample 1000, at 1,008,000, and the probe paused before sample 1800. The second
    # pair is only reached 150 samples into each run.
    current = energy.samples("I")
    read = energy.edges("I", low=low, high=high)
    rises, falls, unknown = [], [], current.unknown.tolist()
    for first, last in ((0, 1000), (1000, 1800), (1800, 2600)):
        ticks = current.ticks[first:last].tolist()
        up, down, levels = plainly(zip(ticks, current.values[first:last].tolist()), low, high)
        rises += up
        falls += down
        settled = levels.count(-1)
        if settled:
            unknown.append([ticks[0], ticks[settled]])
    assert (read.rises.tolist(), read.falls.tolist()) == (rises, falls)
    joined = []
    for start, stop in sorted(unknown):
        if joined and joined[-1][1] == start:
            joined[-1][1] = stop
        else:
            joined.append([start, stop])
    assert read.unknown.tolist() == joined
    assert read.level_at([960_000, 1_007_999, 1_800_000]).tolist() == [-1, -1, -1]
    # The level just before a loss is known, to a read that starts there too.
    after = energy.edges("I", 960_000, 1_100_000, low=low, high=high)
    assert (after.level_before(960_000), after.first) == (read.level_before(960_000), -1)
    assert after.level_before(960_000) == 1


def test_a_channel_worked_out_from_others_has_edges_too(energy):
    power = energy.samples("P", 0, 960_000)
    read = energy.edges("P", 0, 960_000, low=4e-3, high=5e-3)
    rises, falls, _ = plainly(zip(power.ticks.tolist(), power.values.tolist()), 4e-3, 5e-3)
    assert rises and falls
    assert (read.rises.tolist(), read.falls.tolist()) == (rises, falls)


def test_thresholds_are_refused_where_they_say_nothing(energy):
    for wrong in ({}, {"low": 1.0}, {"high": 1.0}):
        with pytest.raises(ValueError, match="I is analog: its edges need low and high, in A"):
            energy.edges("I", **wrong)
    for wrong in ((2.0, 1.0), (float("nan"), 1.0)):
        with pytest.raises(ValueError, match="low is above high"):
            energy.edges("I", low=wrong[0], high=wrong[1])
    with pytest.raises(ValueError, match="range isn't analog"):
        energy.edges("range", low=0.0, high=1.0)
