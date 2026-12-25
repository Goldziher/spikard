# Print what each Elixir file named on the command line declares, as Elixir's own parser sees it.

defmodule Report do
  def of(path) do
    path
    |> File.read!()
    |> Code.string_to_quoted!(file: path)
    |> statements()
    |> Enum.flat_map(&declaration/1)
  end

  defp statements({:__block__, _, statements}), do: statements
  defp statements(statement), do: [statement]

  # The template's own module, which holds the functions.
  defp declaration({:defmodule, _, [{:__aliases__, _, [:Operations]}, [do: body]]}) do
    body |> statements() |> Enum.flat_map(&member(:Operations, &1))
  end

  defp declaration({:defmodule, _, [{:__aliases__, _, [name]}, [do: body]]}) do
    [{:declaration, "type #{name}"} | body |> statements() |> Enum.flat_map(&member(name, &1))]
  end

  defp declaration(node), do: unexpected(node)

  defp member(_, {:@, _, [{attribute, _, [text]}]})
       when attribute in [:doc, :moduledoc] and is_binary(text),
       do: []

  defp member(:Operations, {:def, _, [{name, _, parameters}, [do: values]]})
       when is_list(values) do
    names = Enum.map_join(parameters || [], ", ", &elem(&1, 0))
    [{:declaration, "function #{name}(#{names})"} | strings(values)]
  end

  defp member(type, {:def, _, [{name, _, nil}, [do: values]]}) when is_list(values) do
    [{:declaration, "member #{type}.#{name}"} | strings(values)]
  end

  defp member(_, node), do: unexpected(node)

  defp strings(values) do
    Enum.flat_map(values, fn
      value when is_binary(value) -> [{:string, value}]
      value -> unexpected(value)
    end)
  end

  defp unexpected(node), do: [{:declaration, "unexpected #{inspect(node, limit: 5)}"}]
end

# `inspect` writes Elixir escapes, not JSON ones, and older versions have no JSON module.
defmodule Json do
  def string(text),
    do: [
      ?",
      for(<<unit::16 <- :unicode.characters_to_binary(text, :utf8, :utf16)>>, do: unit(unit)),
      ?"
    ]

  defp unit(unit), do: ["\\u", unit |> Integer.to_string(16) |> String.pad_leading(4, "0")]

  def array(items), do: [?[, Enum.intersperse(items, ?,), ?]]
end

System.argv()
|> Enum.map(fn path ->
  report = Report.of(path)
  pick = fn key -> Json.array(for {^key, text} <- report, do: Json.string(text)) end
  [~s({"declarations":), pick.(:declaration), ~s(,"strings":), pick.(:string), ?}]
end)
|> Json.array()
|> IO.puts()
