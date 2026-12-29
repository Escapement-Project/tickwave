import json
import os
import re
import shutil
import subprocess
import sys
import zipfile

import automation
import made
import pytest
from automation import (
    ChannelConfiguration,
    DigitalInstrumentChannel,
    InstrumentConfiguration,
    LogicChannel,
    LogicDeviceConfiguration,
    Manager,
    MsoDeviceConfiguration,
    ScopeChannel,
    ScopeChannelType,
)

import tickwave
import tickwave.saleae

PORT = made.TESTDATA / "saleae/identify-swd"
SCOPE = made.TESTDATA / "saleae/session50-cut"


@pytest.fixture
def capture():
    """A Logic MSO's: three channels of a port, both scope inputs, and one of those as digital."""
    holds = {file.stem: file for file in [*PORT.glob("*.bin"), *SCOPE.glob("*.bin")]}
    return automation.Capture(holds | {"digital_0": holds["digital_4_0"]})


def same_as_the_command(rec, source, names, tmp_path, *flags):
    """The file is what `tickwave convert saleae` makes of the export's `names`."""
    folder = tmp_path / "export"
    folder.mkdir()
    for stem, file in source.items():
        shutil.copy(file, folder / f"{stem}.bin")
    named = [f"--channel={stem}={name}" for stem, name in names.items()]
    made.tickwave("convert", "saleae", folder, "-o", tmp_path / "theirs.tickwave", *named, *flags)
    assert rec.path.read_bytes() == (tmp_path / "theirs.tickwave").read_bytes()
    assert [c.name for c in rec.channels] == list(names.values())


def test_a_mapping_takes_its_channels_alone(capture, tmp_path):
    (tmp_path / "out").mkdir()
    channels = {
        DigitalInstrumentChannel(2, 1): "SWDIO",
        DigitalInstrumentChannel(2, 0): "SWCLK",
    }
    rec = tickwave.saleae.record(capture, channels, tmp_path / "out/a.tickwave")
    assert capture.asked == [["digital_3_1"], ["digital_3_0"]]
    assert os.listdir(tmp_path / "out") == ["a.tickwave"]
    names = {"digital_3_1": "SWDIO", "digital_3_0": "SWCLK"}
    same_as_the_command(rec, capture.holds, names, tmp_path)
    assert "saleae" not in sys.modules


def test_an_msos_configuration_names_each_channel(capture, tmp_path):
    """One without a name takes its file's."""
    device = MsoDeviceConfiguration(
        analog_channels=[ChannelConfiguration(1, "VBUS"), ChannelConfiguration(0)],
        derived_digital_channels=[ChannelConfiguration(0, "RX")],
        instruments=[InstrumentConfiguration(3, [ChannelConfiguration(0, "TX")])],
    )
    rec = tickwave.saleae.record(capture, device, str(tmp_path / "a.tickwave"))
    names = {"analog_1": "VBUS", "analog_0": "analog_0", "digital_0": "RX", "digital_4_0": "TX"}
    same_as_the_command(rec, capture.holds, names, tmp_path)
    assert [c.kind for c in rec.channels] == ["analog", "analog", "digital", "digital"]


def test_a_logic_devices_configuration_takes_indexes_and_names(tmp_path):
    """A plain tuple is as good as their `LogicChannel`."""
    holds = {f"digital_{k}": PORT / f"digital_3_{k}.bin" for k in range(3)}
    capture = automation.Capture(holds)
    device = LogicDeviceConfiguration([], [LogicChannel(0, "SCL"), (1, "SDA"), 2])
    rec = tickwave.saleae.record(capture, device, tmp_path / "a.tickwave")
    names = {"digital_0": "SCL", "digital_1": "SDA", "digital_2": "digital_2"}
    same_as_the_command(rec, holds, names, tmp_path)

    device = LogicDeviceConfiguration([1], [0])
    with pytest.raises(tickwave.NotFound, match="refused to export analog channel 1"):
        tickwave.saleae.record(capture, device, tmp_path / "b.tickwave")
    assert capture.asked[-1] == ["analog_1"]


