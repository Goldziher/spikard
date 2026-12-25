"""Print what each Python file named on the command line declares, as Python's own parser sees it."""

import ast
import json
import sys


class Report:
    """The declarations and string literals of one file, in source order."""

    def __init__(self) -> None:
        self.declarations: list[str] = []
        self.strings: list[str] = []

    def unexpected(self, node: ast.AST) -> None:
        """Report something the template does not declare."""
        self.declarations.append(f"unexpected {type(node).__name__}")

    def string(self, node: ast.AST | None) -> None:
        """Record the value of a string literal."""
        match node:
            case ast.Constant(value=str(text)):
                self.strings.append(text)
            case _:
                self.unexpected(node or ast.Pass())

    def body(self, node: ast.ClassDef | ast.FunctionDef) -> list[ast.stmt]:
        """The statements after the docstring, which must exist."""
        if ast.get_docstring(node) is None:
            self.unexpected(node)
        return node.body[1:]

    def class_definition(self, node: ast.ClassDef) -> None:
        """Record a class, its fields and its enum members."""
        self.declarations.append(f"type {node.name}")
        for statement in self.body(node):
            match statement:
                case ast.AnnAssign(
                    target=ast.Name(id=name), annotation=ast.Subscript(slice=ast.Tuple(elts=[ast.Name(), wire]))
                ):
                    self.declarations.append(f"member {node.name}.{name}")
                    self.string(wire)
                    if statement.value is not None:
                        self.string(statement.value)
                case ast.Assign(targets=[ast.Name(id=name)], value=value):
                    self.declarations.append(f"member {node.name}.{name}")
                    self.string(value)
                case _:
                    self.unexpected(statement)

    def function(self, node: ast.FunctionDef) -> None:
        """Record a function and the strings it returns."""
        parameters = ", ".join(argument.arg for argument in node.args.args)
        self.declarations.append(f"function {node.name}({parameters})")
        for statement in self.body(node):
            match statement:
                case ast.Return(value=ast.List(elts=elements)):
                    for element in elements:
                        self.string(element)
                case _:
                    self.unexpected(statement)


def report(path: str) -> dict[str, list[str]]:
    """Parse one file."""
    result = Report()
    # Bytes, so that an encoding declaration would take effect.
    with open(path, "rb") as file:
        module = ast.parse(file.read(), path)
    for statement in module.body:
        match statement:
            case ast.ClassDef():
                result.class_definition(statement)
            case ast.FunctionDef():
                result.function(statement)
            case _:
                result.unexpected(statement)
    return vars(result)


print(json.dumps([report(path) for path in sys.argv[1:]]))
