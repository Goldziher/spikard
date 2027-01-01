# Print the syntax tree of each Elixir file named on the command line with every name, atom and literal erased. The
# statements of a block and the pairs of a map are sorted. A public function that is defined twice is reported, because
# only the compiler warns about it.

defmodule Shape do
  # The forms of the language that generated code uses. Any other call has the name of a declaration or a function.
  @forms [
    :defmodule,
    :def,
    :defp,
    :@,
    :|,
    :"::",
    :when,
    :->,
    :case,
    :if,
    :raise,
    :use,
    :alias,
    :%,
    :{},
    :&,
    :/,
    :.,
    :=,
    :in
  ]

  def of({:__block__, _, statements}), do: "(" <> sorted(statements) <> ")"
  def of({:%{}, _, pairs}), do: "map(" <> sorted(pairs) <> ")"
  def of({:__aliases__, _, _}), do: "Alias"
  def of({name, _, context}) when is_atom(name) and is_atom(context), do: "var"

  # The key of a map type keeps the name of its property, and the atoms of `true`, `false` and `nil` are those literals.
  def of({presence, _, [key]}) when presence in [:required, :optional] and is_atom(key), do: "call(atom)"

  def of({name, _, arguments}) when is_atom(name) do
    head = if name in @forms, do: Atom.to_string(name), else: "call"
    head <> "(" <> joined(arguments) <> ")"
  end

  def of({target, _, arguments}), do: of(target) <> "(" <> joined(arguments) <> ")"
  def of({left, right}), do: "{" <> of(left) <> "," <> of(right) <> "}"
  def of(items) when is_list(items), do: "[" <> joined(items) <> "]"
  def of(value) when value in [nil, true, false], do: Atom.to_string(value)
  def of(value) when is_atom(value), do: "atom"
  def of(value) when is_binary(value), do: "string"
  def of(value) when is_number(value), do: "number"

  defp joined(items), do: Enum.map_join(items, ",", &of/1)
  defp sorted(items), do: items |> Enum.map(&of/1) |> Enum.sort() |> Enum.join(",")

  def defined_twice(tree) do
    {_, names} =
      Macro.prewalk(tree, [], fn
        {:def, _, [{name, _, arguments} | _]} = node, names ->
          {node, [{name, length(List.wrap(arguments))} | names]}

        node, names ->
          {node, names}
      end)

    for {{name, _}, count} <- Enum.frequencies(names), count > 1, do: "defined twice: #{name}"
  end
end

# The strings are ASCII without quotes and backslashes, and older versions have no JSON module.
array = fn items -> [?[, Enum.intersperse(items, ?,), ?]] end

System.argv()
|> Enum.map(fn path ->
  tree = path |> File.read!() |> Code.string_to_quoted!(file: path)

  [Shape.of(tree) | Shape.defined_twice(tree)]
  |> Enum.map(&[?", &1, ?"])
  |> array.()
end)
|> array.()
|> IO.puts()
