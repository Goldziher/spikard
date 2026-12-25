package dev.spikard;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;

/**
 * The C functions behind {@link Server}.
 *
 * <p>They are apart from {@link AppLib} so that an app that only calls {@link App#run()} does not
 * need them.
 *
 * <p>The functions that return an {@code int} return one of the status codes below, or another number for
 * a failure that sets the last error.
 */
@SuppressWarnings("PMD")
final class ServerLib {
    /** The status of a call that did what it was asked for. */
    static final int OK = 0;

    /** The status of a stop that dropped requests because the timeout passed. */
    static final int DRAIN_TIMEOUT = 6;

    /** The status of a stop of a server that has ended before. */
    static final int ALREADY_STOPPED = 8;

    /** Holds the longest IPv6 address with a zone, a port and the final NUL. */
    private static final long ADDRESS_BYTES = 128;

    private static final MethodHandle START =
            AppLib.link("spikard_app_start", FunctionDescriptor.of(JAVA_LONG, JAVA_LONG));
    private static final MethodHandle STOP =
            AppLib.link("spikard_server_stop", FunctionDescriptor.of(JAVA_INT, JAVA_LONG, JAVA_LONG));
    /** The parameters are the server, the buffer, its size and where to write the size the address needs. */
    private static final MethodHandle LOCAL_ADDR = AppLib.link(
            "spikard_server_local_addr",
            FunctionDescriptor.of(JAVA_INT, JAVA_LONG, ADDRESS, JAVA_LONG, ADDRESS));
    private static final MethodHandle FREE =
            AppLib.link("spikard_server_free", FunctionDescriptor.ofVoid(JAVA_LONG));

    private ServerLib() {}

    /**
     * Binds the configured address. The call uses up {@code app}, also when it fails.
     *
     * @return the handle of the server, or 0 with the last error set
     */
    static long start(final long app) {
        return AppLib.call(() -> (long) START.invokeExact(app));
    }

    /** Returns the bound address as {@code ip:port}. */
    static String localAddress(final long server) {
        return localAddress(server, ADDRESS_BYTES);
    }

    /**
     * Returns the bound address as {@code ip:port}.
     *
     * @param capacity the size of the first buffer. A longer address gets a second one.
     */
    static String localAddress(final long server, final long capacity) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment needed = arena.allocate(JAVA_LONG);
            MemorySegment buffer = arena.allocate(capacity);
            int status = readAddress(server, buffer, needed);
            long size = needed.get(JAVA_LONG, 0);
            if (status != OK && size > capacity) {
                buffer = arena.allocate(size);
                status = readAddress(server, buffer, needed);
            }
            if (status != OK) {
                throw AppLib.failure("read the address of the server");
            }
            return buffer.getString(0);
        }
    }

    /**
     * Stops the server and frees its handle, also when the stop fails.
     *
     * <p>A server that has ended before, for example on a signal, counts as stopped.
     */
    static void stop(final long server, final long timeoutMillis) {
        try {
            int status = requestStop(server, timeoutMillis);
            if (status == DRAIN_TIMEOUT) {
                throw AppLib.failure("finish the requests in flight within " + timeoutMillis + " ms");
            }
            if (status != OK && status != ALREADY_STOPPED) {
                throw AppLib.failure("stop the server");
            }
        } finally {
            AppLib.call(() -> {
                FREE.invokeExact(server);
                return null;
            });
        }
    }

    /** Stops the server, but keeps its handle. Returns the status of the C library. */
    static int requestStop(final long server, final long timeoutMillis) {
        return AppLib.call(() -> (int) STOP.invokeExact(server, timeoutMillis));
    }

    private static int readAddress(final long server, final MemorySegment buffer, final MemorySegment needed) {
        return AppLib.call(() -> (int) LOCAL_ADDR.invokeExact(server, buffer, buffer.byteSize(), needed));
    }
}
