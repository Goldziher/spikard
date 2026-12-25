namespace Examples.ErrorHandling;

// region: app
using System.Net;
using System.Text.Json;
using Spikard;

/// <summary>Answers failures as RFC 9457 problem details.</summary>
public static class Program
{
    private static readonly Dictionary<string, string> Orders = new() { ["1"] = "open", ["2"] = "shipped" };

    private static string FindOrder(Request request) =>
        Orders.TryGetValue(request.PathParams["order_id"], out var status)
            ? status
            : throw new SpikardHttpException((int)HttpStatusCode.NotFound, "There is no such order");

    private static Response Status(string status) => new() { Content = JsonSerializer.SerializeToElement(new { status }) };

    private static Response CancelOrder(Request request) =>
        FindOrder(request) == "shipped"
            ? throw new SpikardHttpException((int)HttpStatusCode.Conflict, "A shipped order cannot be cancelled")
            : Status("cancelled");

    // Any other exception answers with a 500 problem that does not hold its message.
    private static Response ExportOrders(Request request) =>
        throw new InvalidOperationException("no connection to orders.internal");

    public static App NewApp()
    {
        var app = new App();
        app.Get("/orders/{order_id}", request => Status(FindOrder(request)));
        app.Delete("/orders/{order_id}", CancelOrder);
        app.Get("/export", ExportOrders);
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
