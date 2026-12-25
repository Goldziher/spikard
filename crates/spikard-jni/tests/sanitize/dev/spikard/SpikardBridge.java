package dev.spikard;

/**
 * The native methods of the Kotlin {@code SpikardBridge} that take a handle, under the same class name.
 *
 * <p>{@code scripts/tests/test_sanitize_ffi.py} fails when this list differs from the exports of the crate.
 */
final class SpikardBridge {
    private SpikardBridge() {
    }

    static native long nativeAppRegisterGraphqlRoute(long handle, String requestJson);

    static native long nativeAppRegisterGraphqlSdlRoute(long handle, String requestJson);

    static native void nativeFreeApp(long handle);

    static native long nativeGraphQlRouteConfigPath(long handle, String requestJson);

    static native long nativeGraphQlRouteConfigMethod(long handle, String requestJson);

    static native long nativeGraphQlRouteConfigEnablePlayground(long handle, String requestJson);

    static native long nativeGraphQlRouteConfigDescription(long handle, String requestJson);

    static native String nativeGraphQlRouteConfigGetPath(long handle);

    static native String nativeGraphQlRouteConfigGetMethod(long handle);

    static native boolean nativeGraphQlRouteConfigIsPlaygroundEnabled(long handle);

    static native String nativeGraphQlRouteConfigGetDescription(long handle);

    static native void nativeFreeGraphQlRouteConfig(long handle);

    static native long nativeRouteBuilderHandlerName(long handle, String requestJson);

    static native long nativeRouteBuilderRequestSchemaJson(long handle, String requestJson);

    static native long nativeRouteBuilderResponseSchemaJson(long handle, String requestJson);

    static native long nativeRouteBuilderParamsSchemaJson(long handle, String requestJson);

    static native long nativeRouteBuilderFileParamsJson(long handle, String requestJson);

    static native long nativeRouteBuilderCors(long handle, String requestJson);

    static native long nativeRouteBuilderCompression(long handle, String requestJson);

    static native long nativeRouteBuilderBodyLimit(long handle, String requestJson);

    static native long nativeRouteBuilderRequestTimeout(long handle, String requestJson);

    static native long nativeRouteBuilderRateLimit(long handle, String requestJson);

    static native long nativeRouteBuilderRequestId(long handle, String requestJson);

    static native long nativeRouteBuilderJwtAuth(long handle, String requestJson);

    static native long nativeRouteBuilderApiKeyAuth(long handle, String requestJson);

    static native long nativeRouteBuilderAuthorization(long handle, String requestJson);

    static native long nativeRouteBuilderLifecycleHooks(long handle, String requestJson);

    static native long nativeRouteBuilderJsonrpcMethod(long handle, String requestJson);

    static native long nativeRouteBuilderOpenrpcSpec(long handle, String requestJson);

    static native long nativeRouteBuilderSync(long handle);

    static native long nativeRouteBuilderHandlerDependencies(long handle, String requestJson);

    static native void nativeFreeRouteBuilder(long handle);
}
