"""`items` against `tickwave decode --json`, which writes the same items as text."""

import json
import shutil
from functools import cache

import made
import numpy as np
import pytest

import tickwave

# Enough to decode each of them. The two UARTs have settings of their own.
RECIPES = {
    "can": ["can"],
    "cjtag": ["cjtag", "jtag"],
    "flash": ["spi", "flash"],
    "i2c": ["i2c", "smbus"],
    "jtag-dap": ["jtag", "jtag-dp", "adiv5", "mem-ap"],
    "smbus": ["i2c", "smbus"],
    "spi": ["spi"],
    "swd-wait-runs": ["swd", "adiv5", "mem-ap", "swd-sessions"],
    "uart": ["uart:line=TX", "uart:line=RX,baud=57600,data=7,parity=odd,stop=2"],
}


def path_of(name):
    return made.TESTDATA / f"decoders/{name}.tickwave"


@cache
def lines_of(path, *args):
    """What the command writes: a line for each item, and one for each fault."""
    lines = made.tickwave("decode", path, "--json", *args).splitlines()
    return [json.loads(line) for line in lines]


def decoded(path, recipe, kinds=(), *args):
    given = [arg for d in recipe for arg in ("-d", d)]
    asked = [arg for k in kinds for arg in ("--kinds", k)]
    return [i for i in lines_of(path, *given, *asked, *args) if "citation" in i]


def value(text, kind):
    """A field's value as the array holds it, from what the command wrote."""
    return int(text.replace(",", ""), 0) if kind in "iu" else text


def same(items, lines):
    """Holds every array of `items` to the command's `lines`."""
    lines = sorted(lines, key=lambda i: i["start"])
    assert len(items) == len(lines)
    assert items.start.tolist() == [i["start"] for i in lines]
    assert items.end.tolist() == [i["end"] for i in lines]
    assert items.item.tolist() == [i["citation"] for i in lines]
    assert items.label.tolist() == [i["label"] for i in lines]
    kinds = set()
    for name in {name for i in lines for name in i["fields"]}:
        texts = [i["fields"].get(name, {}).get("value") for i in lines]
        try:
            field = items[name]
        except tickwave.NotFound:
            assert set(texts) == {None}, name
            continue
        kinds.add(field.dtype.kind)
        want = [None if t is None else value(t, field.dtype.kind) for t in texts]
        # A masked array lists what it lacks as None.
        assert field.tolist() == want, name
        assert isinstance(field, np.ma.MaskedArray) == (None in texts), name
    return kinds


def test_each_fixture_has_a_recipe():
    assert {p.stem for p in (made.TESTDATA / "decoders").glob("*.tickwave")} == set(RECIPES)


