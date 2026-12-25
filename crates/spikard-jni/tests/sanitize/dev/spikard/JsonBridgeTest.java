package dev.spikard;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.file.Path;
import java.util.Arrays;

/**
 * Passes values and faulty JSON through every method of the JNI library.
 *
 * <p>Usage: {@code JsonBridgeTest <libspikard_jni> <planted leak library> [leak]}. Prints the number of checks and
 * exits 1 when one fails. With {@code leak} it leaks memory instead, to show that the leak is reported.
 */
public final class JsonBridgeTest {
    private static final int ROUNDS = 64;
    private static final String CORS = "{\"allowed_origins\":[\"https://example.com\"],\"allowed_methods\":[\"GET\"],"
        + "\"allowed_headers\":[\"x-trace\"]}";
    private static final String PROBLEM = "{\"type\":\"about:blank\",\"title\":\"Not Found\",\"status\":404}";
    private static final String RESPONSE = "{\"content\":null,\"status_code\":200,\"headers\":{}}";
    private static final String EVENT = "{\"event_type\":null,\"data\":{\"n\":1},\"id\":null,\"retry\":null}";
    private static final String UPLOAD = "{\"filename\":\"a.txt\",\"content\":\"d\u00e9j\u00e0 vu\"}";

    private static int checks;
    private static int failures;

    private JsonBridgeTest() {
    }

    public static void main(String[] args) throws IllegalAccessException {
        boolean leak = args.length == 3 && "leak".equals(args[2]);
        if (args.length != 2 && !leak) {
            System.err.println("usage: JsonBridgeTest <libspikard_jni> <planted leak library> [leak]");
            System.exit(2);
        }
        System.load(Path.of(args[0]).toAbsolutePath().toString());
        System.load(Path.of(args[1]).toAbsolutePath().toString());

        for (int round = 0; round < ROUNDS; round++) {
            if (leak) {
                PlantedLeak.leak();
            } else {
                checkValues();
                checkMalformedJson();
            }
        }
        if (leak) {
            return;
        }
        System.out.printf("checks: %d, failures: %d%n", checks, failures);
        if (failures != 0) {
            System.exit(1);
        }
    }

    private static void checkValues() {
        check(!SpikardBridge.nativeSchemaFull().isEmpty(), "full schema");
        check(!SpikardBridge.nativeSchemaQueryMutation().isEmpty(), "query and mutation schema");
        check(!SpikardBridge.nativeSchemaQueryOnly().isEmpty(), "query schema");

        contains(SpikardBridge.nativeCorsConfigAllowedMethodsJoined(CORS), "GET");
        contains(SpikardBridge.nativeCorsConfigAllowedHeadersJoined(CORS), "x-trace");
        check(SpikardBridge.nativeCorsConfigIsOriginAllowed(CORS, "{\"origin\":\"https://example.com\"}"),
            "a listed origin is allowed");
        check(!SpikardBridge.nativeCorsConfigIsOriginAllowed(CORS, "{\"origin\":\"https://example.org\"}"),
            "another origin is not allowed");
        check(!SpikardBridge.nativeCorsConfigIsMethodAllowed(CORS, "{\"method\":\"DELETE\"}"),
            "another method is not allowed");

        contains(SpikardBridge.nativeProblemDetailsWithDetail(PROBLEM, "{\"detail\":\"no such user\"}"), "no such user");
        contains(SpikardBridge.nativeProblemDetailsWithInstance(PROBLEM, "{\"instance\":\"/users/42\"}"), "/users/42");
        contains(SpikardBridge.nativeProblemDetailsToJson(PROBLEM), "Not Found");
        contains(SpikardBridge.nativeProblemDetailsToJsonPretty(PROBLEM), "Not Found");
        contains(SpikardBridge.nativeResponseSetHeader(RESPONSE, "{\"key\":\"x-kind\",\"value\":\"item\"}"), "x-kind");
        contains(SpikardBridge.nativeSseEventWithId(EVENT, "{\"id\":\"event-7\"}"), "event-7");
        contains(SpikardBridge.nativeSseEventWithRetry(EVENT, "{\"retry_ms\":3000}"), "3000");
        contains(SpikardBridge.nativeUploadFileReadToString(UPLOAD), "d\u00e9j\u00e0 vu");
        contains(SpikardBridge.nativeUploadFileContentTypeOrDefault(UPLOAD), "/");
    }

    /** Every method that takes JSON must throw for text that is not JSON. */
    private static void checkMalformedJson() throws IllegalAccessException {
        for (Method method : SpikardBridge.class.getDeclaredMethods()) {
            if (!Modifier.isNative(method.getModifiers()) || method.getParameterCount() == 0) {
                continue;
            }
            Object[] arguments = new Object[method.getParameterCount()];
            Arrays.fill(arguments, "{");
            Throwable error = null;
            try {
                method.invoke(null, arguments);
            } catch (InvocationTargetException exception) {
                error = exception.getCause();
            }
            check(error instanceof SpikardBridgeException, method.getName() + "(\"{\") gave " + error);
        }
    }

    private static void contains(String text, String expected) {
        check(text != null && text.contains(expected), "expected " + expected + " in " + text);
    }

    private static void check(boolean condition, String what) {
        checks++;
        if (!condition) {
            failures++;
            System.err.println("failed: " + what);
        }
    }
}
