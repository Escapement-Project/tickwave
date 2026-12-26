"""Recordings of digital and analog signals as numpy arrays, with exact times and what isn't known."""

from ._tickwave import (
    Annotation,
    Annotations,
    Channel,
    Edges,
    Items,
    NotFound,
    Periods,
    Recording,
    Samples,
    convert,
    open,
)

__all__ = [
    "Annotation",
    "Annotations",
    "Channel",
    "Edges",
    "Items",
    "NotFound",
    "Periods",
    "Recording",
    "Samples",
    "convert",
    "open",
]
