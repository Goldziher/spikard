using System.Net.Http.Headers;
using System.Text;
using System.Text.Json;
using Xunit;

namespace Spikard.Tests;

public sealed class RequestTests
{
    private static readonly TimeSpan Timeout = TimeSpan.FromSeconds(10);

    private sealed record Item(string Name, int Count);

    private static Response Order(Request request)
    {
        var item = request.ReadBody<Item>();
        return new Response
        {
            StatusCode = 201,
            Content = JsonSerializer.SerializeToElement(new
            {
                name = item.Name,
                count = item.Count,
                tags = request.Query["tag"],
                trace = request.Header("x-trace"),
            }),
        };
    }

    [Fact]
    public void AHandlerAnswersAConstructedRequestWithoutAServer()
    {
        var request = new Request(
            "post",
            "/orders",
            query: "tag=a&tag=b",
            headers: [new("Content-Type", "application/json"), new("X-Trace", "t1")],
            body: """{"name":"pen","count":2}"""u8.ToArray());

        var response = Order(request);

        Assert.Equal("POST", request.Method);
        Assert.Equal("/orders", request.Route);
        Assert.Equal(201, response.StatusCode);
        Assert.Equal("""{"name":"pen","count":2,"tags":["a","b"],"trace":"t1"}""", response.Content?.GetRawText());
    }

    [Fact]
    public void QueryEscapesDecodeAsTheyDoOnTheServer()
    {
        var request = new Request("GET", "/", query: "bad=%FF&two=%C3%A9&literal=%zz&short=%4&plus=a+%2B");

        Assert.Equal(["\uFFFD"], request.Query["bad"]);
        Assert.Equal(["\u00E9"], request.Query["two"]);
        Assert.Equal(["%zz"], request.Query["literal"]);
        Assert.Equal(["%4"], request.Query["short"]);
        Assert.Equal(["a +"], request.Query["plus"]);
    }

    [Fact]
    public void HeaderNamesMatchInAnyCase()
    {
        var request = new Request("GET", "/", headers: [new("X-Trace", "t1"), new("x-TRACE", "t2")]);

        Assert.Equal("t1", request.Header("x-trace"));
        Assert.Equal(["t1", "t2"], request.Headers["X-TRACE"]);
        Assert.Equal("x-trace", Assert.Single(request.Headers.Keys));
    }

    [Fact]
    public void AConstructedRequestDoesNotChangeWithItsSources()
    {
        var headers = new Dictionary<string, string> { ["x-trace"] = "t1" };
        var body = "1"u8.ToArray();
        var request = new Request("POST", "/", headers: headers, body: body);

        headers["x-trace"] = "t2";
        body[0] = (byte)'2';

        Assert.Equal("t1", request.Header("x-trace"));
        Assert.Equal("1", Encoding.UTF8.GetString(request.Body.Span));
    }

    [Theory]
    [InlineData("""{"name":""", "application/json")]
    [InlineData("""{"name":"pen","count":2}""", "text/plain")]
    public void ReadBodyOfAConstructedRequestRefusesABodyThatIsNotJson(string body, string contentType)
    {
        var request = new Request(
            "POST",
            "/",
            headers: [new("content-type", contentType)],
            body: Encoding.UTF8.GetBytes(body));

        var error = Assert.Throws<SpikardHttpException>(() => request.ReadBody<Item>());
        Assert.Equal(400, error.StatusCode);
    }

    [Fact]
    public async Task AConstructedRequestEqualsTheSameRequestOverHttp()
    {
        const string Query = "tag=a&tag=b&text=x+y%26z&empty";
        const string Cookie = "session=s1; other=\"o\"; session=root";
        const string Body = """{"name":"pen","count":2}""";
        var received = new TaskCompletionSource<Request>(TaskCreationOptions.RunContinuationsAsynchronously);
        await using var app = new App().Config(new ServerConfig { Host = "127.0.0.1", Port = 0 });
        app.Post("/items/{id}", request =>
        {
            received.TrySetResult(request);
            return new Response();
        });
        await app.StartAsync().WaitAsync(Timeout);
        using var client = new HttpClient { BaseAddress = new Uri($"http://{app.LocalEndPoint}"), Timeout = Timeout };

        using var message = new HttpRequestMessage(HttpMethod.Post, $"/items/7?{Query}");
        message.Headers.Host = "example.test";
        message.Headers.Add("X-Trace", "t1");
        message.Headers.Add("X-Request-Id", "r1");
        message.Headers.Add("Cookie", Cookie);
        message.Content = new ByteArrayContent(Encoding.UTF8.GetBytes(Body));
        message.Content.Headers.ContentType = new MediaTypeHeaderValue("application/json");
        using var response = await client.SendAsync(message);
        response.EnsureSuccessStatusCode();

        var constructed = new Request(
            "POST",
            "/items/7",
            route: "/items/{id}",
            query: Query,
            headers:
            [
                new("Host", "example.test"),
                new("X-Trace", "t1"),
                new("X-Request-Id", "r1"),
                new("Cookie", Cookie),
                new("Content-Type", "application/json"),
                new("Content-Length", $"{Encoding.UTF8.GetByteCount(Body)}"),
            ],
            pathParams: [new("id", "7")],
            body: Encoding.UTF8.GetBytes(Body));

        var expected = Values(await received.Task.WaitAsync(Timeout));
        var actual = Values(constructed);
        Assert.True(
            JsonElement.DeepEquals(expected, actual),
            $"over HTTP: {expected.GetRawText()}, constructed: {actual.GetRawText()}");
    }

    [Fact]
    public void A_constructed_request_has_no_claims()
    {
        Assert.Null(new Request("GET", "/").Claims);
    }

    private static JsonElement Values(Request request) => JsonSerializer.SerializeToElement(new
    {
        method = request.Method,
        path = request.Path,
        route = request.Route,
        headers = request.Headers,
        query = request.Query,
        cookies = request.Cookies,
        pathParams = request.PathParams,
        body = Encoding.UTF8.GetString(request.Body.Span),
        bodyJson = Encoding.UTF8.GetString(request.BodyJson.Span),
    });
}
