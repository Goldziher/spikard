package dev.spikard;

import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.time.Duration;
import java.util.Objects;

/**
 * A running server. {@link App#start()} returns it.
 *
 * <p>It is safe for use by several threads. Do not stop a server from one of its own handlers: the
 * stop waits for that handler.
 */
@SuppressWarnings("PMD")
public final class Server implements AutoCloseable {
    private static final Duration SHORTEST_TIMEOUT = Duration.ofMillis(1);
    private static final Duration LONGEST_TIMEOUT = Duration.ofMillis(Long.MAX_VALUE);

    private final InetSocketAddress address;
    private final Duration closeTimeout;
    private long handle;

    private Server(final long handle, final InetSocketAddress address, final Duration closeTimeout) {
        this.handle = handle;
        this.address = address;
        this.closeTimeout = closeTimeout;
    }

    /** Takes over the native server {@code handle}, and stops it if its address cannot be read. */
    static Server of(final long handle, final Duration closeTimeout) {
        try {
            return new Server(handle, parseAddress(ServerLib.localAddress(handle)), closeTimeout);
        } catch (RuntimeException failure) {
            try {
                ServerLib.stop(handle, SHORTEST_TIMEOUT.toMillis());
            } catch (RuntimeException stopFailure) {
                failure.addSuppressed(stopFailure);
            }
            throw failure;
        }
    }

    /**
     * Returns the address the server is bound to.
     *
     * @return the address, with the port the system chose if the configured port is 0
     */
    public InetSocketAddress address() {
        return address;
    }

    /**
     * Stops accepting connections and waits for the requests in flight.
     *
     * <p>Does nothing if the server has been stopped before or has ended by itself.
     *
     * @param timeout how long to wait for the requests in flight
     * @throws IllegalStateException if a request is still in flight at the end of the timeout or if the
     *     stop fails. The server drops the request and cannot be used any more.
     */
    public synchronized void stop(final Duration timeout) {
        Objects.requireNonNull(timeout, "timeout must not be null");
        if (handle == 0) {
            return;
        }
        long stopped = handle;
        handle = 0;
        ServerLib.stop(stopped, timeoutMillis(timeout));
    }

    /** Stops the server like {@link #stop(Duration)}, with the {@code shutdownTimeout} of its configuration. */
    @Override
    public void close() {
        stop(closeTimeout);
    }

    /** Converts a timeout to at least 1 ms, because the C library may give 0 a meaning of its own. */
    static long timeoutMillis(final Duration timeout) {
        if (timeout.compareTo(SHORTEST_TIMEOUT) < 0) {
            return SHORTEST_TIMEOUT.toMillis();
        }
        return timeout.compareTo(LONGEST_TIMEOUT) > 0 ? Long.MAX_VALUE : timeout.toMillis();
    }

    /** Parses {@code 127.0.0.1:8000} or {@code [::1]:8000}. */
    static InetSocketAddress parseAddress(final String text) {
        int colon = text.lastIndexOf(':');
        if (colon < 0) {
            throw new IllegalStateException("The server returned the address \"" + text + "\", which has no port");
        }
        String host = text.substring(0, colon);
        if (host.startsWith("[") && host.endsWith("]")) {
            host = host.substring(1, host.length() - 1);
        }
        return new InetSocketAddress(InetAddress.ofLiteral(host), Integer.parseInt(text.substring(colon + 1)));
    }
}
