package dev.spikard;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemoryLayout;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.StructLayout;
import java.lang.foreign.SymbolLookup;
import java.lang.invoke.MethodHandle;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * The C functions behind {@link App}.
 *
 * <p>Every function is resolved and linked once, when this class is initialized. No method links a
 * function, so a request pays only for the calls it makes.
 */
@SuppressWarnings("PMD")
final class AppLib {
    private static final Linker LINKER = Linker.nativeLinker();
    private static final SymbolLookup LOOKUP = nativeLookup();

    /** The kinds of a response body in the C ABI. */
    static final int NO_BODY = 0;

    static final int JSON_BODY = 1;
    static final int TEXT_BODY = 3;

    /** {@code SPIKARDSlice}. */
    private static final StructLayout SLICE = MemoryLayout.structLayout(ADDRESS, JAVA_LONG);

    /** {@code SPIKARDHeader}: the name and the value, each a slice. */
    private static final StructLayout HEADER = MemoryLayout.structLayout(SLICE, SLICE);

    /** {@code SPIKARDResponseView}. */
    private static final StructLayout RESPONSE =
            MemoryLayout.structLayout(JAVA_LONG, JAVA_INT, JAVA_INT, ADDRESS, JAVA_LONG, SLICE);

    /** The parameters are the app, the path, the callback, the context and context_free. */
    private static final FunctionDescriptor REGISTRATION =
            FunctionDescriptor.of(JAVA_INT, JAVA_LONG, ADDRESS, ADDRESS, ADDRESS, ADDRESS);

    static final MethodHandle GET = link("spikard_app_get", REGISTRATION);
    static final MethodHandle POST = link("spikard_app_post", REGISTRATION);
    static final MethodHandle PUT = link("spikard_app_put", REGISTRATION);
    static final MethodHandle PATCH = link("spikard_app_patch", REGISTRATION);
    static final MethodHandle DELETE = link("spikard_app_delete", REGISTRATION);
    static final MethodHandle HEAD = link("spikard_app_head", REGISTRATION);
    static final MethodHandle OPTIONS = link("spikard_app_options", REGISTRATION);
    static final MethodHandle CONNECT = link("spikard_app_connect", REGISTRATION);
    static final MethodHandle TRACE = link("spikard_app_trace", REGISTRATION);

    private static final MethodHandle REGISTER_ROUTE = link(
            "spikard_app_register_route",
            FunctionDescriptor.of(JAVA_INT, JAVA_LONG, JAVA_LONG, ADDRESS, ADDRESS, ADDRESS));
    private static final MethodHandle NEW = link("spikard_app_new", FunctionDescriptor.of(JAVA_LONG));
    private static final MethodHandle FREE = link("spikard_app_free", FunctionDescriptor.ofVoid(JAVA_LONG));
    private static final MethodHandle CONFIG =
            link("spikard_app_config", FunctionDescriptor.of(JAVA_LONG, JAVA_LONG, JAVA_LONG));
    private static final MethodHandle RUN = link("spikard_app_ep_run", FunctionDescriptor.of(JAVA_INT, JAVA_LONG));
    private static final MethodHandle SERVER_CONFIG_FROM_JSON =
            link("spikard_server_config_from_json", FunctionDescriptor.of(JAVA_LONG, ADDRESS));
    private static final MethodHandle SERVER_CONFIG_FREE =
            link("spikard_server_config_free", FunctionDescriptor.ofVoid(JAVA_LONG));
    private static final MethodHandle LAST_ERROR_CONTEXT =
            link("spikard_last_error_context", FunctionDescriptor.of(ADDRESS));
    private static final MethodHandle RESPOND =
            link("spikard_respond", FunctionDescriptor.of(JAVA_INT, JAVA_LONG, ADDRESS));
    private static final MethodHandle RESPOND_ERROR =
            link("spikard_respond_error", FunctionDescriptor.of(JAVA_INT, JAVA_LONG, SLICE, SLICE));
    private static final MethodHandle ON_CANCEL =
            link("spikard_request_on_cancel", FunctionDescriptor.of(JAVA_INT, JAVA_LONG, ADDRESS, ADDRESS));
    private static final MethodHandle REQUEST_JSON =
            link("spikard_request_json", FunctionDescriptor.of(ADDRESS, JAVA_LONG));
    private static final MethodHandle FREE_STRING =
            link("spikard_free_string", FunctionDescriptor.ofVoid(ADDRESS));

    private AppLib() {}

    /** A call of a native function. */
    @FunctionalInterface
    interface NativeCall<T> {
        /**
         * Calls the function.
         *
         * @return the result
         * @throws Throwable what {@link MethodHandle#invokeExact} declares
         */
        T invoke() throws Throwable;
    }

    /** Links the function {@code name}. Call this only to initialize a static field. */
    static MethodHandle link(
            final String name, final FunctionDescriptor descriptor, final Linker.Option... linkerOptions) {
        return LINKER.downcallHandle(find(name), descriptor, linkerOptions);
    }

    static <T> T call(final NativeCall<T> function) {
        try {
            return function.invoke();
        } catch (RuntimeException | Error failure) {
            throw failure;
        } catch (Throwable failure) {
            throw new IllegalStateException("A native call failed", failure);
        }
    }

    /** Describes why the last native call of this thread failed. */
    static IllegalStateException failure(final String action) {
        MemorySegment context = call(() -> (MemorySegment) LAST_ERROR_CONTEXT.invokeExact());
        String reason = context.address() == 0 ? "the native library gave no reason" : text(context);
        return new IllegalStateException("Failed to " + action + ": " + reason);
    }

