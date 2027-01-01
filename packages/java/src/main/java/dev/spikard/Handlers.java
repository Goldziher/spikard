package dev.spikard;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;

/**
 * The handlers the native server can call.
 *
 * <p>The server gets the same function pointers for every route. The {@code context} pointer it passes
 * to them is not an address, but the number of the handler.
 *
 * <p>Each request runs its handler on a virtual thread of its own, so the callback returns at once and no
 * thread of the server waits. The handler thread is interrupted when the client disconnects or the
 * request times out.
 */
@SuppressWarnings("PMD")
final class Handlers {
    private static final System.Logger LOGGER = System.getLogger(App.class.getName());
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private static final Map<Long, Callable> HANDLERS = new ConcurrentHashMap<>();
    private static final Map<Long, Thread> RUNNING = new ConcurrentHashMap<>();
    private static final AtomicLong LAST_ID = new AtomicLong();

    /** {@code void callback(void *context, const SPIKARDRequestView *request, uint64_t token)}. */
    static final MemorySegment CALLBACK = AppLib.upcallStub(
            method("call", MethodType.methodType(void.class, MemorySegment.class, MemorySegment.class, long.class)),
            FunctionDescriptor.ofVoid(ADDRESS, ADDRESS, JAVA_LONG));

    /** {@code void context_free(void *context)}. */
    static final MemorySegment RELEASE = AppLib.upcallStub(
            method("release", MethodType.methodType(void.class, MemorySegment.class)),
            FunctionDescriptor.ofVoid(ADDRESS));

    /** {@code void callback(void *context)} of a cancelled request, whose context is the token. */
    private static final MemorySegment CANCEL = AppLib.upcallStub(
            method("cancel", MethodType.methodType(void.class, MemorySegment.class)),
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
     * Starts the handler of one request.
     *
     * <p>Nothing may be thrown from here, because an exception that leaves an upcall ends the JVM.
     */
    private static void call(final MemorySegment context, final MemorySegment request, final long token) {
        try {
            Callable handler = HANDLERS.get(context.address());
            Thread worker = Thread.ofVirtual().unstarted(() -> serve(handler, token));
            RUNNING.put(token, worker);
            worker.start();
            AppLib.onCancel(token, CANCEL);
        } catch (Throwable failure) {
            RUNNING.remove(token);
            fail(token, failure);
        }
    }

    /** Runs the handler and answers the request. Nothing may stay unanswered. */
    private static void serve(final Callable handler, final long token) {
        try {
            String response = handler.handle(AppLib.requestJson(token));
            Objects.requireNonNull(response, "The handler returned null");
            respond(token, response);
        } catch (Throwable failure) {
            fail(token, failure);
        } finally {
            RUNNING.remove(token);
        }
    }

    /** Answers with the response that the handler wrote as JSON. */
    private static void respond(final long token, final String response) {
        JsonNode json;
        try {
            json = MAPPER.readTree(response);
        } catch (JsonProcessingException failure) {
            throw new IllegalStateException("The handler returned a response that is not JSON", failure);
        }
        JsonNode status = json.path("status_code");
        JsonNode headers = json.path("headers");
        if (!status.isIntegralNumber() || !status.canConvertToInt() || !headers.isObject()) {
            throw new IllegalStateException("The response needs an integer status_code and an object of headers");
        }
        List<Map.Entry<String, String>> entries = new ArrayList<>();
        headers.fields().forEachRemaining(header -> {
            if (!header.getValue().isTextual()) {
                throw new IllegalStateException("The header " + header.getKey() + " is not a string");
            }
            entries.add(Map.entry(header.getKey(), header.getValue().textValue()));
        });
        JsonNode content = json.path("content");
        if (content.isMissingNode() || content.isNull()) {
            AppLib.respond(token, status.intValue(), entries, AppLib.NO_BODY, new byte[0]);
        } else if (content.isTextual()) {
            byte[] text = content.textValue().getBytes(StandardCharsets.UTF_8);
            AppLib.respond(token, status.intValue(), entries, AppLib.TEXT_BODY, text);
        } else {
            byte[] bytes = content.toString().getBytes(StandardCharsets.UTF_8);
            AppLib.respond(token, status.intValue(), entries, AppLib.JSON_BODY, bytes);
        }
    }

    /** Logs the failure and answers 500. The client does not learn why. */
    private static void fail(final long token, final Throwable failure) {
        try {
            LOGGER.log(System.Logger.Level.ERROR, "A request handler failed", failure);
        } finally {
            AppLib.respondError(
                    token, failure.getClass().getSimpleName(), String.valueOf(failure.getMessage()));
        }
    }

    private static void release(final MemorySegment context) {
        HANDLERS.remove(context.address());
    }

    private static void cancel(final MemorySegment context) {
        Thread worker = RUNNING.get(context.address());
        if (worker != null) {
            worker.interrupt();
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
