package dev.spikard;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatNullPointerException;

import java.lang.foreign.MemorySegment;
import org.junit.jupiter.api.Test;

/** Checks how long the package keeps a handler. */
class HandlersTest {
    @Test
    void theServerReleasesTheHandlersOfAFreedApp() {
        MemorySegment context = Handlers.add(request -> "{}");
        long app = AppLib.create();
        assertThat(AppLib.register(AppLib.GET, app, context, "/")).isZero();
        assertThat(Handlers.contains(context)).isTrue();
        AppLib.free(app);
        assertThat(Handlers.contains(context)).isFalse();
    }

    @Test
    void theServerReleasesTheHandlerOfAFailedRegistration() {
        long app = AppLib.create();
        AppLib.free(app);
        MemorySegment context = Handlers.add(request -> "{}");
        assertThat(AppLib.register(AppLib.GET, app, context, "/")).isNotZero();
        assertThat(Handlers.contains(context)).isFalse();
    }

    @Test
    void aMissingHandlerIsAnError() {
        assertThatNullPointerException().isThrownBy(() -> Handlers.add(null));
    }
}
