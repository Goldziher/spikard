namespace Examples.Validation;

// region: app
using System.Text.Json;
using Spikard;

/// <summary>The body of a new order.</summary>
public sealed record Order(string Item, int Quantity);

/// <summary>Checks a request body against a JSON Schema.</summary>
public static class Program
{
    private const string OrderSchema = """
        {
          "type": "object",
          "properties": {
            "item": {"type": "string", "minLength": 2},
            "quantity": {"type": "integer", "minimum": 1, "maximum": 100}
          },
          "required": ["item", "quantity"]
        }
        """;

    // An invalid body gets a 422 response and never reaches this handler.
    private static Response CreateOrder(Request request)
    {
        var order = request.ReadBody<Order>();
        return new Response
        {
            Content = JsonSerializer.SerializeToElement(new { item = order.Item, quantity = order.Quantity }),
        };
    }

    public static App NewApp()
    {
        var app = new App();
        using var route = new RouteBuilder(Method.Post, "/orders").RequestSchemaJson(OrderSchema);
        app.Route(route, CreateOrder);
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
