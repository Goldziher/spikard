namespace Examples.Testing;

// region: app
using System.Text.Json;
using Spikard;

/// <summary>The numbers to add.</summary>
public sealed record Numbers(int[] Values)
{
    public int Sum() => Values.Sum();
}

/// <summary>An application whose handler and routes can both be tested.</summary>
public static class Program
{
    public static Response Sum(Request request) => new()
    {
        Content = JsonSerializer.SerializeToElement(new { sum = request.ReadBody<Numbers>().Sum() }),
    };

    public static App NewApp()
    {
        var app = new App();
        app.Post("/sum", Sum);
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
