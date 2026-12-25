using System.Net;
using Xunit;

namespace Examples.Tests;

public sealed class ErrorHandlingTests
{
    [Fact]
    public async Task AKnownOrderIsReturned()
    {
        await using var server = await ExampleServer.StartAsync(ErrorHandling.Program.NewApp());

        using var response = await server.Client.GetAsync("/orders/1");

        Assert.Equal(HttpStatusCode.OK, response.StatusCode);
        Assert.Equal("""{"status":"open"}""", await response.Content.ReadAsStringAsync());
    }

    [Fact]
    public async Task AnUnknownOrderIsANotFoundProblem()
    {
        await using var server = await ExampleServer.StartAsync(ErrorHandling.Program.NewApp());

        using var response = await server.Client.GetAsync("/orders/9");

        var problem = await ExampleServer.ReadProblemAsync(response, HttpStatusCode.NotFound);
        Assert.Equal("not_found", problem.GetProperty("code").GetString());
        Assert.Equal("There is no such order", problem.GetProperty("detail").GetString());
    }

    [Fact]
    public async Task TheCancellationOfAShippedOrderIsAConflict()
    {
        await using var server = await ExampleServer.StartAsync(ErrorHandling.Program.NewApp());

        using var conflict = await server.Client.DeleteAsync("/orders/2");
        var problem = await ExampleServer.ReadProblemAsync(conflict, HttpStatusCode.Conflict);
        Assert.Equal("conflict", problem.GetProperty("code").GetString());
        Assert.Equal("A shipped order cannot be cancelled", problem.GetProperty("detail").GetString());

        using var cancelled = await server.Client.DeleteAsync("/orders/1");
        Assert.Equal(HttpStatusCode.OK, cancelled.StatusCode);
        Assert.Equal("""{"status":"cancelled"}""", await cancelled.Content.ReadAsStringAsync());
    }

    [Fact]
    public async Task AnUnexpectedExceptionDoesNotReachTheClient()
    {
        await using var server = await ExampleServer.StartAsync(ErrorHandling.Program.NewApp());

        using var response = await server.Client.GetAsync("/export");

        var problem = await ExampleServer.ReadProblemAsync(response, HttpStatusCode.InternalServerError);
        Assert.DoesNotContain("orders.internal", problem.GetRawText());
    }
}
