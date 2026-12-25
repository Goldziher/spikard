package dev.spikard;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatIllegalStateException;

import org.junit.jupiter.api.Test;

/**
 * Passes stale and wrong handles to the native library, past the checks of {@link App} and {@link Server}.
 *
 * <p>The library keeps a generation and a type for each handle, so none of these calls reaches freed memory.
 */
class NativeHandleTest {
    private static final long STOP_TIMEOUT_MILLIS = 10_000;

    @Test
    void aFreedAppIsRejected() {
        long app = AppLib.create();
        AppLib.free(app);
        assertThatIllegalStateException()
                .isThrownBy(() -> AppLib.configure(app, config()))
                .withMessage("Failed to configure the app: handle generation is stale");
        assertThatIllegalStateException()
                .isThrownBy(() -> AppLib.run(app))
                .withMessage("Failed to run the server: handle generation is stale");
        assertThat(ServerLib.start(app)).isZero();
    }

    /** A second free must not free the app that took the place of the first one. */
    @Test
    void freeingAnAppTwiceFreesNoOtherApp() {
        long freed = AppLib.create();
        AppLib.free(freed);
        long next = AppLib.create();
        assertThat(next).isNotEqualTo(freed);
        AppLib.free(freed);
        try {
            assertThat(AppLib.configure(next, config())).isEqualTo(next);
        } finally {
            AppLib.free(next);
        }
    }

    @Test
    void aStoppedServerIsRejected() {
        long server = ServerLib.start(AppLib.configure(AppLib.create(), config()));
        assertThat(server).isNotZero();
        ServerLib.stop(server, STOP_TIMEOUT_MILLIS);
        assertThatIllegalStateException()
                .isThrownBy(() -> ServerLib.localAddress(server))
                .withMessageStartingWith("Failed to read the address of the server");
        assertThatIllegalStateException()
                .isThrownBy(() -> ServerLib.stop(server, STOP_TIMEOUT_MILLIS))
                .withMessageStartingWith("Failed to stop the server");
    }

    @Test
    void aHandleOfAnotherTypeIsRejected() {
        long app = AppLib.create();
        try {
            assertThatIllegalStateException()
                    .isThrownBy(() -> ServerLib.localAddress(app))
                    .withMessageStartingWith("Failed to read the address of the server");
        } finally {
            AppLib.free(app);
        }
        long server = ServerLib.start(AppLib.configure(AppLib.create(), config()));
        try {
            assertThatIllegalStateException()
                    .isThrownBy(() -> AppLib.configure(server, config()))
                    .withMessage("Failed to configure the app: handle has the wrong type");
        } finally {
            ServerLib.stop(server, STOP_TIMEOUT_MILLIS);
        }
    }

    private static String config() {
        return App.configJson(ServerConfig.builder().withHost("127.0.0.1").withPort(0).build());
    }
}
