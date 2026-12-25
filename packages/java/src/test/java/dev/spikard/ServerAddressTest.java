package dev.spikard;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatIllegalStateException;

import java.net.InetSocketAddress;
import java.time.Duration;
import org.junit.jupiter.api.Test;

/** Checks the conversions of {@link Server}, which need no native library. */
class ServerAddressTest {
    @Test
    void parsesBothAddressFamilies() {
        InetSocketAddress ipv4 = Server.parseAddress("127.0.0.1:8000");
        assertThat(ipv4.getAddress().getHostAddress()).isEqualTo("127.0.0.1");
        assertThat(ipv4.getPort()).isEqualTo(8000);
        InetSocketAddress ipv6 = Server.parseAddress("[::1]:65535");
        assertThat(ipv6.getAddress().isLoopbackAddress()).isTrue();
        assertThat(ipv6.getPort()).isEqualTo(65535);
    }

    @Test
    void anAddressWithoutAPortIsAnError() {
        assertThatIllegalStateException().isThrownBy(() -> Server.parseAddress("localhost"));
    }

    @Test
    void timeoutsAreClampedToWhatTheLibraryTakes() {
        assertThat(Server.timeoutMillis(Duration.ofSeconds(-1))).isEqualTo(1);
        assertThat(Server.timeoutMillis(Duration.ZERO)).isEqualTo(1);
        assertThat(Server.timeoutMillis(Duration.ofSeconds(2))).isEqualTo(2000);
        assertThat(Server.timeoutMillis(Duration.ofSeconds(Long.MAX_VALUE))).isEqualTo(Long.MAX_VALUE);
    }
}
