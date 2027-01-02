using System.Net;
using System.Net.Http.Json;
using System.Net.Sockets;
using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json;
using Xunit;

namespace Spikard.Tests;

public sealed class AppTests
{
    private static readonly TimeSpan Timeout = TimeSpan.FromSeconds(10);

    private static App NewApp(ushort port = 0) =>
        new App().Config(new ServerConfig { Host = "127.0.0.1", Port = port });

    private static async Task<HttpClient> StartAsync(App app)
    {
        await app.StartAsync().WaitAsync(Timeout);
        return new HttpClient { BaseAddress = new Uri($"http://{app.LocalEndPoint}"), Timeout = Timeout };
    }

    private static Response Json(object? value) => new() { Content = JsonSerializer.SerializeToElement(value) };

    private static async Task<JsonElement> ReadProblemAsync(HttpResponseMessage response, HttpStatusCode status)
    {
        Assert.Equal(status, response.StatusCode);
        Assert.Equal("application/problem+json", response.Content.Headers.ContentType?.MediaType);
        var problem = await response.Content.ReadFromJsonAsync<JsonElement>();
        Assert.Equal((int)status, problem.GetProperty("status").GetInt32());
        return problem;
    }

    [Fact]
    public async Task ServesAnAsyncHandlerOnAFreePortUntilItIsStopped()
    {
        await using var app = NewApp();
        app.Get("/users/{id}", async (request, cancellationToken) =>
        {
            await Task.Delay(1, cancellationToken);
            return Json(new { id = request.PathParams["id"] });
        });
        using var client = await StartAsync(app);
        var run = app.RunAsync();
        Assert.NotEqual(0, app.LocalEndPoint?.Port);

        var user = await client.GetFromJsonAsync<JsonElement>("/users/7");
        Assert.Equal("7", user.GetProperty("id").GetString());
        Assert.False(run.IsCompleted);

        await app.StopAsync().WaitAsync(Timeout);
        await run.WaitAsync(Timeout);
        await Assert.ThrowsAsync<HttpRequestException>(() => client.GetAsync("/users/7"));
    }

    [Fact]
    public async Task RunStopsTheServerWhenItsTokenIsCancelled()
    {
        await using var app = NewApp();
        app.Get("/", _ => Json("ok"));
        using var client = await StartAsync(app);
        using var shutdown = new CancellationTokenSource();
        var run = app.RunAsync(shutdown.Token);
        Assert.Equal("ok", await client.GetStringAsync("/"));

        await shutdown.CancelAsync();
        await run.WaitAsync(Timeout);
        await Assert.ThrowsAsync<HttpRequestException>(() => client.GetAsync("/"));
    }

    [Fact]
    public async Task HandlerReadsTheRequest()
    {
        await using var app = NewApp();
        app.Post("/items/{id}", request => Json(new
        {
            method = request.Method,
            path = request.Path,
            route = request.Route,
            id = request.PathParams["id"],
            tags = request.Query["tag"],
            text = request.Query["text"][0],
            trace = request.Header("X-Trace"),
            missing = request.Header("X-Missing"),
            cookie = request.Cookies["session"],
            body = Encoding.UTF8.GetString(request.Body.Span),
        }));
        using var client = await StartAsync(app);
        using var message = new HttpRequestMessage(HttpMethod.Post, "/items/7?tag=a&tag=b&text=x+y%26z");
        message.Headers.Add("x-trace", "t1");
        message.Headers.Add("Cookie", "session=s1; other=o; session=root");
        message.Content = new StringContent("plain text", Encoding.UTF8, "text/plain");

        using var response = await client.SendAsync(message);
        var expected = JsonSerializer.SerializeToElement(new
        {
            method = "POST",
            path = "/items/7",
            route = "/items/{id}",
            id = "7",
            tags = new[] { "a", "b" },
            text = "x y&z",
            trace = "t1",
            missing = (string?)null,
            cookie = "s1",
            body = "plain text",
        });
        var actual = await response.Content.ReadFromJsonAsync<JsonElement>();
        Assert.True(JsonElement.DeepEquals(expected, actual), actual.GetRawText());
    }

    private sealed record Item(string Name, int Count);

