# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""Enumerations of the package."""

from enum import Enum


class Status(Enum):
    """Three answers to "does it exist"."""

    FOUND = "found"
    ABSENT = "absent"
    """It does not exist: using the name is an error."""
    UNKNOWN = "unknown"
    """It is not found, but something that could define it was not understood."""


class ModelKind(Enum):
    """What a model is stored as."""

    REGULAR = "regular"
    ABSTRACT = "abstract"
    TRANSIENT = "transient"


class Binding(Enum):
    """How a method is bound to its class."""

    INSTANCE = "instance"
    CLASS = "class"
    STATIC = "static"
    PROPERTY = "property"


class ParameterKind(Enum):
    """How an argument reaches a parameter."""

    POSITIONAL_ONLY = "positional only"
    POSITIONAL_OR_KEYWORD = "positional or keyword"
    VAR_POSITIONAL = "variadic positional"
    KEYWORD_ONLY = "keyword only"
    VAR_KEYWORD = "variadic keyword"
