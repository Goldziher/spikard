package dev.spikard;

import static java.lang.foreign.ValueLayout.ADDRESS;

import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;

/**
 * The handlers the native server can call.
 *
 * <p>The server gets the same two function pointers for every route. The {@code context} pointer it
 * passes to them is not an address, but the number of the handler.
 */
@SuppressWarnings("PMD")
final class Handlers {
    private static final System.Logger LOGGER = System.getLogger(App.class.getName());

    /** The response to a request whose handler failed. It does not say why, because the client must not see that. */
    private static final byte[] FAILURE_RESPONSE = """
            {"status_code":500,"headers":{"content-type":"application/problem+json"},"content":{\
            "type":"https://goldziher.github.io/spikard/errors/internal-server-error",\
            "title":"Internal Server Error","status":500,"code":"internal_server_error",\
            "detail":"The server failed to process the request"}}"""
            .getBytes(StandardCharsets.UTF_8);

    private static final Map<Long, Callable> HANDLERS = new ConcurrentHashMap<>();
    private static final AtomicLong LAST_ID = new AtomicLong();

    /** {@code char *callback(void *context, const char *request)}. */
    static final MemorySegment CALLBACK = AppLib.upcallStub(
            method("call", MethodType.methodType(MemorySegment.class, MemorySegment.class, MemorySegment.class)),
            FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS));

    /** {@code void context_free(void *context)}. */
    static final MemorySegment RELEASE = AppLib.upcallStub(
            method("release", MethodType.methodType(void.class, MemorySegment.class)),
            FunctionDescriptor.ofVoid(ADDRESS));

    private Handlers() {}

    /** Keeps {@code handler} until the server passes the returned context to {@link #RELEASE}. */
    static MemorySegment add(final Callable handler) {
        Objects.requireNonNull(handler, "handler must not be null");
        long id = LAST_ID.incrementAndGet();
        HANDLERS.put(id, handler);
        return MemorySegment.ofAddress(id);
    }

    /** Tells whether the server can still call the handler behind {@code context}. */
    static boolean contains(final MemorySegment context) {
        return HANDLERS.containsKey(context.address());
    }

    /**
     * Answers one request.
     *
     * <p>Nothing may be thrown from here, because an exception that leaves an upcall ends the JVM.
     *
     * @return a native string that {@code spikard_free_string} frees, or a null pointer, which the
     *     server answers with a 500 response
     */
    private static MemorySegment call(final MemorySegment context, final MemorySegment request) {
        try {
            String response = HANDLERS.get(context.address()).handle(AppLib.text(request));
            Objects.requireNonNull(response, "The handler returned null");
            MemorySegment string = AppLib.allocString(response.getBytes(StandardCharsets.UTF_8));
            if (string.address() == 0) {
                throw AppLib.failure("pass on the response of the handler");
            }
            return string;
        } catch (Throwable failure) {
            return failureResponse(failure);
        }
    }

    private static void release(final MemorySegment context) {
        HANDLERS.remove(context.address());
    }

    private static MemorySegment failureResponse(final Throwable failure) {
        try {
            LOGGER.log(System.Logger.Level.ERROR, "A request handler failed", failure);
            return AppLib.allocString(FAILURE_RESPONSE);
        } catch (Throwable reportingFailure) {
            return MemorySegment.NULL;
        }
    }

    private static MethodHandle method(final String name, final MethodType type) {
        try {
            return MethodHandles.lookup().findStatic(Handlers.class, name, type);
        } catch (ReflectiveOperationException failure) {
            throw new ExceptionInInitializerError(failure);
        }
    }
}
