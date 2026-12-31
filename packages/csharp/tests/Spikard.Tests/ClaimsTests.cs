using System.Net.Http.Headers;
using System.Text.Json;
using Xunit;

namespace Spikard.Tests;

public sealed class ClaimsTests
{
    private static readonly TimeSpan Timeout = TimeSpan.FromSeconds(10);

    // The claims of this token include "sub": "user123", and it expires in 2053.
    private const string Token = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9."
        + "eyJzdWIiOiJ1c2VyMTIzIiwiZXhwIjoyNjI2NzgzOTQ2LCJpYXQiOjE3NjI3ODM5NDYsImF1ZCI6WyJodHRwczovL2FwaS5leGFt"
        + "cGxlLmNvbSJdLCJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20ifQ."
        + "TpRpCJeXROQ12-ehRCVZm6EgN7Dn6QpfoekxJvnzgQg";

    private static Response Subject(Request request) =>
        new() { Content = JsonSerializer.SerializeToElement(new { sub = request.Claims?.GetProperty("sub").GetString() }) };

    [Fact]
    public async Task HandlerReadsTheSubjectOfAVerifiedToken()
    {
        await using var app = new App().Config(new ServerConfig { Host = "127.0.0.1", Port = 0 });
        using var builder = new RouteBuilder(Method.Get, "/me").JwtAuth(new JwtConfig
        {
            Key = new JwtKeySource.Secret("test-secret-key-do-not-use-in-production"),
            Audience = ["https://api.example.com"],
            Issuer = "https://auth.example.com",
        });
        app.Route(builder, Subject);
        app.Get("/anonymous", Subject);
        await app.StartAsync().WaitAsync(Timeout);
        using var client = new HttpClient
        {
            BaseAddress = new Uri($"http://{app.LocalEndPoint}"),
            Timeout = Timeout,
        };
        client.DefaultRequestHeaders.Authorization = new AuthenticationHeaderValue("Bearer", Token);

        Assert.Equal("{\"sub\":\"user123\"}", await client.GetStringAsync("/me"));
        Assert.Equal("{\"sub\":null}", await client.GetStringAsync("/anonymous"));

        await app.StopAsync().WaitAsync(Timeout);
    }
}
