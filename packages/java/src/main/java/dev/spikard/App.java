package dev.spikard;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.lang.invoke.MethodHandle;
import java.time.Duration;
import java.util.Objects;

/**
 * Collects routes and a configuration, then serves them.
 *
 * <p>An app serves once, through {@link #run()} or {@link #start()}. After that it takes no more
 * routes. It is safe for use by several threads.
 *
 * <p>A handler that throws is answered with a 500 problem document that does not repeat the
 * exception. The exception goes to the {@link System.Logger} named {@code dev.spikard.App}.
 */
@SuppressWarnings("PMD")
public class App implements AutoCloseable {
    private static final ObjectMapper MAPPER = new ObjectMapper()
            .registerModule(new com.fasterxml.jackson.datatype.jdk8.Jdk8Module());
    private static final Duration DEFAULT_SHUTDOWN_TIMEOUT = Duration.ofSeconds(30);

    private Duration shutdownTimeout = DEFAULT_SHUTDOWN_TIMEOUT;
    private long handle;
    private boolean running;
    private Server server;

    /** Creates an app without routes that listens on 127.0.0.1:8000. */
    public App() {
        handle = AppLib.create();
    }

    /**
     * Sets the server configuration.
     *
     * @param config the configuration. Port 0 lets the system choose a free port.
     * @return this app
     * @throws IllegalStateException if the app is closed, has served or does not accept the configuration
     */
    public synchronized App config(final ServerConfig config) {
        Objects.requireNonNull(config, "config must not be null");
        handle = AppLib.configure(requireHandle(), configJson(config));
        final Long millis = config.shutdownTimeoutMs();
        if (millis == null) {
            shutdownTimeout = DEFAULT_SHUTDOWN_TIMEOUT;
        } else {
            // In the configuration 0 turns the limit off.
            shutdownTimeout = Duration.ofMillis(millis == 0 ? Long.MAX_VALUE : millis);
        }
        return this;
    }

    /**
     * Registers a handler for the route that {@code builder} describes.
     *
     * @param handler receives the request as JSON and returns the response as JSON
     * @param builder the route. The app copies it, so the caller still closes it.
     * @return this app
     * @throws IllegalStateException if the app is closed or has served, or the server rejects the route
     */
    public synchronized App registerAppRoute(final Callable handler, final RouteBuilder builder) {
        long app = requireHandle();
        try (RouteBuilder.HandleLease lease = builder.borrowHandle()) {
            checkRegistration(AppLib.registerRoute(app, Handlers.add(handler), lease.handle().address()), "the route");
        }
        return this;
    }

    /**
     * Registers a handler for GET requests to {@code path}.
     *
     * @param path the path, for example {@code /users/{id}}
     * @param handler receives the request as JSON and returns the response as JSON
     * @return this app
     * @throws IllegalStateException if the app is closed or has served, or the server rejects the route
     */
    public App get(final String path, final Callable handler) {
        return register(AppLib.GET, "GET", path, handler);
    }

    /**
     * Registers a handler for POST requests to {@code path}.
     *
     * @param path the path, for example {@code /users/{id}}
     * @param handler receives the request as JSON and returns the response as JSON
     * @return this app
     * @throws IllegalStateException if the app is closed or has served, or the server rejects the route
     */
    public App post(final String path, final Callable handler) {
        return register(AppLib.POST, "POST", path, handler);
    }

    /**
     * Registers a handler for PUT requests to {@code path}.
     *
     * @param path the path, for example {@code /users/{id}}
     * @param handler receives the request as JSON and returns the response as JSON
     * @return this app
     * @throws IllegalStateException if the app is closed or has served, or the server rejects the route
     */
    public App put(final String path, final Callable handler) {
        return register(AppLib.PUT, "PUT", path, handler);
    }

    /**
     * Registers a handler for PATCH requests to {@code path}.
     *
     * @param path the path, for example {@code /users/{id}}
     * @param handler receives the request as JSON and returns the response as JSON
     * @return this app
     * @throws IllegalStateException if the app is closed or has served, or the server rejects the route
     */
    public App patch(final String path, final Callable handler) {
        return register(AppLib.PATCH, "PATCH", path, handler);
    }

