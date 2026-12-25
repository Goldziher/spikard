using System.Net;
using Xunit;

namespace Examples.Tests;

public sealed class HelloWorldTests
{
    [Fact]
    public async Task TheRouteGreetsTheNameInThePath()
    {
        await using var server = await ExampleServer.StartAsync(HelloWorld.Program.NewApp());

        using var response = await server.Client.GetAsync("/hello/Ada");

        Assert.Equal(HttpStatusCode.OK, response.StatusCode);
        Assert.Equal("""{"message":"Hello, Ada!"}""", await response.Content.ReadAsStringAsync());
    }

    [Fact]
    public async Task AnUnknownPathIsNotFound()
    {
        await using var server = await ExampleServer.StartAsync(HelloWorld.Program.NewApp());

        using var response = await server.Client.GetAsync("/goodbye/Ada");

        Assert.Equal(HttpStatusCode.NotFound, response.StatusCode);
        Assert.DoesNotContain("Ada", await response.Content.ReadAsStringAsync());
    }
}
