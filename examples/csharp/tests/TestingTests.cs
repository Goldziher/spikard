namespace Examples.Tests;

// region: test
using System.Net;
using System.Text;
using Examples.Testing;
using Spikard;
using Xunit;

public sealed class TestingTests
{
    [Fact]
    public void TheHandlerAddsTheNumbers()
    {
        // No server: the test builds the request and calls the handler.
        var request = new Request(
            "POST",
            "/sum",
            headers: [new("content-type", "application/json")],
            body: """{"values":[1,2,3]}"""u8.ToArray());

        var response = Program.Sum(request);

        Assert.Equal(200, response.StatusCode);
        Assert.Equal("""{"sum":6}""", response.Content?.GetRawText());
    }

    [Fact]
    public async Task TheRouteAddsTheNumbers()
    {
        // Port 0 makes the system choose a free port. Disposing the app stops the server.
        await using var app = Program.NewApp();
        app.Config(new ServerConfig { Host = "127.0.0.1", Port = 0 });
        await app.StartAsync();
        using var client = new HttpClient { BaseAddress = new Uri($"http://{app.LocalEndPoint}") };

        using var body = new StringContent("""{"values":[4,5]}""", Encoding.UTF8, "application/json");
        using var response = await client.PostAsync("/sum", body);

        Assert.Equal(HttpStatusCode.OK, response.StatusCode);
        Assert.Equal("""{"sum":9}""", await response.Content.ReadAsStringAsync());
    }
}
// endregion
