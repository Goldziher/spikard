package dev.spikard;

/** The constructors in {@code handles.rs}. */
final class SanitizeHandles {
    private SanitizeHandles() {
    }

    static native long newApp();

    static native long newGraphQlRouteConfig();

    static native long newRouteBuilder();
}
