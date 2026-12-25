/**
 * Loads the native library through the Java binding and does nothing else.
 *
 * <p>{@code python3 scripts/check_ffi.py abi -- java -cp packages/java/target/classes
 * crates/spikard-ffi/tests/abi/LoadNative.java} runs it against a library with another ABI version.
 */
final class LoadNative {
    private LoadNative() {
    }

    public static void main(String[] arguments) throws ClassNotFoundException {
        Class.forName("dev.spikard.NativeLib");
    }
}
