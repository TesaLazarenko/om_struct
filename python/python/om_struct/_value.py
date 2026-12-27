# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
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
"""A literal of Python. Parts that need running code are `Computed`, and so are bytes, sets and
integers that do not fit into 64 bits."""
