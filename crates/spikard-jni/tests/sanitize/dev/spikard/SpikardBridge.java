package dev.spikard;

/**
 * The native methods of the Kotlin {@code SpikardBridge}, under the same class name.
 *
 * <p>{@code scripts/tests/test_sanitize_ffi.py} fails when this list differs from the exports of the crate.
 */
final class SpikardBridge {
    private SpikardBridge() {
    }

    static native String nativeSchemaFull();

    static native String nativeSchemaQueryMutation();

    static native String nativeSchemaQueryOnly();

    static native String nativeCorsConfigAllowedMethodsJoined(String selfJson);

    static native String nativeCorsConfigAllowedHeadersJoined(String selfJson);

    static native boolean nativeCorsConfigIsOriginAllowed(String selfJson, String requestJson);

    static native boolean nativeCorsConfigIsMethodAllowed(String selfJson, String requestJson);

    static native String nativeProblemDetailsWithDetail(String selfJson, String requestJson);

    static native String nativeProblemDetailsWithInstance(String selfJson, String requestJson);

    static native String nativeProblemDetailsToJson(String selfJson);

    static native String nativeProblemDetailsToJsonPretty(String selfJson);

    static native String nativeResponseSetHeader(String selfJson, String requestJson);

    static native String nativeSseEventWithId(String selfJson, String requestJson);

    static native String nativeSseEventWithRetry(String selfJson, String requestJson);

    static native String nativeUploadFileReadToString(String selfJson);

    static native String nativeUploadFileContentTypeOrDefault(String selfJson);
}