def test_a_channel_recorded_as_analog_and_digital_keeps_its_one_name(capture, tmp_path):
    """Their package refuses a second name for it, on every device. One name of two channels that
    aren't one stays an error, and so does one that's taken: below."""
    scope = MsoDeviceConfiguration(
        analog_channels=[ChannelConfiguration(1, "VBUS"), ChannelConfiguration(0, "VDD")],
        derived_digital_channels=[ChannelConfiguration(0, "VDD")],
    )
    rec = tickwave.saleae.record(capture, scope, tmp_path / "a.tickwave")
    names = {"analog_1": "VBUS", "analog_0": "VDD", "digital_0": "VDD_digital"}
    same_as_the_command(rec, capture.holds, names, tmp_path)

    logic = LogicDeviceConfiguration([LogicChannel(0, "VDD"), 1], [LogicChannel(0, "VDD")])
    rec = tickwave.saleae.record(capture, logic, tmp_path / "b.tickwave")
    assert [(c.name, c.kind) for c in rec.channels] == [
        ("VDD", "analog"),
        ("analog_1", "analog"),
        ("VDD_digital", "digital"),
    ]


@pytest.fixture
def old(tmp_path):
    """A Logic Pro's capture, whose export records no digital rate: a line that rises once, one that
    never moves, and an analog one at 12.5 MS/s."""
    (tmp_path / "old").mkdir()
    holds = {stem: tmp_path / f"old/{stem}.bin" for stem in ["digital_0", "digital_1", "analog_2"]}
    made.write_saleae(holds["digital_0"], [31_493_918 / 500e6], end=0.1)
    made.write_saleae(holds["digital_1"], [], end=0.1)
    made.write_saleae_analog(holds["analog_2"], [0.0, 3.3, 3.3], 12_500_000)
    return automation.Capture(holds)


@pytest.mark.parametrize(
    "analog, digital",
    [([], [(0, "PG")]), ([], [(1, "RUN")]), ([(2, "VDD")], [(0, "PG"), (1, "RUN")])],
)
def test_a_rate_the_export_doesnt_record_is_the_configurations(old, tmp_path, analog, digital):
    """Even where no edge says anything of it."""
    device = LogicDeviceConfiguration(analog, digital, digital_sample_rate=500_000_000)
    rec = tickwave.saleae.record(old, device, tmp_path / "a.tickwave")
    names = {f"analog_{k}": name for k, name in analog}
    names |= {f"digital_{k}": name for k, name in digital}
    if "PG" in names.values():
        assert rec.edges("PG").rises.tolist() == [31_493_918]
    assert rec.ticks_per_second == 500_000_000
    assert made.info(rec.path)["header"]["sources"][0]["rate"] == "given"
    same_as_the_command(rec, old.holds, names, tmp_path, "--rate=500M")


@pytest.mark.parametrize("rate", [None, 0, 5e8, 80_000_000, 12_500_000])
def test_a_rate_that_isnt_the_captures_is_inferred(old, tmp_path, rate):
    """The capture may not be saved, so it converts all the same. 80 MHz is no multiple of the
    analog rate, and the edge is on no tick of 12.5."""
    device = LogicDeviceConfiguration([(2, "VDD")], [(0, "PG")], digital_sample_rate=rate)
    rec = tickwave.saleae.record(old, device, tmp_path / "a.tickwave")
    assert rec.seconds(rec.edges("PG").rises) == [31_493_918 / 500e6]
    assert made.info(rec.path)["header"]["sources"][0]["rate"] == "inferred"
    names = {"analog_2": "VDD", "digital_0": "PG"}
    same_as_the_command(rec, old.holds, names, tmp_path)


def test_a_rate_the_export_records_stays_the_exports(tmp_path):
    holds = {"digital_0": PORT / "digital_3_1.bin"}
    device = LogicDeviceConfiguration([], [(0, "SWDIO")], digital_sample_rate=2_000_000_000)
    rec = tickwave.saleae.record(automation.Capture(holds), device, tmp_path / "a.tickwave")
    assert rec.ticks_per_second == 1_000_000_000
    same_as_the_command(rec, holds, {"digital_0": "SWDIO"}, tmp_path)


