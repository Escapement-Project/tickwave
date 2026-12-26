"""A stand-in for `saleae.automation`: the parts of its classes that a script with a capture uses,
under their names, as strict as theirs. A capture here holds export files, and its export copies
them, one for each channel asked for, named as theirs."""

import shutil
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


class Capture:
    """`holds` has each channel's file by the name an export gives it, without the ending. `asked`
    lists the channels of each export, by those names."""

    def __init__(self, holds: dict[str, Path]):
        self.holds = holds
        self.asked: list[list[str]] = []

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
        for stem in stems or self.holds:
            shutil.copy(self.holds[stem], Path(directory, f"{stem}.bin"))

    @staticmethod
    def _stem(channel: Any) -> str:
        if isinstance(channel, ScopeChannel):
            return f"{channel.type.name.lower()}_{channel.index}"
        if isinstance(channel, DigitalInstrumentChannel):
            return f"digital_{channel.port_index + 1}_{channel.index}"
        raise TypeError("Unsupported MSO channel type")
