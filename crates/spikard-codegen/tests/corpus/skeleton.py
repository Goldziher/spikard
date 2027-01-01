"""Print the kinds of the declarations of each Python file named on the command line, without their names."""

import ast
import json
import sys


def is_documentation(node: ast.stmt) -> bool:
    """Whether a statement only documents or fills a body."""
    return isinstance(node, ast.Pass) or (isinstance(node, ast.Expr) and isinstance(node.value, ast.Constant))


def skeleton(path: str) -> list[str]:
    """The statements of the module, its classes and its functions, and every definition, in any order."""
    with open(path, "rb") as file:
        module = ast.parse(file.read(), path)
    found: list[str] = []
    for node in ast.walk(module):
        if isinstance(node, (ast.Module, ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)):
            found.extend(f"body {type(child).__name__}" for child in node.body if not is_documentation(child))
        if isinstance(node, (ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef, ast.Import, ast.ImportFrom)):
            found.append(type(node).__name__)
    return sorted(found)


print(json.dumps([skeleton(path) for path in sys.argv[1:]]))
