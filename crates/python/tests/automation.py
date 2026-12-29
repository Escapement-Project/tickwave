"""A stand-in for `saleae.automation`: the parts of its classes that a script with a capture uses,
under their names, as strict as theirs. A capture here holds export files, and its export writes
them, one for each channel asked for, named as theirs."""

import struct
from dataclasses import dataclass, field
from enum import Enum
from pathlib import Path
from typing import Any, NamedTuple


class InvalidRequestError(Exception):
    pass


class ScopeChannelType(Enum):
    ANALOG = 1
    DIGITAL = 2


@dataclass(frozen=True)
class ScopeChannel:
    index: int
    type: ScopeChannelType


@dataclass(frozen=True)
class DigitalInstrumentChannel:
    port_index: int
    index: int


class LogicChannel(NamedTuple):
    index: int  # type: ignore[assignment]  # As theirs: a tuple has an `index` of its own.
    name: str | None = None


@dataclass
class LogicDeviceConfiguration:
    enabled_analog_channels: list[int | LogicChannel] = field(default_factory=list)
    enabled_digital_channels: list[int | LogicChannel] = field(default_factory=list)
    digital_sample_rate: int | None = None


@dataclass
class ChannelConfiguration:
    """Theirs are four classes, for a scope's channels and a port's, with settings of their own."""

    index: int
    name: str | None = None


@dataclass
class InstrumentConfiguration:
    port_index: int
    channels: list[ChannelConfiguration]


@dataclass
class MsoDeviceConfiguration:
    analog_channels: list[ChannelConfiguration] = field(default_factory=list)
    derived_digital_channels: list[ChannelConfiguration] = field(default_factory=list)
    instruments: list[InstrumentConfiguration] = field(default_factory=list)


def start_of(file: bytes) -> float:
    """When an export file starts, by its version and whether it's an analog one."""
    at = {(0, 0): 20, (0, 1): 16, (1, 0): 36, (1, 1): 24}[file[8], file[12]]
    start: float = struct.unpack_from("<d", file, at)[0]
    return start


def starting(file: bytes, start: float) -> bytes:
    """An export file without what it holds before `start`. One that starts earlier is of version 1,
    in one chunk."""
    if start == start_of(file):
        return file
    if file[12]:
        rate, _, count = struct.unpack_from("<dQQ", file, 40)
        lost = min(count, round((start - start_of(file)) * rate))
        new = struct.pack("<d", start_of(file) + lost / rate)
        return file[:24] + new + file[32:56] + struct.pack("<Q", count - lost) + file[64 + 4 * lost :]
    level, rate, _, end, count = struct.unpack_from("<Idddq", file, 24)
    lost = sum(time <= start for (time,) in struct.iter_unpack("<d", file[60:]))
    head = struct.pack("<Idddq", level ^ lost % 2, rate, start, end, count - lost)
    return file[:24] + head + file[60 + 8 * lost :]


class Capture:
    """`holds` has each channel's file by the name an export gives it, without the ending. `asked`
    lists the channels of each export, by those names."""

    def __init__(self, holds: dict[str, Path]):
        self.holds = holds
        self.asked: list[list[str]] = []
        self.closed = False

    def __enter__(self) -> "Capture":
        return self

    def __exit__(self, *_: object) -> None:
        self.closed = True

    def export_raw_data_binary(
        self,
        directory: str,
        *,
        analog_channels: list[int] | None = None,
        digital_channels: list[int] | None = None,
        mso_channels: list[Any] | None = None,
        analog_downsample_ratio: int = 1,
    ) -> None:
        if mso_channels is not None:
            if analog_channels is not None or digital_channels is not None:
                raise ValueError("mso_channels cannot be combined with the others")
            stems = [self._stem(channel) for channel in mso_channels]
        else:
            stems = [f"analog_{index}" for index in analog_channels or []]
            stems += [f"digital_{index}" for index in digital_channels or []]
        self.asked.append(stems)
        # Theirs exports all there are for none asked, and none for one it doesn't have.
        if any(stem not in self.holds for stem in stems):
            raise InvalidRequestError("a channel isn't in the capture")
        if not Path(directory).is_absolute() or not Path(directory).is_dir():
            raise InvalidRequestError(f"{directory} isn't a folder")
        files = {stem: self.holds[stem].read_bytes() for stem in stems or self.holds}
        # Theirs starts all of one export at the latest start among them, and loses what's before it.
        start = max(start_of(file) for file in files.values())
        for stem, file in files.items():
            Path(directory, f"{stem}.bin").write_bytes(starting(file, start))

    @staticmethod
    def _stem(channel: Any) -> str:
        if isinstance(channel, ScopeChannel):
            return f"{channel.type.name.lower()}_{channel.index}"
        if isinstance(channel, DigitalInstrumentChannel):
            return f"digital_{channel.port_index + 1}_{channel.index}"
        raise TypeError("Unsupported MSO channel type")


class Manager:
    """`captures` has what loading each `.sal` gives, by its whole path: the server's folder is
    another than the script's."""

    def __init__(self, captures: dict[str, Capture]):
        self.captures = captures

    def load_capture(self, filepath: str) -> Capture:
        if filepath not in self.captures:
            raise InvalidRequestError(f"{filepath} isn't there")
        return self.captures[filepath]