    /** Creates a function pointer that is valid until the JVM ends. */
    static MemorySegment upcallStub(final MethodHandle method, final FunctionDescriptor descriptor) {
        return LINKER.upcallStub(method, descriptor, Arena.global());
    }

    static long create() {
        long app = call(() -> (long) NEW.invokeExact());
        if (app == 0) {
            throw failure("create the app");
        }
        return app;
    }

    static void free(final long app) {
        call(() -> {
            FREE.invokeExact(app);
            return null;
        });
    }

    /** Applies a server configuration and returns the handle of the configured app. */
    static long configure(final long app, final String configJson) {
        long config = call(() -> {
            try (Arena arena = Arena.ofConfined()) {
                return (long) SERVER_CONFIG_FROM_JSON.invokeExact(arena.allocateFrom(configJson));
            }
        });
        if (config == 0) {
            throw failure("read the server configuration");
        }
        try {
            long configured = call(() -> (long) CONFIG.invokeExact(app, config));
            if (configured == 0) {
                throw failure("configure the app");
            }
            return configured;
        } finally {
            call(() -> {
                SERVER_CONFIG_FREE.invokeExact(config);
                return null;
            });
        }
    }

    /** Registers a handler. The server releases {@code context} also when the registration fails. */
    static int register(final MethodHandle function, final long app, final MemorySegment context, final String path) {
        return call(() -> {
            try (Arena arena = Arena.ofConfined()) {
                return (int) function.invokeExact(
                        app, arena.allocateFrom(path), Handlers.CALLBACK, context, Handlers.RELEASE);
            }
        });
    }

    /** Registers a handler. The server releases {@code context} also when the registration fails. */
    static int registerRoute(final long app, final MemorySegment context, final long builder) {
        return call(() ->
                (int) REGISTER_ROUTE.invokeExact(app, builder, Handlers.CALLBACK, context, Handlers.RELEASE));
    }

    /** Serves until the server ends. The call uses up {@code app}. */
    static void run(final long app) {
        int status = call(() -> (int) RUN.invokeExact(app));
        if (status != 0) {
            throw failure("run the server");
        }
    }

    /** Returns the whole request of {@code token} as JSON. */
    static String requestJson(final long token) {
        MemorySegment json = call(() -> (MemorySegment) REQUEST_JSON.invokeExact(token));
        if (json.address() == 0) {
            throw failure("read the request");
        }
        try {
            return text(json);
        } finally {
            call(() -> {
                FREE_STRING.invokeExact(json);
                return null;
            });
        }
    }

    /** Calls {@code callback} with the token if the request is cancelled before it is answered. */
    static void onCancel(final long token, final MemorySegment callback) {
        // The token can be answered already, which leaves nothing to cancel.
        call(() -> (int) ON_CANCEL.invokeExact(token, callback, MemorySegment.ofAddress(token)));
    }

    /** Answers the request of {@code token}. */
    static void respond(
            final long token,
            final int status,
            final List<Map.Entry<String, String>> headers,
            final int bodyKind,
            final byte[] body) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment pairs = headers.isEmpty() ? MemorySegment.NULL : arena.allocate(HEADER, headers.size());
            for (int i = 0; i < headers.size(); i++) {
                long offset = i * HEADER.byteSize();
                slice(pairs, offset, arena, headers.get(i).getKey().getBytes(StandardCharsets.UTF_8));
                slice(pairs, offset + SLICE.byteSize(), arena, headers.get(i).getValue().getBytes(StandardCharsets.UTF_8));
            }
            MemorySegment view = arena.allocate(RESPONSE);
            view.set(JAVA_LONG, 0, RESPONSE.byteSize());
            view.set(JAVA_INT, 8, status);
            view.set(JAVA_INT, 12, bodyKind);
            view.set(ADDRESS, 16, pairs);
            view.set(JAVA_LONG, 24, headers.size());
            slice(view, 32, arena, body);
            if (call(() -> (int) RESPOND.invokeExact(token, view)) != 0) {
                throw failure("send the response");
            }
        }
    }

    /** Answers 500. The server logs the type and the message and does not send them. */
    static void respondError(final long token, final String type, final String message) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment typeName = arena.allocate(SLICE);
            MemorySegment text = arena.allocate(SLICE);
            slice(typeName, 0, arena, type.getBytes(StandardCharsets.UTF_8));
            slice(text, 0, arena, message.getBytes(StandardCharsets.UTF_8));
            // A token that was answered before refuses this, which leaves nothing to do.
            call(() -> (int) RESPOND_ERROR.invokeExact(token, typeName, text));
        }
    }

    /** Writes a slice that lends {@code bytes}, copied into {@code arena}, at {@code offset}. */
    private static void slice(final MemorySegment target, final long offset, final Arena arena, final byte[] bytes) {
        MemorySegment data = bytes.length == 0
                ? MemorySegment.NULL
                : arena.allocate(bytes.length).copyFrom(MemorySegment.ofArray(bytes));
        target.set(ADDRESS, offset, data);
        target.set(JAVA_LONG, offset + ADDRESS.byteSize(), bytes.length);
    }

    /** Reads a native string. A pointer that crosses the boundary has no size, so it gets one here. */
    static String text(final MemorySegment string) {
        return string.reinterpret(Long.MAX_VALUE).getString(0);
    }

    private static MemorySegment find(final String name) {
        return LOOKUP.find(name)
                .orElseThrow(() -> new UnsatisfiedLinkError(
                        "The loaded spikard_ffi library does not export " + name + "; rebuild or update it"));
    }

    private static SymbolLookup nativeLookup() {
        // Reading a field of NativeLib loads the library into the class loader that this lookup searches.
        Objects.requireNonNull(NativeLib.SPIKARD_FREE_STRING);
        return SymbolLookup.loaderLookup();
    }
}
