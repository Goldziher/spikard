"""The public API of the package equals the committed snapshot.

After an intended change, write the snapshot again and review its diff:
``python packages/python/tests/test_public_api.py > packages/python/tests/public_api.txt``.
"""

import importlib
import inspect
import pkgutil
import sys
from pathlib import Path

import spikard

SNAPSHOT = Path(__file__).with_name("public_api.txt")

# The exports written by hand. alef generates the others, so the snapshot lists them by name only.
WITH_SIGNATURE = ("App", "Body", "Cookie", "Header", "Path", "Query", "register_decoder")


def describe_public_api() -> list[str]:
    """One line per export, with the signature of every hand-written callable and the type of every property."""
    lines = []
    for name in sorted(spikard.__all__):
        export = getattr(spikard, name)
        if name not in WITH_SIGNATURE:
            lines.append(name)
        elif not inspect.isclass(export):
            lines.append(f"{name}{inspect.signature(export)}")
        else:
            lines.append(name)
            members = inspect.getmembers(export, inspect.isfunction)
            lines.extend(
                f"{name}.{member}{inspect.signature(function)}"
                for member, function in members
                if member == "__init__" or not member.startswith("_")
            )
            properties = inspect.getmembers(export, lambda member: isinstance(member, property))
            lines.extend(f"{name}.{member}: {value.fget.__annotations__['return']!r}" for member, value in properties)
    return lines


def test_the_public_api_equals_the_snapshot() -> None:
    assert describe_public_api() == SNAPSHOT.read_text(encoding="utf-8").splitlines()


def test_every_name_is_exported_once() -> None:
    assert len(spikard.__all__) == len(set(spikard.__all__))


def test_the_package_has_one_class_named_app() -> None:
    names = [module.name for module in pkgutil.walk_packages(spikard.__path__, "spikard.")]
    assert "spikard.app" in names
    assert "spikard.service" in names
    modules = [spikard, *(importlib.import_module(name) for name in names)]
    found = {value for module in modules for value in vars(module).values() if inspect.isclass(value)}
    assert [value for value in found if value.__name__ == "App"] == [spikard.App]


if __name__ == "__main__":
    sys.stdout.write("\n".join(describe_public_api()) + "\n")