def test_each_port_of_an_mso_keeps_its_own_start(capture, tmp_path, recwarn):
    """Their server starts a port's channels tens of milliseconds after another's, here between
    SWDIO's first two edges and as far off the grid as its arithmetic puts it. The earlier port loses
    nothing, and the later one is unknown until it starts."""
    first = capture.holds["digital_3_1"].read_bytes()
    later = 376_846_000
    start = automation.start_of(first) + later * 1e-9 + 6e-13
    capture.holds["digital_4_0"] = tmp_path / "digital_4_0.bin"
    capture.holds["digital_4_0"].write_bytes(automation.starting(first, start))
    channels = {
        DigitalInstrumentChannel(3, 0): "SWO",
        DigitalInstrumentChannel(2, 1): "SWDIO",
    }
    rec = tickwave.saleae.record(capture, channels, tmp_path / "a.tickwave")
    swdio, swo = rec.edges("SWDIO"), rec.edges("SWO")
    assert swdio.ticks[:2].tolist() == [376_845_415, 376_846_682]
    assert swo.ticks.tolist() == swdio.ticks[1:].tolist()
    assert swo.unknown[0].tolist() == [0, later]
    assert not recwarn.list
    names = {"digital_4_0": "SWO", "digital_3_1": "SWDIO"}
    same_as_the_command(rec, capture.holds, names, tmp_path)


def test_a_relative_path_is_this_programs(capture, tmp_path, monkeypatch):
    """The server's folder is another, so it's given a whole path."""
    monkeypatch.chdir(tmp_path)
    channels = {DigitalInstrumentChannel(2, 0): "SWCLK"}
    tickwave.saleae.record(capture, channels, "a.tickwave")
    assert os.listdir(tmp_path) == ["a.tickwave"]


def test_a_channel_the_capture_doesnt_hold_is_named(capture, tmp_path):
    channels = {
        DigitalInstrumentChannel(2, 0): "SWCLK",
        DigitalInstrumentChannel(1, 5): "SWO",
        DigitalInstrumentChannel(2, 1): "SWDIO",
    }
    with pytest.raises(tickwave.NotFound) as e:
        tickwave.saleae.record(capture, channels, tmp_path / "a.tickwave")
    assert "DigitalInstrumentChannel(port_index=1, index=5): a channel isn't in" in str(e.value)
    assert isinstance(e.value.__cause__, automation.InvalidRequestError)
    assert os.listdir(tmp_path) == []


def sal(path, form, names=None):
    """A `.sal` of a `form` in testdata, whose rows have `names` in place of the names they have."""
    meta = json.loads((made.TESTDATA / f"saleae/sal/{form}.json").read_text())
    for row in meta["data"]["rowsSettings"]:
        row["name"] = (names or {}).get(row["name"], row["name"])
    # A row that isn't a channel's, as an analyser has.
    meta["data"]["rowsSettings"].insert(0, {"type": "other"})
    with zipfile.ZipFile(path, "w") as file:
        file.writestr("meta.json", json.dumps(meta))
    return path


@pytest.mark.parametrize(
    "form, names, channels",
    [
        (
            "mso-scope-and-probes",
            {"Channel 2": "VDD", "Channel 3.0": "SWCLK"},
            {"analog_0": "analog_0", "analog_1": "VDD", "digital_3_0": "SWCLK"}
            | {f"digital_{k}": f"digital_{k}" for k in ["3_1", "3_2", "3_3"]}
            | {f"digital_4_{k}": f"digital_4_{k}" for k in range(4)},
        ),
        # Both halves of the first are named, and neither of the second.
        (
            "mso-scope-both-ways",
            {"Channel 1": "CLK"},
            {"analog_0": "CLK", "analog_1": "analog_1", "digital_0": "CLK_digital"}
            | {"digital_1": "digital_1"},
        ),
        # Named in Logic 2 itself. Each has rows for channels it doesn't hold.
        (
            "logic8-named",
            None,
            {f"digital_{k}": f"digital_{k}" for k in range(3, 8)} | {"digital_4": "SWCLK test"},
        ),
        (
            "mso-named",
            None,
            {f"digital_{p}_{k}": f"digital_{p}_{k}" for p in [3, 4] for k in range(4)}
            | {"digital_3_1": "SWDIO test"},
        ),
    ],
)
def test_a_sal_says_its_channels_and_their_names(tmp_path, form, names, channels):
    assert tickwave.saleae.channels(sal(tmp_path / "a.sal", form, names)) == channels


