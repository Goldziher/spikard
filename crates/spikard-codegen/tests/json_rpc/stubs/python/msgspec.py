"""What a generated JSON-RPC project uses of `msgspec`. It refuses only the member `refused`, and names the first member of each object below it.
A text below it is the name of a field that is missing.
"""

from types import SimpleNamespace
from typing import Any


class ValidationError(Exception):
    """Raised by `convert`."""


class Struct:
    """The base of the models."""

    def __init_subclass__(cls, **_config: Any) -> None:
        """Accept every option."""


class _Unset:
    pass


UNSET = _Unset()
UnsetType = _Unset


def Meta(**_limits: Any) -> None:  # noqa: N802
    return None


def field(**_options: Any) -> Any:
    return None


class _NoType:
    """No instance exists, so every `isinstance` check of a type description fails."""


inspect = SimpleNamespace(
    type_info=lambda _type: None,
    UnionType=_NoType,
    Metadata=_NoType,
    StructType=_NoType,
    DataclassType=_NoType,
    ListType=_NoType,
)


def convert(value: dict[str, Any], *, type: Any, dec_hook: Any = None) -> Any:  # noqa: A002, ARG001
    if "refused" in value:
        path, node = ".refused", value["refused"]
        while isinstance(node, dict):
            if not node:
                raise ValidationError(f"Object missing required field `name` - at `${path}`")
            name, node = next(iter(node.items()))
            path += f".{name}"
        if isinstance(node, str):
            raise ValidationError(f"Object missing required field `{node}` - at `${path}`")
        raise ValidationError(f"refused by the stand-in - at `${path}`")
    return SimpleNamespace(**value)


def to_builtins(value: Any) -> Any:
    return value
