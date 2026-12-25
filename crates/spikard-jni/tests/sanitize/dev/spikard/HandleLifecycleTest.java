package dev.spikard;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.file.Path;

/**
 * Creates, uses and frees every kind of native handle through the JNI library.
 *
 * <p>Usage: {@code HandleLifecycleTest <libspikard_jni> <handles library> [leak]}. Prints the number of checks and
 * exits 1 when one fails. With {@code leak} it skips the free calls instead, to show that the leak is reported.
 */
public final class HandleLifecycleTest {
    private static final int ROUNDS = 64;
    private static final String ZERO_HANDLE = "native handle must not be zero";

    private static int checks;
    private static int failures;

    private HandleLifecycleTest() {
    }

    public static void main(String[] args) throws IllegalAccessException {
        boolean leak = args.length == 3 && "leak".equals(args[2]);
        if (args.length != 2 && !leak) {
            System.err.println("usage: HandleLifecycleTest <libspikard_jni> <handles library> [leak]");
            System.exit(2);
        }
        System.load(Path.of(args[0]).toAbsolutePath().toString());
        System.load(Path.of(args[1]).toAbsolutePath().toString());

        if (leak) {
            for (int round = 0; round < ROUNDS; round++) {
                SpikardBridge.nativeRouteBuilderHandlerName(SanitizeHandles.newRouteBuilder(), "leaked");
            }
            return;
        }
        for (int round = 0; round < ROUNDS; round++) {
            checkApp();
            checkGraphQlRouteConfig();
            checkRouteBuilder();
        }
        checkZeroHandles();
        System.out.printf("checks: %d, failures: %d%n", checks, failures);
        if (failures != 0) {
            System.exit(1);
        }
    }

    private static void checkApp() {
        long app = SanitizeHandles.newApp();
        String request = "{\"path\":\"/graphql\",\"method\":\"Post\",\"schema_type\":\"unknown\","
            + "\"config\":{\"introspection_enabled\":true}}";
        SpikardBridgeException error = thrown(() -> SpikardBridge.nativeAppRegisterGraphqlRoute(app, request));
        check(error != null && "GraphQL".equals(error.kind()), "unknown schema type throws a typed exception");
        check(thrown(() -> SpikardBridge.nativeAppRegisterGraphqlRoute(app, "{")) != null, "malformed request throws");
        SpikardBridge.nativeFreeApp(app);
    }

    private static void checkGraphQlRouteConfig() {
        long config = SanitizeHandles.newGraphQlRouteConfig();
        check(SpikardBridge.nativeGraphQlRouteConfigGetDescription(config) == null, "description is absent");
        check(thrown(() -> SpikardBridge.nativeGraphQlRouteConfigEnablePlayground(config, "{")) != null,
            "malformed flag throws");

        long path = SpikardBridge.nativeGraphQlRouteConfigPath(config, "/api");
        long method = SpikardBridge.nativeGraphQlRouteConfigMethod(path, "GET");
        long playground = SpikardBridge.nativeGraphQlRouteConfigEnablePlayground(method, "true");
        long description = SpikardBridge.nativeGraphQlRouteConfigDescription(playground, "d\u00e9j\u00e0 vu");
        SpikardBridge.nativeFreeGraphQlRouteConfig(config);
        SpikardBridge.nativeFreeGraphQlRouteConfig(path);
        SpikardBridge.nativeFreeGraphQlRouteConfig(method);
        SpikardBridge.nativeFreeGraphQlRouteConfig(playground);

        check("/api".equals(SpikardBridge.nativeGraphQlRouteConfigGetPath(description)), "path is kept");
        check("GET".equals(SpikardBridge.nativeGraphQlRouteConfigGetMethod(description)), "method is kept");
        check(SpikardBridge.nativeGraphQlRouteConfigIsPlaygroundEnabled(description), "playground is enabled");
        check("d\u00e9j\u00e0 vu".equals(SpikardBridge.nativeGraphQlRouteConfigGetDescription(description)),
            "description is kept");
        SpikardBridge.nativeFreeGraphQlRouteConfig(description);
    }

    private static void checkRouteBuilder() {
        long builder = SanitizeHandles.newRouteBuilder();
        check(thrown(() -> SpikardBridge.nativeRouteBuilderRequestSchemaJson(builder, "{")) != null,
            "malformed schema throws");

        long named = SpikardBridge.nativeRouteBuilderHandlerName(builder, "create_item");
        long schema = SpikardBridge.nativeRouteBuilderRequestSchemaJson(named, "{\"type\":\"object\"}");
        long limited = SpikardBridge.nativeRouteBuilderBodyLimit(schema, "1024");
        long dependent = SpikardBridge.nativeRouteBuilderHandlerDependencies(limited, "[\"db\"]");
        long sync = SpikardBridge.nativeRouteBuilderSync(dependent);
        for (long handle : new long[] {builder, named, schema, limited, dependent, sync}) {
            check(handle != 0, "builder call returns a handle");
            SpikardBridge.nativeFreeRouteBuilder(handle);
        }
    }

    /** Free accepts zero. Every other method must throw for it. */
    private static void checkZeroHandles() throws IllegalAccessException {
        for (Method method : SpikardBridge.class.getDeclaredMethods()) {
            if (!Modifier.isNative(method.getModifiers())) {
                continue;
            }
            Object[] arguments = method.getParameterCount() == 1 ? new Object[] {0L} : new Object[] {0L, "{}"};
            Throwable error = null;
            try {
                method.invoke(null, arguments);
            } catch (InvocationTargetException exception) {
                error = exception.getCause();
            }
            boolean expected = method.getName().startsWith("nativeFree")
                ? error == null
                : error instanceof SpikardBridgeException && ZERO_HANDLE.equals(error.getMessage());
            check(expected, method.getName() + "(0) gave " + error);
        }
    }

    private static SpikardBridgeException thrown(Runnable call) {
        try {
            call.run();
            return null;
        } catch (SpikardBridgeException exception) {
            return exception;
        }
    }

    private static void check(boolean condition, String what) {
        checks++;
        if (!condition) {
            failures++;
            System.err.println("failed: " + what);
        }
    }
}
