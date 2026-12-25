using System.Net;
using System.Net.Http.Json;
using System.Text;
using System.Text.Json;
using Spikard;
using Xunit;

namespace Examples.Tests;

/// <summary>Serves an example on a free port and calls it over HTTP.</summary>
internal sealed class ExampleServer : IAsyncDisposable
{
    private static readonly TimeSpan Timeout = TimeSpan.FromSeconds(20);

    private readonly App _app;

    private ExampleServer(App app)
    {
        _app = app;
        Client = new HttpClient { BaseAddress = new Uri($"http://{app.LocalEndPoint}"), Timeout = Timeout };
    }

    public HttpClient Client { get; }

    public static async Task<ExampleServer> StartAsync(App app)
    {
        app.Config(new ServerConfig { Host = "127.0.0.1", Port = 0 });
        await app.StartAsync().WaitAsync(Timeout);
        return new ExampleServer(app);
    }

    public Task<HttpResponseMessage> PostAsync(string path, string json) =>
        Client.PostAsync(path, new StringContent(json, Encoding.UTF8, "application/json"));

    public static async Task<JsonElement> ReadProblemAsync(HttpResponseMessage response, HttpStatusCode status)
    {
        Assert.Equal(status, response.StatusCode);
        Assert.Equal("application/problem+json", response.Content.Headers.ContentType?.MediaType);
        var problem = await response.Content.ReadFromJsonAsync<JsonElement>();
        Assert.Equal((int)status, problem.GetProperty("status").GetInt32());
        return problem;
    }

    public async ValueTask DisposeAsync()
    {
        Client.Dispose();
        await _app.DisposeAsync();
    }
}
