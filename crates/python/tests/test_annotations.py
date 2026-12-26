import shutil
import tomllib

import made
import pytest

import tickwave


def test_annotations_inside_the_recording(energy, example):
    # The example's markers: their ticks, and one named for the samples lost before it.
    at = {
        96_000: "marker",
        480_000: "marker",
        1_008_000: "marker-after-loss",
        2_000_000: "marker",
        2_700_000: "marker",
    }
    notes = energy.annotations
    assert [a.id for a in notes] == [f"verge/{kind}/{tick}" for tick, kind in at.items()]
    assert [(a.start, a.end, a.label, a.channels) for a in notes] == [
        (tick, None, f"Marker {k + 1}", ()) for k, tick in enumerate(at)
    ]


@pytest.fixture
def bundled(tmp_path):
    path = shutil.copy(made.TESTDATA / "decoders/spi.tickwave", tmp_path / "a.tickwave")
    toml = tmp_path / "notes.toml"
    toml.write_text(
        f'format = "tickwave-annotations/1"\nrecording = "a.tickwave"\n'
        f'recording_id = "{tickwave.open(path).content_id}"\n'
        '[[annotation]]\nid = "late"\nstart = "1 ms"\nend = "1.5 ms"\nchannels = ["SCK", "CS"]\nlabel = "a burst"\n'
        '[[annotation]]\nid = "reset"\nstart = 500\n'
    )
    made.tickwave("bundle", path, "--sidecar", toml, "-o", tmp_path / "b.tickwave")
    return tickwave.open(tmp_path / "b.tickwave"), tomllib.loads(toml.read_text())


def beside(rec, include=""):
    """A sidecar beside `rec`, with one annotation of its own."""
    path = rec.path.with_name("b.annotations.toml")
    path.write_text(
        f'format = "tickwave-annotations/1"\nrecording = "b.tickwave"\n{include}'
        f'recording_id = "{rec.content_id}"\n[[annotation]]\nid = "beside"\nstart = 7\n'
    )
    return path


def test_annotations_are_found_by_place_and_by_id(bundled):
    rec, written = bundled
    late, reset = written["annotation"]
    notes = rec.annotations
    assert len(notes) == 2
    assert [a.id for a in notes] == ["reset", "late"]
    assert (notes[0].start, notes[0].end, notes[0].label, notes[0].channels) == (
        reset["start"],
        None,
        None,
        (),
    )
    burst = notes["late"]
    assert (burst.start, burst.end) == (1_000_000, 1_500_000)
    assert (burst.label, burst.channels) == (late["label"], tuple(late["channels"]))
    assert notes[-1].id == "late" and [a.id for a in notes[:1]] == ["reset"]
    assert "late" in notes and "lat" not in notes and notes[0] in notes
    with pytest.raises(
        tickwave.NotFound, match=r'no annotation "early"; the recording has \["reset", "late"\]'
    ):
        notes["early"]
    with pytest.raises(IndexError):
        notes[2]


def test_none_is_an_empty_sequence():
    assert list(tickwave.open(made.TESTDATA / "decoders/uart.tickwave").annotations) == []


def test_what_is_left_out_is_named(example):
    rec = tickwave.open(example("unavailable") / "unavailable.tickwave")
    with pytest.warns(UserWarning) as said:
        ids = [a.id for a in rec.annotations]
    assert ids == ["verge/c", "verge/d", "verge/e", "verge/z"]
    assert [str(w.message) for w in said][0].startswith(
        "left out of the annotations: verge/z: starts at or past"
    )
    assert len(said) == 3
    assert {w.filename for w in said} == {__file__}


def test_a_sidecar_beside_the_recording_comes_first(bundled):
    rec, _ = bundled
    beside(rec)
    assert [a.id for a in tickwave.open(rec.path).annotations] == ["beside"]
    # A recording keeps the annotations it was opened with, asked for only now.
    assert [a.id for a in rec.annotations] == ["reset", "late"]
    # From bytes there's no telling what lies beside them.
    assert [a.id for a in tickwave.open(rec.path.read_bytes()).annotations] == ["reset", "late"]


def test_lines_a_sidecar_includes_are_read_with_it(bundled, recwarn):
    rec, _ = bundled
    path = beside(rec, include='include = ["runs.jsonl", "gone.jsonl"]\n')
    path.with_name("runs.jsonl").write_text(
        '{"format": "tickwave-annotations/1", "source": "verge", '
        f'"recording_id": "{rec.content_id}"}}\n{{"id": "run/90", "start": 90}}\n'
    )
    path.with_name("gone.jsonl").mkdir()
    again = tickwave.open(rec.path)
    assert len(recwarn) == 0
    with pytest.warns(UserWarning, match="b.annotations.toml: the included gone.jsonl: ") as said:
        assert [a.id for a in again.annotations] == ["beside", "verge/run/90"]
        assert len(again.annotations) == 2
    # Why it doesn't read, and what every reader says of one that isn't there; each once.
    assert len(said) == 2
    assert {w.filename for w in said} == {__file__}


@pytest.mark.parametrize("text", [b"[[annotation", b"\xff", b'format = "tickwave-annotations/9"'])
def test_a_sidecar_that_doesnt_read_leaves_those_inside(bundled, text):
    """And says so: an old note shown in silence for a new one is worse than none."""
    rec, _ = bundled
    beside(rec).write_bytes(text)
    again = tickwave.open(rec.path)
    with pytest.warns(UserWarning, match="b.annotations.toml: .*those inside the recording read"):
        assert [a.id for a in again.annotations] == ["reset", "late"]
    assert len(again.edges("SCK").ticks)
