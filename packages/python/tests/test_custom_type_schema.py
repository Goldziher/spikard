"""The JSON Schema of a body with a type that a registered decoder converts."""

from __future__ import annotations

import msgspec
import pytest

from spikard.schema import extract_json_schema


class _DescribesItself(type):
    def model_json_schema(cls) -> dict[str, object]:
        return {"enum": ["a", "b"]}


class Letter(metaclass=_DescribesItself):
    """A type that has a schema."""


class Opaque:
    """A type without a schema."""


class Word(msgspec.Struct):
    """Uses the type in a field and in a list."""

    first: Letter
    rest: list[Letter]


class Box(msgspec.Struct):
    """Uses the type without a schema."""

    content: Opaque


def test_a_custom_type_supplies_the_schema_of_its_place_in_a_model() -> None:
    schema = extract_json_schema(Word)

    assert schema is not None
    assert schema["properties"]["first"] == {"enum": ["a", "b"]}
    assert schema["properties"]["rest"]["items"] == {"enum": ["a", "b"]}


def test_a_custom_type_without_a_schema_is_an_error() -> None:
    with pytest.raises(TypeError, match="No schema available"):
        extract_json_schema(Box)
