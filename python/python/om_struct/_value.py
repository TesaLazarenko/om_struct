"""What a value in the source becomes."""

from typing import TypeAlias, Union

from ._native import Computed

Value: TypeAlias = Union[
    None,
    bool,
    int,
    float,
    str,
    Computed,
    "list[Value]",
    "tuple[Value, ...]",
    "dict[Value, Value]",
]
"""A literal of Python; its parts that need running code are `Computed`."""