    [Fact]
    public async Task HandlerReadsTheFieldsOfAForm()
    {
        await using var app = NewApp();
        app.Post("/forms", request => Json(new
        {
            fields = JsonSerializer.Deserialize<JsonElement>(request.BodyJson.Span),
            body = Encoding.UTF8.GetString(request.Body.Span),
        }));
        using var client = await StartAsync(app);

        using var content = new FormUrlEncodedContent([KeyValuePair.Create("name", "pen")]);
        using var response = await client.PostAsync("/forms", content);
        var actual = await response.Content.ReadFromJsonAsync<JsonElement>();
        Assert.Equal("pen", actual.GetProperty("fields").GetProperty("name").GetString());
        Assert.Equal("name=pen", actual.GetProperty("body").GetString());
    }

    [Fact]
    public async Task ARouteOfABuilderHasItsRouteTemplate()
    {
        await using var app = NewApp();
        using var builder = new RouteBuilder(Method.Get, "/users/{id}");
        app.Route(builder, request => Json(request.Route));
        using var client = await StartAsync(app);

        Assert.Equal("/users/{id}", await client.GetStringAsync("/users/7"));
    }

    [Fact]
    public async Task TheTokenOfAHandlerIsCancelledWhenTheClientDisconnects()
    {
        var limit = TimeSpan.FromSeconds(10);
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var cancelled = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        await using var app = NewApp();
        app.Get("/wait", async (_, cancellationToken) =>
        {
            using var registration = cancellationToken.Register(() => cancelled.TrySetResult());
            started.TrySetResult();
            await Task.Delay(System.Threading.Timeout.Infinite, cancellationToken);
            return new Response();
        });
        using var client = await StartAsync(app);
        using var disconnect = new CancellationTokenSource();

        var request = client.GetAsync("/wait", disconnect.Token);
        await started.Task.WaitAsync(limit);
        await disconnect.CancelAsync();

        await cancelled.Task.WaitAsync(limit);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => request);
    }

    [Theory]
    [InlineData("""{"name":"pen","count":2}""", HttpStatusCode.OK)]
    [InlineData("""{"name":"pen","count":"many"}""", HttpStatusCode.UnprocessableEntity)]
    [InlineData("null", HttpStatusCode.UnprocessableEntity)]
    [InlineData("", HttpStatusCode.BadRequest)]
    public async Task ReadBodyDecodesOrAnswersWithAProblem(string body, HttpStatusCode status)
    {
        await using var app = NewApp();
        app.Post("/items", request => Json(request.ReadBody<Item>().Name));
        using var client = await StartAsync(app);

        using var content = new StringContent(body, Encoding.UTF8, "application/json");
        using var response = await client.PostAsync("/items", content);
        if (status == HttpStatusCode.OK)
        {
            Assert.Equal("pen", await response.Content.ReadAsStringAsync());
            return;
        }
        await ReadProblemAsync(response, status);
    }

    [Fact]
    public async Task ReadBodyReadsDeeplyNestedJsonWithoutAContentType()
    {
        await using var app = NewApp();
        app.Post("/items", request =>
        {
            request.ReadBody<JsonElement>(new JsonSerializerOptions { MaxDepth = 256 });
            return Json("ok");
        });
        using var client = await StartAsync(app);

        var body = new string('[', 200) + new string(']', 200);
        using var content = new ByteArrayContent(Encoding.UTF8.GetBytes(body));
        using var response = await client.PostAsync("/items", content);
        Assert.Equal(HttpStatusCode.OK, response.StatusCode);
    }

    [Fact]
    public async Task HttpExceptionAnswersWithItsProblem()
    {
        await using var app = NewApp();
        app.Get("/users/{id}", (_, _) => throw new SpikardHttpException(404, "There is no user 7")
        {
            Extensions = new Dictionary<string, object?> { ["user"] = 7, ["status"] = 200 },
        });
        using var client = await StartAsync(app);

        using var response = await client.GetAsync("/users/7");
        var problem = await ReadProblemAsync(response, HttpStatusCode.NotFound);
        Assert.Equal("not_found", problem.GetProperty("code").GetString());
        Assert.Equal("There is no user 7", problem.GetProperty("detail").GetString());
        Assert.Equal(7, problem.GetProperty("user").GetInt32());
    }

    public static TheoryData<string, Func<Request, CancellationToken, Task<Response>>> FailingHandlers => new()
    {
        { "throws", (_, _) => throw new InvalidOperationException("secret text") },
        { "faulted task", (_, _) => Task.FromException<Response>(new InvalidOperationException("secret text")) },
        { "cancelled task", (_, _) => Task.FromCanceled<Response>(new CancellationToken(canceled: true)) },
        { "null response", (_, _) => Task.FromResult<Response>(null!) },
        { "invalid status", (_, _) => Task.FromResult(new Response { StatusCode = 99 }) },
        { "null message", (_, _) => throw new NullMessageException() },
    };

    private sealed class NullMessageException : Exception
    {
        public override string Message => null!;
    }

    [Theory]
    [MemberData(nameof(FailingHandlers))]
    public async Task AnyOtherFailureAnswersWithA500ThatHidesTheText(
        string name,
        Func<Request, CancellationToken, Task<Response>> handler)
    {
        await using var app = NewApp();
        app.Get("/fails", handler).Get("/works", _ => Json("ok"));
        using var client = await StartAsync(app);

        using var response = await client.GetAsync("/fails");
        var problem = await ReadProblemAsync(response, HttpStatusCode.InternalServerError);
        Assert.False(problem.GetRawText().Contains("secret text", StringComparison.Ordinal), name);
        Assert.Equal("ok", await client.GetStringAsync("/works"));
    }

    [Fact]
    public async Task DisposeWaitsForTheRequestInFlight()
    {
        using var started = new ManualResetEventSlim();
        using var release = new ManualResetEventSlim();
        var app = NewApp();
        app.Get("/slow", _ =>
        {
            started.Set();
            release.Wait(Timeout);
            return Json("done");
        });
        using var client = await StartAsync(app);
        var request = client.GetStringAsync("/slow");
        Assert.True(started.Wait(Timeout));

        var dispose = app.DisposeAsync().AsTask();
        GC.Collect();
        GC.WaitForPendingFinalizers();
        Assert.False(dispose.IsCompleted);

        release.Set();
        Assert.Equal("done", await request.WaitAsync(Timeout));
        await dispose.WaitAsync(Timeout);
    }

    [Fact]
    public async Task DisposeReleasesTheHandlers()
    {
        var state = await ServeOnceAsync();
        for (var attempt = 0; attempt < 100 && state.IsAlive; attempt++)
        {
            GC.Collect();
            GC.WaitForPendingFinalizers();
            await Task.Delay(10);
        }
        Assert.False(state.IsAlive);

        [MethodImpl(MethodImplOptions.NoInlining)]
        static async Task<WeakReference> ServeOnceAsync()
        {
            var state = new object();
            await using var app = NewApp();
            app.Get("/", _ => Json(state.GetHashCode()));
            using var client = await StartAsync(app);
            await client.GetStringAsync("/");
            return new WeakReference(state);
        }
    }

    [Fact]
    public async Task StartThrowsTheBindErrorAndStopsNothing()
    {
        using var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        var port = (ushort)((IPEndPoint)listener.LocalEndpoint).Port;
        await using var app = NewApp(port);

        await Assert.ThrowsAnyAsync<SpikardException>(() => app.StartAsync().WaitAsync(Timeout));
        Assert.Null(app.LocalEndPoint);
        await app.StopAsync().WaitAsync(Timeout);
    }

    [Fact]
    public async Task FailedRegistrationThrows()
    {
        await using var app = NewApp();
        var builder = new RouteBuilder(Method.Get, "/items");
        builder.Dispose();
        Assert.Throws<ObjectDisposedException>(() => app.Route(builder, _ => Json("never")));
        Assert.Throws<ArgumentNullException>(() => app.Get("/items", (Func<Request, Response>)null!));

        using var route = new RouteBuilder(Method.Get, "/items");
        app.Route(route, _ => Json("ok"));
        using var client = await StartAsync(app);
        Assert.Equal("ok", await client.GetStringAsync("/items"));
    }

    [Fact]
    public async Task AStartedAppTakesNoRoutes()
    {
        var app = NewApp();
        await app.StartAsync().WaitAsync(Timeout);
        Assert.Throws<InvalidOperationException>(() => app.Get("/late", _ => Json("never")));

        await app.DisposeAsync();
        await app.DisposeAsync();
        Assert.Throws<ObjectDisposedException>(() => app.Get("/late", _ => Json("never")));
    }

    [Fact]
    public void AHandlerOfAnotherTypeDoesNotCompile()
    {
        Type[] handlers = [typeof(Func<Request, Response>), typeof(Func<Request, CancellationToken, Task<Response>>)];
        var delegates = typeof(App)
            .GetMethods()
            .Where(method => method.ReturnType == typeof(App) && method.Name != nameof(App.Config))
            .Select(method => method.GetParameters()[^1].ParameterType)
            .ToList();
        Assert.NotEmpty(delegates);
        Assert.All(delegates, type => Assert.Contains(type, handlers));
    }
}
