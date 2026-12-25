package dev.spikard;

/** The two constructors of the Kotlin exception that the native library calls. */
public final class SpikardBridgeException extends RuntimeException {
    private static final long serialVersionUID = 1L;

    private final String kind;

    public SpikardBridgeException(String message) {
        this(message, null, -1, -1L);
    }

    public SpikardBridgeException(String message, String kind, int status, long retryAfterMs) {
        super(message);
        this.kind = kind;
    }

    String kind() {
        return kind;
    }
}
