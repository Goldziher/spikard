using System.Net;
using Xunit;

namespace Spikard.Tests;

public sealed class AppShutdownTests
{
    private static readonly TimeSpan Timeout = TimeSpan.FromSeconds(10);

    private static App NewApp(ulong shutdownTimeoutMs) =>
        new App().Config(new ServerConfig { Host = "127.0.0.1", Port = 0, ShutdownTimeoutMs = shutdownTimeoutMs });

    private static async Task<HttpClient> StartAsync(App app)
    {
        await app.StartAsync().WaitAsync(Timeout);
        return new HttpClient { BaseAddress = new Uri($"http://{app.LocalEndPoint}"), Timeout = Timeout };
    }

    [Fact]
    public async Task StopThrowsWhenAHandlerOutlivesTheShutdownTimeout()
    {
        const int DrainTimeout = 9;
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        await using var app = NewApp(shutdownTimeoutMs: 1000);
        app.Get("/stuck", async (_, _) =>
        {
            started.TrySetResult();
            await release.Task;
            return new Response();
        });
        using var client = await StartAsync(app);
        var run = app.RunAsync();
        var request = client.GetAsync("/stuck");
        try
        {
            await started.Task.WaitAsync(Timeout);

            var error = await Assert.ThrowsAsync<SpikardException>(() => app.StopAsync().WaitAsync(Timeout));
            Assert.Equal(DrainTimeout, error.Code);
            await Assert.ThrowsAsync<SpikardException>(() => run.WaitAsync(Timeout));
        }
        finally
        {
            release.TrySetResult();
            await Record.ExceptionAsync(() => request);
        }
    }

    [Fact]
    public async Task TheTokenOfAHandlerIsCancelledOnceTheServerHasStopped()
    {
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var cancelled = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        await using var app = NewApp(shutdownTimeoutMs: 1000);
        app.Get("/stuck", async (_, cancellationToken) =>
        {
            using var registration = cancellationToken.Register(() => cancelled.TrySetResult());
            started.TrySetResult();
            await Task.Delay(System.Threading.Timeout.Infinite, cancellationToken);
            return new Response();
        });
        using var client = await StartAsync(app);
        var request = client.GetAsync("/stuck");
        await started.Task.WaitAsync(Timeout);
        Assert.False(cancelled.Task.IsCompleted);

        await Assert.ThrowsAsync<SpikardException>(() => app.StopAsync().WaitAsync(Timeout));
        await cancelled.Task.WaitAsync(Timeout);
        await Record.ExceptionAsync(() => request);
    }

    [Fact]
    public async Task ASecondStopSucceeds()
    {
        await using var app = NewApp(shutdownTimeoutMs: 5000);
        app.Get("/", _ => new Response());
        using var client = await StartAsync(app);
        using var response = await client.GetAsync("/");
        Assert.Equal(HttpStatusCode.OK, response.StatusCode);

        await app.StopAsync().WaitAsync(Timeout);
        await app.StopAsync().WaitAsync(Timeout);
        await app.RunAsync().WaitAsync(Timeout);
    }
}
