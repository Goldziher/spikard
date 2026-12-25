formatters =
  if System.get_env("EXAMPLES_REPORT"),
    do: [ExUnit.CLIFormatter, SpikardExamples.PassedTests],
    else: [ExUnit.CLIFormatter]

ExUnit.start(formatters: formatters)