@pytest.mark.parametrize("name", RECIPES)
def test_items_are_those_the_command_decodes(name):
    """Every kind of every decoder, each field of it, over the whole recording and part of it."""
    rec, recipe = tickwave.open(path_of(name)), RECIPES[name]
    whole = decoded(path_of(name), recipe)
    assert whole
    kinds = {f"{i['analysis']}/{i['kind']}" for i in whole}
    for kind in kinds:
        of = [i for i in whole if f"{i['analysis']}/{i['kind']}" == kind]
        same(rec.items(kind, recipe=recipe), of)
        # From inside one item to inside another: both are in it, whole.
        a, b = of[len(of) // 4], of[len(of) // 2]
        start, stop = (a["start"] + a["end"]) // 2, (b["start"] + b["end"]) // 2 + 1
        asked = decoded(path_of(name), recipe, [kind], "--from", start, "--to", stop)
        same(rec.items(kind, start, stop, recipe), asked)


def test_the_fields_come_in_each_sort_there_is():
    """What the test above rests on: that the fixtures have every sort of field, and items that
    lack each."""
    have = set()
    for name, recipe in RECIPES.items():
        whole = decoded(path_of(name), recipe)
        for kind in {f"{i['analysis']}/{i['kind']}" for i in whole}:
            items = tickwave.open(path_of(name)).items(kind, recipe=recipe)
            for field in {f for i in whole if i["citation"].startswith(kind) for f in i["fields"]}:
                try:
                    array = items[field]
                except tickwave.NotFound:
                    have.add("no value")
                    continue
                sort = "text" if array.dtype.kind == "U" else str(array.dtype)
                have.add((sort, isinstance(array, np.ma.MaskedArray)))
    sorts = {(s, lacks) for s in ("text", "bool", "int64", "uint64") for lacks in (False, True)}
    assert have == sorts | {"no value"}


def test_items_are_the_scripts_own():
    rec = tickwave.open(path_of("swd-wait-runs"))
    first, again = (rec.items("transfer", recipe="swd") for _ in range(2))
    first.start[:], first["request"][:] = 0, 0
    assert again.start[0] != 0
    assert again.start.tolist() == rec.items("transfer", recipe="swd").start.tolist()


def test_a_kind_without_its_analysis_is_that_of_all_that_have_it():
    path, recipe = path_of("uart"), RECIPES["uart"]
    both = tickwave.open(path).items("byte", recipe=recipe)
    assert {i.split("/")[0] for i in both.item} == {"uart", "uart-2"}
    same(both, decoded(path, recipe, ["byte"]))

    # These two are of different decoders, whose fields aren't the same.
    with pytest.raises(ValueError, match=r'one of \["swd/wait", "swd-sessions/wait"\]'):
        rec = tickwave.open(path_of("swd-wait-runs"))
        rec.items("wait", recipe=["swd", "swd-sessions"])


def test_what_isnt_there_is_named(caplog):
    rec = tickwave.open(path_of("uart"))
    with pytest.raises(tickwave.NotFound, match='no kind "bite"; the recipe has .*"uart/byte"'):
        rec.items("bite", recipe="uart:line=TX")
    with pytest.raises(tickwave.NotFound, match='no field "size"; uart/byte has .*"parity"'):
        rec.items("uart/byte", recipe="uart:line=TX")["size"]
    with pytest.raises(tickwave.NotFound, match='no digital channel "SWO"'):
        rec.items("uart/byte", recipe="uart:line=SWO")
    for recipe, why in [
        ("morse", 'no decoder "morse"'),
        ("uart:line=TX,speed=9600", "speed"),
        ([], "no kind"),
    ]:
        with pytest.raises((ValueError, tickwave.NotFound), match=why):
            rec.items("byte", recipe=recipe)
    with pytest.raises(TypeError, match="recipe"):
        rec.items("byte", recipe=7)
    with pytest.raises(FileNotFoundError):
        rec.items("byte", recipe="none.toml")
    with pytest.raises(ValueError, match="ends before it starts"):
        rec.items("byte", 9, 5, "uart:line=TX")


def test_the_first_edge_of_an_item_is_found_from_its_start(tmp_path):
    """As `Items.start` says to. The tick in `item` is that edge's where the recording has one
    source, and the source's own tick where it was merged."""
    moved = 5000
    # UART first, so that SWD is the one that moves.
    made.tickwave(
        *("merge", path_of("uart"), path_of("swd-wait-runs"), "--align", f"2={moved}"),
        *("-o", tmp_path / "m.tickwave"),
    )
    for path, by in ((path_of("swd-wait-runs"), 0), (tmp_path / "m.tickwave", moved)):
        rec = tickwave.open(path)
        items = rec.items("transfer", recipe="swd:SWCLK=SWCLK,SWDIO=SWDIO")
        rises = rec.edges("SWCLK").rises
        first = rises[np.searchsorted(rises, items.start)]
        assert len(items) and (items.start < first).all()
        named = np.array([int(i.rsplit("/", 1)[1]) for i in items.item])
        np.testing.assert_array_equal(first, named + by)


def test_an_empty_span_has_no_items():
    rec = tickwave.open(path_of("uart"))
    at = int(rec.items("byte", recipe="uart:line=TX").start[3]) + 1
    none = rec.items("byte", at, at, "uart:line=TX")
    assert len(none) == 0
    assert none.item.tolist() == none.start.tolist() == []
    assert len(rec.items("byte", at, at + 1, "uart:line=TX")) == 1


CLOCK = made.TESTDATA / "charts/clock.tickwave"


def test_the_recordings_own_recipe_is_its_sidecars(tmp_path):
    """From the sidecar beside it, from the one inside, and from a file of the script's."""
    beside = CLOCK.with_name("clock.annotations.toml")
    want = [
        i for i in lines_of(CLOCK, "--sidecar", beside) if i["citation"].startswith("clocks/clock/")
    ]
    assert len(want) == 4
    same(tickwave.open(CLOCK).items("clocks/clock"), want)

    made.tickwave("bundle", CLOCK, "--sidecar", beside, "-o", tmp_path / "b.tickwave")
    inside = tickwave.open((tmp_path / "b.tickwave").read_bytes())
    same(inside.items("clocks/clock"), want)

    bare = tickwave.open(shutil.copy(CLOCK, tmp_path / "bare.tickwave"))
    with pytest.raises(ValueError, match=r"no \[\[decode\]\] table"):
        bare.items("clocks/clock")
    text = beside.read_text()
    text = text[text.index("[[decode]]") : text.index("# Each session's")]
    (tmp_path / "clock.toml").write_text(text)
    same(bare.items("clocks/clock", recipe=tmp_path / "clock.toml"), want)
    same(bare.items("clocks/clock", recipe=str(tmp_path / "clock.toml")), want)


@pytest.mark.parametrize(
    "inputs, more, why",
    [
        ('line = "TX"', "", 'no channel "TX"'),
        ('line = "CLK"', 'settings = { speed = "9600" }\n', "speed"),
        ('line = "CLK"', 'settings = { baud = "fast" }\n', "baud"),
    ],
)
def test_a_table_that_cant_be_used_is_left_out_and_named(tmp_path, inputs, more, why):
    path = shutil.copy(CLOCK, tmp_path / "clock.tickwave")
    text = CLOCK.with_name("clock.annotations.toml").read_text()
    other = '[[decode]]\nid = "line"\ndecoder = "uart"\nversion = 1\n'
    other += f"inputs = {{ {inputs} }}\n{more}\n"
    text = text.replace("[[decode]]", other + "[[decode]]", 1)
    (tmp_path / "clock.annotations.toml").write_text(text)
    rec = tickwave.open(path)
    left_out = f'decode "line".*{why}'
    with pytest.warns(UserWarning, match=f"left out of the decoding: {left_out}") as said:
        assert len(rec.items("clocks/clock")) == 4
    assert {w.filename for w in said} == {__file__}
    with pytest.raises(tickwave.NotFound, match=f'no kind "line/byte".*Left out of it: {left_out}'):
        rec.items("line/byte")


def test_settings_that_look_wrong_are_a_warning_and_a_chosen_channel_a_log_line(caplog):
    rec = tickwave.open(path_of("i2c"))
    with pytest.warns(UserWarning, match="found no byte .* Check the channels and the settings"):
        rec.items("byte", recipe="i2c:scl=SDA,sda=SCL")
    caplog.set_level("INFO", "tickwave")
    tickwave.open(path_of("can")).items("frame", recipe="can")
    assert [r.name for r in caplog.records] == ["tickwave"]
    assert "as none was given" in caplog.text