def test_a_sal_is_converted_whole_or_by_the_channels_named(capture, tmp_path, monkeypatch):
    """Each by their classes, and by its whole path where the script has a relative one."""
    monkeypatch.chdir(tmp_path)
    sal("a.sal", "mso-scope-both-ways", {"Channel 1": "CLK"})
    holds = capture.holds
    holds |= {"digital_1": holds["digital_0"]}
    manager = Manager({str(tmp_path / "a.sal"): capture})
    rec = tickwave.saleae.convert(manager, "a.sal", "a.tickwave")
    assert capture.closed
    names = {"analog_0": "CLK", "analog_1": "analog_1", "digital_0": "CLK_digital"}
    same_as_the_command(rec, holds, names | {"digital_1": "digital_1"}, tmp_path)

    sal("b.sal", "mso-scope-and-probes")
    capture = automation.Capture(holds)
    manager = Manager({str(tmp_path / "b.sal"): capture})
    names = {"digital_3_1": "SWDIO", "analog_0": "VDD"}
    rec = tickwave.saleae.convert(manager, "b.sal", tmp_path / "b.tickwave", names)
    assert capture.asked == [["digital_3_1"], ["analog_0"]]
    assert [c.name for c in rec.channels] == ["SWDIO", "VDD"]


def test_a_logic_8s_sal_gives_the_rate_its_export_doesnt(tmp_path):
    path = sal(tmp_path / "a.sal", "logic8-named")
    made.write_saleae(tmp_path / "digital_3.bin", [1_234_567 / 50e6], end=0.1)
    capture = automation.Capture({"digital_3": tmp_path / "digital_3.bin"})
    manager = Manager({str(path): capture})
    rec = tickwave.saleae.convert(manager, path, tmp_path / "a.tickwave", {"digital_3": "PG"})
    assert capture.asked == [["digital_3"]]
    assert rec.edges("PG").rises.tolist() == [1_234_567]
    assert made.info(rec.path)["header"]["sources"][0]["rate"] == "given"


def test_a_sal_that_cant_be_converted_isnt_loaded(tmp_path):
    path = sal(tmp_path / "a.sal", "logic8-named")
    with pytest.raises(tickwave.NotFound, match="has no channel 'digital_0'; it has digital_3, dig"):
        tickwave.saleae.convert(Manager({}), path, tmp_path / "a.tickwave", {"digital_0": "SCL"})
    (tmp_path / "a.tickwave").write_text("the evidence")
    with pytest.raises(FileExistsError):
        tickwave.saleae.convert(Manager({}), path, tmp_path / "a.tickwave")
    with pytest.raises(FileNotFoundError):
        tickwave.saleae.channels(tmp_path / "none.sal")


@pytest.mark.parametrize(
    "meta",
    [
        None,
        "",
        "[]",
        '{"version": 1}',
        '{"data": {"rowsSettings": []}, "binData": [3]}',
        '{"data": {"rowsSettings": []}, "binData": [{"category": "mso", "type": 1}]}',
        '{"data": {"rowsSettings": [], "legacySettings": 1}, "binData": []}',
    ],
)
def test_a_file_that_doesnt_say_its_channels_is_refused(tmp_path, meta):
    """One that isn't a zip, and those of another form."""
    path = tmp_path / "a.sal"
    path.write_bytes(b"no zip")
    if meta is not None:
        with zipfile.ZipFile(path, "w") as file:
            file.writestr("meta.json", meta)
    with pytest.raises(ValueError, match="a.sal doesn't say which channels it has.* give `record`"):
        tickwave.saleae.channels(path)


VBUS = {ScopeChannel(0, kind): "VBUS" for kind in ScopeChannelType}


@pytest.mark.parametrize(
    "channels, error, text",
    [
        (
            VBUS,
            ValueError,
            "ScopeChannel(index=0, type=<ScopeChannelType.ANALOG: 1>) and ScopeChannel(index=0, "
            'type=<ScopeChannelType.DIGITAL: 2>) would both be named "VBUS"',
        ),
        (
            LogicDeviceConfiguration([(3, "SDA")], [(4, "SDA")]),
            ValueError,
            'analog channel 3 and digital channel 4 would both be named "SDA"',
        ),
        (
            LogicDeviceConfiguration([(3, "SDA")], [(3, "SDA"), (4, "SDA_digital")]),
            ValueError,
            'digital channel 3 and digital channel 4 would both be named "SDA_digital"',
        ),
        (LogicDeviceConfiguration([], [(0, "")]), ValueError, "digital channel 0's name is empty"),
        (LogicDeviceConfiguration([(0, "")], [(0, "")]), ValueError, "analog channel 0's name is"),
        ({}, ValueError, "names none"),
        (MsoDeviceConfiguration(), ValueError, "names none"),
        ({0: "SCL"}, TypeError, "0 is no DigitalInstrumentChannel or ScopeChannel"),
        ({"digital_0": "SCL"}, TypeError, "'digital_0' is no DigitalInstrumentChannel"),
        ([DigitalInstrumentChannel(2, 0)], TypeError, "channels is a list"),
    ],
)
def test_what_cant_be_recorded_isnt_exported(capture, tmp_path, channels, error, text):
    with pytest.raises(error, match=re.escape(text)):
        tickwave.saleae.record(capture, channels, tmp_path / "a.tickwave")
    assert capture.asked == [] and os.listdir(tmp_path) == []


