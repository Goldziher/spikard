```zig
const std = @import("std");
const spikard = @import("spikard");

const App = spikard.App;

fn hello(allocator: std.mem.Allocator, request: App.Request) !App.Response {
    const name = request.pathParam("name") orelse "world";
    const message = try std.fmt.allocPrint(allocator, "Hello, {s}!", .{name});
    return App.Response.json(allocator, 200, .{ .message = message });
}

pub fn main() !void {
    var app = try App.init();
    defer app.deinit();

    try app.config(
        \\{"host": "127.0.0.1", "port": 8000}
    );
    try app.get("/hello/{name}", hello);
    try app.run();
}
```
