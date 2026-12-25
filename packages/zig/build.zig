const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});

    // Default library/include search paths follow the conventional Cargo workspace
    // layout. `alef publish package --lang zig` rewrites this file for the
    // distributed tarball so consumers link the bundled lib/ and include/ dirs.
    // Override with -Dffi_path=... and -Dffi_include_path=... if your layout differs.
    const ffi_path_option = b.option([]const u8, "ffi_path", "Path to directory containing libspikard_ffi.{dylib,so,dll,a}") orelse "../../target/release";
    const ffi_path: std.Build.LazyPath = if (std.fs.path.isAbsolute(ffi_path_option))
        .{ .cwd_relative = ffi_path_option }
    else
        b.path(ffi_path_option);

    const ffi_include_option = b.option([]const u8, "ffi_include_path", "Path to directory containing the FFI C header") orelse "../../crates/spikard-ffi/include";
    const ffi_include: std.Build.LazyPath = if (std.fs.path.isAbsolute(ffi_include_option))
        .{ .cwd_relative = ffi_include_option }
    else
        b.path(ffi_include_option);

    const ffi_header = b.pathJoin(&.{ ffi_include_option, "spikard.h" });
    const translate_c = b.addTranslateC(.{
        .root_source_file = if (std.fs.path.isAbsolute(ffi_header))
            .{ .cwd_relative = ffi_header }
        else
            b.path(ffi_header),
        .target = target,
        .optimize = optimize,
    });
    translate_c.addIncludePath(ffi_include);

    const module = b.addModule("spikard", .{
        .root_source_file = b.path("src/spikard.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    module.addImport("c", translate_c.createModule());
    module.addLibraryPath(ffi_path);
    module.addIncludePath(ffi_include);
    module.linkSystemLibrary("spikard_ffi", .{});

    const test_module = b.createModule(.{
        .root_source_file = b.path("test/spikard_test.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    test_module.addImport("spikard", module);
    test_module.addLibraryPath(ffi_path);
    test_module.addIncludePath(ffi_include);
    test_module.linkSystemLibrary("spikard_ffi", .{});

    const tests = b.addTest(.{
        .root_module = test_module,
    });

    const run_tests = b.addRunArtifact(tests);
    const test_step = b.step("test", "Run unit tests");
    test_step.dependOn(&run_tests.step);

    const example_module = b.createModule(.{
        .root_source_file = b.path("examples/example.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    example_module.addImport("spikard", module);
    example_module.addLibraryPath(ffi_path);
    example_module.addIncludePath(ffi_include);
    example_module.linkSystemLibrary("spikard_ffi", .{});

    const example_exe = b.addExecutable(.{
        .name = "example",
        .root_module = example_module,
    });
    const run_example = b.addRunArtifact(example_exe);
    const example_step = b.step("example", "Run the example");
    example_step.dependOn(&run_example.step);

    // ~keep The tests do not import the example, so compile it with them.
    test_step.dependOn(&example_exe.step);
}