def test_a_file_there_already_stays_and_nothing_is_exported(capture, tmp_path):
    (tmp_path / "a.tickwave").write_text("the evidence")
    channels = {DigitalInstrumentChannel(2, 0): "SWCLK"}
    with pytest.raises(FileExistsError) as e:
        tickwave.saleae.record(capture, channels, tmp_path / "a.tickwave")
    assert e.value.filename == str(tmp_path / "a.tickwave")
    assert (tmp_path / "a.tickwave").read_text() == "the evidence"
    assert capture.asked == [] and os.listdir(tmp_path) == ["a.tickwave"]


@pytest.mark.parametrize("raised", [KeyboardInterrupt, ConnectionError])
def test_an_export_that_stops_leaves_nothing(capture, tmp_path, raised):
    """What isn't the server's refusal comes through as it is. The export goes beside the recording,
    since a folder for temporary files is often in memory."""
    export = capture.export_raw_data_binary

    def stopped(directory, **channels):
        export(directory, **channels)
        assert os.path.dirname(directory) == str(tmp_path)
        raise raised

    capture.export_raw_data_binary = stopped
    channels = {DigitalInstrumentChannel(2, 0): "SWCLK"}
    with pytest.raises(raised):
        tickwave.saleae.record(capture, channels, tmp_path / "a.tickwave")
    assert os.listdir(tmp_path) == []


def test_a_server_that_writes_elsewhere_is_an_error(capture, tmp_path):
    capture.export_raw_data_binary = lambda directory, **channels: None
    channels = {DigitalInstrumentChannel(2, 0): "SWCLK"}
    with pytest.raises(FileNotFoundError, match="wrote 0 files for .*has to run on this machine"):
        tickwave.saleae.record(capture, channels, tmp_path / "a.tickwave")
    assert os.listdir(tmp_path) == []


@pytest.mark.parametrize(
    "checker", [("mypy", "--strict"), ("pyright", "--warnings", "--pythonpath", sys.executable)]
)
def test_the_type_checkers_take_a_script(checker, tmp_path):
    """And the module, whose types are in its source."""
    pytest.importorskip(checker[0])
    script = tmp_path / "script.py"
    script.write_text(
        "from typing import assert_type\n"
        "import automation as a\n"
        "import tickwave\n"
        "import tickwave.saleae\n"
        "def of(capture: a.Capture, mso: a.MsoDeviceConfiguration) -> tickwave.Recording:\n"
        "    logic = a.LogicDeviceConfiguration([0], [a.LogicChannel(1, 'SDA')])\n"
        "    tickwave.saleae.record(capture, logic, 'a.tickwave')\n"
        "    named = {a.DigitalInstrumentChannel(2, 0): 'SWCLK'}\n"
        "    tickwave.saleae.record(capture, named, 'b.tickwave')\n"
        "    rec = tickwave.saleae.record(capture, mso, 'c.tickwave')\n"
        "    held = tickwave.saleae.channels('a.sal')\n"
        "    manager = a.Manager({})\n"
        "    assert_type(tickwave.saleae.convert(manager, 'a.sal', 'd.tickwave', held), tickwave.Recording)\n"
        "    assert_type(rec, tickwave.Recording)\n"
        "    return rec\n"
    )
    shutil.copy(automation.__file__, tmp_path)
    # The tree's: mypy takes no file of site-packages, where a wheel puts it.
    module = made.ROOT / "crates/python/python/tickwave/saleae.py"
    done = subprocess.run(
        [sys.executable, "-m", *checker, "script.py", module],
        cwd=tmp_path,
        capture_output=True,
        text=True,
    )
    assert done.returncode == 0, done.stdout + done.stderr
