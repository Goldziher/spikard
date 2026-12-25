using System.Net;
using Xunit;

namespace Examples.Tests;

public sealed class ValidationTests
{
    [Fact]
    public async Task AValidOrderReachesTheHandler()
    {
        await using var server = await ExampleServer.StartAsync(Validation.Program.NewApp());

        using var response = await server.PostAsync("/orders", """{"item":"tea","quantity":2}""");

        Assert.Equal(HttpStatusCode.OK, response.StatusCode);
        Assert.Equal("""{"item":"tea","quantity":2}""", await response.Content.ReadAsStringAsync());
    }

    [Fact]
    public async Task EveryInvalidFieldIsReported()
    {
        await using var server = await ExampleServer.StartAsync(Validation.Program.NewApp());

        using var response = await server.PostAsync("/orders", """{"item":"","quantity":0}""");

        var problem = await ExampleServer.ReadProblemAsync(response, HttpStatusCode.UnprocessableEntity);
        Assert.Equal("Request Validation Failed", problem.GetProperty("title").GetString());
        Assert.Equal("2 validation errors in request", problem.GetProperty("detail").GetString());
        var errors = problem.GetProperty("errors").EnumerateArray()
            .Select(error => $"{error.GetProperty("loc").GetRawText()} {error.GetProperty("type").GetString()}")
            .Order();
        Assert.Equal(
            ["""["body","item"] string_too_short""", """["body","quantity"] greater_than_equal"""],
            errors);
    }

    [Fact]
    public async Task MalformedJsonIsABadRequest()
    {
        await using var server = await ExampleServer.StartAsync(Validation.Program.NewApp());

        using var response = await server.PostAsync("/orders", """{"item":""");

        var problem = await ExampleServer.ReadProblemAsync(response, HttpStatusCode.BadRequest);
        Assert.Equal("Invalid JSON in request body", problem.GetProperty("detail").GetString());
    }
}
