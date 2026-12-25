"""Re-exports the application class for the import that alef writes to ``spikard/__init__.py``.

alef generates a second ``App`` at this path, in a stage no extension hook reaches, so this repository owns the path
(``[workspace.ownership]`` in ``alef.toml``). ``App`` is defined in ``app.py`` only. ~keep
"""

from .app import App

__all__ = ["App"]
