"""What a generated JSON-RPC project uses of `msgspec`. It refuses only the member `refused`."""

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


def convert(value: dict[str, Any], *, type: Any, dec_hook: Any = None) -> Any:  # noqa: A002, ARG001
    if "refused" in value:
        raise ValidationError("refused by the stand-in - at `$.refused`")
    return SimpleNamespace(**value)


def to_builtins(value: Any) -> Any:
    return value
