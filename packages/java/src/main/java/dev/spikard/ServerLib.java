package dev.spikard;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;

/**
 * The C functions behind {@link Server}.
 *
 * <p>They are apart from {@link AppLib} so that an app that only calls {@link App#run()} does not
 * need them.
 */
@SuppressWarnings("PMD")
final class ServerLib {
    private static final MethodHandle START =
            AppLib.link("spikard_app_start", FunctionDescriptor.of(JAVA_LONG, JAVA_LONG));
    private static final MethodHandle STOP =
            AppLib.link("spikard_server_stop", FunctionDescriptor.of(JAVA_INT, JAVA_LONG, JAVA_LONG));
    private static final MethodHandle LOCAL_ADDR =
            AppLib.link("spikard_server_local_addr", FunctionDescriptor.of(ADDRESS, JAVA_LONG));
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
        MemorySegment address = AppLib.call(() -> (MemorySegment) LOCAL_ADDR.invokeExact(server));
        if (address.address() == 0) {
            throw AppLib.failure("read the address of the server");
        }
        try {
            return AppLib.text(address);
        } finally {
            AppLib.freeString(address);
        }
    }

    /** Stops the server and frees its handle, also when the requests in flight outlast the timeout. */
    static void stop(final long server, final long timeoutMillis) {
        try {
            int status = AppLib.call(() -> (int) STOP.invokeExact(server, timeoutMillis));
            if (status != 0) {
                throw AppLib.failure("stop the server within " + timeoutMillis + " ms");
            }
        } finally {
            AppLib.call(() -> {
                FREE.invokeExact(server);
                return null;
            });
        }
    }
}
