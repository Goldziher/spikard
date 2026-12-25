namespace Examples.HelloWorld;

// region: app
using System.Text.Json;
using Spikard;

/// <summary>Serves a route that returns JSON and reads a path parameter.</summary>
public static class Program
{
    public static App NewApp()
    {
        var app = new App();
        app.Get("/hello/{name}", request => new Response
        {
            Content = JsonSerializer.SerializeToElement(new { message = $"Hello, {request.PathParams["name"]}!" }),
        });
        return app;
    }

    public static async Task Main()
    {
        await using var app = NewApp();
        using var shutdown = new CancellationTokenSource();
        Console.CancelKeyPress += (_, signal) =>
        {
            signal.Cancel = true;
            shutdown.Cancel();
        };
        await app.RunAsync(shutdown.Token);
    }
}
// endregion
