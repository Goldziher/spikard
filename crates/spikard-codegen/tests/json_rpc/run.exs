# Send the messages of the second argument, a term, to the project in the first one, and print the answers.
defmodule Json do
  def encode(nil), do: "null"
  def encode(value) when is_map(value), do: "{" <> Enum.map_join(value, ",", &member/1) <> "}"
  def encode(value) when is_list(value), do: "[" <> Enum.map_join(value, ",", &encode/1) <> "]"
  # `inspect` also escapes the start of an interpolation, which JSON does not know.
  def encode(value), do: value |> inspect() |> String.replace("\\\#{", "\#{")

  defp member({name, value}), do: "#{encode(to_string(name))}:#{encode(value)}"
end

[project, messages, mode] = System.argv()
[{routes, _}] = Code.compile_file(Path.join(project, "api/routes.ex"))
[{handlers, _}] = Code.compile_file(Path.join(project, "api/handlers.ex"))
Logger.configure(level: :none)

defmodule Implemented do
  def ping(_params), do: {:ok, "pong"}
  def repeat(params), do: {:ok, params["text"]}
  def deny(_params), do: {:error, -32_001, "Denied", %{"reason" => "test"}}
  def crash(_params), do: raise("a secret")
  def note(_params), do: {:ok, nil}
end

{messages, _} = Code.eval_string(messages)
handlers = if mode == "implemented", do: Implemented, else: handlers

messages
|> Enum.map(&(routes.dispatch(handlers, &1) || %{"status" => 204}))
|> Json.encode()
|> IO.puts()
