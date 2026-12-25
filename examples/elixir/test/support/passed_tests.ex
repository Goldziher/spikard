defmodule SpikardExamples.PassedTests do
  @moduledoc """
  Writes the file of each passed test to the path in `EXAMPLES_REPORT`, one per line. `examples/run_tests.py`
  counts them.
  """

  use GenServer

  @impl true
  def init(_options), do: {:ok, []}

  @impl true
  def handle_cast({:test_finished, %ExUnit.Test{state: nil, tags: %{file: file}}}, files) do
    {:noreply, [file | files]}
  end

  def handle_cast({:suite_finished, _times}, files) do
    "EXAMPLES_REPORT" |> System.fetch_env!() |> File.write!(files |> Enum.reverse() |> Enum.map(&[&1, ?\n]))
    {:noreply, files}
  end

  def handle_cast(_event, files), do: {:noreply, files}
end
