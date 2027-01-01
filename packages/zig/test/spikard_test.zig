const spikard = @import("spikard");

// `schema_query_only` isn't a zero-arg, primitive-returning function this seed can safely call
// generically — its per-parameter allocator/ownership/JSON conversion contract is not
// knowable here — so this *references* it rather than calling it. That is not a weaker
// `@hasDecl`: taking the address forces Zig to semantically analyse the wrapper's body
// and to resolve the extern C symbol that body calls, neither of which a comptime
// `@hasDecl` does. Measured on Zig 0.16.0 with a deleted extern symbol: `@hasDecl` exits
// 0 ("All 1 tests passed"); this line exits 1 with `undefined symbol: ... referenced
// by ...`, matching a real call (the positive control). Same split for a type error in
// the wrapper body with no extern involved.
//
// LIMIT — read this before trusting a green run. This proves the symbol EXISTS and the
// wrapper typechecks. It does NOT prove the symbol is CORRECT. A C-level ABI change that
// preserves the symbol name is invisible to it: the linker resolves by name and C
// symbols carry no type information, so if the C signature changes and the generated Zig
// `extern` declaration is regenerated to match it, both move together and nothing ever
// disagrees. This closes "the symbol does not exist". It leaves "the symbol lies" wide
// open. Create-only scaffold seed. ~keep
test "spikard.schema_query_only symbol resolves" {
    _ = &spikard.schema_query_only;
}

test "the loaded library has the ABI of the header" {
    try spikard.checkAbiVersion();
}

test "a library with another ABI version is rejected" {
    const version: u32 = spikard.c.SPIKARD_ABI_VERSION;
    try spikard.compareAbiVersion(version);
    try testing.expectError(error.AbiVersionMismatch, spikard.compareAbiVersion(version + 1));
}

const std = @import("std");
const testing = std.testing;
const App = spikard.App;

fn greet(allocator: std.mem.Allocator, request: App.Request) !App.Response {
    return App.Response.json(allocator, 200, .{ .name = request.pathParam("name"), .method = request.method });
}

const Item = struct { name: []const u8, price: f64 };

fn createItem(allocator: std.mem.Allocator, request: App.Request) !App.Response {
    const item = try request.json(Item, allocator);
    return App.Response.json(allocator, 201, .{ .created = item.name });
}

fn echo(allocator: std.mem.Allocator, request: App.Request) !App.Response {
    return .{
        .body = try allocator.dupe(u8, request.raw_body orelse ""),
        .headers = &.{.{ .name = "content-type", .value = "text/plain" }},
    };
}

fn subject(allocator: std.mem.Allocator, request: App.Request) !App.Response {
    const claims = try request.claimsAs(struct { sub: []const u8 }, allocator);
    return App.Response.json(allocator, 200, .{ .sub = if (claims) |found| found.sub else null });
}

fn fail(_: std.mem.Allocator, _: App.Request) !App.Response {
    return error.SecretReason;
}

fn invalidStatus(_: std.mem.Allocator, _: App.Request) !App.Response {
    return .{ .status_code = 0 };
}

fn invalidText(_: std.mem.Allocator, _: App.Request) !App.Response {
    return .{ .body = "\xff" };
}

test "an app registers a route for every method" {
    var app = try App.init();
    defer app.deinit();

    try app.get("/items/{name}", greet);
    try app.post("/items", createItem);
    try app.put("/items/{name}", greet);
    try app.patch("/items/{name}", greet);
    try app.delete("/items/{name}", greet);
    try app.head("/items/{name}", greet);
    try app.options("/items/{name}", greet);
    try app.connect("/items/{name}", greet);
    try app.trace("/items/{name}", greet);
}

test "a route builder registers a route and stays with the caller" {
    var app = try App.init();
    defer app.deinit();

    var plain = try spikard.new_route_builder(.post, "/items");
    var builder = try plain.body_limit(1024);
    defer builder.free();
    try app.route(&builder, createItem);
    try app.route(&builder, createItem);
}

test "a route builder takes every kind of JSON text" {
    var app = try App.init();
    defer app.deinit();

    var plain = try spikard.new_route_builder(.post, "/items/{id}");
    var with_request = try plain.request_schema_json("{\"type\": \"object\"}");
    var with_response = try with_request.response_schema_json("{\"type\": \"object\"}");
    var with_params = try with_response.params_schema_json(
        \\{"type": "object", "properties": {"id": {"type": "string", "source": "path"}}, "required": ["id"]}
    );
    defer with_params.free();
    try app.route(&with_params, createItem);

    var upload = try spikard.new_route_builder(.post, "/uploads");
    var with_files = try upload.file_params_json("{\"file\": {\"required\": true}}");
    var with_spec = try with_files.openrpc_spec("{\"method\": \"upload\"}");
    defer with_spec.free();
}

test "a schema that does not compile is a rejected route" {
    var app = try App.init();
    defer app.deinit();

    var plain = try spikard.new_route_builder(.post, "/items");
    var builder = try plain.request_schema_json(
        \\{"type": "no-such-type"}
    );
    defer builder.free();
    try testing.expectError(error.RouteRejected, app.route(&builder, createItem));
    try testing.expect(spikard._last_error() != null);
}