    /**
     * Registers a handler for DELETE requests to {@code path}.
     *
     * @param path the path, for example {@code /users/{id}}
     * @param handler receives the request as JSON and returns the response as JSON
     * @return this app
     * @throws IllegalStateException if the app is closed or has served, or the server rejects the route
     */
    public App delete(final String path, final Callable handler) {
        return register(AppLib.DELETE, "DELETE", path, handler);
    }

    /**
     * Registers a handler for HEAD requests to {@code path}.
     *
     * @param path the path, for example {@code /users/{id}}
     * @param handler receives the request as JSON and returns the response as JSON
     * @return this app
     * @throws IllegalStateException if the app is closed or has served, or the server rejects the route
     */
    public App head(final String path, final Callable handler) {
        return register(AppLib.HEAD, "HEAD", path, handler);
    }

    /**
     * Registers a handler for OPTIONS requests to {@code path}.
     *
     * @param path the path, for example {@code /users/{id}}
     * @param handler receives the request as JSON and returns the response as JSON
     * @return this app
     * @throws IllegalStateException if the app is closed or has served, or the server rejects the route
     */
    public App options(final String path, final Callable handler) {
        return register(AppLib.OPTIONS, "OPTIONS", path, handler);
    }

    /**
     * Registers a handler for CONNECT requests to {@code path}.
     *
     * @param path the path, for example {@code /users/{id}}
     * @param handler receives the request as JSON and returns the response as JSON
     * @return this app
     * @throws IllegalStateException if the app is closed or has served, or the server rejects the route
     */
    public App connect(final String path, final Callable handler) {
        return register(AppLib.CONNECT, "CONNECT", path, handler);
    }

    /**
     * Registers a handler for TRACE requests to {@code path}.
     *
     * @param path the path, for example {@code /users/{id}}
     * @param handler receives the request as JSON and returns the response as JSON
     * @return this app
     * @throws IllegalStateException if the app is closed or has served, or the server rejects the route
     */
    public App trace(final String path, final Callable handler) {
        return register(AppLib.TRACE, "TRACE", path, handler);
    }

    /**
     * Serves on the calling thread until the server ends, for example after SIGTERM.
     *
     * @throws IllegalStateException if the app is closed, has served or the server fails, for example
     *     because the port is taken
     */
    public void run() {
        long app;
        synchronized (this) {
            app = requireHandle();
            handle = 0;
            running = true;
        }
        try {
            AppLib.run(app);
        } finally {
            synchronized (this) {
                running = false;
            }
        }
    }

    /**
     * Binds the configured address and serves in the background.
     *
     * @return the server, which accepts connections already
     * @throws IllegalStateException if the app is closed, has served or the server cannot start, for
     *     example because the port is taken. The app cannot start again then.
     */
    public synchronized Server start() {
        long started = ServerLib.start(requireHandle());
        handle = 0;
        if (started == 0) {
            throw AppLib.failure("start the server");
        }
        server = Server.of(started, shutdownTimeout);
        return server;
    }

    /**
     * Frees the app. Stops the server that {@link #start()} returned, if it still runs.
     *
     * @throws IllegalStateException if another thread is in {@link #run()}, which nothing but the end
     *     of the server can stop
     */
    @Override
    public void close() {
        Server started;
        synchronized (this) {
            if (running) {
                throw new IllegalStateException("The app cannot be closed while run() serves");
            }
            if (handle != 0) {
                AppLib.free(handle);
                handle = 0;
            }
            started = server;
        }
        if (started != null) {
            started.close();
        }
    }

    private synchronized App register(
            final MethodHandle function, final String method, final String path, final Callable handler) {
        long app = requireHandle();
        Objects.requireNonNull(path, "path must not be null");
        checkRegistration(
                AppLib.register(function, app, Handlers.add(handler), path), "the route " + method + " " + path);
        return this;
    }

    /** Call this right after the registration, before another native call replaces its error. */
    private static void checkRegistration(final int status, final String route) {
        if (status != 0) {
            throw AppLib.failure("register " + route);
        }
    }

    private long requireHandle() {
        if (handle == 0) {
            throw new IllegalStateException("The app is closed or has served already");
        }
        return handle;
    }

    static String configJson(final ServerConfig config) {
        ObjectNode json = MAPPER.valueToTree(config);
        // The record keeps the port, an unsigned 16-bit number, in a short.
        json.put("port", Short.toUnsignedInt(config.port()));
        return json.toString();
    }
}
