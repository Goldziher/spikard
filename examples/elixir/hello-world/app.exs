# A route that returns JSON and reads a path parameter.

# region: app
alias Spikard.{App, Request}

App.new()
|> App.get("/hello/{name}", fn request ->
  %{status_code: 200, content: %{message: "Hello, #{Request.path_param(request, "name")}!"}, headers: %{}}
end)
|> App.run()

# endregion