test "invalid input and a closed app are errors" {
    var app = try App.init();
    try testing.expectError(error.InvalidPath, app.get("/a\x00b", greet));
    try testing.expectError(error.InvalidConfig, app.config("{\"port\": \"none\"}"));

    app.deinit();
    app.deinit();
    try testing.expectError(error.HandleClosed, app.get("/", greet));
    try testing.expectError(error.HandleClosed, app.config("{}"));
    try testing.expectError(error.HandleClosed, app.run());
}

/// A server on a free port. It has no stop function, so it runs until the test process ends.
const TestServer = struct {
    var app: App = undefined;

    fn serve() void {
        app.run() catch |err| std.log.warn("the server stopped: {s}", .{@errorName(err)});
    }

    fn start(io: std.Io) !u16 {
        const any_port = try std.Io.net.IpAddress.parseIp4("127.0.0.1", 0);
        var listener = try any_port.listen(io, .{});
        const port = listener.socket.address.getPort();
        listener.deinit(io);

        app = try App.init();
        errdefer app.deinit();
        var buffer: [64]u8 = undefined;
        try app.config(try std.fmt.bufPrint(&buffer, "{{\"host\":\"127.0.0.1\",\"port\":{d}}}", .{port}));
        try app.get("/items/{name}", greet);
        try app.post("/items", createItem);
        try app.post("/echo", echo);
        try app.get("/fail", fail);
        try app.get("/invalid-status", invalidStatus);
        try app.get("/invalid-text", invalidText);
        try app.get("/anonymous", subject);
        var plain = try spikard.new_route_builder(.get, "/me");
        var secured = try plain.jwt_auth(
            \\{"key": {"type": "secret", "secret": "test-secret-key-do-not-use-in-production"},
            \\ "audience": ["https://api.example.com"], "issuer": "https://auth.example.com"}
        );
        defer secured.free();
        try app.route(&secured, subject);

        const thread = try std.Thread.spawn(.{}, serve, .{});
        thread.detach();
        return port;
    }
};

const Reply = struct { status: u10, body: []u8 };

fn send(io: std.Io, port: u16, path: []const u8, payload: ?[]const u8) !Reply {
    return sendAs(io, port, path, payload, null);
}

fn sendAs(io: std.Io, port: u16, path: []const u8, payload: ?[]const u8, authorization: ?[]const u8) !Reply {
    var url_buffer: [128]u8 = undefined;
    const url = try std.fmt.bufPrint(&url_buffer, "http://127.0.0.1:{d}{s}", .{ port, path });
    var client: std.http.Client = .{ .allocator = testing.allocator, .io = io };
    defer client.deinit();
    var body: std.Io.Writer.Allocating = .init(testing.allocator);
    defer body.deinit();
    const result = try client.fetch(.{
        .location = .{ .url = url },
        .method = if (payload == null) .GET else .POST,
        .payload = payload,
        .headers = .{
            .content_type = .{ .override = "application/json" },
            .authorization = if (authorization) |value| .{ .override = value } else .default,
        },
        .keep_alive = false,
        .response_writer = &body.writer,
    });
    return .{ .status = @backingInt(result.status), .body = try body.toOwnedSlice() };
}

fn expectReply(io: std.Io, port: u16, path: []const u8, payload: ?[]const u8, status: u10, body: []const u8) !void {
    const reply = try send(io, port, path, payload);
    defer testing.allocator.free(reply.body);
    try testing.expectEqual(status, reply.status);
    try testing.expectEqualStrings(body, reply.body);
}

test "a running app answers requests from Zig handlers" {
    var threaded: std.Io.Threaded = .init(testing.allocator, .{});
    defer threaded.deinit();
    const io = threaded.io();
    const port = try TestServer.start(io);

    const attempts = 200;
    for (0..attempts) |attempt| {
        const reply = send(io, port, "/items/ada", null) catch |err| {
            if (attempt + 1 == attempts) return err;
            try std.Io.sleep(io, .fromMilliseconds(25), .awake);
            continue;
        };
        testing.allocator.free(reply.body);
        break;
    }

    try expectReply(io, port, "/items/ada", null, 200, "{\"name\":\"ada\",\"method\":\"GET\"}");
    try expectReply(io, port, "/items", "{\"name\":\"pen\",\"price\":1.5,\"extra\":true}", 201, "{\"created\":\"pen\"}");
    try expectReply(io, port, "/echo", "{\"a\":1}", 200, "{\"a\":1}");

    // The claims of the token include "sub": "user123", and it expires in 2053.
    const token = "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9." ++
        "eyJzdWIiOiJ1c2VyMTIzIiwiZXhwIjoyNjI2NzgzOTQ2LCJpYXQiOjE3NjI3ODM5NDYsImF1ZCI6WyJodHRwczovL2FwaS5leGFt" ++
        "cGxlLmNvbSJdLCJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20ifQ." ++
        "TpRpCJeXROQ12-ehRCVZm6EgN7Dn6QpfoekxJvnzgQg";
    const authorized = try sendAs(io, port, "/me", null, token);
    defer testing.allocator.free(authorized.body);
    try testing.expectEqual(200, authorized.status);
    try testing.expectEqualStrings("{\"sub\":\"user123\"}", authorized.body);
    try expectReply(io, port, "/anonymous", null, 200, "{\"sub\":null}");

    for ([_][]const u8{ "/fail", "/invalid-status", "/invalid-text" }) |path| {
        const reply = try send(io, port, path, null);
        defer testing.allocator.free(reply.body);
        try testing.expectEqual(500, reply.status);
        try testing.expect(std.mem.find(u8, reply.body, "SecretReason") == null);
    }
}
