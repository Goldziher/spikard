# region: handler
defmodule Calculator do
  def add(request) do
    %{status_code: 200, content: %{sum: Enum.sum(request.body["numbers"])}, headers: %{}}
  end
end

# endregion
